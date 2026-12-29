//! The modules the checker's program imports, as Smelt resolved them.
//!
//! A specifier names a file only together with the file it is written in and
//! what asks for it: two packages of a workspace may each have their own `@/x`,
//! and a package may have one file for `import` and another for `require`. A
//! `paths` option has one answer for the whole program, so the checker's
//! resolver is asked instead: it answers with Smelt's own edge where there is
//! one, and finds the rest (the declarations of an installed package) by itself.
#![expect(
    clippy::redundant_pub_crate,
    reason = "the program builder in a sibling module makes the resolver"
)]

use std::collections::HashMap;
use std::sync::Arc;

use smelt_ts_model::AskedBy;
use tsrs_compiler::CreateModuleResolver;
use tsrs_core::{P, RESOLUTION_MODE_COMMON_JS, ResolutionMode};
use tsrs_module::{
    DiagAndArgs, ResolutionData, ResolvedModule, ResolvedProjectReference,
    ResolvedTypeReferenceDirective, Resolver,
};

/// One import of the program.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ModuleEdge {
    /// The location (or path) of the source or declaration it is written in.
    pub importer: String,
    /// The specifier as written.
    pub specifier: String,
    /// What asks for the module.
    pub by: AskedBy,
    /// The location (or path) of the source or declaration it names.
    pub target: String,
}

impl ModuleEdge {
    /// The import of `specifier` in `importer`, which names `target`.
    #[must_use]
    pub fn new(
        importer: impl Into<String>,
        specifier: impl Into<String>,
        by: AskedBy,
        target: impl Into<String>,
    ) -> Self {
        Self {
            importer: importer.into(),
            specifier: specifier.into(),
            by,
            target: target.into(),
        }
    }
}

/// The file each specifier of one importer names, by what asks for it.
type Named = HashMap<(String, AskedBy), String>;

/// Makes the resolver that answers with `edges`, whose locations `program_path`
/// places in the program.
pub(crate) fn resolver_of(
    edges: &[ModuleEdge],
    program_path: impl Fn(&str) -> String,
) -> CreateModuleResolver {
    let mut by_importer: HashMap<String, Named> = HashMap::new();
    for edge in edges {
        by_importer
            .entry(program_path(&edge.importer))
            .or_default()
            .insert(
                (edge.specifier.clone(), edge.by),
                program_path(&edge.target),
            );
    }
    let named = Arc::new(by_importer);
    Arc::new(move |options| {
        Box::new(EdgeResolver {
            edges: Arc::clone(&named),
            installed: Box::new(tsrs_module::new_resolver(options)),
        })
    })
}

/// Resolves by the program's edges first.
struct EdgeResolver {
    /// The files each file of the program names, by its program path.
    edges: Arc<HashMap<String, Named>>,
    /// Resolves the rest.
    installed: Box<dyn Resolver>,
}

impl EdgeResolver {
    /// The file `specifier` names in the file at `importer`.
    ///
    /// An `import type` may say by an attribute that it resolves as a `require`
    /// does. Smelt resolves it as the import it is, so the other edge answers.
    fn named(&self, importer: &str, specifier: &str, mode: ResolutionMode) -> Option<&str> {
        let named = self.edges.get(importer)?;
        let order = if mode == RESOLUTION_MODE_COMMON_JS {
            [AskedBy::Require, AskedBy::Import]
        } else {
            [AskedBy::Import, AskedBy::Require]
        };
        order
            .into_iter()
            .find_map(|by| named.get(&(specifier.to_owned(), by)))
            .map(String::as_str)
    }
}

impl Resolver for EdgeResolver {
    fn resolve_module_name(
        &self,
        module_name: &str,
        containing_file: &str,
        resolution_mode: ResolutionMode,
        redirected_reference: Option<&dyn ResolvedProjectReference>,
    ) -> Result<(P<ResolvedModule>, Vec<DiagAndArgs>), String> {
        let Some(file) = self.named(containing_file, module_name, resolution_mode) else {
            return self.installed.resolve_module_name(
                module_name,
                containing_file,
                resolution_mode,
                redirected_reference,
            );
        };
        let resolved = ResolvedModule {
            resolved_file_name: tsrs_core::alloc_str(file),
            extension: tsrs_core::tspath::try_get_extension_from_path(file),
            is_external_library_import: file.contains("/node_modules/"),
            ..ResolvedModule::default()
        };
        Ok((P::new(resolved), Vec::new()))
    }

    fn resolve_module_name_from_directory(
        &self,
        module_name: &str,
        containing_directory: &str,
        resolution_mode: ResolutionMode,
    ) -> Result<(P<ResolvedModule>, Vec<DiagAndArgs>), String> {
        self.installed.resolve_module_name_from_directory(
            module_name,
            containing_directory,
            resolution_mode,
        )
    }

    fn resolve_type_reference_directive(
        &self,
        type_reference_directive_name: &str,
        containing_file: &str,
        resolution_mode: ResolutionMode,
        redirected_reference: Option<&dyn ResolvedProjectReference>,
    ) -> (P<ResolvedTypeReferenceDirective>, Vec<DiagAndArgs>) {
        self.installed.resolve_type_reference_directive(
            type_reference_directive_name,
            containing_file,
            resolution_mode,
            redirected_reference,
        )
    }

    fn get_resolution_data(&self) -> P<ResolutionData> {
        self.installed.get_resolution_data()
    }
}
