//! Reads of a module binding that find it `undefined` whenever they run.
//!
//! A top-level `var` is `undefined` from the start of the module's evaluation
//! until something writes it, and a top-level `let x: T;` without an
//! initializer is `undefined` from its declaration until something writes it.
//! TypeScript types a read of either as `T` all the same. Where such a read
//! goes to a slot whose type has no `undefined` (a parameter, a return value,
//! an assignment), Rust has no value to put there.
//!
//! A read falls in one of three classes:
//!
//! * **definitely absent**: this module finds it can only run before any write
//!   of the binding (below). The program is refused (`SmeltError::absent_read`).
//! * **possibly absent**: a read the early-read analysis
//!   (`ModuleGraph::early_reads`) flags but this module cannot prove absent: it
//!   is reached through a function that was stored, passed or exported, or the
//!   binding has a write this module does not order before it. What it does is
//!   pending the owner's decision; `POSSIBLY_ABSENT_READ` is the one place that
//!   chooses it.
//! * **never absent**: anything else. Untouched.
//!
//! # The rule
//!
//! A read of a candidate binding `x` (a top-level `var`, or a top-level `let`
//! declared without an initializer) is definitely absent when
//!
//! 1. no function, arrow, method or class body anywhere in the module writes a
//!    name `x`, in any form (plain, compound or logical assignment, a
//!    destructuring target, a `for … in/of` head, `++`/`--`). Any such body may
//!    have been called by then, so the binding takes no part in the rule;
//! 2. the read stands in a top-level statement `S`, outside any function-like
//!    or class it contains, or in the body of a function `S` reaches by direct
//!    calls (`f()` where `f` names a top-level, non-async, non-generator
//!    `function` declaration), again outside nested function-likes. A function
//!    that is only stored, passed or exported is not followed;
//! 3. no top-level statement that starts at or before `S` writes `x` at any
//!    depth (the `var`'s own initializer counts), and for a `let`, `S` comes
//!    after the declaration (before it the read throws a `ReferenceError`,
//!    which the early-read checks produce).
//!
//! Requirement: a refused program has a read that finds `undefined` whenever it
//! runs as part of `S`'s evaluation, which Node then hands to a slot whose type
//! cannot hold it; no program whose reads cannot find `undefined` is refused.
//! The rule only under-approximates: a name is matched by spelling, so a write
//! to a shadowing local counts as a write, and a read of a shadowing local is
//! never a module-binding read where the refusal looks.

use std::collections::{HashMap, HashSet};

use oxc::ast::ast::{
    ArrowFunctionExpression, AssignmentTargetPropertyIdentifier, BindingPattern, CallExpression,
    Class, Declaration, Expression, Function, IdentifierReference, Program, SimpleAssignmentTarget,
    Statement, VariableDeclarationKind,
};
use oxc::ast_visit::{Visit, walk};
use oxc::syntax::scope::ScopeFlags;

/// What a possibly-absent read at a slot without `undefined` does: the one
/// place that chooses it, pending the owner's decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::lowering) enum PossiblyAbsentRead {
    /// Main's behaviour: the slot takes JavaScript's conversion of `undefined`
    /// for a primitive (`NaN`, `"undefined"`, `false`), and an object read
    /// throws a `TypeError` (`ModuleBuilder::absent_static_at_slot`).
    Convert,
}

/// The behaviour of every possibly-absent read; see [`PossiblyAbsentRead`].
pub(in crate::lowering) const POSSIBLY_ABSENT_READ: PossiblyAbsentRead =
    PossiblyAbsentRead::Convert;

/// Where each definitely absent read of `program` starts (see the module docs).
pub(in crate::lowering) fn definitely_absent_reads(program: &Program<'_>) -> HashSet<u32> {
    let candidates = candidates(program);
    if candidates.is_empty() {
        return HashSet::new();
    }
    // Where each candidate is first written by a top-level statement, and the
    // candidates some body writes.
    let mut first_write = HashMap::<&str, usize>::new();
    let mut written_in_bodies = HashSet::<String>::new();
    for (index, statement) in program.body.iter().enumerate() {
        let mut writes = Writes::default();
        writes.visit_statement(statement);
        for name in writes
            .top_level
            .iter()
            .chain(initialized_vars(statement).iter())
        {
            if let Some((name, _)) = candidates.get_key_value(name.as_str()) {
                first_write.entry(name).or_insert(index);
            }
        }
        written_in_bodies.extend(writes.in_bodies);
    }
    let functions = direct_callees(program);
    let mut absent = HashSet::new();
    for (index, statement) in program.body.iter().enumerate() {
        if matches!(statement, Statement::FunctionDeclaration(_))
            || matches!(statement, Statement::ExportDeclaration(export)
                if matches!(export.declaration, Declaration::FunctionDeclaration(_)))
        {
            continue;
        }
        let mut reached = Reads::default();
        reached.visit_statement(statement);
        let mut followed = HashSet::new();
        let mut pending = std::mem::take(&mut reached.called);
        while let Some(name) = pending.pop() {
            if !followed.insert(name.clone()) {
                continue;
            }
            if let Some(function) = functions.get(name.as_str())
                && let Some(body) = &function.body
            {
                let mut inner = Reads::default();
                inner.visit_function_body(body);
                reached.reads.extend(inner.reads);
                pending.extend(inner.called);
            }
        }
        for (name, start) in reached.reads {
            let Some(declared_at) = candidates.get(name.as_str()) else {
                continue;
            };
            let unwritten = first_write
                .get(name.as_str())
                .is_none_or(|written| index < *written);
            let declared = declared_at.is_none_or(|declared| declared < index);
            if unwritten && declared && !written_in_bodies.contains(&name) {
                absent.insert(start);
            }
        }
    }
    absent
}

/// The candidate bindings of `program`: each top-level `var` (`None`: it exists
/// from the start) and each top-level `let` without an initializer, with the
/// index of its declaration statement.
fn candidates<'a>(program: &'a Program<'a>) -> HashMap<&'a str, Option<usize>> {
    let mut found = HashMap::new();
    for (index, statement) in program.body.iter().enumerate() {
        let Some(variable) = declared_variable(statement) else {
            continue;
        };
        if variable.declare {
            continue;
        }
        for declarator in &variable.declarations {
            match variable.kind {
                VariableDeclarationKind::Var => {
                    for binding in declarator.id.get_binding_identifiers() {
                        found.insert(binding.name.as_str(), None);
                    }
                }
                VariableDeclarationKind::Let if declarator.init.is_none() => {
                    if let BindingPattern::BindingIdentifier(binding) = &declarator.id {
                        found.insert(binding.name.as_str(), Some(index));
                    }
                }
                _ => {}
            }
        }
    }
    found
}

/// The variable declaration `statement` makes at top level, exported or not.
fn declared_variable<'a>(
    statement: &'a Statement<'a>,
) -> Option<&'a oxc::ast::ast::VariableDeclaration<'a>> {
    match statement {
        Statement::VariableDeclaration(variable) => Some(variable),
        Statement::ExportDeclaration(export) => match &export.declaration {
            Declaration::VariableDeclaration(variable) => Some(variable),
            _ => None,
        },
        _ => None,
    }
}

/// The bindings a top-level declaration statement writes with an initializer.
fn initialized_vars(statement: &Statement<'_>) -> Vec<String> {
    declared_variable(statement)
        .into_iter()
        .flat_map(|variable| &variable.declarations)
        .filter(|declarator| declarator.init.is_some())
        .flat_map(|declarator| declarator.id.get_binding_identifiers())
        .map(|binding| binding.name.to_string())
        .collect()
}

/// The top-level `function` declarations a direct call is followed into: not
/// an async function or a generator, whose body can go on after the call.
fn direct_callees<'a>(program: &'a Program<'a>) -> HashMap<&'a str, &'a Function<'a>> {
    program
        .body
        .iter()
        .filter_map(|statement| match statement {
            Statement::FunctionDeclaration(function) => Some(&**function),
            Statement::ExportDeclaration(export) => match &export.declaration {
                Declaration::FunctionDeclaration(function) => Some(&**function),
                _ => None,
            },
            _ => None,
        })
        .filter(|function| !function.r#async && !function.generator)
        .filter_map(|function| Some((function.id.as_ref()?.name.as_str(), function)))
        .collect()
}

/// The names one top-level statement writes: outside any function-like or
/// class, and inside one.
#[derive(Default)]
struct Writes {
    /// The names written outside any function-like or class.
    top_level: Vec<String>,
    /// The names written inside one.
    in_bodies: Vec<String>,
    /// How many function-likes and classes enclose the node being visited.
    depth: usize,
}

impl Writes {
    /// Record a write of `name` where the visit stands.
    fn record(&mut self, name: &str) {
        if self.depth == 0 {
            self.top_level.push(name.to_owned());
        } else {
            self.in_bodies.push(name.to_owned());
        }
    }
}

impl<'a> Visit<'a> for Writes {
    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        if let SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier) = target {
            self.record(identifier.name.as_str());
        }
        walk::walk_simple_assignment_target(self, target);
    }

    fn visit_assignment_target_property_identifier(
        &mut self,
        property: &AssignmentTargetPropertyIdentifier<'a>,
    ) {
        self.record(property.binding.name.as_str());
        walk::walk_assignment_target_property_identifier(self, property);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        self.depth += 1;
        walk::walk_function(self, function, flags);
        self.depth -= 1;
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.depth += 1;
        walk::walk_arrow_function_expression(self, arrow);
        self.depth -= 1;
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        self.depth += 1;
        walk::walk_class(self, class);
        self.depth -= 1;
    }
}

/// The names a statement or body reads, and the functions it calls directly,
/// outside any function-like or class it contains: only what runs when it does.
#[derive(Default)]
struct Reads {
    /// Each name read, with where the read starts.
    reads: Vec<(String, u32)>,
    /// Each name called directly (`f()`).
    called: Vec<String>,
}

impl<'a> Visit<'a> for Reads {
    fn visit_identifier_reference(&mut self, reference: &IdentifierReference<'a>) {
        self.reads
            .push((reference.name.to_string(), reference.span.start));
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if let Expression::Identifier(callee) = call.callee.without_parentheses()
            && !call.optional
        {
            self.called.push(callee.name.to_string());
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_function(&mut self, _: &Function<'a>, _: ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}

    fn visit_class(&mut self, _: &Class<'a>) {}
}

#[cfg(test)]
mod tests {
    use oxc::allocator::Allocator;
    use oxc::parser::Parser;
    use oxc::span::SourceType;

    use super::definitely_absent_reads;

    /// The definitely absent reads of `source`, as the text from each to the
    /// end of its line.
    fn absent(source: &str) -> Vec<String> {
        let allocator = Allocator::default();
        let parsed = Parser::new(&allocator, source, SourceType::ts()).parse();
        let mut starts: Vec<_> = definitely_absent_reads(&parsed.program)
            .into_iter()
            .collect();
        starts.sort_unstable();
        starts
            .into_iter()
            .filter_map(|start| {
                let rest = source.get(usize::try_from(start).ok()?..)?;
                Some(rest.lines().next()?.to_owned())
            })
            .collect()
    }

    #[test]
    fn a_read_before_every_write_is_absent() {
        assert_eq!(
            absent("function f(): number { return x; }\nconsole.log(f());\nvar x = 5;\n"),
            vec!["x; }"]
        );
        assert_eq!(
            absent(
                "let t: number;\nfunction r(): number { return t; }\nconsole.log(r());\nt = 3;\n"
            ),
            vec!["t; }"]
        );
    }

    /// Each write form, before the call, makes the read possibly absent at most.
    #[test]
    fn every_write_form_counts() {
        for write in [
            "x = 1;",
            "x += 1;",
            "x ??= 1;",
            "x++;",
            "[x] = [1];",
            "({ x } = { x: 1 });",
            "for (x of [1]) {}",
            "if (Date.now() < 0) { x = 1; } else { x = 2; }",
            "try { x = 1; } catch { x = 0; }",
            "function init(): void { x = 5; }",
            "const set = (n: number) => { x = n; };",
            "class K { static { x = 1; } }",
        ] {
            let source =
                format!("let x: number;\n{write}\nfunction f(): number {{ return x; }}\nf();\n");
            assert_eq!(absent(&source), Vec::<String>::new(), "{write}");
        }
    }

    #[test]
    fn only_direct_calls_are_followed() {
        // Stored, passed: possibly absent.
        assert_eq!(
            absent("function f(): number { return w; }\nconst h = [f];\nh[0]!();\nvar w = 9;\n"),
            Vec::<String>::new()
        );
        assert_eq!(
            absent("function f(): number { return w; }\n[1].map(f);\nvar w = 9;\n"),
            Vec::<String>::new()
        );
        // An async function goes on after the call.
        assert_eq!(
            absent(
                "async function f(): Promise<number> { await 0; return w; }\nf();\nvar w = 9;\n"
            ),
            Vec::<String>::new()
        );
        // Through two direct calls, one of them conditional.
        assert_eq!(
            absent(
                "function g(): number { return w; }\nfunction f(): number { return g(); }\nif (Date.now() > 0) f();\nvar w = 9;\n"
            ),
            vec!["w; }"]
        );
    }

    #[test]
    fn a_let_read_before_its_declaration_is_not_this_rule() {
        assert_eq!(
            absent("function f(): number { return x; }\nf();\nlet x: number;\nx = 1;\n"),
            Vec::<String>::new()
        );
    }
}
