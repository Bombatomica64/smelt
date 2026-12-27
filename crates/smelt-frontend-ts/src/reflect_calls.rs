//! `Reflect.apply` and `Reflect.construct`, written as the operations they are.
//!
//! `Reflect.apply(f, self, args)` calls `f` as `f.apply(self, args)` does, and
//! `Reflect.construct(C, args)` is `new C(...args)`. Each is rewritten to that
//! form before lowering, so the arguments reach the callee as they do from the
//! form's own lowering. A `Reflect.construct` with a third argument
//! constructs for another class, which no syntax says, and is left as it is.

use oxc::allocator::{Allocator, Vec as ArenaVec};
use oxc::ast::ast::{
    Argument, BindingIdentifier, CallExpression, Expression, IdentifierName, Program,
};
use oxc::ast::builder::AstBuilder;
use oxc::ast_visit::{Visit, VisitMut, walk_mut};
use oxc::span::GetSpan;

/// Rewrite every call of the host's `Reflect.apply` and `Reflect.construct` in
/// `program`. A module that binds the name `Reflect` itself is left as written.
#[expect(
    clippy::redundant_pub_crate,
    reason = "the crate's entry points call it; `pub` here would be an unreachable_pub"
)]
pub(crate) fn rewrite<'a>(program: &mut Program<'a>, allocator: &'a Allocator) {
    let mut bindings = ReflectBinding::default();
    bindings.visit_program(program);
    if !bindings.found {
        ReflectCalls {
            builder: AstBuilder::new(allocator),
            allocator,
        }
        .visit_program(program);
    }
}

/// Finds a binding of the name `Reflect`.
#[derive(Default)]
struct ReflectBinding {
    /// Whether one was seen.
    found: bool,
}

impl<'a> Visit<'a> for ReflectBinding {
    fn visit_binding_identifier(&mut self, binding: &BindingIdentifier<'a>) {
        self.found |= binding.name == "Reflect";
    }
}

/// The visitor of [`rewrite`].
struct ReflectCalls<'a> {
    /// Builds the nodes of the rewritten forms.
    builder: AstBuilder<'a>,
    /// Holds their argument lists.
    allocator: &'a Allocator,
}

impl<'a> ReflectCalls<'a> {
    /// The form `call` is another spelling of, its operands taken out of it.
    fn rewritten(&self, call: &mut CallExpression<'a>) -> Option<Expression<'a>> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return None;
        };
        if !matches!(&member.object, Expression::Identifier(object) if object.name == "Reflect")
            || call.arguments.iter().any(Argument::is_spread)
        {
            return None;
        }
        let member_span = member.span;
        let property_span = member.property.span;
        let form = member.property.name.as_str();
        match (form, call.arguments.len()) {
            ("apply", 3) => {
                let target = Self::take_first(call)?;
                let property = IdentifierName::new(property_span, "apply", &self.builder);
                let callee = Expression::new_static_member_expression(
                    member_span,
                    target,
                    property,
                    false,
                    &self.builder,
                );
                let arguments =
                    std::mem::replace(&mut call.arguments, ArenaVec::new_in(&self.allocator));
                Some(Expression::new_call_expression(
                    call.span,
                    callee,
                    None,
                    arguments,
                    false,
                    &self.builder,
                ))
            }
            ("construct", 2) => {
                let target = Self::take_first(call)?;
                let list = Self::take_first(call)?;
                let mut arguments = ArenaVec::new_in(&self.allocator);
                arguments.push(Argument::new_spread_element(
                    list.span(),
                    list,
                    &self.builder,
                ));
                Some(Expression::new_new_expression(
                    call.span,
                    target,
                    None,
                    arguments,
                    &self.builder,
                ))
            }
            _ => None,
        }
    }

    /// The first argument of `call`, removed from it.
    fn take_first(call: &mut CallExpression<'a>) -> Option<Expression<'a>> {
        call.arguments.first()?.as_expression()?;
        Some(call.arguments.remove(0).into_expression())
    }
}

impl<'a> VisitMut<'a> for ReflectCalls<'a> {
    fn visit_expression(&mut self, expression: &mut Expression<'a>) {
        if let Expression::CallExpression(call) = expression
            && let Some(form) = self.rewritten(call)
        {
            *expression = form;
        }
        walk_mut::walk_expression(self, expression);
    }
}
