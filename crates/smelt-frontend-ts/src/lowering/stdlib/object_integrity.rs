//! `Object.preventExtensions`/`seal`/`freeze`, their `isExtensible`/
//! `isSealed`/`isFrozen` tests, and the property-change guards a crate that
//! sets integrity levels takes (`HirCtx::sets_integrity_levels`).
//!
//! Requirements. Behaviour: an object's integrity level is the object's,
//! seen through every alias; a frozen object refuses every property write,
//! add and delete, a sealed one adds and deletes, a non-extensible one adds,
//! each by throwing the `TypeError` strict code (every ES module) throws;
//! the tests answer JavaScript's `TestIntegrityLevel` (a primitive is frozen
//! and sealed, never extensible; a non-extensible object without properties
//! is sealed, and frozen unless it keeps a writable one such as an array's
//! `length`). Type preservation: `Object.freeze(o)` answers `o` at its own
//! type; the tests are `boolean`.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use oxc::ast::ast::Expression;
use oxc::span::GetSpan;
use smelt_hir::{Body, Expr, ExprKind, IntegrityOp, Stmt, Type};

impl ModuleBuilder<'_> {
    /// Lower `Object.preventExtensions(o)`, `Object.seal(o)`, `Object.freeze(o)`
    /// (answering `o`) and `Object.isExtensible(o)`, `Object.isSealed(o)`,
    /// `Object.isFrozen(o)` (answering a boolean); `None` for any other call.
    pub(in crate::lowering) fn object_integrity_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        self.object_integrity_call_with_hint(call, None, body)
    }

    /// [`Self::object_integrity_call`] where the result is used at `type_hint`.
    ///
    /// The call answers its argument, so a literal argument is built at that
    /// type: built at its own and converted afterwards, the object the program
    /// holds would not be the one whose level was set.
    pub(in crate::lowering) fn object_integrity_call_with_hint(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        type_hint: Option<smelt_hir::TypeId>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        let Some(object) = self.host_global(&member.object) else {
            return Ok(None);
        };
        if object.name() != "Object" {
            return Ok(None);
        }
        let op = match member.property.name.as_str() {
            "preventExtensions" => IntegrityOp::PreventExtensions,
            "seal" => IntegrityOp::Seal,
            "freeze" => IntegrityOp::Freeze,
            "isExtensible" => IntegrityOp::IsExtensible,
            "isSealed" => IntegrityOp::IsSealed,
            "isFrozen" => IntegrityOp::IsFrozen,
            _ => return Ok(None),
        };
        let [target] = call.arguments.as_slice() else {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                format!(
                    "Object.{} requires exactly one argument",
                    member.property.name
                ),
            ));
        };
        let span = self.span(call.span.start, call.span.end);
        let target_expression = target.as_expression();
        let literal = target_expression.filter(|expression| {
            matches!(
                expression.without_parentheses(),
                Expression::ObjectExpression(_) | Expression::ArrayExpression(_)
            )
        });
        let hint = type_hint.filter(|ty| self.ctx.krate.types.get(*ty) != Some(&Type::Unknown));
        let value = match (literal, hint) {
            (Some(literal), Some(_)) => self.expression_with_hint(literal, body, hint)?,
            _ => self.argument(target, body)?,
        };
        let value_ty = Self::expr_ty(body, value);
        if matches!(
            op,
            IntegrityOp::IsExtensible | IntegrityOp::IsSealed | IntegrityOp::IsFrozen
        ) {
            let bool_ty = self.ctx.krate.types.intern(Type::Bool);
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::ObjectIntegrityTest { object: value, op },
                ty: bool_ty,
                span,
            })));
        }
        // The level is set as an effect; the call answers its argument. A
        // plain name is read again (its own type, as `setPrototypeOf` does);
        // any other argument is evaluated once into a temporary.
        let none_ty = self.ctx.krate.types.intern(Type::UNDEFINED);
        if let Some(expression @ (Expression::Identifier(_) | Expression::ThisExpression(_))) =
            target_expression
        {
            let set = body.push_expr(Expr {
                kind: ExprKind::ObjectIntegritySet { object: value, op },
                ty: none_ty,
                span,
            });
            self.push_stmt_to_sink(body, Stmt::Expr(set));
            return self.expression(expression, body).map(Some);
        }
        let name = self.intern_synthesized_name("__smelt_integrity_target");
        let local = self.capture_bind_value(value, value_ty, name, span, body);
        let read = body.push_expr(Expr {
            kind: ExprKind::Local(local),
            ty: value_ty,
            span,
        });
        let set = body.push_expr(Expr {
            kind: ExprKind::ObjectIntegritySet { object: read, op },
            ty: none_ty,
            span,
        });
        self.push_stmt_to_sink(body, Stmt::Expr(set));
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::Local(local),
            ty: value_ty,
            span,
        })))
    }

    /// Guard the property change `op` of the object `object` reads (`key` the
    /// changed property, `index` a list index written), in a crate that sets
    /// integrity levels: the guard throws the strict-mode `TypeError` when the
    /// object's level refuses the change.
    ///
    /// The object and index are read a second time for the guard, so only a
    /// read without effects (a name, `this`, a property chain of them, a
    /// literal) is guarded; any other target expression keeps its single
    /// evaluation and is not guarded.
    pub(in crate::lowering) fn guard_property_change(
        &mut self,
        object: &Expression<'_>,
        op: IntegrityOp,
        key: &str,
        index: Option<&Expression<'_>>,
        body: &mut Body,
    ) -> Result<(), SmeltError> {
        self.guard_change_of(object, op, key, index, false, body)
    }

    /// Guard an array method that changes its receiver (`push`, `pop`,
    /// `splice`, `sort`, ..) when the receiver is a list or an erased value;
    /// a class's own method of that name is not an array mutation.
    pub(in crate::lowering) fn guard_list_mutator_call(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<(), SmeltError> {
        if !self.ctx.sets_integrity_levels {
            return Ok(());
        }
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(());
        };
        let Some(op) = Self::list_mutator_op(call) else {
            return Ok(());
        };
        let key = if op == IntegrityOp::Add {
            "length"
        } else {
            "0"
        };
        self.guard_change_of(&member.object, op, key, None, true, body)
    }

    /// The change `call` makes to its receiver when that is an array, by the
    /// method it names; `None` for a method that only reads.
    pub(in crate::lowering) fn list_mutator_op(
        call: &oxc::ast::ast::CallExpression<'_>,
    ) -> Option<IntegrityOp> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return None;
        };
        match member.property.name.as_str() {
            "push" | "unshift" => Some(IntegrityOp::Add),
            "pop" | "shift" => Some(IntegrityOp::Delete),
            "splice" if call.arguments.len() > 2 => Some(IntegrityOp::Add),
            "splice" => Some(IntegrityOp::Delete),
            "sort" | "reverse" | "fill" | "copyWithin" => Some(IntegrityOp::Write),
            _ => None,
        }
    }

    /// [`Self::guard_property_change`]; `lists_only` restricts it to list and
    /// erased receivers.
    fn guard_change_of(
        &mut self,
        object: &Expression<'_>,
        op: IntegrityOp,
        key: &str,
        index: Option<&Expression<'_>>,
        lists_only: bool,
        body: &mut Body,
    ) -> Result<(), SmeltError> {
        let static_this = matches!(object, Expression::ThisExpression(_))
            && (self.static_method_this.is_some() || self.static_initializer_this().is_some());
        if !self.ctx.sets_integrity_levels
            || static_this
            || !Self::is_effect_free_read(object)
            || index.is_some_and(|index| !Self::is_effect_free_read(index))
        {
            return Ok(());
        }
        let receiver = self.expression(object, body)?;
        let receiver_ty = self.type_param_constraint_or_self(Self::expr_ty(body, receiver));
        let guarded = match self.ctx.krate.types.get(receiver_ty) {
            Some(Type::List(_) | Type::Tuple(_) | Type::Unknown) => true,
            Some(Type::Class { .. } | Type::Dict(..)) => {
                !lists_only && !matches!(op, IntegrityOp::Add)
            }
            Some(Type::Optional(inner, _)) => {
                matches!(
                    self.ctx.krate.types.get(*inner),
                    Some(Type::List(_) | Type::Unknown)
                ) || (!lists_only
                    && matches!(self.ctx.krate.types.get(*inner), Some(Type::Class { .. })))
            }
            _ => false,
        };
        if !guarded {
            return Ok(());
        }
        let index = index
            .map(|index| self.expression(index, body))
            .transpose()?;
        let span = self.span(object.span().start, object.span().end);
        let none_ty = self.ctx.krate.types.intern(Type::UNDEFINED);
        let guard = body.push_expr(Expr {
            kind: ExprKind::ObjectIntegrityGuard {
                object: receiver,
                op,
                key: key.to_owned(),
                index: index.into_iter().collect(),
            },
            ty: none_ty,
            span,
        });
        self.push_stmt_to_sink(body, Stmt::Expr(guard));
        Ok(())
    }

    /// Whether evaluating `expression` runs no source code: a value
    /// [`Self::is_effect_free_read`] answers for, or an operator on such values.
    pub(in crate::lowering) fn is_effect_free_operand(expression: &Expression<'_>) -> bool {
        match expression {
            Expression::BinaryExpression(binary) => {
                Self::is_effect_free_operand(&binary.left)
                    && Self::is_effect_free_operand(&binary.right)
            }
            Expression::UnaryExpression(unary) => Self::is_effect_free_operand(&unary.argument),
            Expression::TemplateLiteral(template) => template
                .expressions
                .iter()
                .all(Self::is_effect_free_operand),
            _ => Self::is_effect_free_read(expression),
        }
    }

    /// Whether reading `expression` again has no effect and sees the same
    /// value: a name, `this`, a literal, or a property read of those.
    fn is_effect_free_read(expression: &Expression<'_>) -> bool {
        match expression {
            Expression::Identifier(_)
            | Expression::ThisExpression(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::StringLiteral(_) => true,
            Expression::StaticMemberExpression(member) => {
                !member.optional && Self::is_effect_free_read(&member.object)
            }
            Expression::PrivateFieldExpression(member) => {
                !member.optional && Self::is_effect_free_read(&member.object)
            }
            Expression::ComputedMemberExpression(member) => {
                !member.optional
                    && Self::is_effect_free_read(&member.object)
                    && Self::is_effect_free_read(&member.expression)
            }
            Expression::ParenthesizedExpression(parenthesized) => {
                Self::is_effect_free_read(&parenthesized.expression)
            }
            Expression::TSAsExpression(cast) => Self::is_effect_free_read(&cast.expression),
            Expression::TSNonNullExpression(non_null) => {
                Self::is_effect_free_read(&non_null.expression)
            }
            _ => false,
        }
    }
}
