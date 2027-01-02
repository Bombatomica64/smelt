//! Keyed writes through an assertion to a typed record:
//! `(record as any)[key] = value` and `delete (record as any)[key]` (or any
//! chain of assertions to a dynamic keyed view, `as unknown as Record<..>`).
//!
//! JavaScript writes such a key on the record object itself, so every later
//! read of `record` sees it. A typed record is a concrete Rust struct, and the
//! assertion erases it into a COPY: lowered as an ordinary erased index write,
//! the write landed in that temporary and was lost (date-fns'
//! `setDefaultOptions` merged its options into `const result: DefaultOptions =
//! {}` this way and always produced `{}`).
//!
//! The write is lowered against the struct instead: the key is compared with
//! each of the record's own fields, and the matching field is assigned the
//! value converted to that field's type (a `delete` clears an optional field).
//! The record keeps its concrete type throughout.
//!
//! A key that names none of the record's fields adds a property to the object, as
//! a write through a live view of the record does (`live_view.rs`), and a `delete`
//! takes such a property away again.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::peel::{Wrappers, peel};
use crate::lowering::support::source_spelling;
use oxc::ast::ast::{AssignmentTarget, Expression, TSType, UnaryOperator};
use oxc::span::GetSpan;
use smelt_hir::{
    BinOp, Body, ErasureReason, Expr, ExprKind, Literal, LocalDecl, Pattern, PropertyChange, Stmt,
    Type,
};

/// A keyed write's target: the record local and its declared fields.
struct AssertedRecord {
    /// The local holding the record.
    local: smelt_hir::LocalId,
    /// The record's type.
    ty: smelt_hir::TypeId,
    /// Its own fields, as the record type declares them.
    fields: Vec<smelt_hir::Field>,
}

impl ModuleBuilder<'_> {
    /// Lower `(record as any)[key] = value` in statement position against the
    /// record's fields (see the module docs). `false`, having lowered nothing,
    /// for any other assignment.
    pub(in crate::lowering) fn try_asserted_record_key_write(
        &mut self,
        assign: &oxc::ast::ast::AssignmentExpression<'_>,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<bool, SmeltError> {
        if assign.operator != oxc::ast::ast::AssignmentOperator::Assign {
            return Ok(false);
        }
        let AssignmentTarget::ComputedMemberExpression(member) = &assign.left else {
            return Ok(false);
        };
        if self.is_by_key_parameter(member) {
            return Ok(false);
        }
        let Some(record) = self.asserted_record(&member.object, body) else {
            return Ok(false);
        };
        let Some(key_local) = self.asserted_record_key(&member.expression, body, block)? else {
            return Ok(false);
        };
        // The value is evaluated once, after the key, as JavaScript does, and
        // held at the erased carrier each branch converts from: which field it
        // lands in, and so at which type, is decided by the key at run time.
        let span = self.span(assign.span.start, assign.span.end);
        let value = self.expression(&assign.right, body)?;
        let erased = self.erase_with(ErasureReason::DynamicOperator, "keyed record write value");
        let value = Self::erase_to_unknown(value, erased, span, body);
        let value_local =
            self.asserted_record_temp("__smelt_value", erased, value, span, body, block);
        let change = PropertyChange::Write;
        self.asserted_record_guard(&record, change, key_local, span, body, block);
        for field in record.fields.clone() {
            let stored = body.push_expr(Expr {
                kind: ExprKind::Local(value_local),
                ty: erased,
                span,
            });
            let converted = body.push_expr(Expr {
                kind: ExprKind::UnknownCast {
                    value: stored,
                    target: field.ty,
                },
                ty: field.ty,
                span,
            });
            self.asserted_record_branch(&record, &field, key_local, converted, span, body, block);
        }
        let target = self.undeclared_property(&record, key_local, erased, span, body);
        let kept = body.push_expr(Expr {
            kind: ExprKind::Local(value_local),
            ty: erased,
            span,
        });
        let write = Stmt::Assign {
            target,
            value: kept,
        };
        self.asserted_record_otherwise(&record, key_local, write, span, body, block);
        Ok(true)
    }

    /// Lower `delete (record as any)[key]` in statement position: the
    /// matching OPTIONAL field becomes absent. `false` for any other `delete`.
    pub(in crate::lowering) fn try_asserted_record_key_delete(
        &mut self,
        unary: &oxc::ast::ast::UnaryExpression<'_>,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<bool, SmeltError> {
        if unary.operator != UnaryOperator::Delete {
            return Ok(false);
        }
        let Expression::ComputedMemberExpression(member) = peel(&unary.argument, Wrappers::Parens)
        else {
            return Ok(false);
        };
        let Some(record) = self.asserted_record(&member.object, body) else {
            return Ok(false);
        };
        let Some(key_local) = self.asserted_record_key(&member.expression, body, block)? else {
            return Ok(false);
        };
        let span = self.span(unary.span.start, unary.span.end);
        let change = PropertyChange::Delete;
        self.asserted_record_guard(&record, change, key_local, span, body, block);
        for field in record.fields.clone() {
            // A required field cannot be absent in its struct; JavaScript would
            // remove it, which the record's type rules out.
            if !matches!(self.ctx.krate.types.get(field.ty), Some(Type::Optional(..))) {
                continue;
            }
            // The key is removed, not written `undefined`: a field stored with
            // its presence (`smelt_mir::presence`) becomes absent, an `Option`
            // field `None`.
            let receiver = body.push_expr(Expr {
                kind: ExprKind::Local(record.local),
                ty: record.ty,
                span,
            });
            let string_ty = self.ctx.krate.types.intern(Type::String);
            let field_key = body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::String(
                    source_spelling(&self.ctx.krate, field.name)
                        .unwrap_or_default()
                        .to_owned(),
                )),
                ty: string_ty,
                span,
            });
            let bool_ty = self.ctx.krate.types.intern(Type::Bool);
            let removal = body.push_expr(Expr {
                kind: ExprKind::DictRemoveKey {
                    dict: receiver,
                    key: field_key,
                    throws: false,
                },
                ty: bool_ty,
                span,
            });
            self.asserted_record_guarded(&field, key_local, Stmt::Expr(removal), span, body, block);
        }
        let erased = self.erase_with(ErasureReason::DynamicOperator, "keyed record delete");
        let dict = Self::erased_record(&record, erased, span, body);
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let key = body.push_expr(Expr {
            kind: ExprKind::Local(key_local),
            ty: string_ty,
            span,
        });
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        let removal = body.push_expr(Expr {
            kind: ExprKind::DictRemoveKey {
                dict,
                key,
                throws: self.delete_throws(unary.span),
            },
            ty: bool_ty,
            span,
        });
        self.asserted_record_otherwise(&record, key_local, Stmt::Expr(removal), span, body, block);
        Ok(true)
    }

    /// The live erased view of `record`.
    fn erased_record(
        record: &AssertedRecord,
        erased: smelt_hir::TypeId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let value = body.push_expr(Expr {
            kind: ExprKind::Local(record.local),
            ty: record.ty,
            span,
        });
        Self::erase_to_unknown(value, erased, span, body)
    }

    /// The property of `record` the key names, through the record's erased view.
    fn undeclared_property(
        &mut self,
        record: &AssertedRecord,
        key_local: smelt_hir::LocalId,
        erased: smelt_hir::TypeId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let receiver = Self::erased_record(record, erased, span, body);
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let index = body.push_expr(Expr {
            kind: ExprKind::Local(key_local),
            ty: string_ty,
            span,
        });
        body.push_expr(Expr {
            kind: ExprKind::Index { receiver, index },
            ty: erased,
            span,
        })
    }

    /// Push `if (<the key names no field of the record>) <statement>` into `block`.
    fn asserted_record_otherwise(
        &mut self,
        record: &AssertedRecord,
        key_local: smelt_hir::LocalId,
        statement: Stmt,
        span: smelt_hir::Span,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) {
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        let mut cond = None;
        for field in &record.fields {
            let name = source_spelling(&self.ctx.krate, field.name)
                .unwrap_or_default()
                .to_owned();
            let lhs = body.push_expr(Expr {
                kind: ExprKind::Local(key_local),
                ty: string_ty,
                span,
            });
            let rhs = body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::String(name)),
                ty: string_ty,
                span,
            });
            let differs = body.push_expr(Expr {
                kind: ExprKind::BinOp {
                    op: BinOp::NotEq,
                    lhs,
                    rhs,
                },
                ty: bool_ty,
                span,
            });
            cond = Some(cond.map_or(differs, |others| {
                body.push_expr(Expr {
                    kind: ExprKind::BinOp {
                        op: BinOp::And,
                        lhs: others,
                        rhs: differs,
                    },
                    ty: bool_ty,
                    span,
                })
            }));
        }
        if let Some(cond) = cond {
            let then_block = body.push_block(span);
            body.push_stmt_to_block(then_block, statement);
            body.push_stmt_to_block(
                block,
                Stmt::If {
                    cond,
                    then_block,
                    else_block: None,
                },
            );
        }
    }

    /// The record a keyed write targets: `local` seen through one or more
    /// assertions to a dynamic keyed view (`as any`, `as unknown`, `as
    /// Record<string, unknown>`, `as unknown as Record<..>`), where `local`
    /// holds a declared record type with fields. An open record is one without an
    /// assertion too: its keys may name what it does not declare
    /// (`HirCtx::closed_records`). `None` for anything else.
    fn asserted_record(&mut self, object: &Expression<'_>, body: &Body) -> Option<AssertedRecord> {
        let mut inner = peel(object, Wrappers::Parens);
        let mut asserted = false;
        loop {
            let (view, expression) = match inner {
                Expression::TSAsExpression(assertion) => {
                    (&assertion.type_annotation, &assertion.expression)
                }
                Expression::TSTypeAssertion(assertion) => {
                    (&assertion.type_annotation, &assertion.expression)
                }
                _ => break,
            };
            if !Self::is_dynamic_keyed_view(view) {
                return None;
            }
            asserted = true;
            inner = peel(expression, Wrappers::Parens);
        }
        let Expression::Identifier(ident) = peel(inner, Wrappers::Parens) else {
            return None;
        };
        let local = self.scope.lookup(ident.name.as_str())?;
        let ty = Self::local_ty(body, local);
        if !asserted && !self.is_open_record(ty) {
            return None;
        }
        let Some(Type::Class { name, args }) = self.ctx.krate.types.get(ty).cloned() else {
            return None;
        };
        // Only a declared class or interface is a struct the assertion copies.
        // A type alias of an intersection or mapped type (date-fns'
        // `DefaultOptions`) names fields too, but its values are erased objects,
        // whose ordinary erased index write already lands on the shared object.
        if self.class_by_symbol(name).is_none() && self.find_interface(name).is_none() {
            return None;
        }
        let fields = self.json_class_fields(name, &args)?;
        let fields = fields
            .into_iter()
            .filter(|field| field.visibility.is_own_property())
            .collect::<Vec<_>>();
        (!fields.is_empty()).then_some(AssertedRecord { local, ty, fields })
    }

    /// Whether an assertion's target type is a view that any string key may
    /// index: `any`, `unknown`, `Record<..>` or an index-signature literal.
    fn is_dynamic_keyed_view(view: &TSType<'_>) -> bool {
        match view {
            TSType::TSAnyKeyword(_) | TSType::TSUnknownKeyword(_) => true,
            TSType::TSTypeReference(reference) => matches!(
                &reference.type_name,
                oxc::ast::ast::TSTypeName::IdentifierReference(name) if name.name == "Record"
            ),
            TSType::TSTypeLiteral(literal) => literal
                .members
                .iter()
                .any(|member| matches!(member, oxc::ast::ast::TSSignature::TSIndexSignature(_))),
            _ => false,
        }
    }

    /// Lower the key of a keyed record write into a string local, evaluated
    /// once. `None`, having lowered nothing, when the key is not a string.
    fn asserted_record_key(
        &mut self,
        key: &Expression<'_>,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<Option<smelt_hir::LocalId>, SmeltError> {
        let mark = self.speculation_mark(body);
        let key_expr = self.expression(key, body)?;
        let key_ty = Self::expr_ty(body, key_expr);
        if !matches!(self.ctx.krate.types.get(key_ty), Some(Type::String)) {
            self.roll_back_to(mark, body);
            return Ok(None);
        }
        let span = self.span(key.span().start, key.span().end);
        Ok(Some(self.asserted_record_temp(
            "__smelt_key",
            key_ty,
            key_expr,
            span,
            body,
            block,
        )))
    }

    /// Bind `value` to a fresh local named `name` in `block`.
    fn asserted_record_temp(
        &mut self,
        name: &str,
        ty: smelt_hir::TypeId,
        value: smelt_hir::ExprId,
        span: smelt_hir::Span,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> smelt_hir::LocalId {
        let symbol = self.intern_synthesized_name(name);
        let local = body.push_local(LocalDecl {
            name: Some(symbol),
            ty,
            mutable: false,
            span,
        });
        let pat = body.push_pattern(Pattern::Binding(local));
        body.push_stmt_to_block(
            block,
            Stmt::Let {
                pat,
                ty,
                value: Some(value),
            },
        );
        local
    }

    /// Push the guard of a change of the property the key names, in a crate that sets
    /// integrity levels: the branches ask only for the fields the record has.
    fn asserted_record_guard(
        &mut self,
        record: &AssertedRecord,
        change: PropertyChange,
        key_local: smelt_hir::LocalId,
        span: smelt_hir::Span,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) {
        if !self.ctx.sets_integrity_levels {
            return;
        }
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let object = body.push_expr(Expr {
            kind: ExprKind::Local(record.local),
            ty: record.ty,
            span,
        });
        let key = body.push_expr(Expr {
            kind: ExprKind::Local(key_local),
            ty: string_ty,
            span,
        });
        self.guard_property_change((object, change, key), span, (body, block));
    }

    /// Push the check that `object` admits `change` of its property `key` into `block`,
    /// in a program that sets integrity levels.
    pub(in crate::lowering) fn guard_property_change(
        &mut self,
        (object, change, key): (smelt_hir::ExprId, PropertyChange, smelt_hir::ExprId),
        span: smelt_hir::Span,
        (body, block): (&mut Body, smelt_hir::BlockId),
    ) {
        if !self.ctx.sets_integrity_levels {
            return;
        }
        let guard = body.push_expr(Expr {
            kind: ExprKind::ObjectIntegrityGuard {
                object,
                change,
                args: vec![key],
            },
            ty: self.ctx.krate.types.intern(Type::UNDEFINED),
            span,
        });
        body.push_stmt_to_block(block, Stmt::Expr(guard));
    }

    /// Push `if (key === "<field>") record.<field> = value;` into `block`.
    fn asserted_record_branch(
        &mut self,
        record: &AssertedRecord,
        field: &smelt_hir::Field,
        key_local: smelt_hir::LocalId,
        value: smelt_hir::ExprId,
        span: smelt_hir::Span,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) {
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        // The property's source spelling (`weekStartsOn`), which is what a
        // runtime key holds, not the symbol's internal rendering.
        let key_text = source_spelling(&self.ctx.krate, field.name)
            .unwrap_or_default()
            .to_owned();
        let key = body.push_expr(Expr {
            kind: ExprKind::Local(key_local),
            ty: string_ty,
            span,
        });
        let field_key = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::String(key_text)),
            ty: string_ty,
            span,
        });
        let cond = body.push_expr(Expr {
            kind: ExprKind::BinOp {
                op: BinOp::Eq,
                lhs: key,
                rhs: field_key,
            },
            ty: bool_ty,
            span,
        });
        let receiver = body.push_expr(Expr {
            kind: ExprKind::Local(record.local),
            ty: record.ty,
            span,
        });
        let target = body.push_expr(Expr {
            kind: ExprKind::Field {
                receiver,
                field: field.name,
            },
            ty: field.ty,
            span,
        });
        let then_block = body.push_block(span);
        body.push_stmt_to_block(then_block, Stmt::Assign { target, value });
        body.push_stmt_to_block(
            block,
            Stmt::If {
                cond,
                then_block,
                else_block: None,
            },
        );
    }

    /// Push `if (key === "<field>") <statement>` into `block`.
    fn asserted_record_guarded(
        &mut self,
        field: &smelt_hir::Field,
        key_local: smelt_hir::LocalId,
        statement: Stmt,
        span: smelt_hir::Span,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) {
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        let key_text = source_spelling(&self.ctx.krate, field.name)
            .unwrap_or_default()
            .to_owned();
        let key = body.push_expr(Expr {
            kind: ExprKind::Local(key_local),
            ty: string_ty,
            span,
        });
        let field_key = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::String(key_text)),
            ty: string_ty,
            span,
        });
        let cond = body.push_expr(Expr {
            kind: ExprKind::BinOp {
                op: BinOp::Eq,
                lhs: key,
                rhs: field_key,
            },
            ty: bool_ty,
            span,
        });
        let then_block = body.push_block(span);
        body.push_stmt_to_block(then_block, statement);
        body.push_stmt_to_block(
            block,
            Stmt::If {
                cond,
                then_block,
                else_block: None,
            },
        );
    }
}
