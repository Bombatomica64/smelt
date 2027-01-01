//! A member read through an assertion of an erased value to an object type.
//!
//! A type assertion changes nothing at run time, so
//! `(value as { then?: Function }).then` is `value.then`: an ordinary
//! JavaScript property lookup that answers the value's own property or,
//! failing that, whatever its prototype chain holds. Converting the whole
//! value to the asserted struct first and reading its field is not the same
//! lookup:
//!
//! * the struct holds the value's OWN declared properties, so an inherited
//!   member is lost (a promise's `then`, a class instance's methods);
//! * the conversion checks every declared property, so
//!   `(err as { code: string }).code === "ENOENT"` threw for an error without
//!   a `code`, where JavaScript answers `false`.
//!
//! # The rule
//!
//! Reading a member through such an assertion, or through a `const` that
//! holds one (`crate::lowering::assertion_views`), reads it off the erased
//! value itself and converts the result to the member's declared type
//! ([`smelt_hir::ExprKind::UnknownCast`]). A hand port writes the same: one property
//! read, not a conversion of the whole object. The asserted type may be any
//! structural object type (an object type literal, an interface); a class is
//! nominal and keeps the ordinary assertion. `Error` is taken as an object type:
//! what a `catch` binds is asserted to be one and may be anything.
//!
//! A member whose declared type has no absent value may still be missing. The
//! read is then a `TypeError` where the value is used at that type
//! ([`smelt_hir::ExprKind::PresentValue`]), never a default. Where the program
//! only looks at the value (`===`, `<`, `typeof`, a truthiness test, the left
//! side of `||`, a `switch`, `instanceof`, `Array.isArray`, `includes`,
//! `String(..)`, a template, printing) nothing needs the declared type and the
//! erased value is what is looked at ([`ModuleBuilder::inspected_value`]).
//!
//! A write through the assertion (`(value as { seen: boolean }).seen = true`)
//! is a write of the erased value's own property, for the same reason.
//!
//! A receiver that is a plain read (a binding, a static member chain over one,
//! or an element at a literal index, `values[0]`) is taken this way, and so is
//! any other the checker types as `any` or `unknown` (`(load() as User).name`);
//! the rest keep the ordinary assertion path.

use crate::lowering::assertion_views::{asserted_operand, is_plain_read};
use crate::lowering::body_arena::BodyArena;
use crate::lowering::erasure::NotNewErasure;
use crate::lowering::peel::{Wrappers, peel};
use crate::lowering::presence_tested_locals::PresenceTest;
use oxc::ast::ast::{Expression, StaticMemberExpression};
use oxc::span::GetSpan as _;
use smelt_hir::{Body, Expr, ExprKind, Literal, LocalDecl, Pattern, Stmt, Type, UnknownKind};

use crate::SmeltError;
use crate::lowering::ModuleBuilder;

impl ModuleBuilder<'_> {
    /// Lower `(erased as T).member` as a member read on the erased value (see
    /// [`Self::asserted_erased_member`] and the module docs).
    pub(in crate::lowering) fn asserted_erased_member_read(
        &mut self,
        member: &StaticMemberExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some((read, field_ty)) = self.asserted_erased_member(member, body)? else {
            return Ok(None);
        };
        let span = self.span(member.span.start, member.span.end);
        let unknown_ty = Self::expr_ty(body, read);
        let result_ty = if member.optional {
            self.optional_chain_result_type(field_ty)
        } else {
            field_ty
        };
        if result_ty == unknown_ty {
            return Ok(Some(read));
        }
        // `(value as { then?: Function })?.then`: the chain itself answers the
        // optional of an erased member; no conversion follows it.
        if member.optional
            && let Some(Type::Optional(inner, _)) = self.ctx.krate.types.get(result_ty)
            && (*inner == unknown_ty || self.is_layoutless_class(*inner))
        {
            if let Some(chain) = body.expr_at_mut(read) {
                chain.ty = result_ty;
            }
            return Ok(Some(read));
        }
        let value = if self.admits_absent(result_ty) {
            read
        } else {
            let name = member.property.name.as_str();
            // A member used as an object fails at that use, as in JavaScript.
            let message = self.object_position(span).map_or_else(
                || format!("property `{name}` is missing from the asserted object").into(),
                |object_use| object_use.message(smelt_hir::Absence::Undefined).into(),
            );
            body.push_expr(Expr {
                kind: ExprKind::PresentValue {
                    value: read,
                    message,
                },
                ty: unknown_ty,
                span,
            })
        };
        let checked = body.push_written_cast(value, result_ty, span);
        // A local the program tests holds a missing member as the absence it is.
        let tested = self.presence_test_at(span).is_some_and(|test| {
            !matches!(test, PresenceTest::Object | PresenceTest::HandedOver)
                && self.test_needs_absence(result_ty, test)
        });
        Ok(Some(if tested {
            let kept = self.asserted_read_or_absent(checked, body);
            self.note_asserted_present(kept, body);
            kept
        } else {
            checked
        }))
    }

    /// Whether `object` is a cast the source writes, or a `const` that holds one to a
    /// primitive.
    pub(in crate::lowering) fn is_written_cast(
        &self,
        object: &Expression<'_>,
        body: &Body,
    ) -> bool {
        match peel(object, Wrappers::Parens) {
            Expression::Identifier(view) => self
                .scope
                .lookup(view.name.as_str())
                .is_some_and(|local| self.is_cast_view(local, body)),
            cast => asserted_operand(cast).is_some(),
        }
    }

    /// Whether `ty` names a class nothing declares a layout for (the lib's
    /// `Function`), whose values stay on the erased carrier.
    fn is_layoutless_class(&self, ty: smelt_hir::TypeId) -> bool {
        matches!(self.ctx.krate.types.get(ty), Some(Type::Class { name, .. })
            if self.find_class(*name).is_none() && self.find_interface(*name).is_none())
            && !self.concrete_stdlib_class_type(ty)
    }

    /// Lower `(blob as T).member` as the host value's own typed member
    /// (`blob.member`), when the value behind the assertion is a concrete host
    /// value (`instanceof` narrowed it) whose member has the type `T` gives
    /// it. `None` leaves the ordinary assertion path, which converts.
    pub(in crate::lowering) fn asserted_host_member_read(
        &mut self,
        member: &StaticMemberExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if member.optional
            || !asserted_operand(&member.object)
                .is_some_and(|(operand, _)| is_plain_read(peel(operand, Wrappers::Casts)))
        {
            return Ok(None);
        }
        self.speculate(body, |this, body| {
            let Some((receiver, target)) = this.asserted_erased_object(&member.object, body)?
            else {
                return Ok(None);
            };
            if !this.is_structural_object_type(target) {
                return Ok(None);
            }
            let field = this.intern_source_name(member.property.name.as_str());
            let Ok(declared) = this.class_field_type(target, field) else {
                return Ok(None);
            };
            let receiver_ty = Self::expr_ty(body, receiver);
            // A member the host value lacks is the conversion's to answer.
            let read = match this.typed_array_member_read(member, receiver, receiver_ty, body) {
                Ok(Some(read)) => Some(read),
                _ => this
                    .blob_member_read(member, receiver, receiver_ty, body)
                    .ok()
                    .flatten(),
            };
            Ok(read.filter(|read| Self::expr_ty(body, *read) == declared))
        })
    }

    /// Lower `(erased as T).member` as the target of a write: the property of
    /// the erased value itself. A struct built from the value would take the
    /// write and be dropped.
    pub(in crate::lowering) fn asserted_erased_member_target(
        &mut self,
        member: &StaticMemberExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        Ok(self
            .asserted_erased_member(member, body)?
            .map(|(place, _)| place))
    }

    /// The member place `erased.member` behind `(erased as T).member`, or
    /// `view.member` of a `const view = erased as T`, with the type `T`
    /// declares the member at.
    ///
    /// Returns `None` (the caller then lowers the member expression normally)
    /// unless the value behind the assertion is erased and `T` is a
    /// structural object type that declares the member, or an error class.
    fn asserted_erased_member(
        &mut self,
        member: &StaticMemberExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<(smelt_hir::ExprId, smelt_hir::TypeId)>, SmeltError> {
        let span = self.span(member.span.start, member.span.end);
        let probe = |this: &mut Self, body: &mut Body| {
            let Some((receiver, target)) = this.asserted_erased_object(&member.object, body)?
            else {
                return Ok(None);
            };
            // An absent `value` in `(value as T | undefined)?.member` is `?.`'s to test.
            let target = smelt_hir::type_normalize::peel_optional(&this.ctx.krate.types, target).0;
            let name = member.property.name.as_str();
            let field = this.intern_source_name(name);
            let has_length = matches!(
                this.ctx.krate.types.get(target),
                Some(Type::String | Type::List(_))
            );
            let field_ty = if has_length && name == "length" {
                this.ctx.krate.types.intern(Type::Float)
            } else if let Ok(declared) = this.class_field_type(target, field)
                && (this.is_structural_object_type(target) || this.is_object_handle(target))
            {
                declared
            } else {
                return Ok(None);
            };
            // not a new erasure: compared against, and the receiver is already erased
            let unknown_ty = this.unknown_type(NotNewErasure::ErasedUpstream);
            if Self::expr_ty(body, receiver) != unknown_ty {
                // The probe is dropped with what it lowered, and the ordinary
                // assertion path lowers the operand itself.
                return Ok(None);
            }
            let place = body.push_expr(Expr {
                kind: if member.optional {
                    ExprKind::OptionalField { receiver, field }
                } else {
                    ExprKind::Field { receiver, field }
                },
                ty: unknown_ty,
                span,
            });
            Ok(Some((place, field_ty)))
        };
        // Only an operand that is not a plain read can push statements.
        if asserted_operand(&member.object)
            .is_none_or(|(operand, _)| is_plain_read(peel(operand, Wrappers::Casts)))
        {
            self.speculate(body, probe)
        } else {
            self.speculate_statements(span, body, probe)
        }
    }

    /// The value behind `object` and the type an assertion gives it, when
    /// `object` is an asserted plain read, a `const` holding one, or a member
    /// of either (`(value as Tree).trunk.left`): a member of an asserted
    /// object is itself only asserted to have its declared type.
    fn asserted_erased_object(
        &mut self,
        object: &Expression<'_>,
        body: &mut Body,
    ) -> Result<Option<(smelt_hir::ExprId, smelt_hir::TypeId)>, SmeltError> {
        if let Some((operand, annotation)) = asserted_operand(object) {
            let read = peel(operand, Wrappers::Casts);
            // Any other operand is lowered only to find its type, so it has to be
            // one the source knows nothing of.
            let operand_span = read.span();
            if !is_plain_read(read)
                && !self.checker_types_as_erased(operand_span.start, operand_span.end)
            {
                return Ok(None);
            }
            let Ok(target) = self.ts_type_to_hir(annotation) else {
                return Ok(None);
            };
            let mut value = self.expression(read, body)?;
            // A property of a function (`(f as unknown as { prototype?: object })
            // .prototype`) is looked up on the function object.
            if matches!(
                self.ctx.krate.types.get(Self::expr_ty(body, value)),
                Some(Type::Function(_))
            ) {
                value = self.expression(operand, body)?;
            }
            return Ok(Some((value, target)));
        }
        match peel(object, Wrappers::Parens) {
            Expression::Identifier(view) => Ok(self.named_assertion_view(view, body)),
            Expression::StaticMemberExpression(member) if !member.optional => {
                self.asserted_erased_member(member, body)
            }
            _ => Ok(None),
        }
    }

    /// Whether `ty` is an object type a value satisfies by its members: a
    /// string-keyed record, or the struct of an interface or object type
    /// literal. A class is nominal.
    pub(in crate::lowering) fn is_structural_object_type(&self, ty: smelt_hir::TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Dict(key, _)) => self.ctx.krate.types.get(*key) == Some(&Type::String),
            Some(Type::Class { name, .. }) => {
                self.class_by_symbol(*name).is_none() && self.find_interface(*name).is_some()
            }
            _ => false,
        }
    }

    /// `expr` as an operation that only looks at the value sees it: the erased
    /// member behind an asserted read that would throw when absent, the erased
    /// value behind an assertion to an object type, the optional behind a value
    /// asserted present ([`Self::absence_kept`]), any other expression as it is. A choice between values (`a || b`, `a ?? b`, `c ? a : b`) is looked at
    /// where one of them is.
    pub(in crate::lowering) fn inspected_value(
        &mut self,
        body: &mut Body,
        expr: smelt_hir::ExprId,
    ) -> smelt_hir::ExprId {
        let read = self.asserted_value(body, expr);
        if read != expr {
            return read;
        }
        let kept = self.absence_kept(expr, body);
        if kept == expr {
            self.inspected_choice(body, expr)
        } else {
            kept
        }
    }

    /// `expr`, a choice between values one of which is an asserted read that
    /// would throw when absent, as a choice that may be absent instead.
    fn inspected_choice(&mut self, body: &mut Body, expr: smelt_hir::ExprId) -> smelt_hir::ExprId {
        let Some(Expr { kind, ty, span }) = body.expr_at(expr).cloned() else {
            return expr;
        };
        let kind = match kind {
            ExprKind::Conditional {
                cond,
                then_expr,
                else_expr,
            } => {
                let then_seen = self.inspected_arm(body, then_expr);
                let else_seen = self.inspected_arm(body, else_expr);
                if (then_seen, else_seen) == (then_expr, else_expr) {
                    return expr;
                }
                ExprKind::Conditional {
                    cond,
                    then_expr: then_seen,
                    else_expr: else_seen,
                }
            }
            ExprKind::OptionalCoalesce { optional, fallback } => {
                let seen = self.inspected_arm(body, fallback);
                if seen == fallback {
                    return expr;
                }
                ExprKind::OptionalCoalesce {
                    optional,
                    fallback: seen,
                }
            }
            // The statements that bind an operand of the choice stay in front
            // of it. The block is a new one: the caller may still use `expr`.
            ExprKind::Block(block) => {
                let Some(mut in_place) = body.block_at(block).cloned() else {
                    return expr;
                };
                let Some(tail) = in_place.tail else {
                    return expr;
                };
                let seen = self.inspected_arm(body, tail);
                if seen == tail {
                    return expr;
                }
                in_place.tail = Some(seen);
                let copy = body.push_block(span);
                body.blocks[copy.0 as usize] = in_place;
                ExprKind::Block(copy)
            }
            _ => return expr,
        };
        let ty =
            smelt_hir::type_normalize::rebuild_optional(&mut self.ctx.krate.types, ty, true, true);
        body.push_expr(Expr { kind, ty, span })
    }

    /// `arm`, one of the values a choice answers: optional where it is an
    /// asserted read that would throw when absent.
    fn inspected_arm(&mut self, body: &mut Body, arm: smelt_hir::ExprId) -> smelt_hir::ExprId {
        let throws = matches!(
            body.expr_at(arm).map(|found| &found.kind),
            Some(ExprKind::UnknownCast { value, .. })
                if matches!(
                    body.expr_at(*value).map(|found| &found.kind),
                    Some(ExprKind::PresentValue { .. })
                )
        );
        if throws {
            self.asserted_read_or_absent(arm, body)
        } else {
            self.inspected_choice(body, arm)
        }
    }

    /// `found`, the search of `receiver` for `sought`, as it is for an asserted
    /// read that finds no member: nothing is equal to `undefined` in a
    /// collection whose items, of type `item`, are never absent, so the answer
    /// is `missing` and `found`, which needs the declared type, is not run.
    pub(in crate::lowering) fn found_or_missing(
        &mut self,
        (receiver, sought, item): (smelt_hir::ExprId, smelt_hir::ExprId, smelt_hir::TypeId),
        missing: Literal,
        found: Expr,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let mut asked = sought;
        while let Some(ExprKind::PrimitiveCast { operand, .. }) =
            body.expr_at(asked).map(|inner| &inner.kind)
        {
            asked = *operand;
        }
        let read = self.asserted_value(body, asked);
        if read == asked || self.admits_absent(item) {
            return body.push_expr(found);
        }
        let span = found.span;
        let is_absent = |this: &mut Self, into: &mut Body| {
            into.push_expr(Expr {
                kind: ExprKind::UnknownIs {
                    value: read,
                    kind: UnknownKind::Undefined,
                },
                ty: this.ctx.krate.types.intern(Type::Bool),
                span,
            })
        };
        self.missing_where((receiver, read), is_absent, missing, found, body)
    }

    /// `missing` where `test`, one of the member `read`, holds, else `found`,
    /// the search of `receiver` for that member, which is then not run.
    pub(in crate::lowering) fn missing_where(
        &mut self,
        (receiver, read): (smelt_hir::ExprId, smelt_hir::ExprId),
        test: impl FnOnce(&mut Self, &mut Body) -> smelt_hir::ExprId,
        missing: Literal,
        found: Expr,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let (ty, span) = (found.ty, found.span);
        let searched = body.push_expr(found);
        // Both statements stay with the search, which `go && ..` may skip.
        let block = body.push_block(span);
        self.with_stmt_block(block, |this| {
            // The receiver is evaluated first, whatever the member is.
            if !matches!(
                body.expr_at(receiver).map(|place| &place.kind),
                Some(ExprKind::Local(_) | ExprKind::Field { .. })
            ) {
                this.push_stmt_to_sink(body, Stmt::Expr(receiver));
            }
            this.read_once(read, body);
        });
        let cond = test(self, body);
        let missing_ty = if missing == Literal::Undefined {
            self.ctx.krate.types.intern(Type::UNDEFINED)
        } else {
            ty
        };
        let missing = body.push_expr(Expr {
            kind: ExprKind::Literal(missing),
            ty: missing_ty,
            span,
        });
        let answer = body.push_expr(Expr {
            kind: ExprKind::Conditional {
                cond,
                then_expr: missing,
                else_expr: searched,
            },
            ty,
            span,
        });
        Self::block_value(block, answer, span, body)
    }

    /// Evaluate `read` into a local of its own, which every use of `read` then
    /// reads: a member may be an accessor, which runs once where the source
    /// reads it once.
    pub(in crate::lowering) fn read_once(&mut self, read: smelt_hir::ExprId, body: &mut Body) {
        let Some(source) = body.expr_at(read).cloned() else {
            return;
        };
        if matches!(source.kind, ExprKind::Local(_)) {
            return;
        }
        let (ty, span) = (source.ty, source.span);
        let member = body.push_local(LocalDecl {
            name: Some(self.intern_synthesized_name("smelt_member")),
            ty,
            mutable: false,
            span,
        });
        let pat = body.push_pattern(Pattern::Binding(member));
        let value = body.push_expr(source);
        self.push_stmt_to_sink(
            body,
            Stmt::Let {
                pat,
                ty,
                value: Some(value),
            },
        );
        if let Some(bound) = body.expr_at_mut(read) {
            bound.kind = ExprKind::Local(member);
        }
    }

    /// `asserted`, a read [`Self::asserted_value`] looks behind, made of `value`,
    /// the same erased value already read.
    pub(in crate::lowering) fn asserted_again(
        asserted: Expr,
        value: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let Expr { kind, ty, span } = asserted;
        let ExprKind::UnknownCast {
            value: read,
            target,
        } = kind
        else {
            return value;
        };
        let present = match body.expr_at(read).cloned() {
            Some(Expr {
                kind: ExprKind::PresentValue { message, .. },
                ty,
                span,
            }) => body.push_expr(Expr {
                kind: ExprKind::PresentValue { value, message },
                ty,
                span,
            }),
            _ => value,
        };
        body.push_expr(Expr {
            kind: ExprKind::UnknownCast {
                value: present,
                target,
            },
            ty,
            span,
        })
    }

    /// The erased value behind `expr`, when it is an asserted read that would
    /// throw when absent or an assertion to an object type; `expr` otherwise.
    pub(in crate::lowering) fn asserted_value(
        &self,
        body: &Body,
        expr: smelt_hir::ExprId,
    ) -> smelt_hir::ExprId {
        let kind_of = |id| body.expr_at(id).map(|found| &found.kind);
        let Some(ExprKind::UnknownCast { value, target }) = kind_of(expr) else {
            return expr;
        };
        let read = match kind_of(*value) {
            Some(ExprKind::PresentValue { value: read, .. }) => *read,
            _ if self.is_structural_object_type(*target) || self.is_object_handle(*target) => {
                *value
            }
            _ => return expr,
        };
        let erased = self.ctx.krate.types.get(Self::expr_ty(body, read)) == Some(&Type::Unknown);
        if erased { read } else { expr }
    }

    /// `value` where a slot of type `slot` takes it: an erased slot takes the
    /// erased value an assertion was made about, not a copy converted to the
    /// asserted type and erased again. One with room for `undefined` takes that
    /// for a missing element of a `(string | null)[]`, whose own absence is another; of
    /// any other list the code generator reads it so.
    pub(in crate::lowering) fn value_at_slot(
        &mut self,
        value: smelt_hir::ExprId,
        slot: Option<smelt_hir::TypeId>,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let Some(slot) = slot else { return value };
        let types = &self.ctx.krate.types;
        if types.get(slot) == Some(&Type::Unknown) {
            return self.inspected_value(body, value);
        }
        let reads_list = matches!(body.expr_at(value).map(|expr| &expr.kind), Some(ExprKind::Index { receiver, .. })
            if matches!(types.get(Self::expr_ty(body, *receiver)), Some(Type::List(_))));
        let admits = |ty| smelt_hir::type_normalize::peel_optional(types, ty);
        let (_, holds_undefined, holds_null) = admits(Self::expr_ty(body, value));
        if reads_list && holds_null && !holds_undefined && admits(slot).1 {
            return self.optionalize_index_receiver(value, body);
        }
        value
    }

    /// A class name in a slot of an object type (`const o: { version: number }
    /// = Config`) is read at that type: the object the slot takes is the class
    /// itself, whose properties are its statics. A union (`Named | string`) takes it
    /// as the one of its arms that is an object type.
    pub(in crate::lowering) fn class_at_object_slot(
        &self,
        value: smelt_hir::ExprId,
        slot: Option<smelt_hir::TypeId>,
        body: &mut Body,
    ) {
        let Some(slot) = slot else {
            return;
        };
        let present = smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, slot).0;
        let arms = match self.ctx.krate.types.get(present) {
            Some(Type::Union(arms)) => arms.as_slice(),
            _ => std::slice::from_ref(&present),
        };
        // A function type among them takes the class as its constructor.
        if arms
            .iter()
            .any(|arm| matches!(self.ctx.krate.types.get(*arm), Some(Type::Function(_))))
        {
            return;
        }
        let mut objects = arms.iter().copied().filter(|arm| {
            matches!(self.ctx.krate.types.get(*arm), Some(Type::Class { .. }))
                && self.is_structural_object_type(*arm)
        });
        if let (Some(object), None) = (objects.next(), objects.next())
            && let Some(read) = body.expr_at_mut(value)
            && matches!(read.kind, ExprKind::ClassValue { .. })
        {
            read.ty = object;
        }
    }

    /// `expr` as an operation sees it that takes an absent value and needs the
    /// type of a present one (the left operand of `??` and `||`, a `switch`): an asserted read that would throw when the
    /// member is missing answers an optional of its declared type instead. Any
    /// other expression is returned as it is.
    pub(in crate::lowering) fn asserted_read_or_absent(
        &mut self,
        expr: smelt_hir::ExprId,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let read = self.asserted_value(body, expr);
        if read == expr {
            return self.inspected_choice(body, expr);
        }
        let declared = Self::expr_ty(body, expr);
        let ty = smelt_hir::type_normalize::rebuild_optional(
            &mut self.ctx.krate.types,
            declared,
            true,
            true,
        );
        let Some(span) = body.expr_at(expr).map(|found| found.span) else {
            return expr;
        };
        body.push_expr(Expr {
            kind: ExprKind::UnknownCast {
                value: read,
                target: ty,
            },
            ty,
            span,
        })
    }
}
