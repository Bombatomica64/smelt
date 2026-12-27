//! `Object.preventExtensions`/`seal`/`freeze`, their `isExtensible`/
//! `isSealed`/`isFrozen` tests. What refuses a change of a frozen object's property
//! is a pass over the lowered program (`smelt_mir`'s `frozen_writes`).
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
        let Some(op) = IntegrityOp::of_object_function(member.property.name.as_str()) else {
            return Ok(None);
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
        if op.is_test() {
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

    /// Whether `call` is of a method that changes its receiver when that is an array.
    pub(in crate::lowering) fn is_list_mutator(call: &oxc::ast::ast::CallExpression<'_>) -> bool {
        matches!(&call.callee, Expression::StaticMemberExpression(member) if matches!(
            member.property.name.as_str(),
            "push" | "unshift" | "pop" | "shift" | "splice" | "sort" | "reverse" | "fill" | "copyWithin"
        ))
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
