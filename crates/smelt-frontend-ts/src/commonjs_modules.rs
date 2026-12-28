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

#![expect(
    clippy::redundant_pub_crate,
    reason = "normalizing and linking a module call it; `pub` here would be an unreachable_pub"
)]

use oxc::allocator::{Allocator, Box as ArenaBox, CloneIn, Vec as ArenaVec};
use oxc::ast::ast::{
    Declaration, ExportDefaultDeclaration, ExportDefaultDeclarationKind, ExportNamedDeclaration,
    ExportSpecifier, Expression, ExpressionStatement, IdentifierName, ImportDeclaration,
    ImportDeclarationSpecifier, ImportDefaultSpecifier, ImportNamespaceSpecifier,
    ImportOrExportKind, ImportPhase, ModuleExportName, Program, Statement, StringLiteral,
    TSImportEqualsDeclaration, TSModuleReference,
};
use oxc::ast::builder::AstBuilder;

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
