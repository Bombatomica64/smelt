//! `export = value` and `import x = require("./m")`, written as the
//! declarations that mean the same.
//!
//! A module with `export = value` is its value: Node gives it to an `import v
//! from "./m"` as the default export, and to `require("./m")` as the whole
//! result. So `export = value` is an `export default value`, and `import x =
//! require("./m")` imports the default of such a module and the namespace of
//! any other.
//!
//! `require` runs where it stands, and an import declaration before the whole
//! body. The two are the same as long as nothing ran before the `require`
//! ([`runs_nothing`]). After code that runs, the declaration only binds the
//! name, and the module is evaluated where the `require` stands: a deferred
//! `import("./m")` marks the place (`loaded_modules::evaluates_here`).
//!
//! A call `require("./m")` anywhere evaluates the module there too, and gives
//! it. It is written as an `import("./m")` of the `source` phase, which
//! `loaded_modules` reads like the namespace an awaited one gives. `require` is
//! Node's where no code declares it, and where it is what `createRequire` of
//! `node:module` makes for the module itself.

#![expect(
    clippy::redundant_pub_crate,
    reason = "normalizing and linking a module call it; `pub` here would be an unreachable_pub"
)]

use std::collections::HashSet;

use oxc::allocator::{Allocator, Box as ArenaBox, CloneIn, Vec as ArenaVec};
use oxc::ast::AstKind;
use oxc::ast::ast::{
    Argument, BindingPattern, CallExpression, Declaration, ExportDefaultDeclaration,
    ExportDefaultDeclarationKind, ExportNamedDeclaration, ExportSpecifier, Expression,
    ExpressionStatement, IdentifierName, ImportDeclaration, ImportDeclarationSpecifier,
    ImportDefaultSpecifier, ImportNamespaceSpecifier, ImportOrExportKind, ImportPhase,
    ModuleExportName, Program, Statement, StringLiteral, TSImportEqualsDeclaration,
    TSModuleReference, VariableDeclarator,
};
use oxc::ast::builder::AstBuilder;
use oxc::ast_visit::{Visit, VisitMut, walk, walk_mut};
use oxc::semantic::{Semantic, SemanticBuilder, SymbolFlags, SymbolId};
use oxc::span::GetSpan;

/// Write each `export = value` of `program` as `export default value`, and
/// answer whether there is one.
pub(crate) fn export_the_value<'a>(program: &mut Program<'a>, allocator: &'a Allocator) -> bool {
    let mut found = false;
    let body = std::mem::replace(&mut program.body, ArenaVec::new_in(&allocator));
    for statement in body {
        let Statement::TSExportAssignment(assignment) = statement else {
            program.body.push(statement);
            continue;
        };
        found = true;
        let assignment = assignment.unbox();
        program.body.push(Statement::ExportDefaultDeclaration(
            ExportDefaultDeclaration::boxed(
                assignment.span,
                ExportDefaultDeclarationKind::from(assignment.expression),
                &AstBuilder::new(allocator),
            ),
        ));
    }
    found
}

/// Write each `import x = require("./m")` of `program` as an import declaration,
/// and where it stands after code that runs, the evaluation of the module. `is_value` says whether the
/// module of a specifier has an `export =`.
pub(crate) fn import_the_required<'a>(
    program: &mut Program<'a>,
    is_value: impl Fn(&str) -> bool,
    allocator: &'a Allocator,
) {
    if !program
        .body
        .iter()
        .any(|statement| required(statement).is_some())
    {
        return;
    }
    let builder = AstBuilder::new(allocator);
    let mut leading = true;
    let body = std::mem::replace(&mut program.body, ArenaVec::new_in(&allocator));
    for statement in body {
        let evaluates = required(&statement)
            .is_some_and(|(import, _)| import.import_kind != ImportOrExportKind::Type);
        if required(&statement).is_none() {
            leading = leading && runs_nothing(&statement);
            program.body.push(statement);
            continue;
        }
        let (import, exported) = match statement {
            Statement::TSImportEqualsDeclaration(import) => (import.unbox(), false),
            Statement::ExportDeclaration(export) => match export.unbox().declaration {
                Declaration::TSImportEqualsDeclaration(import) => (import.unbox(), true),
                other => {
                    program.body.push(Statement::from(other));
                    continue;
                }
            },
            other => {
                program.body.push(other);
                continue;
            }
        };
        let TSModuleReference::ExternalModuleReference(reference) = import.module_reference else {
            continue;
        };
        let source = reference.unbox().expression;
        if evaluates && !leading {
            let module =
                Expression::StringLiteral(ArenaBox::new_in(source.clone_in(allocator), &allocator));
            let evaluation = Expression::new_import_expression(
                import.span,
                module,
                None,
                Some(ImportPhase::Defer),
                &builder,
            );
            program
                .body
                .push(Statement::ExpressionStatement(ExpressionStatement::boxed(
                    import.span,
                    evaluation,
                    &builder,
                )));
        }
        let (span, name, place) = (import.span, import.id.name, import.id.span);
        let imported = if is_value(&crate::lowering::js_str_text(source.value)) {
            ImportDeclarationSpecifier::ImportDefaultSpecifier(ImportDefaultSpecifier::boxed(
                place, import.id, &builder,
            ))
        } else {
            ImportDeclarationSpecifier::ImportNamespaceSpecifier(ImportNamespaceSpecifier::boxed(
                place, import.id, &builder,
            ))
        };
        program
            .body
            .push(Statement::ImportDeclaration(ImportDeclaration::boxed(
                span,
                Some(ArenaVec::from_array_in([imported], &allocator)),
                source,
                None,
                None,
                import.import_kind,
                &builder,
            )));
        if exported {
            let named =
                || ModuleExportName::IdentifierName(IdentifierName::new(place, name, &builder));
            let specifier =
                ExportSpecifier::new(place, named(), named(), import.import_kind, &builder);
            program.body.push(Statement::ExportNamedDeclaration(
                ExportNamedDeclaration::boxed(
                    span,
                    ArenaVec::from_array_in([specifier], &allocator),
                    import.import_kind,
                    &builder,
                ),
            ));
        }
    }
}

/// The `import x = require(..)` that `statement` is, and its specifier.
pub(crate) fn required<'s, 'a>(
    statement: &'s Statement<'a>,
) -> Option<(&'s TSImportEqualsDeclaration<'a>, &'s StringLiteral<'a>)> {
    let import = match statement {
        Statement::TSImportEqualsDeclaration(import) => import,
        Statement::ExportDeclaration(export) => match &export.declaration {
            Declaration::TSImportEqualsDeclaration(import) => import,
            _ => return None,
        },
        _ => return None,
    };
    match &import.module_reference {
        TSModuleReference::ExternalModuleReference(reference) => {
            Some((import, &reference.expression))
        }
        _ => None,
    }
}

/// Whether evaluating a module does nothing at `statement`: it declares a type
/// or a function, which exists before the body runs, or imports.
pub(crate) fn runs_nothing(statement: &Statement<'_>) -> bool {
    let declaration = match statement {
        Statement::ExportDeclaration(export) => Some(&export.declaration),
        other => other.as_declaration(),
    };
    declaration.is_some_and(|declared| {
        declared.declare()
            || matches!(
                declared,
                Declaration::FunctionDeclaration(_)
                    | Declaration::TSInterfaceDeclaration(_)
                    | Declaration::TSTypeAliasDeclaration(_)
                    | Declaration::TSGlobalDeclaration(_)
            )
    }) || matches!(
        statement,
        Statement::ImportDeclaration(_)
            | Statement::ExportNamedDeclaration(_)
            | Statement::ExportFromDeclaration(_)
            | Statement::ExportAllDeclaration(_)
            | Statement::EmptyStatement(_)
    )
}

/// Write each call of Node's `require` in `program` as the import that marks it;
/// see the module docs.
pub(crate) fn mark_required_calls<'a>(program: &mut Program<'a>, allocator: &'a Allocator) {
    let mut named = NamesRequire(false);
    named.visit_program(program);
    if !named.0 {
        return;
    }
    let semantic = SemanticBuilder::new()
        .with_build_nodes(true)
        .build(program)
        .semantic;
    let mut finder = RequiredCalls {
        semantic: &semantic,
        calls: HashSet::new(),
        made: HashSet::new(),
    };
    finder.visit_program(program);
    let RequiredCalls { calls, made, .. } = finder;
    let mut marks = MarkCalls {
        calls,
        made,
        allocator,
        builder: AstBuilder::new(allocator),
    };
    marks.visit_program(program);
}

/// Whether a program calls something by the name `require`, or makes one.
struct NamesRequire(bool);

impl<'a> Visit<'a> for NamesRequire {
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        self.0 |= matches!(&call.callee, Expression::Identifier(name) if name.name == "require")
            || matches!(&call.callee, Expression::Identifier(_)) && is_own_place(call);
        if !self.0 {
            walk::walk_call_expression(self, call);
        }
    }
}

/// Whether the only argument of `call` says which module it stands in.
fn is_own_place(call: &CallExpression<'_>) -> bool {
    match call.arguments.as_slice() {
        [Argument::Identifier(name)] => name.name == "__filename",
        [Argument::StaticMemberExpression(member)] => {
            member.property.name == "url" && matches!(member.object, Expression::ImportMeta(_))
        }
        _ => false,
    }
}

/// Finds the calls of Node's `require`.
struct RequiredCalls<'s, 'a> {
    /// The module's scopes and references.
    semantic: &'s Semantic<'a>,
    /// Where each call starts and ends.
    calls: HashSet<(u32, u32)>,
    /// Where each name `createRequire` gives starts, when it is only called.
    made: HashSet<u32>,
}

impl RequiredCalls<'_, '_> {
    /// Whether `call` is `createRequire(..)` for the module it stands in.
    fn makes_require(&self, call: &CallExpression<'_>) -> bool {
        let Expression::Identifier(callee) = &call.callee else {
            return false;
        };
        let symbol = callee
            .reference_id
            .get()
            .and_then(|reference| self.semantic.scoping().get_reference(reference).symbol_id());
        let Some(symbol) = symbol.filter(|_| is_own_place(call)) else {
            return false;
        };
        let nodes = self.semantic.nodes();
        let declared = self.semantic.scoping().symbol_declaration(symbol);
        let imported = match nodes.kind(declared) {
            AstKind::ImportSpecifier(import) => {
                crate::lowering::module_export_name(&import.imported) == "createRequire"
            }
            _ => false,
        };
        imported
            && nodes.ancestor_kinds(declared).any(|kind| {
                matches!(
                    kind,
                    AstKind::ImportDeclaration(import)
                        if matches!(import.source.value.as_str(), Some("module" | "node:module"))
                )
            })
    }

    /// Whether `symbol` is a constant that is what `createRequire` gives.
    fn is_made(&self, symbol: SymbolId) -> bool {
        let declared = self.semantic.scoping().symbol_declaration(symbol);
        let AstKind::VariableDeclarator(declarator) = self.semantic.nodes().kind(declared) else {
            return false;
        };
        self.semantic
            .scoping()
            .symbol_flags(symbol)
            .is_const_variable()
            && matches!(&declarator.id, BindingPattern::BindingIdentifier(_))
            && matches!(
                &declarator.init,
                Some(Expression::CallExpression(call)) if self.makes_require(call)
            )
    }
}

impl<'a> Visit<'a> for RequiredCalls<'_, 'a> {
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        walk::walk_call_expression(self, call);
        let Expression::Identifier(callee) = &call.callee else {
            return;
        };
        let scoping = self.semantic.scoping();
        let symbol = callee
            .reference_id
            .get()
            .and_then(|reference| scoping.get_reference(reference).symbol_id());
        let is_require = match symbol {
            None => callee.name == "require",
            Some(symbol) => {
                callee.name == "require"
                    && scoping.symbol_flags(symbol).contains(SymbolFlags::Ambient)
                    || self.is_made(symbol)
            }
        };
        if is_require
            && call
                .arguments
                .first()
                .is_some_and(|argument| argument.as_expression().is_some())
        {
            self.calls.insert((call.span.start, call.span.end));
        }
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        walk::walk_variable_declarator(self, declarator);
        let BindingPattern::BindingIdentifier(name) = &declarator.id else {
            return;
        };
        let Some(symbol) = name.symbol_id.get().filter(|symbol| self.is_made(*symbol)) else {
            return;
        };
        let nodes = self.semantic.nodes();
        let only_called = self.semantic.symbol_references(symbol).all(|reference| {
            matches!(
                nodes.parent_kind(reference.node_id()),
                AstKind::CallExpression(call)
                    if call.callee.span() == self.semantic.reference_span(reference)
            )
        });
        if only_called {
            self.made.insert(declarator.span.start);
        }
    }
}

/// Writes the calls [`RequiredCalls`] found.
struct MarkCalls<'a> {
    /// The calls.
    calls: HashSet<(u32, u32)>,
    /// The declarations of names that nothing reads once those are written.
    made: HashSet<u32>,
    /// Holds what is written.
    allocator: &'a Allocator,
    /// Builds it.
    builder: AstBuilder<'a>,
}

impl<'a> VisitMut<'a> for MarkCalls<'a> {
    fn visit_expression(&mut self, expression: &mut Expression<'a>) {
        walk_mut::walk_expression(self, expression);
        let Expression::CallExpression(call) = expression else {
            return;
        };
        let span = call.span;
        if !self.calls.contains(&(span.start, span.end)) {
            return;
        }
        let empty = ArenaVec::new_in(&self.allocator);
        let first = std::mem::replace(&mut call.arguments, empty)
            .into_iter()
            .next();
        let Some(specifier) = first.map(Argument::into_expression) else {
            return;
        };
        *expression = Expression::new_import_expression(
            span,
            specifier,
            None,
            Some(ImportPhase::Source),
            &self.builder,
        );
    }

    fn visit_expression_statement(&mut self, statement: &mut ExpressionStatement<'a>) {
        walk_mut::walk_expression_statement(self, statement);
        if let Expression::ImportExpression(import) = &mut statement.expression
            && import.phase == Some(ImportPhase::Source)
        {
            import.phase = Some(ImportPhase::Defer);
        }
    }

    fn visit_statements(&mut self, statements: &mut ArenaVec<'a, Statement<'a>>) {
        walk_mut::walk_statements(self, statements);
        let made = &self.made;
        for statement in &mut *statements {
            if let Statement::VariableDeclaration(declaration) = statement {
                declaration
                    .declarations
                    .retain(|declarator| !made.contains(&declarator.span.start));
            }
        }
        statements.retain(|statement| {
            !matches!(statement, Statement::VariableDeclaration(declaration)
                if declaration.declarations.is_empty())
        });
    }
}
