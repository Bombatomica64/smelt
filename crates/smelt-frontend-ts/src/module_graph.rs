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

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use indexmap::{IndexMap, IndexSet};
use oxc::allocator::{Allocator, Box as ArenaBox, Vec as ArenaVec};
use oxc::ast::AstKind;
use oxc::ast::ast::{
    ArrowFunctionExpression, AssignmentTarget, BindingIdentifier, BindingPattern, Class,
    Declaration, ExportDeclaration, ExportDefaultDeclarationKind, Expression, Function,
    IdentifierReference, ImportDeclarationSpecifier, ImportOrExportKind, Program, Statement,
    VariableDeclaration, VariableDeclarationKind, VariableDeclarator,
};
use oxc::ast::builder::AstBuilder;
use oxc::span::{GetSpan, Span};
use oxc::syntax::operator::AssignmentOperator;
use oxc::syntax::scope::ScopeFlags;
use smelt_ts_model::AskedBy;
use smelt_ts_model::model::{TsLocation, TsTypeKind};

use crate::context::{ModuleKey, QualifiedExport};
use crate::declared_types::{
    DeclaredTypes, member_path, module_program_relative, program_relative,
};
use crate::global_declarations::{GlobalTypes, Home};
use crate::lowering::{DeclaredTypeName, js_str_text, module_export_name};
use crate::module_references::ModuleReferences;
use crate::module_shapes::{ModuleShapes, aliased_name, split_declarations};
use crate::recursive_aliases::{RecursiveAliases, TypeDeclaration};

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
    /// What `require` of the module gives: the value of its `export =`, or its
    /// namespace object.
    Required,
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

impl ImportRequest {
    /// What asks for the module.
    const fn by(&self) -> AskedBy {
        match self.name {
            ImportedName::Required => AskedBy::Require,
            ImportedName::Named(_) | ImportedName::Namespace => AskedBy::Import,
        }
    }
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
    /// The functions the module declares at top level.
    functions: HashSet<String>,
    /// Each `var` the module declares at top level.
    vars: HashSet<String>,
    /// The enums the module declares at top level.
    enums: HashSet<String>,
    /// The classes the module declares at top level.
    classes: HashSet<String>,
    /// The constants that name what another name names (`const Alias = Tree`), by
    /// the constant.
    aliases: IndexMap<String, String>,
    /// Where the evaluation of each top-level `let`, `const`, `var`, class and
    /// enum of the module ends, which initializes it, and where the first block
    /// of a value namespace starts, which creates its object.
    initialized_at: HashMap<String, u32>,
    /// Where each top-level class declaration of the module stands: a read of
    /// the class's name inside it reads the class's own binding, which the
    /// class body sees initialized.
    class_spans: HashMap<String, (u32, u32)>,
    /// The binding `export default <name>` copies, which the default export is
    /// a binding of its own of, set once where the statement stands.
    default_copy: Option<String>,
    /// The top-level `let`s and `var`s of the module.
    reassignable: HashSet<String>,
    /// The imports of the module that name a `let` or `var` of another
    /// module, and the globals the program declares, which any module can set,
    /// once every module is recorded
    /// ([`ModuleGraph::copy_changing_default_imports`]).
    changing_names: HashSet<String>,
    /// Whether this is a declaration file with no import or export: its
    /// declarations are globals of the whole program.
    ambient: bool,
    /// The variables and functions it says the global object has, for the whole
    /// program (`declare global { var x }`).
    global_values: HashSet<String>,
    /// Whether the module uses `export =`, whose names are the members of a
    /// value: which names it exports cannot be read off the source text.
    export_assignment: bool,
    /// The namespaces it declares and what their members name.
    shapes: ModuleShapes,
    /// The type aliases and interfaces it declares, at any depth.
    type_declarations: Vec<TypeDeclaration>,
    /// The types it declares, by where they are declared.
    declared_types: DeclaredTypes,
    /// The interfaces its `declare module` blocks add to: the specifier of the
    /// block, and the interface's name.
    interface_additions: Vec<(String, String)>,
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

/// What a module binding holds before its declaration is evaluated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Uninitialized {
    /// Nothing: reading a `let`, `const` or class throws a `ReferenceError`.
    Dead,
    /// `undefined`: a `var`, an `enum` or a `namespace`.
    Undefined,
    /// The function, which is no member of the prototype yet
    /// (`crate::prototype_members`).
    Uninstalled,
}

/// A read that can run before the module of the binding it reads is evaluated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EarlyRead {
    /// The binding the read finds uninitialized.
    pub(crate) binding: QualifiedExport,
    /// The name the read spells the binding with, which is the one the error
    /// names: an import's own name for it.
    pub(crate) spelled: String,
    /// What it finds there.
    pub(crate) finds: Uninitialized,
    /// The member the read takes off the binding, if any.
    pub(crate) member: Option<String>,
}

/// Where a read of a module binding stands: where its first name starts, and the path
/// it spells. What the compiler writes may put several names in one place.
pub(crate) type ReadPlace = (u32, String);

/// The early reads of a crate; see [`ModuleGraph::early_reads`].
#[derive(Debug, Default)]
pub(crate) struct EarlyReads {
    /// The early reads of each module.
    pub(crate) reads: HashMap<ModuleKey, BTreeMap<ReadPlace, EarlyRead>>,
    /// The bindings of each module that some early read finds uninitialized.
    pub(crate) bindings: HashMap<ModuleKey, BTreeSet<String>>,
    /// Each `var` of a module that some early read reads, which finds `undefined`.
    pub(crate) vars: HashMap<ModuleKey, BTreeSet<String>>,
    /// The reads of a namespace member that can run once the namespace
    /// exists but before the member is declared, by module and where the read
    /// starts, with the path read: the namespace object has no such property
    /// yet.
    pub(crate) absent_members: HashMap<ModuleKey, BTreeMap<u32, String>>,
}

impl EarlyReads {
    /// Add the call at `read` of the prototype member whose function is
    /// `declared`, which may not be installed then.
    fn add_uninstalled(
        &mut self,
        reader: &ModuleKey,
        read: &crate::module_references::BindingRead,
        declared: QualifiedExport,
    ) {
        self.bindings
            .entry(declared.module.clone())
            .or_default()
            .insert(declared.name.clone());
        self.reads.entry(reader.clone()).or_default().insert(
            (read.start, read.path.clone()),
            EarlyRead {
                binding: declared,
                spelled: read.path.clone(),
                finds: Uninitialized::Uninstalled,
                member: None,
            },
        );
    }

    /// The early read at `start` whose path begins with `name`, which may have dots.
    pub(crate) fn named<'r>(
        reads: &'r BTreeMap<ReadPlace, EarlyRead>,
        start: u32,
        name: &str,
    ) -> Option<&'r ReadPlace> {
        let here = reads.range((start, String::new())..(start.saturating_add(1), String::new()));
        here.map(|(place, _)| place).find(|(_, path)| {
            (path.strip_prefix(name)).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        })
    }

    /// Add those another order of evaluation makes.
    #[expect(
        clippy::iter_over_hash_type,
        reason = "each entry is added to the one of its own module"
    )]
    pub(crate) fn add(&mut self, other: Self) {
        for (module, reads) in other.reads {
            self.reads.entry(module).or_default().extend(reads);
        }
        for (module, reads) in other.absent_members {
            self.absent_members.entry(module).or_default().extend(reads);
        }
        for (module, names) in other.bindings {
            self.bindings.entry(module).or_default().extend(names);
        }
        for (module, names) in other.vars {
            self.vars.entry(module).or_default().extend(names);
        }
    }
}

/// Whether resolving an export goes on from a constant that is a second name
/// of a class (`export const Alias = Tree`) to the class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Aliases {
    /// To the class: what the name is.
    Follow,
    /// Not: the binding the name reads, which has its own initialization.
    Stop,
}

/// What a dotted name a module spells names.
#[derive(Debug)]
enum ReadTarget {
    /// A binding, and the members read off it, in the order they are read.
    Binding(QualifiedExport, Vec<String>),
    /// A whole namespace object.
    Namespace(ModuleKey),
}

/// What Node says of a module that code asks for and that does not exist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AbsentModule {
    /// What an `import(..)` of it is rejected with; `None` when it finds one.
    pub imported: Option<AbsentError>,
    /// What a `require(..)` of it throws; `None` when it finds one.
    pub required: Option<AbsentError>,
}

/// The error Node gives for a module that does not exist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AbsentError {
    /// The error's `code`.
    pub code: &'static str,
    /// Its message.
    pub message: String,
    /// The module that asked for it, in the `requireStack` of the error of a
    /// `require`.
    pub required_by: Option<String>,
}

/// The module each specifier of one module names, by what asks for it.
type Resolutions = HashMap<(String, AskedBy), ModuleKey>;

/// The module linking facts of a crate; see the module docs.
#[derive(Debug, Default)]
pub struct ModuleGraph {
    /// Each module lowered into the crate.
    modules: HashMap<ModuleKey, ModuleRecord>,
    /// The module each import specifier of a module names, as the manifest
    /// layer resolved it. `None` when no manifest resolved anything: a module
    /// handed directly to the frontend, whose relative specifiers name the
    /// files beside it.
    resolutions: Option<HashMap<ModuleKey, Resolutions>>,
    /// The specifiers a module asks for while it runs that name nothing.
    absent: HashMap<ModuleKey, HashMap<String, AbsentModule>>,
    /// The recursive type aliases among `modules`, found when first asked for
    /// and again after a module with other aliases is recorded.
    recursive_aliases: OnceCell<RecursiveAliases>,
    /// `modules` by the file the checker knows each as, found when first asked
    /// for and again after another module is recorded.
    files: OnceCell<HashMap<String, ModuleKey>>,
    /// The global types among those of `modules`, found when first asked for and
    /// again after a module that declares some is recorded.
    global_types: OnceCell<GlobalTypes>,
    /// The names of those that are declared outside the crate too.
    outside_globals: HashSet<String>,
}

impl ModuleGraph {
    /// Install the manifest layer's resolution of the import specifiers of the
    /// module `importer`: each specifier as written, what asks for its module,
    /// and the module it names then.
    ///
    /// A specifier left out names no module of the crate.
    pub fn resolve_imports<'a>(
        &mut self,
        importer: ModuleKey,
        resolved: impl IntoIterator<Item = (&'a str, AskedBy, ModuleKey)>,
    ) {
        let targets = resolved
            .into_iter()
            .map(|(specifier, by, module)| ((specifier.to_owned(), by), module))
            .collect();
        self.resolutions
            .get_or_insert_default()
            .insert(importer, targets);
    }

    /// Record the specifiers the code of `importer` asks for that name nothing,
    /// with what Node says of each.
    pub fn record_absent(
        &mut self,
        importer: &ModuleKey,
        absent: impl IntoIterator<Item = (String, AbsentModule)>,
    ) {
        self.absent
            .entry(importer.clone())
            .or_default()
            .extend(absent);
    }

    /// What Node says of `specifier` in `importer`, when it names nothing.
    pub(crate) fn absent(&self, importer: &ModuleKey, specifier: &str) -> Option<&AbsentModule> {
        self.absent.get(importer)?.get(specifier)
    }

    /// Resolve an import of `specifier` in `importer` to `module` too.
    pub(crate) fn resolve_also(
        &mut self,
        importer: ModuleKey,
        specifier: String,
        module: ModuleKey,
    ) {
        self.resolutions
            .get_or_insert_default()
            .entry(importer)
            .or_default()
            .insert((specifier, AskedBy::Import), module);
    }

    /// Whether what `module` exports as `name` may be assigned again after its
    /// declaration, or is not known.
    pub(crate) fn may_change(&self, module: &ModuleKey, name: &str) -> bool {
        match self.exported_binding(module, name) {
            Some(ExportTarget::Binding(declared)) => self
                .modules
                .get(&declared.module)
                .is_none_or(|record| record.reassignable.contains(&declared.name)),
            Some(ExportTarget::Namespace(_)) => false,
            None => true,
        }
    }

    /// Whether `module` has no export `name`.
    pub(crate) fn is_missing(&self, module: &ModuleKey, name: &str) -> bool {
        self.resolve_export(module, name) == ExportResolution::Missing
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
        let known = self
            .modules
            .get(&key)
            .map(|recorded| &recorded.type_declarations);
        if known.map_or(!record.type_declarations.is_empty(), |known| {
            *known != record.type_declarations
        }) {
            self.recursive_aliases.take();
        }
        if !self.modules.contains_key(&key) {
            self.files.take();
            self.global_types.take();
        }
        self.modules.insert(key, record);
    }

    /// The module the checker knows as `file`.
    fn module_of_file(&self, file: &str) -> Option<&ModuleKey> {
        let files = self.files.get_or_init(|| {
            self.modules
                .keys()
                .map(|key| (module_program_relative(key), key.clone()))
                .collect()
        });
        files.get(&program_relative(file))
    }

    /// The type of the crate declared at `place`; `None` when the crate declares
    /// none there: a type of the lib or of a package it does not have, or one
    /// declared in a function.
    pub(crate) fn declared_type(&self, place: &TsLocation) -> Option<QualifiedExport> {
        let module = self.module_of_file(&place.file)?;
        let name = self.modules.get(module)?.declared_types.at(place)?;
        match self.global_home(module, name) {
            Some(Home::Declared(home)) => Some(home.clone()),
            Some(Home::Outside) => None,
            None => Some(QualifiedExport {
                module: module.clone(),
                name: name.to_owned(),
            }),
        }
    }

    /// The global types of the crate.
    pub(crate) fn global_types(&self) -> &GlobalTypes {
        self.global_types.get_or_init(|| {
            let mut modules: Vec<_> = self
                .modules
                .iter()
                .filter(|(_, record)| record.declares_globals())
                .collect();
            modules.sort_by_key(|(key, _)| *key);
            GlobalTypes::new(
                modules.into_iter().flat_map(|(key, record)| {
                    record.global_types().map(|(_, public, local)| {
                        let declared = QualifiedExport {
                            module: key.clone(),
                            name: local.to_owned(),
                        };
                        (public, declared)
                    })
                }),
                |name| self.outside_globals.contains(name),
            )
        })
    }

    /// The home of the global type `module` declares by the path `path`; `None`
    /// when that type is no global.
    pub(crate) fn global_home(&self, module: &ModuleKey, path: &str) -> Option<&Home> {
        let public = self.modules.get(module)?.global_name(path)?;
        self.global_types().home(&public)
    }

    /// Whether a module of the crate says the global object has a variable or a
    /// function `name`.
    pub(crate) fn declares_global_value(&self, name: &str) -> bool {
        self.modules
            .values()
            .any(|record| record.global_values.contains(name))
    }

    /// Whether `module` declares types for the whole program.
    pub(crate) fn declares_globals(&self, module: &ModuleKey) -> bool {
        self.modules
            .get(module)
            .is_some_and(ModuleRecord::declares_globals)
    }

    /// Ask the checker which global types of `modules`, each with the path the
    /// checker knows it by, are declared outside the crate too: a type is of its
    /// first declaration, and those of the lib and of packages come first.
    pub(crate) fn settle_globals<'m>(
        &mut self,
        facts: &smelt_ts_model::TsTypeFacts,
        modules: impl Iterator<Item = (&'m ModuleKey, &'m str)>,
    ) {
        let mut outside = HashSet::new();
        for (key, path) in modules {
            let Some(record) = self.modules.get(key) else {
                continue;
            };
            for (start, public, _) in record.global_types() {
                let name = public.rsplit('.').next().unwrap_or_default();
                let end = u32::try_from(name.len()).map_or(start, |length| start + length);
                let declared = match facts.type_at(path, start, end).map(|ty| &ty.kind) {
                    Some(TsTypeKind::Named { symbol, .. }) => symbol.declaration.as_ref(),
                    // The lib's own `Array`.
                    Some(TsTypeKind::Array { .. }) => {
                        outside.insert(public);
                        continue;
                    }
                    _ => continue,
                };
                if declared.is_some_and(|place| self.module_of_file(&place.file).is_none()) {
                    outside.insert(public);
                }
            }
        }
        self.outside_globals = outside;
        self.global_types.take();
    }

    /// The interfaces of other modules the `declare module` blocks and the global
    /// interfaces of `module` add to, by the module that declares each and where
    /// its name stands there.
    pub(crate) fn interfaces_added_to(&self, module: &ModuleKey) -> Vec<(ModuleKey, u32)> {
        let Some(record) = self.modules.get(module) else {
            return Vec::new();
        };
        let globals = record.global_types().filter_map(|(_, _, local)| {
            match self.global_home(module, local)? {
                Home::Declared(home) if home.module != *module => Some(home.clone()),
                _ => None,
            }
        });
        record
            .interface_additions
            .iter()
            .filter_map(
                |(specifier, name)| match self.resolve_import(module, specifier, name)? {
                    ExportResolution::Found(ExportTarget::Binding(declared)) => Some(declared),
                    _ => None,
                },
            )
            .chain(globals)
            .filter_map(|declared| {
                let target = self.modules.get(&declared.module)?;
                let start = target.declared_types.place_of(&declared.name)?;
                Some((declared.module, start))
            })
            .collect()
    }

    /// The recursive type aliases of the crate.
    pub(crate) fn recursive_aliases(&self) -> &RecursiveAliases {
        self.recursive_aliases.get_or_init(|| {
            RecursiveAliases::find(
                self.modules
                    .iter()
                    .map(|(key, record)| (key, record.type_declarations.as_slice())),
                |module, path| {
                    let declared =
                        self.imported_declaration(module, path).or_else(|| {
                            match self.global_types().home(path)? {
                                Home::Declared(home) => Some(home.clone()),
                                Home::Outside => None,
                            }
                        })?;
                    Some((declared.module, declared.name))
                },
            )
        })
    }

    /// Whether the module `key` is recorded.
    pub(crate) fn contains(&self, key: &ModuleKey) -> bool {
        self.modules.contains_key(key)
    }

    /// Make each `export default x` of an imported `let` or `var` a binding of
    /// its own, as one of the module's own `let` or `var` is
    /// ([`ModuleRecord::collect`]): it exports the value `x` holds when the
    /// statement runs, which a later assignment to `x` does not change. Runs
    /// once every module is recorded.
    pub(crate) fn copy_changing_default_imports(&mut self) {
        let globals = self
            .modules
            .values()
            .flat_map(|record| &record.global_values)
            .collect::<HashSet<_>>();
        let changing = self
            .modules
            .iter()
            .map(|(key, record)| {
                let names = record
                    .imports
                    .iter()
                    .filter(|(_, import)| {
                        matches!(
                            self.resolve_request(key, import, Aliases::Follow, &mut HashSet::new()),
                            ExportResolution::Found(ExportTarget::Binding(declared))
                                if self.modules.get(&declared.module).is_some_and(|declaring| {
                                    declaring.reassignable.contains(&declared.name)
                                })
                        )
                    })
                    .map(|(local, _)| local)
                    .chain(
                        globals
                            .iter()
                            .copied()
                            .filter(|name| !record.imports.contains_key(*name)),
                    )
                    .cloned()
                    .collect::<HashSet<_>>();
                (key.clone(), names)
            })
            .filter(|(_, names)| !names.is_empty())
            .collect::<Vec<_>>();
        for (key, names) in changing {
            if let Some(record) = self.modules.get_mut(&key) {
                record.changing_names = names;
                if record
                    .default_copy
                    .as_ref()
                    .is_some_and(|local| record.changing_names.contains(local))
                {
                    record.copy_default();
                }
            }
        }
    }

    /// The record of the module `key`.
    pub(crate) fn module(&self, key: &ModuleKey) -> Option<&ModuleRecord> {
        self.modules.get(key)
    }

    /// The crate module `specifier` names in `importer` when `by` asks for it.
    pub(crate) fn resolve_specifier(
        &self,
        importer: &ModuleKey,
        specifier: &str,
        by: AskedBy,
    ) -> Option<ModuleKey> {
        let Some(resolutions) = &self.resolutions else {
            return importer
                .relative_candidates(specifier)
                .into_iter()
                .find(|key| self.contains(key));
        };
        resolutions
            .get(importer)?
            .get(&(specifier.to_owned(), by))
            .filter(|key| self.contains(key))
            .cloned()
    }

    /// Whether what `module` binds by an import to `local` is of a module of the
    /// crate.
    pub(crate) fn imports_from_crate(&self, module: &ModuleKey, local: &str) -> bool {
        self.modules
            .get(module)
            .and_then(|record| record.imports.get(local))
            .is_some_and(|import| {
                self.resolve_specifier(module, &import.specifier, import.by())
                    .is_some()
            })
    }

    /// What `importer` gets when it imports `name` from `specifier`; `None`
    /// when `specifier` names no module of the crate.
    pub(crate) fn resolve_import(
        &self,
        importer: &ModuleKey,
        specifier: &str,
        name: &str,
    ) -> Option<ExportResolution> {
        let module = self.resolve_specifier(importer, specifier, AskedBy::Import)?;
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
        Some(self.resolve_request(module, import, Aliases::Follow, &mut HashSet::new()))
    }

    /// The binding (not the class an alias of one names) or module that `module` imports
    /// as `local`, a value or a type.
    pub(crate) fn imported(&self, module: &ModuleKey, local: &str) -> Option<ExportTarget> {
        let import = self.modules.get(module)?.imports.get(local)?;
        match self.resolve_request(module, import, Aliases::Stop, &mut HashSet::new()) {
            ExportResolution::Found(target) => Some(target),
            _ => None,
        }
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
                // A namespace that holds only types is no value, so the graph
                // has no module for it: its types go by their path.
                (ExportTarget::Binding(declared), Some(member)) => {
                    let record = self.modules.get(&declared.module)?;
                    if !record.shapes.namespaces.contains_key(&declared.name) {
                        let name = segments
                            .fold(member_path(&declared.name, member), |outer, segment| {
                                member_path(&outer, segment)
                            });
                        return record
                            .declared_types
                            .declares(&name)
                            .then(|| QualifiedExport {
                                module: declared.module.clone(),
                                name,
                            });
                    }
                    // A class or function that a namespace of the same name
                    // adds to.
                    resolution =
                        self.resolve_export(&declared.module.namespace(&declared.name), member);
                }
                (ExportTarget::Namespace(_), None) => return None,
            }
        }
    }

    /// The value imports of `module`: each local name, with the binding it
    /// reads (not the class an alias of one names) or the namespace it is.
    /// An import the crate does not resolve is left out.
    pub(crate) fn value_imports(&self, module: &ModuleKey) -> Vec<(String, ExportTarget)> {
        let Some(record) = self.modules.get(module) else {
            return Vec::new();
        };
        record
            .imports
            .iter()
            .filter(|(local, _)| !record.type_only_imports.contains(*local))
            .filter_map(|(local, import)| {
                match self.resolve_request(module, import, Aliases::Stop, &mut HashSet::new()) {
                    ExportResolution::Found(target) => Some((local.clone(), target)),
                    _ => None,
                }
            })
            .collect()
    }

    /// The binding (not the class an alias of one names) or namespace that
    /// `module` exports as `name`, when exactly one.
    pub(crate) fn exported_binding(&self, module: &ModuleKey, name: &str) -> Option<ExportTarget> {
        match self.resolve_export_in(module, name, Aliases::Stop, &mut HashSet::new()) {
            ExportResolution::Found(target) => Some(target),
            _ => None,
        }
    }

    /// Whether `module` imports something under the local name `name`.
    pub(crate) fn imports_name(&self, module: &ModuleKey, name: &str) -> bool {
        self.modules
            .get(module)
            .is_some_and(|record| record.imports.contains_key(name))
    }

    /// Whether the default export of `module` is a binding of its own that
    /// holds a copy of `name` ([`ModuleRecord::copy_default`]).
    pub(crate) fn default_copies(&self, module: &ModuleKey, name: &str) -> bool {
        self.modules.get(module).is_some_and(|record| {
            record.default_copy.as_deref() == Some(name)
                && record.exports.get(DEFAULT_EXPORT)
                    == Some(&ExportEntry::Local(DEFAULT_EXPORT.to_owned()))
        })
    }

    /// What the module `module` exports as `name`; see the module docs.
    pub(crate) fn resolve_export(&self, module: &ModuleKey, name: &str) -> ExportResolution {
        self.resolve_export_in(module, name, Aliases::Follow, &mut HashSet::new())
    }

    /// [`Self::resolve_export`], with the requests already made on the way
    /// here: asking one again means the chain is circular, or that another
    /// `export *` already followed it.
    fn resolve_export_in(
        &self,
        module: &ModuleKey,
        name: &str,
        aliases: Aliases,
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
                if aliases == Aliases::Stop
                    && name == DEFAULT_EXPORT
                    && record.default_copy.as_ref() == Some(local)
                {
                    // `export default f` reads as `f`, but the binding is
                    // initialized where the statement stands.
                    return ExportResolution::Found(ExportTarget::Binding(QualifiedExport {
                        module: module.clone(),
                        name: DEFAULT_EXPORT.to_owned(),
                    }));
                }
                if let Some(import) = record.imports.get(local) {
                    return self.resolve_request(module, import, aliases, asked);
                }
                let class = match aliases {
                    Aliases::Follow => self.aliased_class(module, local, asked),
                    Aliases::Stop => None,
                };
                return ExportResolution::Found(
                    class.unwrap_or_else(|| record.own_target(module, local)),
                );
            }
            Some(ExportEntry::Member(target)) => return ExportResolution::Found(target.clone()),
            Some(ExportEntry::From(import)) => {
                return self.resolve_request(module, import, aliases, asked);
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
            let Some(target) = self.resolve_specifier(module, specifier, AskedBy::Import) else {
                if found == ExportResolution::Missing {
                    found = ExportResolution::OutsideCrate;
                }
                continue;
            };
            match self.resolve_export_in(&target, name, aliases, asked) {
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
    fn aliased_class(
        &self,
        module: &ModuleKey,
        local: &str,
        asked: &mut HashSet<QualifiedExport>,
    ) -> Option<ExportTarget> {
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
            Some(import) => match self.resolve_request(module, import, Aliases::Follow, asked) {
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
        aliases: Aliases,
        asked: &mut HashSet<QualifiedExport>,
    ) -> ExportResolution {
        let Some(target) = self.resolve_specifier(module, &import.specifier, import.by()) else {
            return ExportResolution::OutsideCrate;
        };
        match &import.name {
            ImportedName::Named(name) => self.resolve_export_in(&target, name, aliases, asked),
            ImportedName::Required if self.is_value(&target) => {
                self.resolve_export_in(&target, DEFAULT_EXPORT, aliases, asked)
            }
            ImportedName::Namespace | ImportedName::Required => {
                ExportResolution::Found(ExportTarget::Namespace(target))
            }
        }
    }

    /// Whether what `module` requires by `specifier` is one value, which an
    /// `import` declaration gives as the default export: the value of an
    /// `export =`, or a module of Node's.
    pub(crate) fn requires_value(&self, module: &ModuleKey, specifier: &str) -> bool {
        self.resolve_specifier(module, specifier, AskedBy::Require)
            .is_none_or(|target| self.is_value(&target))
    }

    /// Whether the namespace object that `module` binds to `local` has the
    /// property `__esModule`, which `require` adds for a module with a default
    /// export.
    pub(crate) fn has_es_module_mark(&self, module: &ModuleKey, local: &str) -> bool {
        self.modules
            .get(module)
            .and_then(|record| record.imports.get(local))
            .filter(|import| import.name == ImportedName::Required)
            .and_then(|import| self.resolve_specifier(module, &import.specifier, import.by()))
            .is_some_and(|target| self.has_default(&target))
    }

    /// Whether `module` has a default export.
    pub(crate) fn has_default(&self, module: &ModuleKey) -> bool {
        self.modules
            .get(module)
            .is_some_and(|record| record.exports.contains_key(DEFAULT_EXPORT))
    }

    /// Whether `module` is the value of its `export =`.
    fn is_value(&self, module: &ModuleKey) -> bool {
        self.modules
            .get(module)
            .is_some_and(|record| record.shapes.is_value)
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
    ///
    /// A module declared early types its declarations from its own imports
    /// (`export let o = util.make()`), so what it imports from a module that
    /// lowers after its first importer is declared early too, before it.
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
            for declared in self.imported_declarations(importer) {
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
        }
        let mut pending = early
            .iter()
            .map(|(at, declarations)| (*at, declarations.first_importer))
            .collect::<Vec<_>>();
        while let Some((index, first_importer)) = pending.pop() {
            let Some(importer) = order.get(index) else {
                continue;
            };
            for declared in self.imported_declarations(importer) {
                let Some(&at) = position.get(&declared.module) else {
                    continue;
                };
                if at <= first_importer || at == index {
                    continue;
                }
                let declarations = early.entry(at).or_insert_with(|| EarlyDeclarations {
                    names: BTreeSet::new(),
                    first_importer,
                });
                let sooner = first_importer < declarations.first_importer;
                declarations.first_importer = declarations.first_importer.min(first_importer);
                if declarations.names.insert(declared.name) || sooner {
                    pending.push((at, declarations.first_importer));
                }
            }
        }
        early
    }

    /// The `early` modules of `order`, one after those it imports from, which a
    /// declaration of it may need (`class Tree extends make(3)`).
    pub(crate) fn imported_first(
        &self,
        mut early: BTreeMap<usize, EarlyDeclarations>,
        order: &[ModuleKey],
    ) -> Vec<(usize, EarlyDeclarations)> {
        let mut sorted = Vec::new();
        let mut open = early.keys().rev().copied().collect::<Vec<_>>();
        let mut entered = HashSet::new();
        while let Some(&index) = open.last() {
            if let Some(importer) = order.get(index).filter(|_| entered.insert(index)) {
                let imported = self.imported_declarations(importer);
                open.extend(early.keys().rev().copied().filter(|at| {
                    !entered.contains(at)
                        && imported
                            .iter()
                            .any(|one| order.get(*at) == Some(&one.module))
                }));
                continue;
            }
            open.pop();
            sorted.extend(early.remove_entry(&index));
        }
        sorted
    }

    /// The declarations `importer` imports as values, with every member of a
    /// namespace it imports.
    fn imported_declarations(&self, importer: &ModuleKey) -> Vec<QualifiedExport> {
        let Some(record) = self.modules.get(importer) else {
            return Vec::new();
        };
        let mut targets = record
            .imports
            .iter()
            .filter(|(local, _)| !record.type_only_imports.contains(*local))
            .filter_map(|(_, import)| {
                match self.resolve_request(importer, import, Aliases::Follow, &mut HashSet::new()) {
                    ExportResolution::Found(target) => Some(target),
                    _ => None,
                }
            })
            .collect::<Vec<_>>();
        let mut namespaces = HashSet::new();
        let mut declared = Vec::new();
        while let Some(target) = targets.pop() {
            match target {
                ExportTarget::Binding(binding) => {
                    let added = binding.module.namespace(&binding.name);
                    if namespaces.insert(added.clone()) {
                        targets.extend(
                            self.namespace_exports(&added)
                                .into_iter()
                                .map(|(_, member)| member),
                        );
                    }
                    declared.push(binding);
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
        declared
    }

    /// The reads that can run while an earlier module of `order` is evaluated
    /// and so find a binding of a later one uninitialized, given the references
    /// of every module.
    ///
    /// Follows each module's evaluation, in order, through the functions and
    /// classes it can reach. Reaching is naming: whether a function that is
    /// named is called is not asked, so a read reported here may still always
    /// run in time, and a read not reported cannot run early.
    pub(crate) fn early_reads(
        &self,
        order: &[ModuleKey],
        references: &HashMap<ModuleKey, ModuleReferences>,
    ) -> EarlyReads {
        let position = order
            .iter()
            .enumerate()
            .map(|(index, module)| (module, index))
            .collect::<HashMap<_, _>>();
        let mut found = EarlyReads::default();
        // Each declaration followed, with the earliest moment it was reached at:
        // a module's place in `order` and the place in its source of the
        // top-level read that reached it. What is reached earlier finds at least
        // as much uninitialized, so it is followed again only from an earlier
        // moment.
        // Reaching is naming: a function named anywhere the evaluation
        // reaches (called, passed, stored, returned) may be called from that
        // moment on, so what it reads is read from that moment on.
        let mut followed = HashMap::<QualifiedExport, (usize, u32)>::new();
        for (index, module) in order.iter().enumerate() {
            let Some(own) = references.get(module) else {
                continue;
            };
            let mut pending = own
                .evaluation
                .iter()
                .map(|read| (module.clone(), read, read.start))
                .collect::<Vec<_>>();
            while let Some((reader, read, origin)) = pending.pop() {
                let Some(target) = self.read_target(&reader, &read.path) else {
                    continue;
                };
                let reached: Vec<QualifiedExport> = match target {
                    ReadTarget::Binding(declared, members) => {
                        let is_member =
                            crate::prototype_members::is_member_function(&declared.name);
                        // A later module is not evaluated yet, and the module
                        // being evaluated has not reached what it declares after
                        // the statement making the read.
                        let is_later = (is_member && !self.installs_always(&declared)
                            || position
                            .get(&declared.module)
                            .is_some_and(|declaring| *declaring > index)
                            || (declared.module == *module
                                && self.modules.get(module).is_some_and(|record| {
                                    record.initializes_after(&declared.name, origin)
                                })))
                            // A class's body reads its own binding.
                            && !(reader == declared.module
                                && self.modules.get(&reader).is_some_and(|record| {
                                    record.inside_class(&declared.name, read.start)
                                }));
                        // Code gets the namespace of a module it asks for once
                        // the module is evaluated, unless an import hands it
                        // out before.
                        if is_later
                            && crate::loaded_modules::is_loaded_namespace(&read.path)
                            && !self.takes_namespace(&declared.module)
                        {
                            continue;
                        }
                        if !is_later
                            && declared.module == *module
                            && self.modules.get(module).is_some_and(|record| {
                                record.member_declared_after(&declared.name, origin)
                                    && !record.inside_class(&declared.name, read.start)
                            })
                        {
                            found
                                .absent_members
                                .entry(reader.clone())
                                .or_default()
                                .insert(read.start, read.path.clone());
                        }
                        if is_later && self.is_var(&declared) {
                            // Reading a member off it throws a TypeError until
                            // its declaration runs, which the marker tells.
                            let member = members.first().cloned();
                            if member.is_some() {
                                found
                                    .bindings
                                    .entry(declared.module.clone())
                                    .or_default()
                                    .insert(declared.name.clone());
                            }
                            found.reads.entry(reader).or_default().insert(
                                (read.start, read.path.clone()),
                                EarlyRead {
                                    binding: declared.clone(),
                                    spelled: read.path.clone(),
                                    finds: Uninitialized::Undefined,
                                    member,
                                },
                            );
                            found
                                .vars
                                .entry(declared.module)
                                .or_default()
                                .insert(declared.name);
                            continue;
                        }
                        if is_later
                            && let Some(mut early) =
                                self.uninitialized(&declared, &members, &read.path)
                        {
                            // What `require` gives is not there either.
                            let first = read.path.split('.').next().unwrap_or_default();
                            if self.modules.get(&reader).is_some_and(|record| {
                                record
                                    .imports
                                    .get(first)
                                    .is_some_and(|import| import.name == ImportedName::Required)
                            }) {
                                first.clone_into(&mut early.spelled);
                            }
                            found
                                .bindings
                                .entry(early.binding.module.clone())
                                .or_default()
                                .insert(early.binding.name.clone());
                            found
                                .reads
                                .entry(reader)
                                .or_default()
                                .insert((read.start, read.path.clone()), early);
                            continue;
                        }
                        if is_member && is_later {
                            found.add_uninstalled(&reader, read, declared.clone());
                        }
                        let copied = self.copied_binding(&declared);
                        std::iter::once(declared).chain(copied).collect()
                    }
                    ReadTarget::Namespace(namespace) => {
                        // The module's own namespace is `undefined` until its
                        // first block runs (`typeof Late` before `namespace
                        // Late { .. }`).
                        if reader == *module
                            && namespace == module.namespace(&read.path)
                            && self.modules.get(module).is_some_and(|record| {
                                record.namespace_declared_after(&read.path, origin)
                            })
                        {
                            found
                                .absent_members
                                .entry(reader)
                                .or_default()
                                .insert(read.start, read.path.clone());
                        }
                        self.namespace_exports(&namespace)
                            .into_iter()
                            .filter_map(|(_, export)| match export {
                                ExportTarget::Binding(declared) => Some(declared),
                                ExportTarget::Namespace(_) => None,
                            })
                            .collect()
                    }
                };
                for declared in reached {
                    let reads = references
                        .get(&declared.module)
                        .and_then(|declaring| declaring.deferred.get(&declared.name));
                    let moment = (index, origin);
                    if followed
                        .get(&declared)
                        .is_none_or(|earliest| moment < *earliest)
                        && let Some(reads) = reads
                    {
                        followed.insert(declared.clone(), moment);
                        pending.extend(
                            reads
                                .iter()
                                .map(|next| (declared.module.clone(), next, origin)),
                        );
                    }
                }
            }
        }
        found
    }

    /// Whether evaluating the module of `declared`, the function of a prototype
    /// member, always installs it.
    fn installs_always(&self, declared: &QualifiedExport) -> bool {
        self.modules
            .get(&declared.module)
            .is_some_and(|record| record.initialized_at.contains_key(&declared.name))
    }

    /// The calls of prototype members in a module that can run where nothing
    /// evaluates the module that installs them, given the modules each run of the
    /// program evaluates and those that code asks for while it runs.
    pub(crate) fn uninstalled_reads(
        &self,
        runs: &[HashSet<ModuleKey>],
        loaded: &HashSet<ModuleKey>,
        references: &HashMap<ModuleKey, ModuleReferences>,
    ) -> EarlyReads {
        let mut found = EarlyReads::default();
        #[expect(
            clippy::iter_over_hash_type,
            reason = "each read is recorded under the module it is in"
        )]
        for (reader, own) in references {
            let mut evaluating = runs.iter().filter(|run| run.contains(reader)).peekable();
            let unknown = loaded.contains(reader) || evaluating.peek().is_none();
            let evaluating: Vec<_> = evaluating.collect();
            for read in own.all_reads() {
                if !crate::prototype_members::is_member_function(&read.path) {
                    continue;
                }
                let Some(ReadTarget::Binding(declared, _)) = self.read_target(reader, &read.path)
                else {
                    continue;
                };
                // Code can catch that a module it asked for failed before the
                // assignment, and call what the module handed out until then.
                let always = !unknown
                    && self.installs_always(&declared)
                    && evaluating.iter().all(|run| run.contains(&declared.module));
                if !always {
                    found.add_uninstalled(reader, read, declared);
                }
            }
        }
        found
    }

    /// The bindings whose value some code can change, so every reader has to
    /// see the one value the declaration makes: an object written through
    /// (`list.push(1)`, `config.port = 80`) by any module, under any import,
    /// namespace or re-export, and one read as a whole value anywhere, which
    /// hands it to code that may write through it (`bump(config)`).
    ///
    /// Only the other bindings can be folded into their readers unobserved.
    pub(crate) fn changing_bindings(
        &self,
        references: &HashMap<ModuleKey, ModuleReferences>,
    ) -> HashSet<QualifiedExport> {
        let mut changing = HashSet::new();
        #[expect(
            clippy::iter_over_hash_type,
            reason = "the bindings are collected into a set"
        )]
        for (module, own) in references {
            let written = own.writes.iter().map(|write| (write, true));
            let read = own.all_reads().map(|read| (read, false));
            for (access, is_write) in written.chain(read) {
                match self.read_target(module, &access.path) {
                    Some(ReadTarget::Binding(declared, members))
                        if is_write || (members.is_empty() && access.hands_out) =>
                    {
                        changing.insert(declared);
                    }
                    // A namespace object handed out reaches every binding it
                    // exports.
                    Some(ReadTarget::Namespace(namespace)) if access.hands_out => {
                        changing.extend(self.namespace_exports(&namespace).into_iter().filter_map(
                            |(_, export)| match export {
                                ExportTarget::Binding(declared) => Some(declared),
                                ExportTarget::Namespace(_) => None,
                            },
                        ));
                    }
                    _ => {}
                }
            }
        }
        changing
    }

    /// The binding the dotted name `path` names in `module`, read as a whole.
    pub(crate) fn binding_named(&self, module: &ModuleKey, path: &str) -> Option<QualifiedExport> {
        match self.read_target(module, path)? {
            ReadTarget::Binding(declared, members) if members.is_empty() => Some(declared),
            _ => None,
        }
    }

    /// The binding `declared` holds the value of, read where `declared` is: the
    /// class a second name of a class names, and what `export default <name>`
    /// copies.
    fn copied_binding(&self, declared: &QualifiedExport) -> Option<QualifiedExport> {
        let record = self.modules.get(&declared.module)?;
        let target = match record.default_copy.as_ref() {
            Some(local)
                if declared.name == DEFAULT_EXPORT
                    && record.exports.get(DEFAULT_EXPORT)
                        == Some(&ExportEntry::Local(local.clone())) =>
            {
                match record.imports.get(local) {
                    Some(import) => match self.resolve_request(
                        &declared.module,
                        import,
                        Aliases::Follow,
                        &mut HashSet::new(),
                    ) {
                        ExportResolution::Found(target) => target,
                        _ => return None,
                    },
                    None => record.own_target(&declared.module, local),
                }
            }
            _ => self.aliased_class(&declared.module, &declared.name, &mut HashSet::new())?,
        };
        match target {
            ExportTarget::Binding(copied) => Some(copied),
            ExportTarget::Namespace(_) => None,
        }
    }

    /// Whether the dotted name `path` that `module` spells names a namespace
    /// object: a module namespace or a value namespace.
    pub(crate) fn names_namespace(&self, module: &ModuleKey, path: &str) -> bool {
        matches!(
            self.read_target(module, path),
            Some(ReadTarget::Namespace(_))
        )
    }

    /// Whether a module binds the namespace object of `module` by an import, a
    /// `require` or an `export * as`: it has the object as soon as it is
    /// linked, whether or not `module` is evaluated.
    pub(crate) fn takes_namespace(&self, module: &ModuleKey) -> bool {
        self.modules.iter().any(|(taker, record)| {
            let imports = record
                .imports
                .iter()
                .filter(|(local, _)| !record.type_only_imports.contains(*local))
                .map(|(_, request)| request);
            let exports = record.exports.values().filter_map(|export| match export {
                ExportEntry::From(request) => Some(request),
                ExportEntry::Local(_) | ExportEntry::Member(_) => None,
            });
            imports.chain(exports).any(|request| {
                !matches!(request.name, ImportedName::Named(_))
                    && !crate::loaded_modules::is_loaded_namespace(&request.specifier)
                    && (self.resolve_specifier(taker, &request.specifier, request.by())).as_ref()
                        == Some(module)
            })
        })
    }

    /// The module whose namespace object the name `local` of `module` is.
    pub(crate) fn namespace_named(&self, module: &ModuleKey, local: &str) -> Option<ModuleKey> {
        match self.read_target(module, local)? {
            ReadTarget::Namespace(namespace) => Some(namespace),
            ReadTarget::Binding(..) => None,
        }
    }

    /// What the dotted name `path` names in `module`.
    fn read_target(&self, module: &ModuleKey, path: &str) -> Option<ReadTarget> {
        let record = self.modules.get(module)?;
        let mut segments = path.split('.');
        let first = segments.next()?;
        let mut target = if let Some(import) = record
            .imports
            .get(first)
            .filter(|_| !record.is_namespace(first))
        {
            // The binding the module reads, which may be a second name of a
            // class: a read of it before its declaration throws even when the
            // class exists.
            match self.resolve_request(module, import, Aliases::Stop, &mut HashSet::new()) {
                ExportResolution::Found(target) => target,
                _ => return None,
            }
        } else {
            record.own_target(module, first)
        };
        loop {
            match (target, segments.next()) {
                (ExportTarget::Namespace(namespace), None) => {
                    return Some(ReadTarget::Namespace(namespace));
                }
                (ExportTarget::Namespace(namespace), Some(member)) => {
                    let ExportResolution::Found(found) = self.resolve_export(&namespace, member)
                    else {
                        return None;
                    };
                    target = found;
                }
                (ExportTarget::Binding(declared), None) => {
                    return Some(ReadTarget::Binding(declared, Vec::new()));
                }
                (ExportTarget::Binding(declared), Some(member)) => {
                    let added = declared.module.namespace(&declared.name);
                    if let ExportResolution::Found(found) = self.resolve_export(&added, member) {
                        target = found;
                    } else {
                        let members = std::iter::once(member)
                            .chain(segments)
                            .map(str::to_owned)
                            .collect();
                        return Some(ReadTarget::Binding(declared, members));
                    }
                }
            }
        }
    }

    /// The bindings some module assigns that another module declares: members
    /// of a namespace (`area.scale = 3` from an importer of `area`), which a
    /// module reaches as properties of the namespace object, while an imported
    /// binding itself is read-only. The declaring module keeps such a binding
    /// in one slot, which the assignment writes and every reader reads.
    pub(crate) fn assigned_elsewhere(
        &self,
        references: &HashMap<ModuleKey, ModuleReferences>,
    ) -> HashSet<QualifiedExport> {
        let mut assigned = HashSet::new();
        #[expect(
            clippy::iter_over_hash_type,
            reason = "the bindings are collected into a set"
        )]
        for (module, own) in references {
            for write in &own.assigned {
                if let Some(ReadTarget::Binding(declared, members)) =
                    self.read_target(module, &write.path)
                    && members.is_empty()
                    && declared.module != *module
                {
                    assigned.insert(declared);
                }
            }
        }
        assigned
    }

    /// Whether `declared` is a `var`.
    fn is_var(&self, declared: &QualifiedExport) -> bool {
        self.modules
            .get(&declared.module)
            .is_some_and(|record| record.vars.contains(&declared.name))
    }

    /// The early read that reading `members` off `declared` makes, by `path`, before the
    /// module of `declared` is evaluated; `None` for a function, which exists
    /// before any evaluation.
    ///
    /// A member of a namespace finds the namespace `undefined`, and one of a
    /// class finds no class.
    fn uninitialized(
        &self,
        declared: &QualifiedExport,
        members: &[String],
        path: &str,
    ) -> Option<EarlyRead> {
        let record = self.modules.get(&declared.module)?;
        let ends = declared
            .name
            .match_indices('.')
            .map(|(at, _)| at)
            .chain([declared.name.len()]);
        for end in ends {
            let (name, rest) = declared.name.split_at_checked(end)?;
            let finds = if record.functions.contains(name) {
                continue;
            } else if record.enums.contains(name) || record.is_namespace(name) {
                Uninitialized::Undefined
            } else {
                Uninitialized::Dead
            };
            let next = rest
                .strip_prefix('.')
                .and_then(|rest| rest.split('.').next());
            // The rest of the path is what is read off the binding.
            let read_off = rest.matches('.').count() + members.len();
            let spelled = path.rsplit('.').nth(read_off).unwrap_or(name);
            return Some(EarlyRead {
                spelled: spelled.to_owned(),
                binding: QualifiedExport {
                    module: declared.module.clone(),
                    name: name.to_owned(),
                },
                finds,
                member: next.map(str::to_owned).or_else(|| members.first().cloned()),
            });
        }
        None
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
            if let Some(target) = self.resolve_specifier(module, specifier, AskedBy::Import) {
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
            record.collect_initialization(statement);
        }
        record.ambient = declaration_file && !module_syntax;
        record.global_values = record.declared_global_values(program, &shapes);
        declared.retain(|name| !shapes.globals.values().any(|global| global == name));
        record.collect_shapes(shapes, &mut declared);
        record.type_declarations = TypeDeclaration::collect(program);
        record.declared_types = DeclaredTypes::collect(program);
        // `export default process` names no binding of the module, and
        // `export default count` of a `let` or `var` names one that can change
        // after: each exports the value, as any other expression does. A list,
        // `export { count as default }`, exports the variable.
        if record.default_copy.as_ref().is_some_and(|local| {
            (!declared.contains(local) || record.reassignable.contains(local))
                && !record.imports.contains_key(local)
        }) {
            record.copy_default();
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

    /// The variables and functions `program` declares for the whole program, of
    /// which `shapes` says what stood in a `declare global` block.
    fn declared_global_values(
        &self,
        program: &Program<'_>,
        shapes: &ModuleShapes,
    ) -> HashSet<String> {
        let mut declared = Vec::new();
        for statement in &program.body {
            match statement {
                Statement::VariableDeclaration(variable) if variable.declare || self.ambient => {
                    for declarator in &variable.declarations {
                        declared.extend(
                            (declarator.id.get_binding_identifiers().iter())
                                .map(|binding| binding.name.as_str()),
                        );
                    }
                }
                Statement::FunctionDeclaration(function) if function.declare || self.ambient => {
                    declared.extend(function.id.iter().map(|id| id.name.as_str()));
                }
                _ => {}
            }
        }
        if self.ambient {
            return declared.into_iter().map(str::to_owned).collect();
        }
        shapes
            .globals
            .iter()
            .filter(|(_, local)| declared.contains(&local.as_str()))
            .map(|(public, _)| public.clone())
            .collect()
    }

    /// Take what the whole graph decided about this module
    /// ([`ModuleGraph::copy_changing_default_imports`]) from its `recorded`
    /// record.
    pub(crate) fn adopt_graph_facts(&mut self, recorded: &Self) {
        self.changing_names.clone_from(&recorded.changing_names);
        if recorded.exports.get(DEFAULT_EXPORT)
            == Some(&ExportEntry::Local(DEFAULT_EXPORT.to_owned()))
        {
            self.copy_default();
        }
    }

    /// Whether evaluating `expression` reads a `let` or `var`, the module's
    /// own or an imported one, or a declared global.
    fn reads_changing(&self, expression: &Expression<'_>) -> bool {
        reads_any(expression, &self.reassignable) || reads_any(expression, &self.changing_names)
    }

    /// Make `export default x` a binding of its own, a copy of `x`.
    pub(crate) fn copy_default(&mut self) {
        if let Some(ExportEntry::Local(local)) = self.exports.get_mut(DEFAULT_EXPORT)
            && self.default_copy.as_ref() == Some(local)
        {
            DEFAULT_EXPORT.clone_into(local);
        }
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
                // The namespace object exists from its first block on (its
                // statements now stand in the module body); before, the
                // binding is an `undefined` `var`. A class, function or enum
                // of the same name is the binding instead.
                if !namespace.merged
                    && let Some(start) = namespace.start
                {
                    self.initialized_at.entry(path.clone()).or_insert(start);
                }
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

    /// Whether the code of the module at `span` is strict.
    pub(crate) fn is_strict_at(&self, span: oxc::span::Span) -> bool {
        self.shapes.strict.holds(span)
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

    /// Record where each binding `statement` declares is initialized.
    fn collect_initialization(&mut self, statement: &Statement<'_>) {
        if let Some(function) = crate::prototype_members::installed_by(statement) {
            self.initialized_at.insert(function, statement.span().end);
        }
        let declaration = match statement {
            Statement::ExportDeclaration(export) => Some(&export.declaration),
            other => other.as_declaration(),
        };
        match declaration {
            Some(Declaration::VariableDeclaration(variable)) => {
                for declarator in &variable.declarations {
                    for binding in declarator.id.get_binding_identifiers() {
                        self.initialized_at
                            .insert(binding.name.to_string(), declarator.span.end);
                    }
                }
            }
            Some(Declaration::FunctionDeclaration(_)) => {}
            Some(Declaration::ClassDeclaration(class)) => {
                if let Some(id) = &class.id {
                    self.initialized_at
                        .insert(id.name.to_string(), statement.span().end);
                    self.class_spans
                        .insert(id.name.to_string(), (class.span.start, class.span.end));
                }
            }
            None => {
                if let Statement::ExportDefaultDeclaration(export) = statement
                    && !matches!(
                        export.declaration,
                        ExportDefaultDeclarationKind::FunctionDeclaration(_)
                    )
                {
                    self.initialized_at
                        .insert(DEFAULT_EXPORT.to_owned(), statement.span().end);
                    if let ExportDefaultDeclarationKind::ClassDeclaration(class) =
                        &export.declaration
                        && let Some(id) = &class.id
                    {
                        self.initialized_at
                            .insert(id.name.to_string(), statement.span().end);
                        self.class_spans
                            .insert(id.name.to_string(), (class.span.start, class.span.end));
                    }
                }
            }
            Some(declared) => {
                if let Some(id) = declared.id() {
                    self.initialized_at
                        .entry(id.name.to_string())
                        .or_insert_with(|| statement.span().end);
                }
            }
        }
    }

    /// Whether the place `at` of the module's source is inside the declaration
    /// of its class `name`, where `name` is the class's own binding.
    fn inside_class(&self, name: &str, at: u32) -> bool {
        self.class_spans
            .get(name)
            .is_some_and(|(start, end)| (*start..*end).contains(&at))
    }

    /// Whether the evaluation of the module initializes its binding `name` (or
    /// the namespace a dotted `name` starts with) after the place `at` of its
    /// source.
    fn initializes_after(&self, name: &str, at: u32) -> bool {
        let first = name.split('.').next().unwrap_or(name);
        self.initialized_at.get(first).is_some_and(|end| at < *end)
    }

    /// Whether the module's namespace `path` is read at `at`, before its first
    /// block runs, when only a class, function or enum of the same name would
    /// make it exist.
    fn namespace_declared_after(&self, path: &str, at: u32) -> bool {
        self.shapes.namespaces.get(path).is_some_and(|namespace| {
            !namespace.merged && namespace.start.is_some_and(|start| at < start)
        })
    }

    /// Whether `name` is a member of a namespace of the module that exists at
    /// the place `at` of its source while `name` does not yet: a value is a
    /// property of the namespace once its declaration ran, a function once the
    /// block declaring it started.
    fn member_declared_after(&self, name: &str, at: u32) -> bool {
        let Some(block) = self.shapes.member_blocks.get(name) else {
            return false;
        };
        let start = if self.functions.contains(name) {
            Some(*block)
        } else {
            self.initialized_at.get(name).copied()
        };
        start.is_some_and(|start| at < start)
    }

    /// Whether the top-level declaration that initializes the module's
    /// binding `name` ends at `end`: a declarator, a class or the default
    /// export.
    pub(crate) fn initialized_at(&self, name: &str, end: u32) -> bool {
        self.initialized_at.get(name) == Some(&end)
    }

    /// Whether the module declares a value by `name` at top level: a variable,
    /// a function, a class or an enum.
    pub(crate) fn declares_value(&self, name: &str) -> bool {
        self.functions.contains(name) || self.initialized_at.contains_key(name)
    }

    /// Whether the module declares a class named `name` at top level.
    pub(crate) fn declares_class(&self, name: &str) -> bool {
        self.classes.contains(name)
    }

    /// Whether the module declares a type named `name` at top level.
    pub(crate) fn declares_type(&self, name: &str) -> bool {
        self.types.contains(name) || self.declared_types.declares(name)
    }

    /// Whether the type of the module with the path `path` is a class, wherever it
    /// is declared.
    pub(crate) fn names_class(&self, path: &str) -> bool {
        self.declared_types.declares_class(path)
    }

    /// Whether `name` is a value, a type or an import of the module.
    pub(crate) fn binds_name(&self, name: &str) -> bool {
        self.declares_value(name)
            || self.imports.contains_key(name)
            || self.declared_types.paths().iter().any(|path| path == name)
    }

    /// Whether the module declares types for the whole program.
    pub(crate) fn declares_globals(&self) -> bool {
        self.ambient || !self.shapes.globals.is_empty()
    }

    /// The types it declares for the whole program: where the name in the
    /// declaration starts, the name the program knows the type by and the path the
    /// module declares it by.
    fn global_types(&self) -> impl Iterator<Item = (u32, String, &str)> {
        self.declared_types
            .places()
            .filter_map(|(start, path)| Some((start, self.global_name(path)?, path)))
    }

    /// The types it declares, each once.
    pub(crate) fn declared_type_names(&self) -> Vec<DeclaredTypeName> {
        self.declared_types
            .paths()
            .into_iter()
            .map(|path| DeclaredTypeName {
                is_global: self.global_name(&path).is_some(),
                path,
            })
            .collect()
    }

    /// The names the module declares its global types by.
    pub(crate) fn global_paths(&self) -> Vec<String> {
        self.global_types()
            .map(|(_, _, local)| local.to_owned())
            .collect()
    }

    /// The name the program knows the type `path` of the module by, when it is one
    /// of the program's globals.
    fn global_name(&self, path: &str) -> Option<String> {
        if self.ambient {
            return Some(path.to_owned());
        }
        self.shapes.globals.iter().find_map(|(public, local)| {
            let inside = path.strip_prefix(local.as_str())?;
            (inside.is_empty() || inside.starts_with('.')).then(|| format!("{public}{inside}"))
        })
    }

    /// Whether the module's declarations are globals of the program.
    pub(crate) const fn is_ambient(&self) -> bool {
        self.ambient
    }

    /// Record one top-level statement, and the names it declares in `declared`.
    fn collect_statement(&mut self, statement: &Statement<'_>, declared: &mut Vec<String>) {
        if let Some((import, specifier)) = crate::commonjs_modules::required(statement) {
            let local = import.id.name.to_string();
            if import.import_kind == ImportOrExportKind::Type {
                self.type_only_imports.insert(local.clone());
            }
            if matches!(statement, Statement::ExportDeclaration(_)) {
                self.exports
                    .insert(local.clone(), ExportEntry::Local(local.clone()));
            }
            self.imports.insert(
                local,
                ImportRequest {
                    specifier: js_str_text(specifier.value).into_owned(),
                    name: ImportedName::Required,
                },
            );
            return;
        }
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
                    ExportDefaultDeclarationKind::Identifier(binding) => {
                        self.default_copy = Some(binding.name.to_string());
                        binding.name.as_str()
                    }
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
            Statement::TSExternalModuleDeclaration(block) => {
                let specifier = js_str_text(block.id.value);
                for added in block.body.iter().flat_map(|body| &body.body) {
                    let declaration = match added {
                        Statement::ExportDeclaration(export) => Some(&export.declaration),
                        other => other.as_declaration(),
                    };
                    if let Some(Declaration::TSInterfaceDeclaration(interface)) = declaration {
                        self.interface_additions
                            .push((specifier.to_string(), interface.id.name.to_string()));
                    }
                }
            }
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
                if let Some((binding, target)) = aliased_name(variable) {
                    self.aliases
                        .insert(binding.name.to_string(), target.name.to_string());
                }
                for declarator in &variable.declarations {
                    if variable.kind != VariableDeclarationKind::Const {
                        self.reassignable.extend(
                            declarator
                                .id
                                .get_binding_identifiers()
                                .into_iter()
                                .map(|binding| binding.name.to_string()),
                        );
                    }
                    if variable.kind == VariableDeclarationKind::Var {
                        self.vars.extend(
                            declarator
                                .id
                                .get_binding_identifiers()
                                .into_iter()
                                .map(|binding| binding.name.to_string()),
                        );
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
        let values = match declaration {
            Declaration::ClassDeclaration(_) => Some(&mut self.classes),
            Declaration::FunctionDeclaration(_) => Some(&mut self.functions),
            Declaration::TSEnumDeclaration(_) => Some(&mut self.enums),
            _ => None,
        };
        if let Some(values) = values {
            values.insert(id.name.to_string());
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
/// ([`evaluates_in_place`], or an initializer that `reads_early` says can find a
/// binding uninitialized) keeps its statement (`const x = f()`, and
/// `const default = f()` for `export default f()`), because it runs there, once,
/// in source order; [`ModuleRecord::exported_bindings`] then makes the binding a
/// module slot (`collect_module_bindings`). Spans are kept.
pub(crate) fn export_declarations<'a>(
    program: &mut Program<'a>,
    record: &ModuleRecord,
    reads_early: impl Fn(&Expression<'_>) -> bool,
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
                            && variable.declarations.iter().any(|declarator| {
                                !initializes_its_binding(declarator)
                                    || declarator.init.as_ref().is_some_and(|init| {
                                        reads_early(init) || record.reads_changing(init)
                                    })
                            })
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
            *statement = if variable.declarations.iter().any(|declarator| {
                evaluates_in_place(declarator, record)
                    || declarator.init.as_ref().is_some_and(&reads_early)
            }) {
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

/// Write each `var` of `names` as the two things it is: a binding that is
/// `undefined` from the start, and an assignment where its declaration stands.
///
/// Only a `var` another module reads before this one is evaluated needs it
/// ([`ModuleGraph::early_reads`]): no other read can tell.
pub(crate) fn separate_early_vars<'a>(
    program: &mut Program<'a>,
    names: &BTreeSet<String>,
    allocator: &'a Allocator,
) {
    let is_early = |variable: &VariableDeclaration<'_>| {
        variable.kind == VariableDeclarationKind::Var
            && variable
                .declarations
                .iter()
                .flat_map(|declarator| declarator.id.get_binding_identifiers())
                .any(|binding| names.contains(binding.name.as_str()))
    };
    split_declarations(program, is_early, allocator);
    let builder = AstBuilder::new(allocator);
    let body = std::mem::replace(&mut program.body, ArenaVec::new_in(&allocator));
    for mut statement in body {
        let variable = match &mut statement {
            Statement::VariableDeclaration(variable) => Some(variable),
            Statement::ExportDeclaration(export) => match &mut export.declaration {
                Declaration::VariableDeclaration(variable) => Some(variable),
                _ => None,
            },
            _ => None,
        };
        let assignment = variable
            .filter(|variable| is_early(variable))
            .and_then(|variable| {
                let declarator = variable.declarations.first_mut()?;
                let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                    return None;
                };
                let target = AssignmentTarget::AssignmentTargetIdentifier(ArenaBox::new_in(
                    IdentifierReference::new(id.span, id.name, &builder),
                    &allocator,
                ));
                let value = declarator.init.take()?;
                let assigned = Expression::new_assignment_expression(
                    declarator.span,
                    AssignmentOperator::Assign,
                    target,
                    value,
                    &builder,
                );
                Some(Statement::new_expression_statement(
                    variable.span,
                    assigned,
                    &builder,
                ))
            });
        if assignment.is_some()
            && let Statement::ExportDeclaration(export) = &mut statement
            && let Declaration::VariableDeclaration(exported) = &mut export.declaration
        {
            statement = Statement::VariableDeclaration(take_variable(exported, allocator));
        }
        program.body.push(statement);
        program.body.extend(assignment);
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
/// there: it runs code, takes a value apart, leaves the binding `undefined` for
/// a later assignment, or reads a `let`, a `var` or a declared global, whose value
/// later may not be the one the binding was initialized with.
fn evaluates_in_place(declarator: &VariableDeclarator<'_>, record: &ModuleRecord) -> bool {
    !initializes_its_binding(declarator)
        || declarator
            .init
            .as_ref()
            .is_some_and(|init| runs_code(init) || record.reads_changing(init))
}

/// Whether evaluating `expression` reads one of the module bindings `names`.
/// What a function or class in it reads is read when it is called.
fn reads_any(expression: &Expression<'_>, names: &HashSet<String>) -> bool {
    let mut found = ReadsAny {
        names,
        found: false,
    };
    oxc::ast_visit::Visit::visit_expression(&mut found, expression);
    found.found
}

/// The visitor behind [`reads_any`].
struct ReadsAny<'n> {
    /// The names looked for.
    names: &'n HashSet<String>,
    /// Whether one was found.
    found: bool,
}

impl<'a> oxc::ast_visit::Visit<'a> for ReadsAny<'_> {
    fn visit_function(&mut self, _: &Function<'a>, _: ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}

    fn visit_class(&mut self, _: &Class<'a>) {}

    fn visit_identifier_reference(&mut self, reference: &IdentifierReference<'a>) {
        self.found |= self.names.contains(reference.name.as_str());
    }
}

/// The spans of the functions and arrows in `expression`, outermost only:
/// what is written in them is done when they are called, not when
/// `expression` is evaluated. A class stays out: its static initializers run
/// where it stands.
pub(crate) fn function_spans(expression: &Expression<'_>) -> Vec<Span> {
    let mut found = FunctionSpans(Vec::new());
    oxc::ast_visit::Visit::visit_expression(&mut found, expression);
    found.0
}

/// The visitor behind [`function_spans`].
struct FunctionSpans(Vec<Span>);

impl<'a> oxc::ast_visit::Visit<'a> for FunctionSpans {
    fn visit_function(&mut self, function: &Function<'a>, _: ScopeFlags) {
        self.0.push(function.span);
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.0.push(arrow.span);
    }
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

/// Whether evaluating `expression` waits (`await load()`), which only the
/// module body, an async evaluation, can do.
pub(crate) fn awaits(expression: &Expression<'_>) -> bool {
    let mut found = Awaits(false);
    oxc::ast_visit::Visit::visit_expression(&mut found, expression);
    found.0
}

/// The visitor behind [`awaits`]: whether one was found.
struct Awaits(bool);

impl<'a> oxc::ast_visit::Visit<'a> for Awaits {
    fn visit_function(&mut self, _: &Function<'a>, _: ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}

    fn visit_class(&mut self, _: &Class<'a>) {}

    fn enter_node(&mut self, kind: AstKind<'a>) {
        self.0 |= matches!(kind, AstKind::AwaitExpression(_));
    }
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
