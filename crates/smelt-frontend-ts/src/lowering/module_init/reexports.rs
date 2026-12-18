//! Re-export declarations: `export { a } from`, `export * from` and
//! `export * as ns from`.
//!
//! What a re-export means to an importer is the module graph's answer
//! (`crate::module_graph`), and a re-export binds no name in the module that
//! writes it. Lowering one only records the module metadata.

use super::super::ModuleBuilder;
use super::super::support::module_export_name;
use crate::lowering::js_text::js_str_text;
use crate::module_graph::{ExportResolution, ExportTarget};
use smelt_hir::{Import, Module};

impl ModuleBuilder<'_> {
    /// Lower `export { name } from "module"` metadata.
    pub(in crate::lowering) fn reexport_from_declaration(
        &mut self,
        export: &oxc::ast::ast::ExportFromDeclaration<'_>,
        module: &mut Module,
    ) {
        let source_value = js_str_text(export.source.value);
        let source_text = source_value.as_ref();
        let span = self.span(export.span.start, export.span.end);
        for specifier in &export.specifiers {
            let imported = module_export_name(&specifier.local);
            let exported = module_export_name(&specifier.exported);
            let name = self.intern_source_name(&imported);
            let alias = (exported != imported).then(|| self.intern_source_name(&exported));
            module.imports.push(Import {
                module: source_text.to_owned(),
                name,
                alias,
                span,
            });
            if let Some(ExportResolution::Found(ExportTarget::Binding(declared))) =
                self.resolve_import(source_text, &imported)
                && let Some(item) = self.ctx.declared_item(&declared)
            {
                module.reexports.push((alias.unwrap_or(name), item));
            }
        }
    }

    /// Lower `export * from "module"` metadata for dependency discovery.
    pub(in crate::lowering) fn reexport_all_declaration(
        &mut self,
        export: &oxc::ast::ast::ExportAllDeclaration<'_>,
        module: &mut Module,
    ) {
        let source_text = js_str_text(export.source.value);
        let span = self.span(export.span.start, export.span.end);
        let name = self.intern_source_name("*");
        let alias = export
            .exported
            .as_ref()
            .map(|exported| self.intern_source_name(&module_export_name(exported)));
        module.imports.push(Import {
            module: source_text.into_owned(),
            name,
            alias,
            span,
        });
    }
}
