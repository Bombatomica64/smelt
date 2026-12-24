//! Assignment targets written through a type assertion.
//!
//! `total[key]! += 1`, `(o.v as number) = 2` and `<number>o.v++` write the
//! place the assertion wraps: a TypeScript assertion emits no code. The wrapper
//! is taken off before lowering, so each kind of assignment sees the place
//! itself.

use oxc::allocator::Allocator;
use oxc::ast::ast::{
    AssignmentTarget, Expression, MemberExpression, Program, SimpleAssignmentTarget,
};
use oxc::ast::builder::AstBuilder;
use oxc::ast_visit::{VisitMut, walk_mut};

use crate::module_shapes::inner_expression;

/// Take the type assertions off every assignment target of `program`.
#[expect(
    clippy::redundant_pub_crate,
    reason = "the crate's entry points call it; `pub` here would be an unreachable_pub"
)]
pub(crate) fn unwrap<'a>(program: &mut Program<'a>, allocator: &'a Allocator) {
    AssertedTargets {
        builder: AstBuilder::new(allocator),
    }
    .visit_program(program);
}

/// The place an assertion wraps.
enum Place<'a> {
    /// A name.
    Name(oxc::allocator::Box<'a, oxc::ast::ast::IdentifierReference<'a>>),
    /// A property or an element.
    Member(MemberExpression<'a>),
}

/// The visitor of [`unwrap`].
struct AssertedTargets<'a> {
    /// Builds the placeholder left in a wrapper whose expression is taken.
    builder: AstBuilder<'a>,
}

impl<'a> AssertedTargets<'a> {
    /// The place `target` asserts a type of, taken out of it. `None` when
    /// `target` is a place itself.
    fn place(&self, target: &mut SimpleAssignmentTarget<'a>) -> Option<Place<'a>> {
        let wrapped = target.get_expression_mut()?;
        let span = oxc::span::GetSpan::span(&*wrapped);
        let placeholder = Expression::new_null_literal(span, &self.builder);
        match inner_expression(std::mem::replace(wrapped, placeholder)) {
            Expression::Identifier(name) => Some(Place::Name(name)),
            other if other.is_member_expression() => {
                Some(Place::Member(other.into_member_expression()))
            }
            // The parser takes only a place as a target.
            other => {
                *wrapped = other;
                None
            }
        }
    }
}

impl<'a> VisitMut<'a> for AssertedTargets<'a> {
    fn visit_simple_assignment_target(&mut self, target: &mut SimpleAssignmentTarget<'a>) {
        if let Some(place) = self.place(target) {
            *target = match place {
                Place::Name(name) => SimpleAssignmentTarget::AssignmentTargetIdentifier(name),
                Place::Member(member) => SimpleAssignmentTarget::from(member),
            };
        }
        walk_mut::walk_simple_assignment_target(self, target);
    }

    fn visit_assignment_target(&mut self, target: &mut AssignmentTarget<'a>) {
        if let Some(place) = target
            .as_simple_assignment_target_mut()
            .and_then(|simple| self.place(simple))
        {
            *target = match place {
                Place::Name(name) => AssignmentTarget::AssignmentTargetIdentifier(name),
                Place::Member(member) => AssignmentTarget::from(member),
            };
        }
        walk_mut::walk_assignment_target(self, target);
    }
}
