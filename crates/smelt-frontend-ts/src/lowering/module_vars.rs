//! A `var` nested in a module's blocks is a module binding items can read.
//!
//! JavaScript hoists a `var` out of every block it is written in (`if`, a
//! loop body, a `for (var …)` head, `try`, `switch`, a bare block) up to the
//! nearest function, and at module level that is the module itself: `if (c)
//! { var y = 1 }` declares the same `y` a top-level `var y` does, and a
//! function of the module reads it. Lowering already keeps such a binding in
//! scope for the rest of the module body (`stmt::blocks`), so module-body
//! statements and closures read it; what it lacks is the module-level
//! declaration an item context (a function declaration, a class, an exported
//! initializer: `binding_usage::collect_item_context_reads`) reaches a module
//! binding through. For a name an item context reads, this pass writes the
//! program the way the language reads it before lowering starts: one
//! top-level `var` per name, placed after the module's imports, and an
//! assignment where each nested declaration stood (`y = 1`; a `for` head's
//! `i = 0`). A declarator without an initializer assigns nothing, as in
//! JavaScript, where `var y;` never resets `y`.
//!
//! Requirement: a nested `var` an item reads behaves exactly as a top-level
//! `var` of the same name, declared without an initializer and assigned where
//! the nested declaration stood, and its type is the one TypeScript gives the
//! binding. The hoisted declaration carries the original binding's span and
//! annotation, so the checker's facts about the binding still apply to it. A
//! program no item of which reads a nested `var` is left unchanged.
//!
//! Left as they are: a destructuring `var` (`{ var { a } = o }`; its
//! assignment form is a different target grammar), a `for…of`/`for…in` head
//! `var` (its assignment form `for (s of xs)` is a loop target lowering does
//! not take yet), a name a top-level `let`/`const`/function/class already
//! declares (TypeScript rejects the redeclaration), and everything inside a
//! function or class body, whose `var`s belong to that function.

use oxc::allocator::{Allocator, Box as ArenaBox, Vec as ArenaVec};
use oxc::ast::ast::{
    AssignmentOperator, AssignmentTarget, BindingIdentifier, BindingPattern, Expression,
    ForStatementInit, Program, Statement, VariableDeclaration, VariableDeclarationKind,
    VariableDeclarator,
};
use std::collections::HashSet;

use oxc::ast::builder::AstBuilder;
use oxc::span::{GetSpan, Span};

use super::ModuleBuilder;
use super::module_init::test_tier::is_test_tier;

/// Hoist each `var` nested in `program`'s module-level statements whose name
/// an item context reads to one top-level declaration per name.
pub(in crate::lowering) fn hoist_module_vars<'a>(
    program: &mut Program<'a>,
    allocator: &'a Allocator,
    path: &str,
) {
    let item_reads =
        ModuleBuilder::collect_item_context_reads(program, is_test_tier(path, program));
    let builder = AstBuilder::new(allocator);
    let mut hoister = Hoister {
        builder,
        allocator,
        hoisted: Vec::new(),
        top_level: top_level_names(program),
        item_reads,
    };
    for statement in &mut program.body {
        hoister.nested_in(statement);
    }
    if hoister.hoisted.is_empty() {
        return;
    }
    let declarations = hoister
        .hoisted
        .into_iter()
        .map(|declarator| {
            Statement::VariableDeclaration(VariableDeclaration::boxed(
                declarator.span,
                VariableDeclarationKind::Var,
                ArenaVec::from_iter_in([declarator], &allocator),
                false,
                &hoister.builder,
            ))
        })
        .collect::<Vec<_>>();
    let after_imports = program
        .body
        .iter()
        .take_while(|statement| matches!(statement, Statement::ImportDeclaration(_)))
        .count();
    let tail = program.body.split_off(after_imports);
    program.body.extend(declarations);
    program.body.extend(tail);
}

/// Names a top-level statement of `program` declares, each with whether a
/// `var` declares it.
fn top_level_names(program: &Program<'_>) -> Vec<(String, bool)> {
    let mut names = Vec::new();
    for statement in &program.body {
        match statement {
            Statement::VariableDeclaration(declaration) => {
                let var = declaration.kind == VariableDeclarationKind::Var;
                for declarator in &declaration.declarations {
                    names.extend(
                        declarator
                            .id
                            .get_binding_identifiers()
                            .into_iter()
                            .map(|binding| (binding.name.to_string(), var)),
                    );
                }
            }
            Statement::FunctionDeclaration(function) => {
                names.extend(function.id.as_ref().map(|id| (id.name.to_string(), false)));
            }
            Statement::ClassDeclaration(class) => {
                names.extend(class.id.as_ref().map(|id| (id.name.to_string(), false)));
            }
            _ => {}
        }
    }
    names
}

/// The rewrite's state over one module.
struct Hoister<'a> {
    /// Builds the replacement nodes.
    builder: AstBuilder<'a>,
    /// The arena the program lives in.
    allocator: &'a Allocator,
    /// One uninitialized declarator per hoisted name, in source order.
    hoisted: Vec<VariableDeclarator<'a>>,
    /// Top-level names, each with whether a `var` declares it.
    top_level: Vec<(String, bool)>,
    /// Module bindings an item context reads.
    item_reads: HashSet<String>,
}

impl<'a> Hoister<'a> {
    /// Rewrite the `var`s nested anywhere in `statement`'s blocks; a `var`
    /// that IS `statement` is top-level already and stays.
    fn nested_in(&mut self, statement: &mut Statement<'a>) {
        match statement {
            Statement::BlockStatement(block) => self.each(&mut block.body),
            Statement::IfStatement(branch) => {
                self.statement(&mut branch.consequent);
                if let Some(alternate) = &mut branch.alternate {
                    self.statement(alternate);
                }
            }
            Statement::ForStatement(for_statement) => {
                if let Some(ForStatementInit::VariableDeclaration(declaration)) =
                    &mut for_statement.init
                    && self.hoistable(declaration)
                {
                    // `for (var i; …)` evaluates nothing in its head.
                    let assigned = self.assignments(declaration);
                    for_statement.init = assigned.map(ForStatementInit::from);
                }
                self.statement(&mut for_statement.body);
            }
            Statement::ForInStatement(for_in) => self.statement(&mut for_in.body),
            Statement::ForOfStatement(for_of) => self.statement(&mut for_of.body),
            Statement::WhileStatement(loop_statement) => self.statement(&mut loop_statement.body),
            Statement::DoWhileStatement(loop_statement) => {
                self.statement(&mut loop_statement.body);
            }
            Statement::LabeledStatement(labeled) => self.statement(&mut labeled.body),
            Statement::TryStatement(try_statement) => {
                self.each(&mut try_statement.block.body);
                if let Some(handler) = &mut try_statement.handler {
                    self.each(&mut handler.body.body);
                }
                if let Some(finalizer) = &mut try_statement.finalizer {
                    self.each(&mut finalizer.body);
                }
            }
            Statement::SwitchStatement(switch) => {
                for case in &mut switch.cases {
                    self.each(&mut case.consequent);
                }
            }
            _ => {}
        }
    }

    /// Each statement of a block's list, as [`Self::statement`].
    fn each(&mut self, statements: &mut ArenaVec<'a, Statement<'a>>) {
        for statement in statements {
            self.statement(statement);
        }
    }

    /// A statement nested in a block: a hoistable `var` becomes its
    /// assignments, anything else is searched further.
    fn statement(&mut self, statement: &mut Statement<'a>) {
        if let Statement::VariableDeclaration(declaration) = statement
            && self.hoistable(declaration)
        {
            let span = declaration.span;
            *statement = match self.assignments(declaration) {
                Some(expression) => {
                    Statement::new_expression_statement(span, expression, &self.builder)
                }
                None => Statement::new_empty_statement(span, &self.builder),
            };
            return;
        }
        self.nested_in(statement);
    }

    /// A plain `var` (no `declare`) of identifier declarators only, none of
    /// them a name a top-level non-`var` declaration owns, and one of them a
    /// name an item context reads.
    fn hoistable(&self, declaration: &VariableDeclaration<'a>) -> bool {
        declaration.kind == VariableDeclarationKind::Var
            && !declaration.declare
            && declaration.declarations.iter().all(|declarator| {
                matches!(&declarator.id, BindingPattern::BindingIdentifier(binding)
                    if !self.declared_otherwise(binding))
            })
            && declaration.declarations.iter().any(|declarator| {
                matches!(&declarator.id, BindingPattern::BindingIdentifier(binding)
                    if self.item_reads.contains(binding.name.as_str()))
            })
    }

    /// Whether a top-level `let`, `const`, function or class owns `binding`'s name.
    fn declared_otherwise(&self, binding: &BindingIdentifier<'a>) -> bool {
        self.top_level
            .iter()
            .any(|(name, var)| !var && name == binding.name.as_str())
    }

    /// Whether `name` has its hoisted declaration already.
    fn hoisted_name(&self, name: &str) -> bool {
        self.hoisted.iter().any(|declarator| {
            matches!(&declarator.id, BindingPattern::BindingIdentifier(binding)
                if binding.name.as_str() == name)
        })
    }

    /// Record `declarator`'s binding as hoisted (once per name; a name a
    /// top-level `var` declares is hoisted already).
    fn hoist(&mut self, declarator: &mut VariableDeclarator<'a>) {
        let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
            return;
        };
        let name = binding.name.as_str();
        if self.hoisted_name(name) || self.top_level.iter().any(|(top, _)| top == name) {
            return;
        }
        let id = BindingPattern::BindingIdentifier(ArenaBox::new_in(
            BindingIdentifier::new(binding.span, binding.name, &self.builder),
            &self.allocator,
        ));
        self.hoisted.push(VariableDeclarator::new(
            binding.span,
            id,
            declarator.type_annotation.take(),
            None,
            false,
            &self.builder,
        ));
    }

    /// The assignments a `var` declaration performs where it stands: one per
    /// initialized declarator, joined in order.
    fn assignments(&mut self, declaration: &mut VariableDeclaration<'a>) -> Option<Expression<'a>> {
        let mut assigned = Vec::new();
        for declarator in &mut declaration.declarations {
            self.hoist(declarator);
            let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
                continue;
            };
            let (binding_span, name) = (binding.span, binding.name);
            let Some(init) = declarator.init.take() else {
                continue;
            };
            let span = Span::new(declarator.span.start, init.span().end);
            assigned.push(Expression::new_assignment_expression(
                span,
                AssignmentOperator::Assign,
                AssignmentTarget::new_assignment_target_identifier(
                    binding_span,
                    name,
                    &self.builder,
                ),
                init,
                &self.builder,
            ));
        }
        match assigned.len() {
            0 => None,
            1 => assigned.pop(),
            _ => Some(Expression::new_sequence_expression(
                declaration.span,
                ArenaVec::from_iter_in(assigned, &self.allocator),
                &self.builder,
            )),
        }
    }
}
