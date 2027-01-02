//! The functions of `Reflect` that another form says, written as that form.
//!
//! `Reflect.apply(f, self, args)` calls `f` as `f.apply(self, args)` does, and
//! `Reflect.construct(C, args)` is `new C(...args)`. Each is rewritten to that
//! form before lowering, so the arguments reach the callee as they do from the
//! form's own lowering; a list written as `[a, b]` is `new C(a, b)`. A
//! `Reflect.construct` with a third argument constructs for another class, which no
//! syntax says, and is left as it is.
//!
//! `Reflect.isExtensible` and `Reflect.getOwnPropertyDescriptor` are the functions
//! `Object` has under those names. `Reflect.preventExtensions` and
//! `Reflect.setPrototypeOf` are too, and answer `true` where `Object`'s answer the
//! object. What is left (`get`, `set`, `defineProperty`, ..) answers in a way of its
//! own and is lowered under its name.

use oxc::allocator::{Allocator, Vec as ArenaVec};
use oxc::ast::ast::{
    Argument, ArrayExpressionElement, BindingIdentifier, CallExpression, Expression,
    IdentifierName, Program,
};
use oxc::ast::builder::AstBuilder;
use oxc::ast_visit::{Visit, VisitMut, walk_mut};
use oxc::span::GetSpan;

/// Rewrite every call of a function of the host's `Reflect` that another form says
/// in `program`. A module that binds the name `Reflect` itself is left as written.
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
                let given = Self::take_first(call)?;
                let mut arguments = ArenaVec::new_in(&self.allocator);
                match given {
                    // A list written there is the arguments.
                    Expression::ArrayExpression(list)
                        if (list.elements.iter()).all(ArrayExpressionElement::is_expression) =>
                    {
                        let elements = list.unbox().elements.into_iter();
                        arguments.extend(elements.map(|one| Argument::from(one.into_expression())));
                    }
                    other => arguments.push(Argument::new_spread_element(
                        other.span(),
                        other,
                        &self.builder,
                    )),
                }
                Some(Expression::new_new_expression(
                    call.span,
                    target,
                    None,
                    arguments,
                    &self.builder,
                ))
            }
            ("isExtensible", 1) | ("getOwnPropertyDescriptor", 2) => {
                Some(self.call_of_object(call))
            }
            ("preventExtensions", 1) | ("setPrototypeOf", 2) => {
                let changed = self.call_of_object(call);
                let mut steps = ArenaVec::new_in(&self.allocator);
                steps.push(changed);
                steps.push(Expression::new_boolean_literal(
                    call.span,
                    true,
                    &self.builder,
                ));
                Some(Expression::new_sequence_expression(
                    call.span,
                    steps,
                    &self.builder,
                ))
            }
            _ => None,
        }
    }

    /// The function of `Object` with the name of the one `call` calls, called with its
    /// arguments, which are taken out of it.
    fn call_of_object(&self, call: &mut CallExpression<'a>) -> Expression<'a> {
        let (object_span, member_span, name) = match &call.callee {
            Expression::StaticMemberExpression(member) => (
                member.object.span(),
                member.span,
                IdentifierName::new(member.property.span, member.property.name, &self.builder),
            ),
            _ => (
                call.span,
                call.span,
                IdentifierName::new(call.span, "", &self.builder),
            ),
        };
        let object = Expression::new_identifier(object_span, "Object", &self.builder);
        let callee = Expression::new_static_member_expression(
            member_span,
            object,
            name,
            false,
            &self.builder,
        );
        let arguments = std::mem::replace(&mut call.arguments, ArenaVec::new_in(&self.allocator));
        Expression::new_call_expression(call.span, callee, None, arguments, false, &self.builder)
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
