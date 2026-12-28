//! The modules a TypeScript source asks for, read off its syntax tree before
//! anything resolves them.

use oxc::allocator::Allocator;
use oxc::ast::ast::{
    Expression, ImportDeclarationSpecifier, ImportExpression, ImportOrExportKind, Program,
    Statement, StringLiteral,
};
use oxc::ast_visit::Visit;
use oxc::parser::Parser;
use oxc::span::SourceType;

use crate::lowering::{js_str_text, module_export_name};

/// One `import` or `export .. from` of a source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleRequest {
    /// The module specifier as written.
    pub specifier: String,
    /// The names an import lists in braces, by the name the module exports each
    /// under; `None` when it lists none so.
    pub names: Option<Vec<String>>,
    /// Whether the whole statement is `import type` or `export type`, or it is
    /// a type `import("./m").T`, which leaves nothing in the program: the
    /// module is not evaluated for it.
    pub type_only: bool,
    /// Whether the module is evaluated when code asks for it, and not before
    /// this one: `import("./m")`, a call `require("./m")`, and an
    /// `import x = require("./m")` that stands after code that runs.
    pub on_demand: bool,
    /// Whether `require` asks for it, as a call or in an `import x = require(..)`:
    /// a package may have another file for that.
    pub required: bool,
}

/// One name a module exports from another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReExport {
    /// The exported name; `None` for `export * from`, which names none.
    pub name: Option<String>,
    /// The specifier of the module it comes from.
    pub specifier: String,
}

/// What `source` imports and exports again, in source order. `declaration` says
/// whether it is a declaration file. A source with a syntax error answers with
/// what could be read.
#[must_use]
pub fn scan_module_requests(source: &str, declaration: bool) -> Vec<ModuleRequest> {
    with_program(source, declaration, |program| {
        let mut leading = true;
        let mut requests: Vec<ModuleRequest> = program
            .body
            .iter()
            .filter_map(|statement| match statement {
                Statement::ImportDeclaration(import) => {
                    let names: Vec<String> = import
                        .specifiers
                        .iter()
                        .flatten()
                        .filter_map(|binding| match binding {
                            ImportDeclarationSpecifier::ImportSpecifier(named) => {
                                Some(module_export_name(&named.imported))
                            }
                            _ => None,
                        })
                        .collect();
                    Some(ModuleRequest {
                        specifier: specifier(&import.source),
                        names: (!names.is_empty()).then_some(names),
                        type_only: import.import_kind == ImportOrExportKind::Type,
                        on_demand: false,
                        required: false,
                    })
                }
                Statement::ExportFromDeclaration(export) => Some(ModuleRequest {
                    specifier: specifier(&export.source),
                    names: None,
                    type_only: export.export_kind == ImportOrExportKind::Type,
                    on_demand: false,
                    required: false,
                }),
                Statement::ExportAllDeclaration(export) => Some(ModuleRequest {
                    specifier: specifier(&export.source),
                    names: None,
                    type_only: export.export_kind == ImportOrExportKind::Type,
                    on_demand: false,
                    required: false,
                }),
                other => {
                    let Some((import, required)) = crate::commonjs_modules::required(other) else {
                        leading = leading && crate::commonjs_modules::runs_nothing(other);
                        return None;
                    };
                    let type_only = import.import_kind == ImportOrExportKind::Type;
                    Some(ModuleRequest {
                        specifier: specifier(required),
                        names: None,
                        type_only,
                        on_demand: !type_only && !leading,
                        required: true,
                    })
                }
            })
            .collect();
        let mut loaded = LoadedSpecifiers(Vec::new());
        loaded.visit_program(program);
        requests.extend(
            loaded
                .0
                .into_iter()
                .map(|(specifier, required)| ModuleRequest {
                    specifier,
                    names: None,
                    type_only: false,
                    on_demand: true,
                    required,
                }),
        );
        let types = crate::type_imports::specifiers(program).into_iter();
        requests.extend(types.map(|specifier| ModuleRequest {
            specifier,
            names: None,
            type_only: true,
            on_demand: false,
            required: false,
        }));
        requests
    })
}

/// The literal specifiers of the `import(..)` expressions of a module, and of
/// its `require(..)` calls, which are the ones marked true.
struct LoadedSpecifiers(Vec<(String, bool)>);

impl<'a> Visit<'a> for LoadedSpecifiers {
    fn visit_import_expression(&mut self, import: &ImportExpression<'a>) {
        if let Expression::StringLiteral(source) = &import.source {
            self.0.push((specifier(source), import.phase.is_some()));
        }
        oxc::ast_visit::walk::walk_import_expression(self, import);
    }
}

/// The names `source` exports from other modules, in source order.
#[must_use]
pub fn scan_re_exports(source: &str) -> Vec<ReExport> {
    with_program(source, false, |program| {
        let mut found = Vec::new();
        for statement in &program.body {
            match statement {
                Statement::ExportFromDeclaration(export) => {
                    let from = specifier(&export.source);
                    found.extend(export.specifiers.iter().map(|specifier| ReExport {
                        name: Some(module_export_name(&specifier.exported)),
                        specifier: from.clone(),
                    }));
                }
                Statement::ExportAllDeclaration(export) if export.exported.is_none() => {
                    found.push(ReExport {
                        name: None,
                        specifier: specifier(&export.source),
                    });
                }
                _ => {}
            }
        }
        found
    })
}

/// The text of a module specifier.
fn specifier(source: &StringLiteral<'_>) -> String {
    js_str_text(source.value).into_owned()
}

/// `read` on the syntax tree of `source`.
fn with_program<T>(source: &str, declaration: bool, read: impl FnOnce(&Program<'_>) -> T) -> T {
    let allocator = Allocator::default();
    let source_type = if declaration {
        SourceType::d_ts()
    } else {
        SourceType::default().with_typescript(true)
    };
    let mut program = Parser::new(&allocator, source, source_type).parse().program;
    crate::commonjs_modules::mark_required_calls(&mut program, &allocator);
    read(&program)
}

#[cfg(test)]
mod tests {
    use super::{ModuleRequest, scan_module_requests, scan_re_exports};

    /// `specifier`, its names and whether it is type-only, in short.
    fn summary(requests: &[ModuleRequest]) -> Vec<(&str, Option<Vec<&str>>, bool)> {
        requests
            .iter()
            .map(|request| {
                let names = request.names.as_ref();
                (
                    request.specifier.as_str(),
                    names.map(|names| names.iter().map(String::as_str).collect()),
                    request.type_only,
                )
            })
            .collect()
    }

    #[test]
    fn requests_do_not_depend_on_how_the_source_is_laid_out() {
        let source = "/* a */ import { a as b } from './a'; import type { T } from\n'./t'\n\
            const text = `\nimport { no } from './no'\n`; import'./effect';\n\
            export*from\"./star\"; export type { U } from './u'; import d, { type V } from './v'\n\
            // import { x } from './comment'\n";
        assert_eq!(
            summary(&scan_module_requests(source, false)),
            [
                ("./a", Some(vec!["a"]), false),
                ("./t", Some(vec!["T"]), true),
                ("./effect", None, false),
                ("./star", None, false),
                ("./u", None, true),
                ("./v", Some(vec!["V"]), false),
            ]
        );
    }

    #[test]
    fn a_module_asked_for_by_running_code_is_on_demand() {
        let source = "import './first'; import early = require('./early'); function f() {\n\
            return import('./lazy'); }\nf(); import late = require('./late');\n\
            import type types = require('./types'); f(name => import(name));\n\
            const called = require('./called'); f((require) => require('./own'));\n\
            import { createRequire as make } from 'node:module';\n\
            const load = make(import.meta.url); load('./made');\n";
        let on_demand: Vec<_> = scan_module_requests(source, false)
            .into_iter()
            .map(|request| (request.specifier, request.on_demand, request.required))
            .collect();
        let expected = [
            ("./first", false, false),
            ("./early", false, true),
            ("./late", true, true),
            ("./types", false, true),
            ("node:module", false, false),
            ("./lazy", true, false),
            ("./called", true, true),
            ("./made", true, true),
        ];
        assert_eq!(
            on_demand,
            expected.map(|(name, late, required)| (name.to_owned(), late, required))
        );
    }

    #[test]
    fn a_re_export_goes_by_its_exported_name() {
        let found = scan_re_exports(
            "export { a, b as c } from './a'; export * from './star'; export * as ns from './ns';",
        );
        let named: Vec<_> = found
            .iter()
            .map(|export| (export.name.as_deref(), export.specifier.as_str()))
            .collect();
        assert_eq!(
            named,
            [(Some("a"), "./a"), (Some("c"), "./a"), (None, "./star")]
        );
    }
}
