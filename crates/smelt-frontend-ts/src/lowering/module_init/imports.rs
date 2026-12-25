//! Import declarations: binding an import's locals to the source module's items,
//! recording import provenance, and classifying host-module imports.

use super::super::support::module_export_name;
use super::super::{ModuleBuilder, PendingHostImport};
use crate::lowering::js_text::js_str_text;
use crate::module_graph::{ExportResolution, ExportTarget};
use crate::test_support;
use oxc::ast::ast::{ImportDeclarationSpecifier, ImportOrExportKind, Program, Statement};
use smelt_hir::{ErasureReason, Import, Module};

impl ModuleBuilder<'_> {
    /// Record where each imported name came from before the predeclaration
    /// pass lowers any type surface.
    ///
    /// The predeclaration pass lowers every module's type aliases (and class
    /// field surfaces) before ANY module body lowers, and a consumer that
    /// lowers before the alias's own module reads that predeclared body — the
    /// real lowering overwrites it only once the declaring module's turn comes.
    /// Its builder is otherwise fresh, so without this the alias body had no
    /// import provenance at all: an ambiguous name it imports (`import type {
    /// Context } from './context'` in a crate that also declares an
    /// `interface Context` elsewhere) could not ask the crate-wide rename map
    /// for the EXPORTING module's rendering, fell through to the bare spelling,
    /// and so named the OTHER module's type. Hono's `types.ts` alias
    /// `NotFoundHandler<E> = (c: Context<E>) => ..` was read that way by
    /// `hono-base.ts`/`compose.ts` whenever the build order lowered them before
    /// `types.ts`, emitting `Context<SmeltUnknown>` against the router's
    /// zero-parameter `struct Context` (4,645 `E0107`).
    ///
    /// Only the name-provenance facts are recorded (the specifier and the
    /// exported spelling); binding the name to an item, value-import
    /// classification and host-import bookkeeping stay with
    /// [`Self::import_declaration`] in the real pass, because the imported
    /// module's items need not exist yet.
    pub(in crate::lowering) fn predeclare_import_provenance(&mut self, program: &Program<'_>) {
        for statement in &program.body {
            let Statement::ImportDeclaration(import) = statement else {
                continue;
            };
            let Some(specifiers) = &import.specifiers else {
                continue;
            };
            let source_text = js_str_text(import.source.value);
            let source = source_text.as_ref();
            for specifier in specifiers {
                let (imported, local) = match specifier {
                    ImportDeclarationSpecifier::ImportSpecifier(data) => (
                        module_export_name(&data.imported),
                        data.local.name.as_str().to_owned(),
                    ),
                    ImportDeclarationSpecifier::ImportDefaultSpecifier(data) => {
                        ("default".to_owned(), data.local.name.as_str().to_owned())
                    }
                    ImportDeclarationSpecifier::ImportNamespaceSpecifier(data) => {
                        ("*".to_owned(), data.local.name.as_str().to_owned())
                    }
                };
                self.imports
                    .record_import_source(local.clone(), source.to_owned());
                self.imports.record_imported_name(local, imported);
            }
        }
    }

    /// Lower an import declaration into module metadata and local item aliases.
    pub(in crate::lowering) fn import_declaration(
        &mut self,
        import: &oxc::ast::ast::ImportDeclaration<'_>,
        module: &mut Module,
    ) {
        let source_text = js_str_text(import.source.value);
        let source = source_text.as_ref();
        let span = self.span(import.span.start, import.span.end);
        let Some(specifiers) = &import.specifiers else {
            return;
        };
        for specifier in specifiers {
            let (imported, local) = match specifier {
                ImportDeclarationSpecifier::ImportSpecifier(specifier_data) => {
                    let imported = module_export_name(&specifier_data.imported);
                    let local = specifier_data.local.name.as_str().to_owned();
                    if import.import_kind == ImportOrExportKind::Type
                        || specifier_data.import_kind == ImportOrExportKind::Type
                    {
                        self.imports.mark_type_only(local.clone());
                    }
                    (imported, local)
                }
                ImportDeclarationSpecifier::ImportDefaultSpecifier(specifier_data) => (
                    "default".to_owned(),
                    specifier_data.local.name.as_str().to_owned(),
                ),
                ImportDeclarationSpecifier::ImportNamespaceSpecifier(specifier_data) => {
                    let local = specifier_data.local.name.as_str().to_owned();
                    self.imports.mark_namespace(local.clone());
                    ("*".to_owned(), local)
                }
            };
            if import.import_kind == ImportOrExportKind::Type {
                self.imports.mark_type_only(local.clone());
            } else {
                self.imports.mark_value(local.clone());
            }
            self.imports
                .record_import_source(local.clone(), source.to_owned());
            self.imports
                .record_imported_name(local.clone(), imported.clone());
            let name = self.intern_source_name(&imported);
            let alias = (local != imported).then(|| self.intern_source_name(&local));
            module.imports.push(Import {
                module: source.to_owned(),
                name,
                alias,
                span,
            });
            if test_support::is_vitest_compatible_module(source)
                && test_support::is_vitest_builtin_name(&imported)
            {
                self.imports.mark_test_builtin(local.clone());
            } else {
                let resolution = self
                    .ctx
                    .module_graph
                    .resolve_binding(&self.module_key, &local);
                self.bind_import(resolution, source, &imported, &local);
            }
        }
    }

    /// Bind the import `local` (the export `imported` of `source`) to what it
    /// resolved to; `None` when `source` is no module of the crate.
    pub(in crate::lowering) fn bind_import(
        &mut self,
        resolution: Option<ExportResolution>,
        source: &str,
        imported: &str,
        local: &str,
    ) {
        match resolution {
            // The module's own binding has no item yet: it is bound once the
            // module declared it.
            Some(ExportResolution::Found(ExportTarget::Binding(declared)))
                if declared.module == self.module_key =>
            {
                self.pending_self_imports.push((declared, local.to_owned()));
                return;
            }
            Some(ExportResolution::Found(ExportTarget::Binding(declared))) => {
                // An imported binding that the source module resolved to the
                // ambient global object *is* the ambient global object here.
                if self.imports.is_value(local)
                    && self.ctx.global_object_aliases.contains(&declared)
                {
                    self.imports.mark_global_object_alias(local.to_owned());
                }
                self.bind_declaration(&declared, local);
            }
            Some(ExportResolution::Found(ExportTarget::Namespace(module))) => {
                self.imports.mark_namespace(local.to_owned());
                self.bind_namespace(&module, local);
                return;
            }
            Some(ExportResolution::Ambiguous) => {
                self.imports.mark_unresolved_value_import(
                    local.to_owned(),
                    format!(
                        "`{imported}` is imported from `{source}`, where two `export *` provide it from different modules, so it is not exported"
                    ),
                );
                return;
            }
            Some(ExportResolution::Missing) => {
                self.imports.mark_unresolved_value_import(
                    local.to_owned(),
                    format!("`{source}` has no export named `{imported}`"),
                );
                return;
            }
            Some(ExportResolution::OutsideCrate) | None => {}
        }
        if imported != "*"
            && !self.imports.is_type_only(local)
            && !self.import_alias_resolved(local)
        {
            self.pending_host_imports.push(PendingHostImport {
                module: source.to_owned(),
                imported: imported.to_owned(),
                local: local.to_owned(),
            });
        }
    }

    /// Classify the value imports that resolved to no local source item.
    ///
    /// Runs once, after every import statement of the module has been seen, so
    /// the decision can depend on the module as a whole (see the test-tier
    /// carve-out below) rather than on statement order. Each pending binding
    /// falls into one of three cases, decided by the host-module registry
    /// (`smelt_stdlib::host_modules`) rather than by package-name tests:
    ///
    /// - the module models the export: the binding keeps the erased module
    ///   global it has always had, because the rule that models the export
    ///   recognizes the *use* site, not the binding;
    /// - the module is modeled but the export is only declared: the binding
    ///   records the blocker its first use must report, and deliberately gets
    ///   NO module global. Inserting `Type::Unknown` here is what let
    ///   `import { DatabaseSync } from "node:sqlite"` transpile into a crate of
    ///   no-op dynamic lookups with zero blockers;
    /// - the module is not modeled at all: same blocker, *except* in the test
    ///   tier and for relative specifiers (both below).
    ///
    /// # Two deliberate carve-outs
    ///
    /// A **relative or absolute specifier** (`./falsey`, `/abs/x`) never blocks:
    /// by construction it names a source file, which the manifest resolver owns.
    /// A module lowered on its own (a unit test, or one file of a larger graph)
    /// legitimately sees such an import unresolved, and that is not a host-module
    /// gap.
    ///
    /// The one exception is a specifier the manifest *excluded*: there the
    /// resolver deliberately produced no source file, so the carve-out's
    /// premise does not hold, and using an imported value has to report the
    /// exclusion instead of erasing the binding. That check runs first.
    ///
    /// A **test module** never blocks either. Test code routinely reaches for
    /// assertion and fixture libraries Smelt does not model (`chai`, `yup`,
    /// `@date-fns/utc`), and those values only ever flow into matchers that are
    /// already erased. `CLAUDE.md` sanctions exactly this exception ("everything
    /// must lower through general rules, except test functions"). Program code
    /// gets no such pass: a framework import that drives the program is the
    /// false green this classification exists to stop.
    pub(super) fn classify_pending_host_imports(&mut self, test_module: bool) {
        let pending = std::mem::take(&mut self.pending_host_imports);
        for candidate in pending {
            // A specifier the manifest excluded is neither a missing file nor a
            // host package: the scope decision is recorded, so the blocker can
            // name it precisely. This runs BEFORE the relative-specifier
            // carve-out below, which exists for source files the manifest
            // resolver owns — an excluded module is exactly the case where the
            // resolver deliberately did not produce one. Type-only imports
            // never reach here (the push site skips them), so `import type`
            // and `export type` re-exports from an excluded module stay free,
            // which is what keeps a barrel's type surface usable.
            if self.excluded_modules.contains(&candidate.module) {
                let blocker = format!(
                    "`{name}` is imported from `{module}`, which the manifest excludes",
                    name = candidate.imported,
                    module = candidate.module,
                );
                self.imports
                    .mark_unresolved_value_import(candidate.local, blocker);
                continue;
            }
            let bare_package =
                !candidate.module.starts_with('.') && !candidate.module.starts_with('/');
            let blocker = if bare_package {
                smelt_stdlib::host_value_blocker(&candidate.module, &candidate.imported)
            } else {
                None
            };
            // A modeled host module with a declared-only export is a known gap
            // in Smelt's own surface, so it blocks in the test tier too: no
            // matcher erasure can stand in for `node:sqlite`.
            let modeled_module = smelt_stdlib::is_host_module(&candidate.module);
            let blocker = match blocker {
                Some(blocker) if modeled_module || !test_module => Some(blocker),
                _ => None,
            };
            if let Some(blocker) = blocker {
                self.imports
                    .mark_unresolved_value_import(candidate.local, blocker);
                continue;
            }
            let unknown_ty = self.erase_with(ErasureReason::UntypedPackage, &candidate.module);
            self.module_globals.insert(candidate.local, unknown_ty);
        }
    }

    /// Bind each import of this module's own binding to the item the module
    /// declared it as, as an importer binds it: `import m from "./self"`
    /// reads the default export's slot, not a host value.
    ///
    /// Rule (ECMA-262 module namespace resolution): an import of the module's
    /// own export resolves to the SAME binding as the declaration's own name,
    /// live, whatever kind of declaration it is and wherever it stands. Runs
    /// once every signature is declared, so a function, a class or a slot the
    /// binding passes lifted is bound here. A declaration whose item only its
    /// own statement creates (an exported `const` whose initializer runs code)
    /// stays pending; [`Self::bind_declared_self_imports`] binds it when that
    /// statement is lowered, before any body after it and the module body
    /// read the import.
    pub(in crate::lowering) fn bind_self_imports(&mut self) {
        if self.pending_self_imports.is_empty() {
            return;
        }
        self.publish_module_bindings(&[]);
        self.bind_declared_self_imports();
    }

    /// Bind each pending self-import whose declaration has its item now
    /// ([`Self::bind_self_imports`]); the others stay pending.
    ///
    /// Behaviour: the import reads, writes and compares as the declaration's
    /// own name does (`v2 === val`, a `let` reassigned later). Type
    /// preservation: it takes the declaration's item, so its type is the
    /// declaration's, never the erased module global an unresolved import has.
    pub(in crate::lowering) fn bind_declared_self_imports(&mut self) {
        if self.pending_self_imports.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.pending_self_imports);
        let mut published = false;
        for (declared, local) in pending {
            let declared_item = self.items.contains_key(&declared.name)
                || self.classes.item(&declared.name).is_some()
                || self.interfaces.item(&declared.name).is_some();
            if !declared_item {
                self.pending_self_imports.push((declared, local));
                continue;
            }
            if !published {
                self.publish_module_bindings(&[]);
                published = true;
            }
            self.bind_declaration(&declared, &local);
        }
    }

    /// The declaration's own name of `local`, when `local` is a self-import
    /// still waiting for its declaration's item.
    pub(in crate::lowering) fn pending_self_import_target(&self, local: &str) -> Option<String> {
        self.pending_self_imports
            .iter()
            .find(|(_, pending)| pending == local)
            .map(|(declared, _)| declared.name.clone())
    }

    /// Add to `names` the declaration behind each pending self-import it holds.
    pub(in crate::lowering) fn add_self_import_targets(
        &self,
        names: &mut std::collections::HashSet<String>,
    ) {
        for (declared, local) in &self.pending_self_imports {
            if names.contains(local) {
                names.insert(declared.name.clone());
            }
        }
    }

    /// Give each self-import still unbound once every module item is lowered
    /// the erased module global any unresolved import has: its declaration
    /// has no item (a binding only the module body holds).
    pub(in crate::lowering) fn erase_unbound_self_imports(&mut self) {
        for (_, local) in std::mem::take(&mut self.pending_self_imports) {
            if !self.import_alias_resolved(&local) && !self.imports.is_type_only(&local) {
                let unknown_ty = self.erase_with(ErasureReason::UntypedPackage, &local);
                self.module_globals.insert(local, unknown_ty);
            }
        }
    }

    /// Return whether an imported local already resolves to concrete frontend metadata.
    pub(in crate::lowering) fn import_alias_resolved(&self, local: &str) -> bool {
        self.items.contains_key(local)
            || self.classes.is_known(local)
            || self.interfaces.contains(local)
            || self.consts.is_folded_const(local)
            || self.object_namespaces.contains_key(local)
            || self.functions.has_overloads(local)
    }
}
