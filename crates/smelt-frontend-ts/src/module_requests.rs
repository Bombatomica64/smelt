//! The modules a TypeScript source asks for, read off its syntax tree before
//! anything resolves them.

use oxc::allocator::Allocator;
use oxc::ast::ast::{
    ImportDeclarationSpecifier, ImportOrExportKind, Program, Statement, StringLiteral,
};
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
    /// Whether the whole statement is `import type` or `export type`, which
    /// leaves nothing in the program: the module is not evaluated for it.
    pub type_only: bool,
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
        program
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
                    })
                }
                Statement::ExportFromDeclaration(export) => Some(ModuleRequest {
                    specifier: specifier(&export.source),
                    names: None,
                    type_only: export.export_kind == ImportOrExportKind::Type,
                }),
                Statement::ExportAllDeclaration(export) => Some(ModuleRequest {
                    specifier: specifier(&export.source),
                    names: None,
                    type_only: export.export_kind == ImportOrExportKind::Type,
                }),
                other => {
                    let (import, required) = crate::commonjs_modules::required(other)?;
                    Some(ModuleRequest {
                        specifier: specifier(required),
                        names: None,
                        type_only: import.import_kind == ImportOrExportKind::Type,
                    })
                }
            })
            .collect()
    })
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
    read(&Parser::new(&allocator, source, source_type).parse().program)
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
