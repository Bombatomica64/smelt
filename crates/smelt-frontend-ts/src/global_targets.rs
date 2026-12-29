//! Writes and tests of the variables of the global object.
//!
//! `declare global { var counter: number }` says there is a property `counter`
//! of the global object, which every module reads and writes by its bare name:
//! `counter += 1` is `globalThis.counter += 1`. It is written so before
//! lowering, so that each kind of write (an assignment, an update, a pattern,
//! the head of a loop) is the one of a member.
//!
//! So is the operand of a `typeof`, which asks whether the property is there
//! at all. Any other read stays as it is written: it has the type the
//! declaration gives it (`ModuleBuilder::ambient_global_member_read`).

use std::collections::HashSet;

use oxc::allocator::Allocator;
use oxc::ast::AstKind;
use oxc::ast::ast::{
    AssignmentTarget, AssignmentTargetProperty, Expression, IdentifierName, IdentifierReference,
    Program, SimpleAssignmentTarget, StaticMemberExpression, UnaryExpression, UnaryOperator,
};
use oxc::ast::builder::AstBuilder;
use oxc::ast_visit::{VisitMut, walk_mut};
use oxc::semantic::SemanticBuilder;
use oxc::span::Span;

use crate::module_shapes::written_property;

/// The global object, by the name every host has it by.
const GLOBAL_OBJECT: &str = "globalThis";

/// Write each write of `program` to a variable of the global object, and each
/// `typeof` of one, as that of its member.
///
/// `is_global` says whether a name is one, given whether the module itself
/// declares it (`declare var`); a name bound to anything else is not asked.
#[expect(
    clippy::redundant_pub_crate,
    reason = "linking a module calls it; `pub` here would be an unreachable_pub"
)]
pub(crate) fn write_members<'a>(
    program: &mut Program<'a>,
    is_global: impl Fn(&str, bool) -> bool,
    allocator: &'a Allocator,
) {
    let places = places(program, is_global);
    if !places.is_empty() {
        GlobalTargets {
            places,
            builder: AstBuilder::new(allocator),
        }
        .visit_program(program);
    }
}

/// Where `program` writes or tests the variables `is_global` names
/// ([`write_members`]).
fn places(program: &Program<'_>, is_global: impl Fn(&str, bool) -> bool) -> HashSet<Span> {
    let semantic = SemanticBuilder::new()
        .with_build_nodes(true)
        .build(program)
        .semantic;
    let scoping = semantic.scoping();
    semantic
        .nodes()
        .iter()
        .filter_map(|node| {
            let AstKind::IdentifierReference(identifier) = node.kind() else {
                return None;
            };
            let reference = scoping.get_reference(identifier.reference_id.get()?);
            let tested = matches!(
                semantic.nodes().parent_kind(node.id()),
                AstKind::UnaryExpression(unary) if unary.operator == UnaryOperator::Typeof
            );
            if !(reference.is_write() || tested)
                || (scoping.find_binding(reference.scope_id(), GLOBAL_OBJECT.into())).is_some()
            {
                return None;
            }
            let declared = reference.symbol_id();
            if declared.is_some_and(|symbol| {
                !is_ambient_variable(semantic.nodes(), scoping.symbol_declaration(symbol))
            }) {
                return None;
            }
            is_global(&identifier.name, declared.is_some()).then_some(identifier.span)
        })
        .collect()
}

/// Whether `declaration` is that of a `declare var`, `let` or `const`.
fn is_ambient_variable(
    nodes: &oxc::semantic::AstNodes<'_>,
    declaration: oxc::semantic::NodeId,
) -> bool {
    std::iter::once(nodes.kind(declaration))
        .chain(nodes.ancestor_kinds(declaration))
        .find_map(|kind| match kind {
            AstKind::VariableDeclaration(variable) => Some(variable.declare),
            AstKind::Function(_) | AstKind::Program(_) => Some(false),
            _ => None,
        })
        .unwrap_or_default()
}

/// The visitor of [`write_members`].
struct GlobalTargets<'a> {
    /// The identifiers that write or test a variable of the global object.
    places: HashSet<Span>,
    /// Builds what is written.
    builder: AstBuilder<'a>,
}

impl<'a> GlobalTargets<'a> {
    /// The member of the global object to have for `identifier`, if any.
    fn member(
        &self,
        identifier: &IdentifierReference<'a>,
    ) -> Option<oxc::allocator::Box<'a, StaticMemberExpression<'a>>> {
        let span = identifier.span;
        self.places.contains(&span).then(|| {
            StaticMemberExpression::boxed(
                span,
                Expression::new_identifier(
                    Span::new(span.start, span.start),
                    GLOBAL_OBJECT,
                    &self.builder,
                ),
                IdentifierName::new(span, identifier.name, &self.builder),
                false,
                &self.builder,
            )
        })
    }
}

impl<'a> VisitMut<'a> for GlobalTargets<'a> {
    fn visit_unary_expression(&mut self, unary: &mut UnaryExpression<'a>) {
        if let Expression::Identifier(identifier) = &unary.argument
            && let Some(member) = self.member(identifier)
        {
            unary.argument = Expression::StaticMemberExpression(member);
        }
        walk_mut::walk_unary_expression(self, unary);
    }

    fn visit_simple_assignment_target(&mut self, target: &mut SimpleAssignmentTarget<'a>) {
        if let SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier) = target
            && let Some(member) = self.member(identifier)
        {
            *target = SimpleAssignmentTarget::StaticMemberExpression(member);
        }
        walk_mut::walk_simple_assignment_target(self, target);
    }

    fn visit_assignment_target(&mut self, target: &mut AssignmentTarget<'a>) {
        if let AssignmentTarget::AssignmentTargetIdentifier(identifier) = target
            && let Some(member) = self.member(identifier)
        {
            *target = AssignmentTarget::StaticMemberExpression(member);
        }
        walk_mut::walk_assignment_target(self, target);
    }

    fn visit_assignment_target_property(&mut self, property: &mut AssignmentTargetProperty<'a>) {
        if let AssignmentTargetProperty::AssignmentTargetPropertyIdentifier(shorthand) = property
            && let Some(member) = self.member(&shorthand.binding)
        {
            let name = shorthand.binding.name;
            let target = AssignmentTarget::StaticMemberExpression(member);
            *property = written_property(shorthand, name, target, &self.builder);
        }
        walk_mut::walk_assignment_target_property(self, property);
    }
}
