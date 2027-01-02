//! What a local is after the branches and the loops that assign it.
//!
//! A narrowing holds until the local is assigned. A branch keeps its own facts
//! to itself, so one proved before an `if`, a `switch` or a loop is still there
//! after it, whatever a branch assigned. Here each statement that may run a part
//! of its code, or run it again, gives the local the type of every value it may
//! have there: `path` of `string | symbol | string[]`, narrowed to a symbol, is
//! a string after `if (c) { path = "-0" } else { path = String(path) }`.

use crate::lowering::ModuleBuilder;
use oxc::ast::ast::{
    ArrowFunctionExpression, AssignmentExpression, AssignmentTarget, BindingPattern, Function,
    SimpleAssignmentTarget, Statement, UpdateExpression, VariableDeclaration,
};
use oxc::ast_visit::{Visit, walk};
use oxc::span::{GetSpan, Span};
use oxc::syntax::operator::AssignmentOperator;
use oxc::syntax::scope::{ScopeFlags, ScopeId};
use smelt_hir::{Body, TypeId};
use std::cell::Cell;

/// One narrowed local that a statement assigns.
struct Reassigned {
    /// Its name.
    name: String,
    /// Its type where each branch that runs to its end leaves it.
    ends: Vec<TypeId>,
}

/// The narrowed locals that the branches of one statement assign.
pub(in crate::lowering) struct BranchJoin(Vec<Reassigned>);

impl ModuleBuilder<'_> {
    /// Start the join of `branches`, before any of them is lowered.
    ///
    /// A local that is only given values of the type it is narrowed to keeps it.
    pub(in crate::lowering) fn open_join(&mut self, branches: &[&Statement<'_>]) -> BranchJoin {
        let mut names = Vec::new();
        for (name, values) in assignments(branches) {
            let Some(narrowed) = self.narrowed_type(&name) else {
                continue;
            };
            let stays = values.into_iter().all(|value| {
                self.assigned_type(value)
                    .is_some_and(|ty| self.type_accepts_all_of(narrowed, ty))
            });
            if !stays {
                let ends = Vec::new();
                names.push(Reassigned { name, ends });
            }
        }
        BranchJoin(names)
    }

    /// Record what the branch whose facts are open, `branch` when it is
    /// written, leaves each local of `join`. One that leaves for elsewhere never
    /// reaches the join.
    pub(in crate::lowering) fn end_branch(
        &self,
        join: &mut BranchJoin,
        branch: Option<&Statement<'_>>,
        body: &Body,
    ) {
        if branch.is_some_and(Self::statement_must_exit) {
            return;
        }
        for local in &mut join.0 {
            let declared = || {
                self.scope
                    .lookup(&local.name)
                    .map(|id| Self::local_ty(body, id))
            };
            local
                .ends
                .extend(self.narrowed_type(&local.name).or_else(declared));
        }
    }

    /// Give each local of `join` the type its branches leave it.
    pub(in crate::lowering) fn close_join(&mut self, join: BranchJoin, body: &Body) {
        for local in join.0 {
            self.narrow_to_any_of(local.name, &local.ends, body);
        }
    }

    /// Before what a loop `statement` repeats, or after a `switch`: a narrowed local it
    /// assigns may hold any value assigned there as well.
    ///
    /// The checker says what is assigned. Where it cannot, as for an item a loop
    /// visits or a part of a destructured value, that is any value of the
    /// local's declared type.
    pub(in crate::lowering) fn admit_reassigned(&mut self, statement: &Statement<'_>, body: &Body) {
        self.admit_values(assignments(&[statement]), body);
    }

    /// As [`Self::admit_reassigned`], for the callback `arrow` of a walk that is
    /// written out as a loop: its body is what the loop repeats.
    pub(in crate::lowering) fn admit_reassigned_by(
        &mut self,
        arrow: &ArrowFunctionExpression<'_>,
        body: &Body,
    ) {
        let mut found = Assignments::default();
        for param in &arrow.params.items {
            found.declare(&param.pattern);
        }
        walk::walk_arrow_function_expression(&mut found, arrow);
        self.admit_values(found.values, body);
    }

    /// Admit, for each narrowed local named in `given`, the values at its places.
    fn admit_values(&mut self, given: Vec<(String, Vec<Option<Span>>)>, body: &Body) {
        for (name, values) in given {
            let Some(narrowed) = self.narrowed_type(&name) else {
                continue;
            };
            let given: Option<Vec<TypeId>> = values
                .into_iter()
                .map(|value| self.assigned_type(value))
                .collect();
            let Some(given) = given else {
                if let Some(local) = self.scope.lookup(&name) {
                    self.apply_narrowing(name, Self::local_ty(body, local));
                }
                continue;
            };
            let mut held = vec![narrowed];
            held.extend(
                given
                    .into_iter()
                    .filter(|ty| !self.type_accepts_all_of(narrowed, *ty)),
            );
            if held.len() > 1 {
                self.narrow_to_any_of(name, &held, body);
            }
        }
    }

    /// Narrow the local `name` to the arms of its declared type that a value of
    /// one of `held` may be; to that type where one of them is no arm of it.
    fn narrow_to_any_of(&mut self, name: String, held: &[TypeId], body: &Body) {
        let (Some(local), Some((&first, others))) = (self.scope.lookup(&name), held.split_first())
        else {
            return;
        };
        if others.iter().all(|ty| *ty == first) {
            self.apply_narrowing(name, first);
            return;
        }
        let declared = Self::local_ty(body, local);
        let arms = self.flatten_union_member_types(declared);
        let given: Vec<TypeId> = held
            .iter()
            .flat_map(|ty| self.flatten_union_member_types(*ty))
            .collect();
        let left = if given.iter().all(|ty| arms.contains(ty)) {
            let ruled_out: Vec<TypeId> = arms
                .into_iter()
                .filter(|arm| !given.contains(arm))
                .collect();
            self.without_arms(declared, &ruled_out)
        } else {
            None
        };
        self.apply_narrowing(name, left.unwrap_or(declared));
    }

    /// The type the checker gives the value at `value`; `None` when it has none
    /// that can be written here.
    fn assigned_type(&mut self, value: Option<Span>) -> Option<TypeId> {
        let span = value?;
        let id = self
            .ts_facts?
            .type_id_at(&self.path, span.start, span.end)?;
        self.checker_type_spelled(id)
    }
}

/// Each local around `statements` that they assign, with the places of the
/// values: `None` for a part of one, as destructuring gives it.
fn assignments(statements: &[&Statement<'_>]) -> Vec<(String, Vec<Option<Span>>)> {
    let mut found = Assignments::default();
    for statement in statements {
        found.visit_statement(statement);
    }
    found.values
}

/// Collects the assignments of the statements it visits.
///
/// A function in them assigns when it is called, which a narrowing does not
/// follow, as TypeScript's do not.
#[derive(Default)]
struct Assignments {
    /// What is assigned, by name, in the order met.
    values: Vec<(String, Vec<Option<Span>>)>,
    /// The names declared around the statement visited.
    declared: Vec<String>,
    /// How many of them each open scope found declared.
    scopes: Vec<usize>,
}

impl Assignments {
    /// Record the names `pattern` declares in the open scope.
    fn declare(&mut self, pattern: &BindingPattern<'_>) {
        let names = pattern.get_binding_identifiers();
        self.declared
            .extend(names.iter().map(|own| own.name.to_string()));
    }

    /// Record that `name` is given the value at `value`.
    fn give(&mut self, name: &str, value: Option<Span>) {
        if self.declared.iter().any(|own| own == name) {
            return;
        }
        if let Some((_, values)) = self.values.iter_mut().find(|(known, _)| known == name) {
            values.push(value);
        } else {
            self.values.push((name.to_owned(), vec![value]));
        }
    }
}

impl<'a> Visit<'a> for Assignments {
    fn visit_function(&mut self, _function: &Function<'a>, _flags: ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _arrow: &ArrowFunctionExpression<'a>) {}

    fn enter_scope(&mut self, _flags: ScopeFlags, _scope: &Cell<Option<ScopeId>>) {
        self.scopes.push(self.declared.len());
    }

    fn leave_scope(&mut self) {
        self.declared
            .truncate(self.scopes.pop().unwrap_or_default());
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        if !declaration.kind.is_var() {
            for declarator in &declaration.declarations {
                self.declare(&declarator.id);
            }
        }
        walk::walk_variable_declaration(self, declaration);
    }

    fn visit_assignment_expression(&mut self, assignment: &AssignmentExpression<'a>) {
        if let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left {
            let value = if assignment.operator == AssignmentOperator::Assign {
                assignment.right.span()
            } else {
                assignment.span
            };
            self.give(target.name.as_str(), Some(value));
            self.visit_expression(&assignment.right);
        } else {
            walk::walk_assignment_expression(self, assignment);
        }
    }

    fn visit_update_expression(&mut self, update: &UpdateExpression<'a>) {
        if let SimpleAssignmentTarget::AssignmentTargetIdentifier(target) = &update.argument {
            self.give(target.name.as_str(), Some(update.span));
        } else {
            walk::walk_update_expression(self, update);
        }
    }

    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        if let SimpleAssignmentTarget::AssignmentTargetIdentifier(written) = target {
            self.give(written.name.as_str(), None);
        }
        walk::walk_simple_assignment_target(self, target);
    }
}
