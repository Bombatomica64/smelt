//! What each module of the crate imports and exports, and the one resolver that
//! answers which declaration an import names.
//!
//! JavaScript links a program before it evaluates any of it: an import binds to
//! one declaration of one module, through the module its specifier names and
//! that module's own re-exports. [`ModuleGraph`] is that linking step. It holds
//! one [`ModuleRecord`] per module, read from the source text alone, so the
//! answer exists before any module is lowered and does not depend on the order
//! modules lower in (an import cycle always lowers some importer first).
//!
//! [`ModuleGraph::resolve_export`] is ECMA-262 `ResolveExport`:
//!
//! * a module's own export wins over anything an `export *` provides;
//! * an `export *` never provides `default`;
//! * a name that two `export *` provide from different declarations is
//!   ambiguous and is not exported;
//! * a chain of re-exports ends at the declaring module, under the name it is
//!   declared by there, and a circular chain exports nothing.
//!
//! Which module a specifier names is not decided here. The manifest layer
//! already resolved every import when it built the dependency closure, and
//! installs its answers with [`ModuleGraph::resolve_imports`].

#![expect(
    clippy::redundant_pub_crate,
    reason = "lowering and `HirCtx` read the graph; `pub` here would be an unreachable_pub"
)]

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use indexmap::{IndexMap, IndexSet};
use oxc::allocator::{Allocator, Box as ArenaBox, Vec as ArenaVec};
use oxc::ast::AstKind;
use oxc::ast::ast::{
    ArrowFunctionExpression, BindingIdentifier, BindingPattern, Class, Declaration,
    ExportDeclaration, ExportDefaultDeclarationKind, Expression, Function,
    ImportDeclarationSpecifier, ImportOrExportKind, Program, Statement, VariableDeclaration,
    VariableDeclarationKind, VariableDeclarator,
};
use oxc::ast::builder::AstBuilder;
use oxc::span::Span;
use oxc::syntax::scope::ScopeFlags;

use crate::context::{ModuleKey, QualifiedExport};
use crate::lowering::{js_str_text, module_export_name};
use crate::module_shapes::{ModuleShapes, split_declarations};

/// The name a module exports its default under, and the name an anonymous
/// default export is declared by: no source binding can be spelled `default`.
pub(crate) const DEFAULT_EXPORT: &str = "default";

/// Which export of a module an import or re-export asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ImportedName {
    /// One export, `default` included.
    Named(String),
    /// The whole module, as a namespace object (`* as ns`).
    Namespace,
}

/// A request for an export of the module `specifier` names.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ImportRequest {
    /// The module specifier as written.
    specifier: String,
    /// The export asked for.
    name: ImportedName,
}

/// What a module exports under one name.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ExportEntry {
    /// A binding of the module itself: a declaration, or an import it exports
    /// again (`import { a } from './m'; export { a }`).
    Local(String),
    /// `export { name } from 'm'` or `export * as ns from 'm'`.
    From(ImportRequest),
    /// A member of a namespace the module declares, which its
    /// [`ModuleShapes`] says what it names.
    Member(ExportTarget),
}

/// The imports and exports of one module, read from its source text.
#[derive(Debug, Clone, Default)]
pub struct ModuleRecord {
    /// Import bindings, by local name, in source order.
    imports: IndexMap<String, ImportRequest>,
    /// The imports written `import type` or `import { type a }`, which read no
    /// value.
    type_only_imports: HashSet<String>,
    /// Explicit exports, by exported name, in source order.
    exports: IndexMap<String, ExportEntry>,
    /// The specifiers of `export * from`, in source order.
    stars: Vec<String>,
    /// The type names (class, interface, alias, enum) the module declares at
    /// top level.
    types: HashSet<String>,
    /// The classes the module declares at top level.
    classes: HashSet<String>,
    /// The constants that name what another name names (`const Alias = Tree`), by
    /// the constant.
    aliases: IndexMap<String, String>,
    /// Whether this is a declaration file with no import or export: its
    /// declarations are globals of the whole program.
    ambient: bool,
    /// Whether the module uses `export =`, whose names are the members of a
    /// value: which names it exports cannot be read off the source text.
    export_assignment: bool,
    /// The namespaces it declares and what their members name.
    shapes: ModuleShapes,
}

/// The declaration, or module, an import names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ExportTarget {
    /// A binding, by its declaring module and the name it is declared by there.
    Binding(QualifiedExport),
    /// A module's namespace object.
    Namespace(ModuleKey),
}

/// The answer to "what does this module export under this name".
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ExportResolution {
    /// Exactly one declaration or namespace.
    Found(ExportTarget),
    /// Two `export *` provide the name from different declarations.
    Ambiguous,
    /// The crate does not say: a re-export names a module that is not part of
    /// it, or the module uses `export =`.
    OutsideCrate,
    /// Nothing exports the name.
    Missing,
}

/// The declarations of one module that modules lowered before it import.
#[derive(Debug)]
pub(crate) struct EarlyDeclarations {
    /// Their names in the declaring module.
    pub(crate) names: BTreeSet<String>,
    /// The place in the lowering order of the first module that imports one.
    pub(crate) first_importer: usize,
}

/// The module linking facts of a crate; see the module docs.
#[derive(Debug, Default)]
pub struct ModuleGraph {
    /// Each module lowered into the crate.
    modules: HashMap<ModuleKey, ModuleRecord>,
    /// The module each import specifier of a module names, as the manifest
    /// layer resolved it. `None` when no manifest resolved anything: a module
    /// handed directly to the frontend, whose relative specifiers name the
    /// files beside it.
    resolutions: Option<HashMap<ModuleKey, HashMap<String, ModuleKey>>>,
}

impl ModuleGraph {
    /// Install the manifest layer's resolution of the import specifiers of the
    /// module at `importer`: pairs of a specifier as written and the path of
    /// the module it names.
    ///
    /// A specifier left out names no module of the crate.
    pub fn resolve_imports<'a>(
        &mut self,
        importer: &str,
        resolved: impl IntoIterator<Item = (&'a str, String)>,
    ) {
        let targets = resolved
            .into_iter()
            .map(|(specifier, path)| (specifier.to_owned(), ModuleKey::of_path(&path)))
            .collect();
        self.resolutions
            .get_or_insert_default()
            .insert(ModuleKey::of_path(importer), targets);
    }

    /// Record the imports and exports of the module `key`, and those of each
    /// namespace it declares.
    ///
    /// A namespace is a module to whoever imports it: it has exports and no
    /// source file. Its members are declared by `key`, under their paths.
    pub(crate) fn record(&mut self, key: ModuleKey, record: ModuleRecord) {
        for (path, namespace) in &record.shapes.namespaces {
            let members = ModuleRecord {
                exports: namespace
                    .members
                    .iter()
                    .map(|(name, member)| {
                        let target = record.own_target(&key, member);
                        (name.clone(), ExportEntry::Member(target))
                    })
                    .collect(),
                ..ModuleRecord::default()
            };
            self.modules.insert(key.namespace(path), members);
        }
        self.modules.insert(key, record);
    }

    /// Whether the module `key` is recorded.
    pub(crate) fn contains(&self, key: &ModuleKey) -> bool {
        self.modules.contains_key(key)
    }

    /// The record of the module `key`.
    pub(crate) fn module(&self, key: &ModuleKey) -> Option<&ModuleRecord> {
        self.modules.get(key)
    }

    /// The crate module `specifier` names in `importer`.
    pub(crate) fn resolve_specifier(
        &self,
        importer: &ModuleKey,
        specifier: &str,
    ) -> Option<ModuleKey> {
        let Some(resolutions) = &self.resolutions else {
            return importer
                .relative_candidates(specifier)
                .into_iter()
                .find(|key| self.contains(key));
        };
        resolutions
            .get(importer)?
            .get(specifier)
            .filter(|key| self.contains(key))
            .cloned()
    }

    /// What `importer` gets when it imports `name` from `specifier`; `None`
    /// when `specifier` names no module of the crate.
    pub(crate) fn resolve_import(
        &self,
        importer: &ModuleKey,
        specifier: &str,
        name: &str,
    ) -> Option<ExportResolution> {
        let module = self.resolve_specifier(importer, specifier)?;
        Some(self.resolve_export(&module, name))
    }

    /// What the import binding `local` of `module` names; `None` when the
    /// module imports no such name. A namespace the module declares is one to it
    /// as it is to an importer.
    pub(crate) fn resolve_binding(
        &self,
        module: &ModuleKey,
        local: &str,
    ) -> Option<ExportResolution> {
        let record = self.modules.get(module)?;
        if record.is_namespace(local) {
            return Some(ExportResolution::Found(record.own_target(module, local)));
        }
        let import = record.imports.get(local)?;
        Some(self.resolve_request(module, import, &mut HashSet::new()))
    }

    /// The declaration the imported name `path` names in `module`: a binding
    /// it imports, or a member of a namespace it imports (`ns.Type`).
    pub(crate) fn imported_declaration(
        &self,
        module: &ModuleKey,
        path: &str,
    ) -> Option<QualifiedExport> {
        let mut segments = path.split('.');
        let mut resolution = self.resolve_binding(module, segments.next()?)?;
        loop {
            let ExportResolution::Found(target) = resolution else {
                return None;
            };
            match (target, segments.next()) {
                (ExportTarget::Binding(declared), None) => return Some(declared),
                (ExportTarget::Namespace(namespace), Some(member)) => {
                    resolution = self.resolve_export(&namespace, member);
                }
                // A class or function that a namespace of the same name adds to.
                (ExportTarget::Binding(declared), Some(member)) => {
                    self.modules
                        .get(&declared.module)?
                        .shapes
                        .namespaces
                        .get(&declared.name)?;
                    resolution =
                        self.resolve_export(&declared.module.namespace(&declared.name), member);
                }
                (ExportTarget::Namespace(_), None) => return None,
            }
        }
    }

    /// What the module `module` exports as `name`; see the module docs.
    pub(crate) fn resolve_export(&self, module: &ModuleKey, name: &str) -> ExportResolution {
        self.resolve_export_in(module, name, &mut HashSet::new())
    }

    /// [`Self::resolve_export`], with the requests already made on the way
    /// here: asking one again means the chain is circular, or that another
    /// `export *` already followed it.
    fn resolve_export_in(
        &self,
        module: &ModuleKey,
        name: &str,
        asked: &mut HashSet<QualifiedExport>,
    ) -> ExportResolution {
        let request = QualifiedExport {
            module: module.clone(),
            name: name.to_owned(),
        };
        let Some(record) = self.modules.get(module) else {
            return ExportResolution::OutsideCrate;
        };
        if !asked.insert(request) {
            return ExportResolution::Missing;
        }
        match record.exports.get(name) {
            Some(ExportEntry::Local(local)) => {
                if let Some(import) = record.imports.get(local) {
                    return self.resolve_request(module, import, asked);
                }
                return ExportResolution::Found(
                    self.aliased_class(module, local)
                        .unwrap_or_else(|| record.own_target(module, local)),
                );
            }
            Some(ExportEntry::Member(target)) => return ExportResolution::Found(target.clone()),
            Some(ExportEntry::From(import)) => {
                return self.resolve_request(module, import, asked);
            }
            None => {}
        }
        if record.export_assignment {
            return ExportResolution::OutsideCrate;
        }
        if name == DEFAULT_EXPORT {
            return ExportResolution::Missing;
        }
        let mut found = ExportResolution::Missing;
        for specifier in &record.stars {
            let Some(target) = self.resolve_specifier(module, specifier) else {
                if found == ExportResolution::Missing {
                    found = ExportResolution::OutsideCrate;
                }
                continue;
            };
            match self.resolve_export_in(&target, name, asked) {
                ExportResolution::Ambiguous => return ExportResolution::Ambiguous,
                ExportResolution::Missing => {}
                ExportResolution::OutsideCrate => {
                    if found == ExportResolution::Missing {
                        found = ExportResolution::OutsideCrate;
                    }
                }
                resolved @ ExportResolution::Found(_) => {
                    if matches!(found, ExportResolution::Found(_)) && found != resolved {
                        return ExportResolution::Ambiguous;
                    }
                    found = resolved;
                }
            }
        }
        found
    }

    /// The class the constant `local` of `module` is a second name of
    /// (`export const Alias = Tree`): importing the constant imports the class.
    fn aliased_class(&self, module: &ModuleKey, local: &str) -> Option<ExportTarget> {
        let record = self.modules.get(module)?;
        let mut name = local;
        let mut seen = HashSet::new();
        while let Some(target) = record.aliases.get(name) {
            if !seen.insert(target) {
                return None;
            }
            name = target;
        }
        if name == local {
            return None;
        }
        let target = match record.imports.get(name) {
            Some(import) => match self.resolve_request(module, import, &mut HashSet::new()) {
                ExportResolution::Found(target) => target,
                _ => return None,
            },
            None => record.own_target(module, name),
        };
        let ExportTarget::Binding(declared) = &target else {
            return None;
        };
        self.modules
            .get(&declared.module)?
            .classes
            .contains(&declared.name)
            .then_some(target)
    }

    /// Follow an import or re-export of `module` to what it names.
    fn resolve_request(
        &self,
        module: &ModuleKey,
        import: &ImportRequest,
        asked: &mut HashSet<QualifiedExport>,
    ) -> ExportResolution {
        let Some(target) = self.resolve_specifier(module, &import.specifier) else {
            return ExportResolution::OutsideCrate;
        };
        match &import.name {
            ImportedName::Named(name) => self.resolve_export_in(&target, name, asked),
            ImportedName::Namespace => ExportResolution::Found(ExportTarget::Namespace(target)),
        }
    }

    /// Every export of the namespace object of `module`: the name and what it
    /// resolves to, explicit exports first, then those of each `export *`.
    ///
    /// An ambiguous or unresolved name is left out, as the namespace object
    /// leaves it out.
    pub(crate) fn namespace_exports(&self, module: &ModuleKey) -> Vec<(String, ExportTarget)> {
        let mut names = IndexSet::new();
        self.collect_export_names(module, &mut names, &mut HashSet::new());
        names
            .into_iter()
            .filter_map(|name| match self.resolve_export(module, &name) {
                ExportResolution::Found(target) => Some((name, target)),
                ExportResolution::Ambiguous
                | ExportResolution::OutsideCrate
                | ExportResolution::Missing => None,
            })
            .collect()
    }

    /// The declarations a module of `order` imports as values from a module that
    /// comes later in it, by the declaring module's place in `order`.
    ///
    /// Only an import cycle has any: `order` puts a module after everything it
    /// imports wherever it can.
    pub(crate) fn early_declarations(
        &self,
        order: &[ModuleKey],
    ) -> BTreeMap<usize, EarlyDeclarations> {
        let position = order
            .iter()
            .enumerate()
            .map(|(index, module)| (module, index))
            .collect::<HashMap<_, _>>();
        let mut early = BTreeMap::<usize, EarlyDeclarations>::new();
        for (index, importer) in order.iter().enumerate() {
            let Some(record) = self.modules.get(importer) else {
                continue;
            };
            let mut targets = record
                .imports
                .iter()
                .filter(|(local, _)| !record.type_only_imports.contains(*local))
                .filter_map(|(_, import)| {
                    match self.resolve_request(importer, import, &mut HashSet::new()) {
                        ExportResolution::Found(target) => Some(target),
                        _ => None,
                    }
                })
                .collect::<Vec<_>>();
            let mut namespaces = HashSet::new();
            while let Some(target) = targets.pop() {
                match target {
                    ExportTarget::Binding(declared) => {
                        let added = declared.module.namespace(&declared.name);
                        if namespaces.insert(added.clone()) {
                            targets.extend(
                                self.namespace_exports(&added)
                                    .into_iter()
                                    .map(|(_, member)| member),
                            );
                        }
                        if let Some(at) = position.get(&declared.module)
                            && *at > index
                        {
                            early
                                .entry(*at)
                                .or_insert_with(|| EarlyDeclarations {
                                    names: BTreeSet::new(),
                                    first_importer: index,
                                })
                                .names
                                .insert(declared.name);
                        }
                    }
                    ExportTarget::Namespace(module) => {
                        if namespaces.insert(module.clone()) {
                            targets.extend(
                                self.namespace_exports(&module)
                                    .into_iter()
                                    .map(|(_, member)| member),
                            );
                        }
                    }
                }
            }
        }
        early
    }

    /// The names `module` exports, ECMA-262 `GetExportedNames`.
    fn collect_export_names(
        &self,
        module: &ModuleKey,
        names: &mut IndexSet<String>,
        visited: &mut HashSet<ModuleKey>,
    ) {
        let Some(record) = self.modules.get(module) else {
            return;
        };
        let is_root = visited.is_empty();
        if !visited.insert(module.clone()) {
            return;
        }
        names.extend(
            record
                .exports
                .keys()
                .filter(|name| is_root || name.as_str() != DEFAULT_EXPORT)
                .cloned(),
        );
        for specifier in &record.stars {
            if let Some(target) = self.resolve_specifier(module, specifier) {
                self.collect_export_names(&target, names, visited);
            }
        }
    }
}

impl ModuleRecord {
    /// Read the imports and exports of `program`. `declaration_file` is whether
    /// it is a `.d.ts`, and `shapes` what normalizing it took out of it.
    pub(crate) fn collect(
        program: &Program<'_>,
        declaration_file: bool,
        shapes: ModuleShapes,
    ) -> Self {
        let mut record = Self::default();
        let mut module_syntax = false;
        let mut declared = Vec::new();
        for statement in &program.body {
            module_syntax |= statement.is_module_declaration();
            record.collect_statement(statement, &mut declared);
        }
        record.ambient = declaration_file && !module_syntax;
        record.collect_shapes(shapes, &mut declared);
        // `export default process` names no binding of the module: it exports
        // the value, as any other expression does.
        if let Some(ExportEntry::Local(local)) = record.exports.get_mut(DEFAULT_EXPORT)
            && !declared.contains(local)
            && !record.imports.contains_key(local)
        {
            DEFAULT_EXPORT.clone_into(local);
        }
        // Every top-level declaration of a declaration file is visible to the
        // modules that see the file, `export` keyword or not.
        if declaration_file {
            for name in declared {
                record
                    .exports
                    .entry(name.clone())
                    .or_insert(ExportEntry::Local(name));
            }
        }
        record
    }

    /// The record of a module that has no TypeScript source: each name is a
    /// binding it exports.
    pub(crate) fn of_names(names: impl IntoIterator<Item = String>) -> Self {
        Self {
            exports: names
                .into_iter()
                .map(|name| (name.clone(), ExportEntry::Local(name)))
                .collect(),
            ..Self::default()
        }
    }

    /// Take the namespaces and aliases normalizing the module took out of it, and
    /// push the names they declare to `declared`.
    ///
    /// A member of a namespace is an export of the namespace, not of the module.
    fn collect_shapes(&mut self, shapes: ModuleShapes, declared: &mut Vec<String>) {
        for (path, namespace) in &shapes.namespaces {
            for member in namespace.members.values() {
                self.exports.shift_remove(member);
            }
            if !path.contains('.') {
                declared.push(path.clone());
            }
            if namespace.exported {
                self.exports
                    .insert(path.clone(), ExportEntry::Local(path.clone()));
            }
        }
        for (alias, target) in &shapes.exported_aliases {
            declared.push(target.clone());
            self.exports
                .insert(alias.clone(), ExportEntry::Local(target.clone()));
        }
        self.shapes = shapes;
    }

    /// Whether `path` is a namespace of the module and nothing else: a class,
    /// function or enum of the same name is what the name names.
    pub(crate) fn is_namespace(&self, path: &str) -> bool {
        self.shapes
            .namespaces
            .get(path)
            .is_some_and(|namespace| !namespace.merged)
    }

    /// The name JavaScript gives each function and class the module declares
    /// under another one, by that other name.
    pub(crate) const fn js_names(&self) -> &IndexMap<String, String> {
        &self.shapes.js_names
    }

    /// The namespaces the module declares, by path.
    pub(crate) fn own_namespaces(&self) -> impl Iterator<Item = &str> {
        self.shapes
            .namespaces
            .keys()
            .map(String::as_str)
            .filter(|path| self.is_namespace(path))
    }

    /// What the own name `path` of this module, whose key is `module`, names.
    fn own_target(&self, module: &ModuleKey, path: &str) -> ExportTarget {
        if self.is_namespace(path) {
            ExportTarget::Namespace(module.namespace(path))
        } else {
            ExportTarget::Binding(QualifiedExport {
                module: module.clone(),
                name: path.to_owned(),
            })
        }
    }

    /// The names of the module's own bindings that another module can read, in
    /// source order and without duplicates: those it exports, the members of its
    /// namespaces, and a class either is a second name of.
    pub(crate) fn exported_bindings(&self) -> IndexSet<String> {
        self.exports
            .values()
            .filter_map(|entry| match entry {
                ExportEntry::Local(local) if !self.imports.contains_key(local) => Some(local),
                ExportEntry::Local(_) | ExportEntry::From(_) | ExportEntry::Member(_) => None,
            })
            .chain(
                self.shapes
                    .namespaces
                    .values()
                    .flat_map(|namespace| namespace.members.values()),
            )
            .filter(|path| !self.is_namespace(path))
            .flat_map(|path| {
                let class =
                    std::iter::successors(self.aliases.get(path), |name| self.aliases.get(*name))
                        .take(self.aliases.len())
                        .find(|name| self.classes.contains(*name));
                std::iter::once(path).chain(class)
            })
            .cloned()
            .collect()
    }

    /// Whether the module declares a type named `name` at top level.
    pub(crate) fn declares_type(&self, name: &str) -> bool {
        self.types.contains(name)
    }

    /// Whether the module's declarations are globals of the program.
    pub(crate) const fn is_ambient(&self) -> bool {
        self.ambient
    }

    /// Record one top-level statement, and the names it declares in `declared`.
    fn collect_statement(&mut self, statement: &Statement<'_>, declared: &mut Vec<String>) {
        match statement {
            Statement::ImportDeclaration(import) => {
                let specifier = js_str_text(import.source.value);
                for binding in import.specifiers.iter().flatten() {
                    let name = match binding {
                        ImportDeclarationSpecifier::ImportSpecifier(named) => {
                            ImportedName::Named(module_export_name(&named.imported))
                        }
                        ImportDeclarationSpecifier::ImportDefaultSpecifier(_) => {
                            ImportedName::Named(DEFAULT_EXPORT.to_owned())
                        }
                        ImportDeclarationSpecifier::ImportNamespaceSpecifier(_) => {
                            ImportedName::Namespace
                        }
                    };
                    let local = binding.local().name.to_string();
                    let type_only = import.import_kind == ImportOrExportKind::Type
                        || matches!(binding, ImportDeclarationSpecifier::ImportSpecifier(named)
                            if named.import_kind == ImportOrExportKind::Type);
                    if type_only {
                        self.type_only_imports.insert(local.clone());
                    }
                    self.imports.insert(
                        local,
                        ImportRequest {
                            specifier: specifier.clone().into_owned(),
                            name,
                        },
                    );
                }
            }
            Statement::ExportNamedDeclaration(export) => {
                for specifier in &export.specifiers {
                    self.exports.insert(
                        module_export_name(&specifier.exported),
                        ExportEntry::Local(module_export_name(&specifier.local)),
                    );
                }
            }
            Statement::ExportFromDeclaration(export) => {
                let source = js_str_text(export.source.value);
                for specifier in &export.specifiers {
                    self.exports.insert(
                        module_export_name(&specifier.exported),
                        ExportEntry::From(ImportRequest {
                            specifier: source.clone().into_owned(),
                            name: ImportedName::Named(module_export_name(&specifier.local)),
                        }),
                    );
                }
            }
            Statement::ExportAllDeclaration(export) => {
                let specifier = js_str_text(export.source.value).into_owned();
                match &export.exported {
                    Some(exported) => {
                        self.exports.insert(
                            module_export_name(exported),
                            ExportEntry::From(ImportRequest {
                                specifier,
                                name: ImportedName::Namespace,
                            }),
                        );
                    }
                    None => self.stars.push(specifier),
                }
            }
            Statement::ExportDefaultDeclaration(export) => {
                let local = match &export.declaration {
                    ExportDefaultDeclarationKind::Identifier(binding) => binding.name.as_str(),
                    declaration => {
                        let name = default_declaration_name(declaration);
                        declared.push(name.to_owned());
                        name
                    }
                };
                self.types.extend(default_type_name(&export.declaration));
                self.exports.insert(
                    DEFAULT_EXPORT.to_owned(),
                    ExportEntry::Local(local.to_owned()),
                );
            }
            Statement::ExportDeclaration(export) => {
                let first = declared.len();
                self.collect_declaration(&export.declaration, declared);
                for name in declared.iter().skip(first) {
                    self.exports
                        .insert(name.clone(), ExportEntry::Local(name.clone()));
                }
            }
            Statement::TSExportAssignment(_) => self.export_assignment = true,
            other => {
                if let Some(declaration) = other.as_declaration() {
                    self.collect_declaration(declaration, declared);
                }
            }
        }
    }

    /// Push every name `declaration` binds to `declared`.
    fn collect_declaration(&mut self, declaration: &Declaration<'_>, declared: &mut Vec<String>) {
        let (name, is_type) = match declaration {
            Declaration::VariableDeclaration(variable) => {
                for declarator in &variable.declarations {
                    if variable.kind == VariableDeclarationKind::Const
                        && let Some(binding) = declarator.id.get_binding_identifier()
                        && let Some(Expression::Identifier(target)) = &declarator.init
                    {
                        self.aliases
                            .insert(binding.name.to_string(), target.name.to_string());
                    }
                    declared.extend(
                        declarator
                            .id
                            .get_binding_identifiers()
                            .into_iter()
                            .map(|binding| binding.name.to_string()),
                    );
                }
                return;
            }
            Declaration::FunctionDeclaration(function) => (function.id.as_ref(), false),
            Declaration::ClassDeclaration(class) => (class.id.as_ref(), true),
            Declaration::TSTypeAliasDeclaration(alias) => (Some(&alias.id), true),
            Declaration::TSInterfaceDeclaration(interface) => (Some(&interface.id), true),
            Declaration::TSEnumDeclaration(declaration) => (Some(&declaration.id), true),
            Declaration::TSNamespaceDeclaration(namespace) => (Some(&namespace.id), false),
            Declaration::TSImportEqualsDeclaration(import) => (Some(&import.id), false),
            Declaration::TSExternalModuleDeclaration(_) | Declaration::TSGlobalDeclaration(_) => {
                return;
            }
        };
        let Some(id) = name else { return };
        if matches!(declaration, Declaration::ClassDeclaration(_)) {
            self.classes.insert(id.name.to_string());
        }
        if is_type {
            self.types.insert(id.name.to_string());
        }
        declared.push(id.name.to_string());
    }
}

/// The name the declaration of an `export default` binds: its own, or
/// [`DEFAULT_EXPORT`] when it has none (an anonymous function or class, or an
/// expression).
fn default_declaration_name<'a>(declaration: &'a ExportDefaultDeclarationKind<'_>) -> &'a str {
    match declaration {
        ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
            function.id.as_ref().map(|id| id.name.as_str())
        }
        ExportDefaultDeclarationKind::ClassDeclaration(class) => {
            class.id.as_ref().map(|id| id.name.as_str())
        }
        ExportDefaultDeclarationKind::TSInterfaceDeclaration(interface) => {
            Some(interface.id.name.as_str())
        }
        _ => None,
    }
    .unwrap_or(DEFAULT_EXPORT)
}

/// The type name an `export default` declares, if it declares a class or an
/// interface.
pub(crate) fn default_type_name(declaration: &ExportDefaultDeclarationKind<'_>) -> Option<String> {
    matches!(
        declaration,
        ExportDefaultDeclarationKind::ClassDeclaration(_)
            | ExportDefaultDeclarationKind::TSInterfaceDeclaration(_)
    )
    .then(|| default_declaration_name(declaration).to_owned())
}

/// Write every export of a module as an export of its declaration, so a binding
/// lowers the same however the source exports it:
///
/// * `export default function f() {}` declares `f`; an anonymous function, class
///   or expression declares a constant named [`DEFAULT_EXPORT`], which is also
///   the name JavaScript gives the function;
/// * `const f = ..; export { f }`, and `export default f` of it, is
///   `export const f = ..`.
///
/// A declaration with several declarators becomes one for each, which evaluate in
/// the same order.
///
/// A declarator that evaluates something where it stands
/// ([`evaluates_in_place`]) keeps its statement (`const x = f()`, and
/// `const default = f()` for `export default f()`), because it runs there, once,
/// in source order; [`ModuleRecord::exported_bindings`] then makes the binding a
/// module slot (`collect_module_bindings`). Spans are kept.
pub(crate) fn export_declarations<'a>(
    program: &mut Program<'a>,
    record: &ModuleRecord,
    allocator: &'a Allocator,
) {
    let builder = AstBuilder::new(allocator);
    let exported = record.exported_bindings();
    split_declarations(
        program,
        |variable| {
            variable
                .declarations
                .iter()
                .flat_map(|declarator| declarator.id.get_binding_identifiers())
                .any(|binding| exported.contains(binding.name.as_str()))
        },
        allocator,
    );
    for statement in &mut program.body {
        let (span, declaration) = match statement {
            Statement::ExportDeclaration(export)
                if matches!(
                    &export.declaration,
                    Declaration::VariableDeclaration(variable)
                        if !variable.declare
                            && !variable.declarations.iter().all(initializes_its_binding)
                ) =>
            {
                let span = export.span;
                let Declaration::VariableDeclaration(variable) = &mut export.declaration else {
                    continue;
                };
                (
                    span,
                    Declaration::VariableDeclaration(take_variable(variable, allocator)),
                )
            }
            Statement::ExportDefaultDeclaration(export) => {
                // A module binding is declared, and so exported, elsewhere.
                if matches!(
                    export.declaration,
                    ExportDefaultDeclarationKind::Identifier(_)
                ) && !exported.contains(DEFAULT_EXPORT)
                {
                    continue;
                }
                let placeholder = ExportDefaultDeclarationKind::from(Expression::new_null_literal(
                    export.span,
                    &builder,
                ));
                let declaration = std::mem::replace(&mut export.declaration, placeholder);
                (
                    export.span,
                    default_declaration(declaration, export.span, allocator),
                )
            }
            Statement::VariableDeclaration(variable)
                if exports_every_binding(variable, &exported) =>
            {
                (
                    variable.span,
                    Declaration::VariableDeclaration(take_variable(variable, allocator)),
                )
            }
            _ => continue,
        };
        if let Declaration::VariableDeclaration(variable) = declaration {
            *statement = if variable.declarations.iter().any(evaluates_in_place) {
                Statement::VariableDeclaration(variable)
            } else {
                Statement::ExportDeclaration(ArenaBox::new_in(
                    ExportDeclaration::new(
                        span,
                        Declaration::VariableDeclaration(variable),
                        &builder,
                    ),
                    &allocator,
                ))
            };
            continue;
        }
        *statement = Statement::ExportDeclaration(ArenaBox::new_in(
            ExportDeclaration::new(span, declaration, &builder),
            &allocator,
        ));
    }
}

/// `variable`, with an empty declaration left in its place.
fn take_variable<'a>(
    variable: &mut VariableDeclaration<'a>,
    allocator: &'a Allocator,
) -> ArenaBox<'a, VariableDeclaration<'a>> {
    let placeholder = VariableDeclaration::new(
        variable.span,
        variable.kind,
        ArenaVec::new_in(&allocator),
        false,
        &AstBuilder::new(allocator),
    );
    ArenaBox::new_in(std::mem::replace(variable, placeholder), &allocator)
}

/// Whether `declarator` does something where it stands that a module must do
/// there: it runs code, takes a value apart, or leaves the binding `undefined`
/// for a later assignment.
fn evaluates_in_place(declarator: &VariableDeclarator<'_>) -> bool {
    !initializes_its_binding(declarator) || declarator.init.as_ref().is_some_and(runs_code)
}

/// Whether `declarator` gives one name an initializer of its own.
fn initializes_its_binding(declarator: &VariableDeclarator<'_>) -> bool {
    matches!(declarator.id, BindingPattern::BindingIdentifier(_)) && declarator.init.is_some()
}

/// Whether evaluating `expression` can run code of the program: a call, a
/// construction, a wait or a write. What a function or class in it does is done
/// when it is called, not here.
pub(crate) fn runs_code(expression: &Expression<'_>) -> bool {
    let mut found = RunsCode(false);
    oxc::ast_visit::Visit::visit_expression(&mut found, expression);
    found.0
}

/// The visitor behind [`runs_code`]: whether one was found.
struct RunsCode(bool);

impl<'a> oxc::ast_visit::Visit<'a> for RunsCode {
    fn visit_function(&mut self, _: &Function<'a>, _: ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}

    fn visit_class(&mut self, _: &Class<'a>) {}

    fn enter_node(&mut self, kind: AstKind<'a>) {
        self.0 |= matches!(
            kind,
            AstKind::CallExpression(_)
                | AstKind::NewExpression(_)
                | AstKind::TaggedTemplateExpression(_)
                | AstKind::ImportExpression(_)
                | AstKind::AwaitExpression(_)
                | AstKind::AssignmentExpression(_)
                | AstKind::UpdateExpression(_)
        );
    }
}

/// Whether `variable` declares only names that are all `exported`.
///
/// `export` applies to a whole declaration, so a pattern that also binds a
/// private name stays as written.
fn exports_every_binding(variable: &VariableDeclaration<'_>, exported: &IndexSet<String>) -> bool {
    !variable.declare
        && variable.declarations.iter().all(|declarator| {
            declarator
                .id
                .get_binding_identifiers()
                .iter()
                .all(|binding| exported.contains(binding.name.as_str()))
        })
}

/// The declaration `export default declaration` makes.
fn default_declaration<'a>(
    declaration: ExportDefaultDeclarationKind<'a>,
    span: Span,
    allocator: &'a Allocator,
) -> Declaration<'a> {
    let builder = AstBuilder::new(allocator);
    let name = || BindingIdentifier::new(Span::empty(span.start), DEFAULT_EXPORT, &builder);
    match declaration {
        ExportDefaultDeclarationKind::FunctionDeclaration(mut function) => {
            function.id.get_or_insert_with(name);
            Declaration::FunctionDeclaration(function)
        }
        ExportDefaultDeclarationKind::ClassDeclaration(mut class) => {
            class.id.get_or_insert_with(name);
            Declaration::ClassDeclaration(class)
        }
        ExportDefaultDeclarationKind::TSInterfaceDeclaration(interface) => {
            Declaration::TSInterfaceDeclaration(interface)
        }
        expression => {
            let declarator = VariableDeclarator::new(
                span,
                BindingPattern::BindingIdentifier(ArenaBox::new_in(name(), &allocator)),
                None,
                Some(expression.into_expression()),
                false,
                &builder,
            );
            let mut declarators = ArenaVec::new_in(&allocator);
            declarators.push(declarator);
            Declaration::VariableDeclaration(ArenaBox::new_in(
                VariableDeclaration::new(
                    span,
                    VariableDeclarationKind::Const,
                    declarators,
                    false,
                    &builder,
                ),
                &allocator,
            ))
        }
    }
}
