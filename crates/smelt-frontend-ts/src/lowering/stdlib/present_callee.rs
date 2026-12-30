//! The callee of a call whose value may be absent (`pick()!(x)`,
//! `(o.f as F)(x)`): JavaScript throws a `TypeError` naming it.

use oxc::ast::ast::{ArrayExpressionElement, CallExpression, Expression};
use smelt_hir::{Body, Expr, ExprId, ExprKind, TypeId, declared_private_name};

use crate::lowering::ModuleBuilder;
use crate::lowering::js_text::js_str_text;

impl ModuleBuilder<'_> {
    /// `callee`, the callee of `call`, as the function type `function_ty` its
    /// arguments are written against.
    ///
    /// One that may be absent is asserted present: calling it otherwise throws,
    /// after the arguments ran (MIR orders the two). Any other type `callee`
    /// has is converted.
    pub(in crate::lowering) fn callee_as_function(
        &self,
        callee: ExprId,
        function_ty: TypeId,
        call: &CallExpression<'_>,
        body: &mut Body,
    ) -> ExprId {
        let callee_ty = Self::expr_ty(body, callee);
        let (present_ty, undefined, null) =
            smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, callee_ty);
        let kind = if (undefined || null) && present_ty == function_ty {
            ExprKind::PresentValue {
                value: callee,
                message: not_a_function_message(&call.callee, &self.source).into(),
            }
        } else {
            ExprKind::TypeAssert { value: callee }
        };
        let span = Self::body_expr_span(body, callee);
        body.push_expr(Expr {
            kind,
            ty: function_ty,
            span,
        })
    }
}

/// The message of the `TypeError` for calling `callee` when it is no function.
pub(in crate::lowering) fn not_a_function_message(callee: &Expression<'_>, source: &str) -> String {
    format!("{} is not a function", callee_text(callee, source))
}

/// `callee` as Node names it in that message: a path of names, with every call
/// in it as `f(...)`, literals and operators as they are, and
/// `(intermediate value)` for what has no name. A member
/// is named as `source` spells its key (`h[key]`), also when it lowers by its
/// name (`module_shapes::name_constant_keys`).
pub(in crate::lowering) fn callee_text(callee: &Expression<'_>, source: &str) -> String {
    match callee.get_inner_expression() {
        Expression::Identifier(name) => name.name.to_string(),
        Expression::ThisExpression(_) => "this".to_owned(),
        Expression::StaticMemberExpression(member) => member_text(member, source),
        Expression::PrivateFieldExpression(member) => {
            format!(
                "{}[#{}]",
                callee_text(&member.object, source),
                declared_private_name(member.field.name.as_str())
            )
        }
        Expression::ComputedMemberExpression(member) => {
            let object = callee_text(&member.object, source);
            let (named, bracketed) = if member.optional {
                ("?.", "?.")
            } else {
                (".", "")
            };
            match &member.expression {
                Expression::StringLiteral(key) => {
                    format!("{object}{named}{}", js_str_text(key.value))
                }
                Expression::NumericLiteral(key) => format!("{object}{bracketed}[{}]", key.value),
                key => format!("{object}{bracketed}[{}]", callee_text(key, source)),
            }
        }
        Expression::CallExpression(call) => format!("{}(...)", callee_text(&call.callee, source)),
        Expression::StringLiteral(text) => format!("\"{}\"", js_str_text(text.value)),
        Expression::NumericLiteral(number) => number.value.to_string(),
        Expression::BooleanLiteral(is) => is.value.to_string(),
        Expression::NullLiteral(_) => "null".to_owned(),
        Expression::RegExpLiteral(pattern) => pattern.regex.to_string(),
        Expression::ObjectExpression(object) if object.properties.is_empty() => "{}".to_owned(),
        Expression::ArrayExpression(list) => {
            let items = list
                .elements
                .iter()
                .map(|item| match item {
                    ArrayExpressionElement::SpreadElement(spread) => {
                        format!("(...{})", callee_text(&spread.argument, source))
                    }
                    other => other.as_expression().map_or_else(
                        || "(intermediate value)".to_owned(),
                        |value| callee_text(value, source),
                    ),
                })
                .collect::<Vec<_>>();
            format!("[{}]", items.join(","))
        }
        Expression::UnaryExpression(unary) => {
            let operator = unary.operator.as_str();
            let space = if operator.len() > 1 { " " } else { "" };
            let operand = callee_text(&unary.argument, source);
            // A negative number is one literal.
            if matches!(unary.argument, Expression::NumericLiteral(_)) {
                format!("{operator}{operand}")
            } else {
                format!("({operator}{space}{operand})")
            }
        }
        Expression::BinaryExpression(binary) => format!(
            "({} {} {})",
            callee_text(&binary.left, source),
            binary.operator.as_str(),
            callee_text(&binary.right, source)
        ),
        Expression::LogicalExpression(logical) => format!(
            "({} {} {})",
            callee_text(&logical.left, source),
            logical.operator.as_str(),
            callee_text(&logical.right, source)
        ),
        _ => "(intermediate value)".to_owned(),
    }
}

/// The same, of a member read by name.
#[expect(
    clippy::redundant_pub_crate,
    reason = "a plain pub would trip rustc's unreachable_pub instead"
)]
pub(crate) fn member_text(
    member: &oxc::ast::ast::StaticMemberExpression<'_>,
    source: &str,
) -> String {
    let object = callee_text(&member.object, source);
    bracketed_name(member.property.span, source).map_or_else(
        || {
            format!(
                "{object}{}{}",
                if member.optional { "?." } else { "." },
                member.property.name
            )
        },
        |key| format!("{object}[{key}]"),
    )
}

/// The key at `span` when `source` spells it as a name in brackets (`key` of
/// `h[key]`); `None` for a property name, and for a string (`h["run"]`), which
/// Node names as one.
fn bracketed_name(span: oxc::span::Span, source: &str) -> Option<&str> {
    let start = usize::try_from(span.start).ok()?;
    let end = usize::try_from(span.end).ok()?;
    let before = source.get(..start)?.trim_end();
    let key = source.get(start..end)?;
    let key = key.trim_matches(|text: char| text == '(' || text == ')' || text.is_whitespace());
    (before.ends_with('[') && !key.starts_with(['"', '\'', '`'])).then_some(key)
}
