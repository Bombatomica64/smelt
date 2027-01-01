//! Which file a TypeScript module specifier names.
//!
//! `oxc_resolver` answers, over the typed-version layer
//! ([`crate::sound_overlay`]) and with the options of the project a file
//! belongs to: the nearest `tsconfig.json` that includes it, `extends`
//! followed, says what `paths` and `baseUrl` make of a specifier. What it finds
//! has to be a source Smelt reads; so do the candidates tried after it, for a
//! project that writes the extension its output will have (`./app.js` for
//! `app.ts`).

use std::fs;
use std::path::{Path, PathBuf};

use oxc_resolver::{ResolveOptions, ResolverGeneric, TsconfigDiscovery};
use smelt_ts_model::AskedBy;

use crate::manifest::{ManifestImport, ManifestSource};
use crate::published_javascript::Declarations;
use crate::sound_overlay::SoundOverlay;
use crate::source_files::{RESOLVER_EXTENSIONS, SourceLang};

/// The resolver of TypeScript specifiers.
pub(crate) struct TypeScriptResolver {
    /// How an import is resolved.
    imports: Conditional,
    /// How a `require` is.
    requires: Conditional,
    /// The typed-version layer all of them read through.
    overlay: SoundOverlay,
}

/// The resolvers for one way to ask, by the conditions a package's `exports`
/// and `imports` are read under.
struct Conditional {
    /// What Node runs.
    runtime: Resolvers,
    /// What the type checker reads.
    types: Resolvers,
    /// The declaration files of it: the `types` of a package, or the file beside its code.
    declarations: ResolverGeneric<SoundOverlay>,
}

/// The resolvers for one set of conditions.
struct Resolvers {
    /// Resolves with the options of the importer's project.
    configured: ResolverGeneric<SoundOverlay>,
    /// Resolves without any, for a project whose `tsconfig.json` cannot be read
    /// whole (what it extends is not installed).
    plain: ResolverGeneric<SoundOverlay>,
}

impl Resolvers {
    /// The resolvers over `overlay` for the conditions `conditions`.
    fn new(overlay: &SoundOverlay, conditions: Vec<String>) -> Self {
        let options = ResolveOptions {
            extensions: RESOLVER_EXTENSIONS.map(str::to_owned).to_vec(),
            main_files: vec!["index".into(), "__init__".into()],
            condition_names: conditions,
            tsconfig: Some(TsconfigDiscovery::Auto),
            ..ResolveOptions::default()
        };
        // Apart, for a cache two resolvers share keeps which configuration a file
        // has, and that is what they differ in.
        let plain = ResolverGeneric::new_with_file_system(
            overlay.clone(),
            ResolveOptions {
                tsconfig: None,
                ..options.clone()
            },
        );
        let configured = ResolverGeneric::new_with_file_system(overlay.clone(), options);
        Self { configured, plain }
    }

    /// The file `module` names in `importer`.
    fn resolve(&self, importer: &Path, module: &str) -> Option<PathBuf> {
        self.configured
            .resolve_file(importer, module)
            .or_else(|_| self.plain.resolve_file(importer, module))
            .ok()
            .map(oxc_resolver::Resolution::into_path_buf)
    }
}

impl Conditional {
    /// The resolvers for what `asked` asks, where the project adds `own`.
    fn new(overlay: &SoundOverlay, asked: AskedBy, own: &[String]) -> Self {
        let kind = match asked {
            AskedBy::Import => "import",
            AskedBy::Require => "require",
        };
        let conditions = |first: &[&str]| {
            let known = first
                .iter()
                .copied()
                .chain(["node", kind])
                .map(str::to_owned);
            known.chain(own.iter().cloned()).collect()
        };
        Self {
            runtime: Resolvers::new(overlay, conditions(&[])),
            types: Resolvers::new(overlay, conditions(&["types"])),
            declarations: declaration_resolver(overlay, conditions(&["types"])),
        }
    }
}

/// The resolver of declaration files over `overlay` under `conditions`: where `package.json`
/// names no types, and for a module inside a package, they have the name of the code.
fn declaration_resolver(
    overlay: &SoundOverlay,
    conditions: Vec<String>,
) -> ResolverGeneric<SoundOverlay> {
    let declared = |extensions: &[&str]| extensions.iter().copied().map(str::to_owned).collect();
    let alias = |written: &str, files: &[&str]| (written.to_owned(), declared(files));
    ResolverGeneric::new_with_file_system(
        overlay.clone(),
        ResolveOptions {
            condition_names: conditions,
            main_fields: declared(&["types", "typings", "main"]),
            extensions: declared(&[".d.ts", ".d.mts", ".d.cts"]),
            extension_alias: vec![
                alias(".js", &[".d.ts"]),
                alias(".mjs", &[".d.mts", ".d.ts"]),
                alias(".cjs", &[".d.cts", ".d.ts"]),
            ],
            ..ResolveOptions::default()
        },
    )
}

impl TypeScriptResolver {
    /// The resolver over the typed-version layer `overlay`.
    pub(crate) fn new(overlay: SoundOverlay) -> Self {
        Self {
            imports: Conditional::new(&overlay, AskedBy::Import, &[]),
            requires: Conditional::new(&overlay, AskedBy::Require, &[]),
            overlay,
        }
    }

    /// Reads packages under the `customConditions` of the `tsconfig.json` at
    /// `config` too. A program has one set of conditions, as `node --conditions`
    /// has, and the type checker takes them from the same file.
    pub(crate) fn follow(&mut self, config: &Path) {
        let own = smelt_ts_types::custom_conditions(&config.display().to_string());
        if !own.is_empty() {
            self.imports = Conditional::new(&self.overlay, AskedBy::Import, &own);
            self.requires = Conditional::new(&self.overlay, AskedBy::Require, &own);
        }
    }

    /// The `tsconfig.json` of the project the file at `path` belongs to.
    pub(crate) fn project_config(&self, path: &Path) -> Option<PathBuf> {
        let config = self.imports.runtime.configured.find_tsconfig(path).ok()??;
        Some(config.path().to_path_buf())
    }

    /// Resolves the specifier `module`, written in the module whose canonical
    /// path is `importer`, to a source Smelt reads.
    ///
    /// Resolution reads through the typed-version layer: a laid file is a
    /// supported source whatever its extension (format 2 lays TypeScript text at
    /// a `.js` path), and an installed JavaScript file whose TypeScript input is
    /// laid beside it resolves to that input ([`SoundOverlay::redirect`]).
    ///
    /// The file is the one Node runs. Where that is not a source, the one the
    /// package gives for its types may be: a workspace package not built yet
    /// often names its TypeScript there. Declarations are no substitute for the
    /// code, and the type checker finds them by itself.
    pub(crate) fn resolve(&self, importer: &Path, module: &str, by: AskedBy) -> Option<PathBuf> {
        let conditional = match by {
            AskedBy::Import => &self.imports,
            AskedBy::Require => &self.requires,
        };
        if crate::published_javascript::is_installed(importer)
            && let Some(output) = output_specifier(module)
            && let Some(path) = self.resolve(importer, &output, by)
        {
            return Some(path);
        }
        let named = |resolvers: &Resolvers| {
            let named = resolvers.resolve(importer, module)?;
            Some(self.overlay.redirect(named)).filter(|path| self.is_source(path))
        };
        if let Some(path) = named(&conditional.runtime) {
            return Some(path);
        }
        if let Some(path) = named(&conditional.types)
            && !crate::stubs::is_declaration_path(&path.display().to_string())
        {
            return Some(path);
        }
        // A module Smelt has itself is not read from its package.
        if !smelt_stdlib::is_host_module(module)
            && !smelt_frontend_ts::test_support::is_modelled_test_library(module)
            && let Some(path) = conditional.runtime.resolve(importer, module)
            && crate::published_javascript::is_published(&path)
        {
            return Some(path);
        }
        let bases = if module.starts_with('/') {
            vec![PathBuf::from(module)]
        } else if module.starts_with('.') {
            let directory = importer.parent().unwrap_or_else(|| Path::new("."));
            vec![directory.join(module)]
        } else {
            let config = self
                .imports
                .runtime
                .configured
                .find_tsconfig(importer)
                .ok()
                .flatten();
            config.map_or_else(Vec::new, |found| {
                found.resolve_path_alias_or_base_url(module)
            })
        };
        bases
            .iter()
            .flat_map(|base| manifest_import_candidates(base))
            .find(|candidate| {
                self.overlay.is_laid(candidate) || candidate.is_file() && self.is_source(candidate)
            })
            .and_then(|candidate| self.overlay.canonical_path(&candidate).ok())
    }

    /// The declaration file that `import` of the published module `importer` names by a path:
    /// where `importer` has its own types, a module can be all types and have no code.
    pub(crate) fn declared_module(
        &self,
        importer: &ManifestSource,
        import: &ManifestImport,
    ) -> Option<PathBuf> {
        let declared = importer.published.as_ref()?;
        let inside = import.module.starts_with('.');
        inside.then(|| self.declaration_file(&declared.place, &import.module, import.by))?
    }

    /// The declaration file that `module` names in `importer`.
    fn declaration_file(&self, importer: &Path, module: &str, by: AskedBy) -> Option<PathBuf> {
        let resolver = match by {
            AskedBy::Import => &self.imports.declarations,
            AskedBy::Require => &self.requires.declarations,
        };
        let output = output_specifier(module);
        let found = resolver.resolve_file(importer, output.as_deref().unwrap_or(module));
        let path = found.ok()?.into_path_buf();
        crate::stubs::is_declaration_path(&path.display().to_string()).then_some(path)
    }

    /// Where the types of the published file `target` are declared, which `import`
    /// of `importer` names: where its package says, beside the file, or in the folder that holds the
    /// types of `importer`; then in `@types`.
    pub(crate) fn declarations(
        &self,
        importer: &ManifestSource,
        import: &ManifestImport,
        target: &Path,
    ) -> Declarations {
        let module = import.module.as_str();
        let find = |from: &Path, specifier: &str| self.declaration_file(from, specifier, import.by);
        let named = || {
            self.declared_module(importer, import)
                .or_else(|| find(&importer.canonical, module))
        };
        let apart = || {
            let types = crate::manifest::types_package(module)?;
            find(&importer.canonical, &types)
        };
        if let Some(file) = named().or_else(apart) {
            return Declarations::in_file(file);
        }
        let folder = importer
            .published
            .as_ref()
            .and_then(|own| own.place.parent());
        if module.starts_with('.')
            && let Some(types) = folder
        {
            return Declarations::missing(&types.join(module));
        }
        Declarations::missing(target)
    }

    /// Whether the file at `path` is one Smelt reads: a source of a language it
    /// has, or JSON data ([`crate::json_modules`]).
    fn is_source(&self, path: &Path) -> bool {
        self.overlay.is_laid(path)
            || SourceLang::from_path(&path.display().to_string()).is_ok()
            || crate::json_modules::is_json(path)
    }

    /// The file that `module`, `package` itself or a path in it, names.
    pub(crate) fn resolve_in_workspace(
        &self,
        package: &WorkspacePackage,
        module: &str,
        by: AskedBy,
    ) -> Option<PathBuf> {
        let rest = module.strip_prefix(&package.name)?;
        let Some(subpath) = rest.strip_prefix('/') else {
            return package.entry.clone();
        };
        // The package says by `exports` what its own name leads to.
        let own = package.directory.join("package.json");
        self.resolve(&own, module, by)
            .or_else(|| self.resolve(&own, &format!("./{subpath}"), by))
    }
}

/// TypeScript inputs a JavaScript output extension can have come from.
///
/// Under `moduleResolution: NodeNext` an ESM import specifier names the file
/// that will exist *after* compilation, so a TypeScript project spells its own
/// modules `./app.js` even though the file on disk is `./app.ts`. `tsc` resolves
/// such a specifier by substituting the input extension; this table is that
/// substitution, keyed by the output extension the specifier carries. It is a
/// property of the module system, not of any particular package, so it applies
/// to every relative specifier Smelt collects.
const NODE_NEXT_INPUT_EXTENSIONS: &[(&str, &[&str])] = &[
    ("js", &["ts", "d.ts"]),
    ("mjs", &["mts", "d.mts"]),
    ("cjs", &["cts", "d.cts"]),
];

/// What the path `module` in a package's declarations names: they call its modules as its
/// author's sources were called (`./types.ts`), and what is there is their output.
fn output_specifier(module: &str) -> Option<String> {
    let (stem, output) = NODE_NEXT_INPUT_EXTENSIONS
        .iter()
        .find_map(|(output, inputs)| Some((module.strip_suffix(inputs.first()?)?, output)))?;
    module.starts_with('.').then(|| format!("{stem}{output}"))
}

/// Return the TypeScript input extensions a specifier extension can resolve to.
fn node_next_input_extensions(extension: &str) -> &'static [&'static str] {
    NODE_NEXT_INPUT_EXTENSIONS
        .iter()
        .find(|(output, _)| *output == extension)
        .map_or(&[], |(_, inputs)| *inputs)
}

/// Builds possible source paths for an import specifier.
///
/// An extensionless specifier gets the usual per-language extension and
/// directory-index candidates. A specifier that already carries a JavaScript
/// output extension additionally gets its `NodeNext` input candidates (see
/// [`NODE_NEXT_INPUT_EXTENSIONS`]), so `./app.js` finds `./app.ts`.
pub(crate) fn manifest_import_candidates(base: &Path) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    candidates.push(base.to_path_buf());
    match base.extension().and_then(|extension| extension.to_str()) {
        None => {
            candidates.push(base.with_extension("ts"));
            candidates.push(base.with_extension("d.ts"));
            candidates.push(base.with_extension("py"));
            candidates.push(base.with_extension("pyi"));
            candidates.push(base.join("index.ts"));
            candidates.push(base.join("index.d.ts"));
            candidates.push(base.join("__init__.py"));
            candidates.push(base.join("__init__.pyi"));
        }
        Some(extension) => {
            for input in node_next_input_extensions(extension) {
                candidates.push(base.with_extension(input));
            }
        }
    }
    candidates
}

/// A package whose directory is in the workspace of the project.
#[derive(Debug, Clone)]
pub(crate) struct WorkspacePackage {
    /// Its name.
    name: String,
    /// Where its `package.json` is.
    directory: PathBuf,
    /// The source its own name leads to, if there is one.
    entry: Option<PathBuf>,
}

/// Choose a bounded root for scanning workspace packages.
///
/// The importer path is made absolute first: run with a relative manifest
/// (`smelt --manifest-path Smelt.toml` inside the project), importers are
/// relative paths whose last ancestor is the EMPTY path, and choosing it as the
/// root made `read_dir("")` fail and every workspace package "unresolved".
pub(crate) fn workspace_search_root(importer_path: &Path) -> PathBuf {
    let absolute =
        std::path::absolute(importer_path).unwrap_or_else(|_| importer_path.to_path_buf());
    let importer_path = absolute.as_path();
    let mut candidate = importer_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    for ancestor in importer_path.ancestors() {
        if ancestor.join("pnpm-workspace.yaml").exists()
            || ancestor.join("yarn.lock").exists()
            || ancestor.join("package.json").exists() && ancestor.join("packages").is_dir()
        {
            candidate = ancestor.to_path_buf();
        }
    }
    candidate
}

/// Find a workspace package by its package.json `name`. One with a source entry
/// goes before one without.
pub(crate) fn find_workspace_package(
    root: &Path,
    package_name: &str,
) -> Result<Option<WorkspacePackage>, Box<dyn std::error::Error>> {
    let mut without_entry = None;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if dir
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| matches!(name, "node_modules" | "dist" | "target" | ".git"))
        {
            continue;
        }
        let package_json = dir.join("package.json");
        if package_json.exists()
            && let Some(package) = workspace_package(&package_json, package_name)?
        {
            if package.entry.is_some() {
                return Ok(Some(package));
            }
            without_entry.get_or_insert(package);
        }
        let Ok(children) = fs::read_dir(&dir) else {
            continue;
        };
        for child in children.flatten() {
            let Ok(file_type) = child.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                stack.push(child.path());
            }
        }
    }
    Ok(without_entry)
}

/// The package `package_name`, if that is whose `package.json` this is.
fn workspace_package(
    package_json: &Path,
    package_name: &str,
) -> Result<Option<WorkspacePackage>, Box<dyn std::error::Error>> {
    let value: serde_json::Value = serde_json::from_str(&fs::read_to_string(package_json)?)?;
    if value.get("name").and_then(serde_json::Value::as_str) != Some(package_name) {
        return Ok(None);
    }
    let Some(package_dir) = package_json.parent() else {
        return Ok(None);
    };
    Ok(Some(WorkspacePackage {
        name: package_name.to_owned(),
        directory: package_dir.to_path_buf(),
        entry: workspace_entry(&value, package_dir),
    }))
}

/// The source that the package in `package_dir`, whose `package.json` is
/// `value`, is entered by.
fn workspace_entry(value: &serde_json::Value, package_dir: &Path) -> Option<PathBuf> {
    for field in ["source", "types", "typings", "main"] {
        let Some(entry) = value.get(field).and_then(serde_json::Value::as_str) else {
            continue;
        };
        for candidate in manifest_import_candidates(&package_dir.join(entry)) {
            if candidate.exists() && SourceLang::from_path(&candidate.display().to_string()).is_ok()
            {
                return Some(candidate);
            }
        }
    }
    [
        package_dir.join("src/index.ts"),
        package_dir.join("index.ts"),
    ]
    .into_iter()
    .find(|source_entry| source_entry.is_file())
}

#[cfg(test)]
#[expect(
    clippy::panic_in_result_fn,
    reason = "tests assert on what resolves and use `?` for setup failures"
)]
mod tests {
    use std::fs;
    use std::io;
    use std::path::PathBuf;

    use super::{AskedBy, TypeScriptResolver, node_next_input_extensions};

    /// The files that `src/main.ts` names by `specifiers` in a project of
    /// `files`, by their paths in it.
    fn resolved(files: &[(&str, &str)], specifiers: &[&str]) -> io::Result<Vec<Option<PathBuf>>> {
        let directory = tempfile::tempdir()?;
        let root = directory.path().canonicalize()?;
        for (file, text) in files.iter().chain(&[("src/main.ts", "")]) {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap_or(&root))?;
            fs::write(path, text)?;
        }
        let resolver = TypeScriptResolver::new(crate::sound_overlay::SoundOverlay::default());
        let main = root.join("src/main.ts");
        Ok(specifiers
            .iter()
            .map(|specifier| {
                let found = resolver.resolve(&main, specifier, AskedBy::Import)?;
                Some(found.strip_prefix(&root).unwrap_or(&found).to_path_buf())
            })
            .collect())
    }

    #[test]
    fn a_configuration_that_cannot_be_read_whole_leaves_the_rest_to_resolve() -> io::Result<()> {
        let files = [
            (
                "tsconfig.json",
                "{\"extends\": \"not-installed/base.json\"}",
            ),
            ("src/other.ts", ""),
            (
                "node_modules/geometry/package.json",
                "{\"main\": \"main.ts\"}",
            ),
            ("node_modules/geometry/main.ts", ""),
        ];
        assert_eq!(
            resolved(&files, &["./other", "geometry", "gone"])?,
            [
                Some("src/other.ts".into()),
                Some("node_modules/geometry/main.ts".into()),
                None
            ]
        );
        Ok(())
    }

    /// The published JavaScript beside the declarations is what runs.
    #[test]
    fn declarations_are_no_implementation() -> io::Result<()> {
        let declared = "{\"exports\": {\"types\": \"./index.d.ts\", \"default\": \"./index.js\"}}";
        let files = [
            ("node_modules/declared/package.json", declared),
            ("node_modules/declared/index.d.ts", ""),
            ("node_modules/declared/index.js", ""),
        ];
        assert_eq!(
            resolved(&files, &["declared"])?,
            [Some("node_modules/declared/index.js".into())]
        );
        Ok(())
    }

    /// The code of a test library Smelt has a model of is not read.
    #[test]
    fn modelled_test_libraries_stay_models() -> io::Result<()> {
        let files = [
            (
                "node_modules/fast-check/package.json",
                "{\"main\": \"index.js\"}",
            ),
            ("node_modules/fast-check/index.js", ""),
            (
                "node_modules/vitest/package.json",
                "{\"main\": \"index.js\"}",
            ),
            ("node_modules/vitest/index.js", ""),
        ];
        assert_eq!(resolved(&files, &["fast-check", "vitest"])?, [None, None]);
        Ok(())
    }

    /// `NodeNext` output extensions map to their TypeScript inputs.
    #[test]
    fn node_next_specifiers_map_to_typescript_inputs() {
        assert_eq!(node_next_input_extensions("js"), &["ts", "d.ts"]);
        assert_eq!(node_next_input_extensions("mjs"), &["mts", "d.mts"]);
        assert_eq!(node_next_input_extensions("cjs"), &["cts", "d.cts"]);
        assert_eq!(node_next_input_extensions("ts"), <&[&str]>::default());
        assert_eq!(node_next_input_extensions("json"), <&[&str]>::default());
    }
}
