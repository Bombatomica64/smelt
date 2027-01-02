//! HIR construction context for TypeScript frontend lowering.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Deref;
use std::rc::Rc;

use indexmap::IndexMap;

use crate::lowering::decls::evaluation_statics::EvaluationStatics;
use crate::lowering::{ConstCollection, ConstLiteral, EnumFacts, RestParam};
use crate::module_graph::EarlyReads;
use crate::module_references::ModuleReferences;
use smelt_hir::{
    Absence, Crate as HirCrate, ExprKind, Field, FileId, FunctionType, ItemId, Literal, Span,
    TypeId, TypeParamDef,
};

/// Reusable value stored in a static object constant.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum ObjectConstValue {
    /// Primitive literal value.
    Literal(Literal),
    /// JavaScript `RegExp` literal value with source pattern and flags.
    RegExp {
        /// Regex source without flag translation.
        pattern: String,
        /// JavaScript regular-expression flags.
        flags: String,
    },
    /// Literal array value.
    List(Vec<ObjectConstEntryValue>),
    /// Literal object value.
    Object(ObjectConst),
    /// Capturable HIR expression value.
    Expr(ExprKind),
}

/// A nested static value stored inside an object constant.
#[derive(Debug, Clone)]
pub struct ObjectConstEntryValue {
    /// Nested value payload.
    pub value: ObjectConstValue,
    /// HIR type of the nested value.
    pub ty: TypeId,
}

/// A static object-constant entry that can be recreated in later lowered bodies.
#[derive(Debug, Clone)]
pub struct ObjectConstEntry {
    /// Source object key, as Rust text (a lone surrogate written as U+FFFD).
    pub key: String,
    /// The key's exact UTF-16 code units when it holds a lone surrogate, which
    /// [`Self::key`] cannot spell.
    pub key_units: Option<Vec<u16>>,
    /// Value stored under the key.
    pub value: ObjectConstValue,
    /// HIR type of the value.
    pub value_ty: TypeId,
}

impl ObjectConstEntry {
    /// The key as the HIR string literal a lowered body reads it as.
    #[must_use]
    pub fn key_literal(&self) -> Literal {
        self.key_units
            .clone()
            .map_or_else(|| Literal::String(self.key.clone()), Literal::StringUnits)
    }
}

/// The declaration a module identity slot evaluates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IdentitySlotKey {
    /// A folded object constant, by its declaring binding's span.
    Site(FileId, u32, u32),
    /// A const item.
    Item(ItemId),
    /// An object namespace of methods, by its first member's function item.
    Namespace(ItemId),
    /// The namespace object of a module, and whether it is the one `require`
    /// gives, with `__esModule`.
    Module(FileId, bool),
}

/// Static object-constant metadata preserved across TypeScript modules.
#[derive(Debug, Clone)]
pub struct ObjectConst {
    /// Entries in source order.
    pub entries: Vec<ObjectConstEntry>,
    /// HIR type of the object literal.
    pub ty: TypeId,
    /// The declaring binding of a module-level constant (`None` for a nested
    /// literal). It names the ONE object the source declares, so every module
    /// that reads the constant as a value shares a single slot for it (see
    /// `lowering::module_init::identity_slots`).
    pub site: Option<Span>,
}

/// A [`smelt_hir::Item::MutableGlobal`] and the type of its live value.
///
/// Every read of a mutable global needs both, and the type lives on the item.
/// Handing the pair around, built once where the item is known to be a mutable
/// global, means no consumer looks the item up again and invents a type (an
/// erasure) for an arm that cannot occur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MutableGlobalRef {
    /// The mutable-global item.
    pub item: ItemId,
    /// The type of its live value.
    pub ty: TypeId,
}

/// Whether a call of a generic may answer a closer type than the one its result
/// is lowered to, as `Exclude<T, S>` is a `T` until both are known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CloserResults {
    /// The declared result is one type at any call.
    None,
    /// Part of the declared result is open until the call.
    Some,
    /// So it is, and the declaration's own body types every other call: only
    /// one with a closer result has an instance.
    Only,
}

/// A TypeScript overload signature attached to a concrete implementation item.
#[derive(Debug, Clone)]
pub struct OverloadSignature {
    /// The path of the module declaring it, and where its name starts.
    pub declared_at: (String, u32),
    /// Generic parameters and their TypeScript constraints/defaults.
    pub type_params: Vec<TypeParamDef>,
    /// Parameter types in source order.
    pub params: Vec<TypeId>,
    /// Source index of a rest parameter, when this overload declares one.
    pub rest: Option<usize>,
    /// Number of leading parameters counted by JavaScript `Function.length`.
    pub required_params: Option<usize>,
    /// Return type promised by this overload.
    pub return_ty: TypeId,
    /// [`Self::return_ty`] as a call's result reads it, when the annotation
    /// indexes a type parameter (`T[K]`): the access kept unevaluated
    /// (`Type::IndexedAccess`) for the call to evaluate. Every other reader
    /// uses `return_ty`, where the access is erased. See
    /// `lowering/ty/deferred_index.rs`.
    pub deferred_return: Option<TypeId>,
    /// The same for each of [`Self::params`].
    pub deferred_params: Vec<Option<TypeId>>,
    /// What each `T[K]` is, in a signature instantiated at a call
    /// (`lowering/ty/bound_access.rs`).
    pub accesses: Vec<BoundAccess>,
    /// Whether the signature describes an async function.
    pub is_async: bool,
    /// The source names of [`Self::params`], `None` for a destructured one.
    pub param_names: Vec<Option<String>>,
    /// What each type parameter of the declaration stands for in a signature
    /// instantiated at a call (`overload_at_call`): the body lowered at it
    /// reads those names as these types. Empty for a declared signature.
    pub bindings: Vec<(smelt_hir::Symbol, TypeId)>,
    /// Whether a body lowered at it takes the parameters as the source declares
    /// them, with their defaults, at [`Self::bindings`]; else one parameter for
    /// each argument of the call.
    pub keeps_arity: bool,
    /// Which calls answer a closer type than the declared result.
    pub closer_results: CloserResults,
    /// The parameters whose default such a body leaves out, as every call it is
    /// for gives them.
    pub given: Vec<usize>,
}

/// What one `T[K]` is, in a signature whose type parameters have types.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundAccess {
    /// The type parameter that is read.
    pub object: smelt_hir::Symbol,
    /// The type parameter that is the key.
    pub key: smelt_hir::Symbol,
    /// The type of the property.
    pub ty: TypeId,
}

impl OverloadSignature {
    /// Whether a call at this signature supplies every parameter, as the call a
    /// body was instantiated for does.
    pub(crate) fn supplies_every_param(&self) -> bool {
        self.required_params
            .is_none_or(|required| required >= self.params.len())
    }
}

/// One source module's identity as a key of the crate-wide export tables.
///
/// The canonical path when the module exists on disk, so `./a.ts`, `a.ts` and
/// the absolute spelling of one file are one key; otherwise the path as given,
/// without a leading `./` (a module lowered on its own in a unit test).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ModuleKey(String);

impl ModuleKey {
    /// The key of the module at `path`.
    #[must_use]
    pub fn of_path(path: &str) -> Self {
        if let Ok(canonical) = std::fs::canonicalize(path) {
            return Self(canonical.display().to_string());
        }
        // Not on disk: normalize lexically, so `src/./number.ts` (an
        // importer's `./number` joined onto its directory) and `src/number.ts`
        // are one key.
        let mut normalized = std::path::PathBuf::new();
        for component in std::path::Path::new(path).components() {
            match component {
                std::path::Component::CurDir => {}
                std::path::Component::ParentDir => {
                    if !normalized.pop() {
                        normalized.push("..");
                    }
                }
                other => normalized.push(other),
            }
        }
        Self(normalized.display().to_string())
    }

    /// The key of the built-in module `name`, which has no file.
    pub(crate) fn built_in(name: &str) -> Self {
        Self(name.to_owned())
    }

    /// The modules a relative `specifier` written in this module can name, most
    /// specific first: the rule for a module handed to the frontend without a
    /// manifest, whose imports nothing resolved.
    pub(crate) fn relative_candidates(&self, specifier: &str) -> Vec<Self> {
        if !specifier.starts_with('.') && !specifier.starts_with('/') {
            return Vec::new();
        }
        let directory = std::path::Path::new(&self.0)
            .parent()
            .unwrap_or_else(|| std::path::Path::new(""));
        let base = directory.join(specifier).display().to_string();
        let mut candidates = vec![Self::of_path(&base)];
        for suffix in [".ts", ".tsx", ".d.ts", "/index.ts", "/index.d.ts"] {
            candidates.push(Self::of_path(&format!("{base}{suffix}")));
        }
        if let Some(output) = base.strip_suffix(".js") {
            candidates.push(Self::of_path(&format!("{output}.ts")));
        }
        candidates
    }

    /// The key of the namespace `path` this module declares.
    pub(crate) fn namespace(&self, path: &str) -> Self {
        Self(format!("{}#{path}", self.0))
    }

    /// The path this key spells.
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

/// The key of each path one compile asked for, resolved the first time.
///
/// A path names one module for the whole compile: its source was read before
/// lowering starts, so a file that appears, moves or goes away meanwhile must
/// not change which module it is.
#[derive(Debug, Default)]
struct ModuleKeys(HashMap<String, ModuleKey>);

impl ModuleKeys {
    /// The key of the module at `path`.
    fn of_path(&mut self, path: &str) -> &ModuleKey {
        self.0
            .entry(path.to_owned())
            .or_insert_with(|| ModuleKey::of_path(path))
    }
}

/// A binding of one module: the key of every crate-wide table that carries
/// facts from a declaring module to its importers.
///
/// Two modules may declare the same name (`a.ts` and `b.ts` both
/// `export const DEFAULTS`), so a table keyed by the bare name answers with
/// whichever module wrote last. An importer instead asks the
/// [`ModuleGraph`](crate::ModuleGraph) which declaration its `from` clause
/// names, and reads the facts under that.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct QualifiedExport {
    /// The declaring module.
    pub module: ModuleKey,
    /// The name it is declared by there (dotted for a static hung off a
    /// function: `partial.placeholder`).
    pub name: String,
}

/// What an interface asks of a value, by names alone.
#[derive(Debug, Clone, Default)]
pub struct DeclaredInterface {
    /// The members it requires itself.
    pub required: HashSet<smelt_hir::Symbol>,
    /// The interfaces it extends.
    pub parents: HashSet<smelt_hir::Symbol>,
    /// Whether it asks for more than names tell: an index, call or construct
    /// signature, or a parent that is no plain name.
    pub asks_more: bool,
}

/// A crate-wide table of facts about exported names, keyed by [`QualifiedExport`].
pub type ExportTable<V> = Published<HashMap<QualifiedExport, V>>;

#[cfg(test)]
impl<V> Published<HashMap<QualifiedExport, V>> {
    /// The entry some module published for `name`, for tests that lower one
    /// module and inspect what it exported.
    pub(crate) fn exported(&self, name: &str) -> Option<&V> {
        self.0
            .iter()
            .find(|(key, _)| key.name == name)
            .map(|(_, value)| value)
    }
}

/// A table every module has published, shared with the builders that read it.
///
/// A builder takes a snapshot when it starts: taking one shares the table, and the
/// first write on either side copies it, so a builder never sees what a later
/// write publishes.
#[derive(Debug, Default)]
pub struct Published<T>(Rc<T>);

impl<T> Clone for Published<T> {
    /// Share the table.
    fn clone(&self) -> Self {
        Self(Rc::clone(&self.0))
    }
}

impl<T> Deref for Published<T> {
    type Target = T;

    /// Read the table.
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T: Clone> Published<T> {
    /// Write to this side's table, detaching it from any snapshot still sharing it.
    pub fn write(&mut self) -> &mut T {
        Rc::make_mut(&mut self.0)
    }
}

/// The narrowing a type predicate function proves for one of its parameters.
#[derive(Debug, Clone, Copy)]
pub struct ItemPredicate {
    /// `asserts value is T` rather than `value is T`.
    pub is_assertion: bool,
    /// Positional index of the parameter it narrows.
    pub param_index: usize,
    /// The type it proves.
    pub target: TypeId,
    /// Whether a value of that type reaches Rust at a concrete type. Reading an
    /// importer's local as any other target (`value is any[]`, `value is
    /// PropertyKey`) is only a cast into one more erased value.
    pub has_carrier: bool,
}

/// A source position, as a set or map key.
type SourceSpan = (FileId, u32, u32);

/// What lowering knows about reads that may miss; see `lowering::record_reads`.
#[derive(Debug, Default)]
pub struct RecordReadFacts {
    /// The declarations of the locals bound to a read that may miss. A closure
    /// captures a local under a new id with the same declaration span, so the
    /// span is what identifies the binding everywhere.
    pub absent_locals: HashSet<SourceSpan>,
    /// The union types with an option for an absent value the program does not
    /// name (`TsTypeTable::unchecked_absences`).
    pub unchecked_unions: HashSet<TypeId>,
    /// The values a type assertion (`x!`, `x as T`) types as present although
    /// `x` may be absent. An assertion does nothing at run time.
    pub asserted_present: HashSet<SourceSpan>,
    /// The reads of a list element or a record entry a type assertion types as
    /// present, by their own span.
    pub asserted_reads: HashSet<SourceSpan>,
    /// The declarations of the `number` locals given an asserted read: a missing
    /// one is the number hole.
    pub hole_locals: HashSet<SourceSpan>,
    /// Declaration spans of the locals a pattern gives an item of a list, which
    /// may not be there and which nothing asserts.
    pub item_locals: HashSet<SourceSpan>,
    /// The declarations of the assertion views (`const view = erased as T`),
    /// with the asserted type; see `lowering::assertion_views`.
    pub assertion_views: HashMap<SourceSpan, TypeId>,
    /// Those among them that hold a primitive the source casts (`const s = x as string`).
    /// Unlike a claim, such a cast converts where a use needs the type.
    pub cast_views: HashSet<SourceSpan>,
    /// The expressions used where JavaScript needs an object.
    pub object_positions: HashMap<SourceSpan, ObjectPosition>,
}

/// What JavaScript does with a value it needs an object for, which decides the
/// message of the `TypeError` an absent one throws.
#[derive(Clone, Debug)]
pub enum ObjectUse {
    /// `x.name` or `x[key]`, with the name when the source spells it.
    Read(Option<String>),
    /// `x.name = v` or `x[key] = v`, likewise.
    Write(Option<String>),
    /// `[...x]`, `for (const item of x)`, `const [a] = x`.
    Iterate,
    /// `const { name } = x`.
    Destructure,
    /// `key in x`, with the key when the source spells it.
    Contains(Option<String>),
    /// `f(x)`, `return x`, `{ name: x }`: `x`, asserted present, is handed on
    /// where its type is required. Holds the source of `x`.
    HandOver(String),
    /// Any other, whose message does not name the value.
    Other(String),
}

impl ObjectUse {
    /// The message of the `TypeError` when the value is `absence`.
    #[must_use]
    pub fn message(&self, absence: Absence) -> String {
        let value = absence.js_text();
        match self {
            Self::Read(Some(name)) => {
                format!("Cannot read properties of {value} (reading '{name}')")
            }
            Self::Read(None) => format!("Cannot read properties of {value}"),
            Self::Write(Some(name)) => {
                format!("Cannot set properties of {value} (setting '{name}')")
            }
            Self::Write(None) => format!("Cannot set properties of {value}"),
            Self::Iterate => format!("{value} is not iterable"),
            Self::Destructure => format!("Cannot destructure '{value}' as it is {value}."),
            Self::Contains(Some(key)) => {
                format!("Cannot use 'in' operator to search for '{key}' in {value}")
            }
            Self::Contains(None) => format!("Cannot use 'in' operator to search in {value}"),
            Self::HandOver(source) => format!("{source} is {value} where a value is required"),
            Self::Other(message) => message.clone(),
        }
    }
}

/// A use of an expression that needs an object.
#[derive(Clone, Debug)]
pub struct ObjectPosition {
    /// What the use does with it.
    pub object_use: ObjectUse,
    /// The name the use is a function of (`Object` in `Object.keys(x)`), when
    /// it only needs an object if that name is the host's.
    pub host: Option<String>,
}

/// Whether the program names `addInitializer`. No decorator can call it
/// otherwise.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "the lowering reads what the context keeps of the program"
)]
pub(crate) enum AddInitializer {
    /// No module names it.
    #[default]
    Unnamed,
    /// Some module does.
    Named,
}

/// What becomes of the value that a function of a `void` type answers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "the lowering reads what the context keeps of the program"
)]
pub(crate) enum VoidAnswers {
    /// No call reads it.
    #[default]
    Dropped,
    /// Some call does (`TsTypeFacts::reads_void_results`).
    Read,
}

/// Context for building HIR from TypeScript source.
///
/// Manages the crate structure and accumulates items during lowering.
#[derive(Debug)]
pub struct HirCtx {
    /// The HIR crate being constructed.
    pub krate: HirCrate,
    /// The classes, interfaces and type aliases of each name among `krate.items`;
    /// see [`Self::latest_interface`].
    type_declarations: crate::type_declarations::TypeDeclarationIndex,
    /// The key of each path [`Self::module_key`] was asked for.
    module_keys: ModuleKeys,
    /// What each module imports and exports, and which declaration an import
    /// names. The only answer to that question; see `crate::module_graph`.
    pub module_graph: crate::ModuleGraph,
    /// The modules code asks for while it runs; see `crate::loaded_modules`.
    pub(crate) loaded_modules: crate::loaded_modules::LoadedModules,
    /// The members the program gives to the prototypes of built-ins; see
    /// `crate::prototype_members`.
    pub(crate) prototype_members: crate::prototype_members::PrototypeMembers,
    /// The functions written once for each class they are given; see
    /// `crate::class_copies`.
    pub(crate) class_copies: crate::class_copies::ClassCopies,
    /// Where the code of each package module does not have the type it says; see
    /// `crate::untyped_places`.
    pub(crate) untyped_places: HashMap<ModuleKey, HashSet<(u32, u32)>>,
    /// The path and the source of each module with a class that a copy in another one
    /// names.
    pub(crate) given_sources: HashMap<ModuleKey, (String, String)>,
    /// The class decorators of each module whose answer is known; see
    /// `crate::replaced_classes`.
    pub(crate) replaced_classes: HashMap<ModuleKey, crate::replaced_classes::KnownAnswers>,
    /// The type of the statics of each class made at each evaluation that something
    /// holds before the class is lowered.
    pub(crate) reserved_frames: HashMap<crate::class_copies::MadeBase, (smelt_hir::Symbol, TypeId)>,
    /// The modules each run of the program evaluates.
    evaluated_together: Vec<HashSet<ModuleKey>>,
    /// The file of each TypeScript module of the crate.
    pub(crate) module_files: HashMap<ModuleKey, FileId>,
    /// The item of each exported binding of the modules lowered so far, by
    /// declaring module and declared name. A type alias, and a function an
    /// import cycle reads early, is here from predeclaration on.
    pub module_bindings: HashMap<ModuleKey, BTreeMap<String, ItemId>>,
    /// The declarations a module lowered before their own module imports, set by
    /// [`Self::find_early_declarations`]; see `lowering::module_init::import_cycles`.
    pub(crate) early_declarations: HashMap<ModuleKey, BTreeSet<String>>,
    /// The item reserved for a declaration read before it lowers, or for a member
    /// of a class read so, by source span and name, until the declaration's own
    /// lowering fills it (`ModuleBuilder::declare_item`).
    pub(crate) reserved_items: HashMap<(Span, String), ItemId>,
    /// The return type of a function declaration that only its body gives,
    /// by source span and name, for one an import cycle reads before its
    /// module lowers. The early phase lowers the body to learn it, and the
    /// module's own lowering declares the function at it, so the callers
    /// lowered before and the module agree
    /// (`lowering::module_init::import_cycles`).
    pub(crate) body_return_types: HashMap<(Span, String), TypeId>,
    /// The early classes whose base a call computes: the base is known once the
    /// called function is lowered, so such a class has no shell
    /// (`lowering::module_init::class_shells`).
    pub(crate) computed_base_classes: HashSet<QualifiedExport>,
    /// What [`Self::find_early_reads`] works on, until it has run.
    pub(crate) module_references: HashMap<ModuleKey, ModuleReferences>,
    /// The reads that can run before the binding they read is initialized; see
    /// `lowering::early_reads`.
    pub(crate) early_reads: EarlyReads,
    /// Whether a decorator of the program can add an initializer.
    pub(crate) initializers: AddInitializer,
    /// The module bindings whose value some code can change; see
    /// [`ModuleGraph::changing_bindings`](crate::module_graph::ModuleGraph::changing_bindings).
    pub(crate) changing_bindings: HashSet<QualifiedExport>,
    /// The module bindings another module assigns; see
    /// [`ModuleGraph::assigned_elsewhere`](crate::module_graph::ModuleGraph::assigned_elsewhere).
    pub(crate) assigned_elsewhere: HashSet<QualifiedExport>,
    /// The slot that says whether the declaration of a binding an early read
    /// reads was evaluated.
    pub(crate) evaluation_markers: HashMap<QualifiedExport, ItemId>,
    /// The function that throws what an early read throws, by the binding's
    /// marker and the message.
    pub(crate) early_read_checks: HashMap<(ItemId, String), ItemId>,
    /// The function that throws unless the global object has the variable of
    /// this name, once a read of a `declare`d one asked for it.
    pub(crate) set_global_checks: HashMap<String, ItemId>,
    /// The per-evaluation statics of each class that needs them, by owner class
    /// (`lowering::decls::evaluation_statics`).
    pub(crate) evaluation_statics: HashMap<smelt_hir::Symbol, EvaluationStatics>,
    /// Each binding cell, by the field holding its value
    /// (`lowering::decls::shared_bindings`).
    pub(crate) binding_cells:
        HashMap<smelt_hir::Symbol, crate::lowering::decls::shared_bindings::BindingCell>,
    /// Each statics frame class, to its owner class.
    pub(crate) evaluation_frames: HashMap<smelt_hir::Symbol, smelt_hir::Symbol>,
    /// The module global holding the statics frame of each module-level
    /// per-evaluation class (one whose base is a class a function returns),
    /// with the frame's type, by owner class.
    pub(crate) module_class_frames: HashMap<smelt_hir::Symbol, (ItemId, TypeId)>,
    /// The literal an early constant folds to.
    pub(crate) const_literals: ExportTable<ConstLiteral>,
    /// The declaration files whose declarations are globals of the program, in
    /// source order.
    pub ambient_modules: indexmap::IndexSet<ModuleKey>,
    /// Generic functions whose declared type-parameter return is fed by an
    /// erased value (`lowering::unchecked_returns`): a call keeps the erased
    /// result instead of converting it to the instantiation.
    pub unchecked_generic_returns: HashSet<ItemId>,
    /// The declared return of each function item whose annotation indexes a
    /// type parameter (`T[K]`), as its callers read it: the access kept
    /// unevaluated (`Type::IndexedAccess`) for each call to evaluate. The
    /// item itself keeps the erased lowering. See
    /// `lowering/ty/deferred_index.rs`.
    pub deferred_returns: HashMap<ItemId, TypeId>,
    /// The storage of every static field declared without an initializer at
    /// a type that does not admit `undefined` (`static x: number;`).
    ///
    /// TypeScript types a read of such a field `T`, but JavaScript defines it
    /// as `undefined` until something assigns it, so the storage is
    /// `T | undefined`. A binding initialized from a read of it keeps that
    /// wider type (`lowering::stmt::local_declarations`), so the value it
    /// holds before the first assignment is still `undefined` when printed,
    /// compared or used in arithmetic.
    pub absent_static_storage: HashSet<ItemId>,
    /// The module slots of a `var` or an uninitialized `let`, which hold
    /// `undefined` until assigned (`lowering::absent_reads`).
    pub unassigned_module_slots: HashSet<ItemId>,
    /// Which reads of those slots each module makes are proven to find them
    /// assigned, by the walk over the whole program (`analyze_program`).
    pub(crate) assignment_proofs: HashMap<ModuleKey, crate::lowering::AssignmentProofs>,
    /// What the modules of the program do with the object literals others
    /// export (`lowering::literal_record_uses`), found by the same pass.
    pub(crate) exported_literals: crate::lowering::ExportedLiterals,
    /// The record reads by a key nothing proves present, and the bindings that
    /// hold one (`lowering::record_reads`).
    pub record_reads: RecordReadFacts,
    /// The arrow-valued class fields of the crate that lower as methods
    /// (`crate::program_facts`, decision F), decided once over every module before
    /// any is lowered ([`Self::decide_own_method_fields`]).
    own_method_fields: crate::OwnMethodFields,
    /// What the program does with the answers of `void` functions, kept here for
    /// the modules lowered without facts.
    pub(crate) void_answers: VoidAnswers,
    /// The abstract members subclasses answer another way than they are
    /// declared, decided with [`Self::own_method_fields`].
    abstract_members: crate::AbstractMembers,
    /// The private names a class shares with one it extends, decided with
    /// [`Self::own_method_fields`].
    private_names: crate::PrivateNames,
    /// Whether a value seen through an interface may be a class
    /// (`crate::program_facts`).
    pub(crate) class_objects: crate::ClassObjects,
    /// Whether an error class without a constructor is given the options of `Error`
    /// (`crate::program_facts`).
    pub(crate) error_options: crate::ErrorOptions,
    /// The program-wide facts of decision G (type-only brands of a class
    /// intersection, `crate::program_facts`), decided once over every
    /// module before any is lowered ([`Self::decide_own_method_fields`]).
    pub(crate) type_only_brands: crate::TypeOnlyBrands,
    /// The same fact for a per-evaluation class, whose statics are fields of
    /// its statics frame: `(frame class, field)`.
    pub absent_frame_fields: HashSet<(smelt_hir::Symbol, smelt_hir::Symbol)>,
    /// What each exported `value is T` or `asserts value is T` function proves.
    ///
    /// A type predicate is a fact of the signature, so it reaches an importer
    /// with the item, under whatever local name the importer gives it.
    pub item_predicates: HashMap<ItemId, ItemPredicate>,
    /// The exported constants that hold `Array.isArray`.
    pub array_tests: HashSet<ItemId>,
    /// Module bindings that alias the ambient global object.
    ///
    /// Populated when a module binds the global object (`const g = globalThis;`
    /// or the portable `(typeof globalThis === 'object' && globalThis) || …`
    /// detection chain) so that an importer of that binding recognizes it as the
    /// global object too. Without this carry, `import { globalThis } from
    /// './globalThis'` would read members off a fresh empty record instead of
    /// resolving them against the modeled global.
    pub global_object_aliases: HashSet<QualifiedExport>,
    /// Exported object constants used as namespace-like API surfaces, each with
    /// its entries in source order.
    pub object_namespaces: ExportTable<IndexMap<String, ItemId>>,
    /// Exported object constants with literal data values.
    pub object_consts: ExportTable<ObjectConst>,
    /// The module slot holding each module-level object value read by
    /// identity, keyed by the declaration it evaluates (see
    /// `lowering::module_init::identity_slots`). Crate-wide, so an importer
    /// and the declaring module read the same object.
    pub identity_slots: HashMap<IdentitySlotKey, MutableGlobalRef>,
    /// Each identity slot in creation order, with the crate's item count
    /// before it: a discarded speculative lowering removes the slots it
    /// created (`lowering::speculation`).
    pub identity_slot_log: Vec<(IdentitySlotKey, usize)>,
    /// Module-level `let`/`var` bindings lifted to a mutable global: the
    /// bindings a module namespace VALUE cannot copy, since a later
    /// reassignment would not reach the copy (`lowering::namespace_value`).
    pub reassignable_globals: HashSet<ItemId>,
    /// The module slots that hold an assertion view (`const view = erased as
    /// T`), with the `T` each stands for (`lowering::assertion_views`).
    pub assertion_view_slots: HashMap<ItemId, TypeId>,
    /// Module bindings lifted from their declaration to a mutable global and
    /// written inside a container they hold (`conf.pair[0] = v`); see
    /// `lowering::module_init::tuple_writes`.
    pub nested_written_globals: HashSet<ItemId>,
    /// The struct of each module namespace used as a value, with its keys in
    /// the namespace's order (`lowering::namespace_value`).
    pub namespace_structs: HashMap<smelt_hir::Symbol, Vec<String>>,
    /// Exported object constants whose values can be projected by `Object.values`.
    pub object_value_collections: ExportTable<ConstCollection>,
    /// Exported array/set constants that can be inlined by later modules.
    pub const_collections: ExportTable<ConstCollection>,
    /// What each exported `enum` folds to, so a module that imports it reads the
    /// same members, reverse names and object as the declaring one.
    pub enums: ExportTable<Rc<EnumFacts>>,
    /// Function overload signatures visible to later TypeScript modules.
    pub overloads: ExportTable<Vec<OverloadSignature>>,
    /// The declared signature of each generic function without overloads that is
    /// lowered at its calls (`decls/overload_bodies.rs`).
    pub generic_signatures: HashMap<ItemId, OverloadSignature>,
    /// Rest-parameter metadata visible to later TypeScript modules.
    pub function_rests: ExportTable<RestParam>,
    /// Functions whose source return contract is a JavaScript `Date` value.
    pub date_returning_functions: HashSet<ItemId>,
    /// Structural fields attached to type aliases visible to later modules.
    pub type_alias_fields: Published<HashMap<smelt_hir::Symbol, Vec<Field>>>,
    /// Interface heritage clauses visible to later modules for lazy field lookup.
    pub interface_extends:
        Published<HashMap<smelt_hir::Symbol, Vec<crate::lowering::InterfaceHeritageRef>>>,
    /// Value types declared by interface string index signatures.
    pub interface_index_values: Published<HashMap<smelt_hir::Symbol, TypeId>>,
    /// Declared type parameters of every class the crate lowers, by name symbol.
    ///
    /// CRATE-scoped rather than per-module, and filled by the crate-wide
    /// predeclaration pass before any module body is lowered, because a type
    /// reference must take a generic class's type-parameter DEFAULTS even when
    /// the declaring module has not been lowered yet. Dependency cycles through
    /// barrel files routinely put a consumer first, and within one module
    /// TypeScript hoists class types anyway, so "the class is already an
    /// `Item::Class`" is not a condition the defaults rule can depend on.
    ///
    /// Keyed by the interned spelling of the declared name, which is what an
    /// unqualified type reference to it resolves to.
    pub class_type_params: HashMap<smelt_hir::Symbol, Vec<TypeParamDef>>,
    /// The struct of each object type on the cycle of a recursive alias, by the
    /// name its shape would have were it not on one
    /// (`lowering::decls::anonymous_record`).
    pub(crate) recursive_records: HashMap<String, TypeId>,
    /// Each class declaration's constructor parameter types, lowered in the
    /// class's own type-parameter scope by a prepass
    /// (`collect_class_constructor_param_types`), keyed like
    /// `class_type_params`. A `new C(..)` lowered while `C` is still pending
    /// (inside its own body, or earlier in an import cycle) types its
    /// arguments from these.
    pub class_constructor_params: HashMap<smelt_hir::Symbol, crate::lowering::DeclaredParams>,
    /// The class each class names in its `extends` clause, and the type arguments
    /// it gives it, recorded with its members before any class lowers.
    pub class_bases: HashMap<smelt_hir::Symbol, (smelt_hir::Symbol, Vec<TypeId>)>,
    /// The names of the instance members each class declaration spells, recorded
    /// before any class lowers. A name is here even when its type is not known
    /// yet (`lives = count()`), so this also tells which names are classes.
    pub(crate) declared_class_members: HashMap<smelt_hir::Symbol, HashSet<smelt_hir::Symbol>>,
    /// What each interface declaration asks of a value, recorded before any
    /// interface lowers: a module of an import cycle may need it first.
    pub declared_interfaces: HashMap<smelt_hir::Symbol, DeclaredInterface>,
    /// Whether the classes a subclass of `Map` or `Set` extends are lowered
    /// (`lowering::container_classes`).
    pub(crate) container_classes_declared: bool,
    /// What a method's `this is T` or `asserts this is T` proves of its receiver:
    /// `T`, by class, method and whether it asserts.
    pub receiver_predicates: HashMap<(smelt_hir::Symbol, smelt_hir::Symbol, bool), TypeId>,
    /// The members each class itself declares, by class and member name: the
    /// type with `this` as a type parameter, `None` for a member that does not
    /// mention `this` (see `lowering/this_types.rs`).
    pub this_members: HashMap<(smelt_hir::Symbol, smelt_hir::Symbol), Option<TypeId>>,
    /// The interface synthesized for a mapped utility over record `X` (see
    /// `ty/annotations/derived_records.rs`), keyed by `X`'s type and the
    /// derived property list. Crate-wide so every module spelling the same
    /// derivation names the same struct.
    pub derived_records: HashMap<(TypeId, Vec<(smelt_hir::Symbol, bool)>), TypeId>,
    /// Function type parameters carried as their element type: the source
    /// constrains them to an array, and inside their declaration their name
    /// resolves to a list of the parameter (`lowering/ty/element_params.rs`).
    /// An explicit type argument for one names the whole list and binds the
    /// element.
    pub element_carried_type_params: HashSet<smelt_hir::Symbol>,
    /// Function type parameters that stand for a whole ARGUMENT LIST: an
    /// erased-element array bound (`A extends unknown[]`) typing a rest
    /// parameter of a callable in the signature. A rest slot of one keeps the
    /// parameter as its type, so the list lifts to a Rust tuple parameter
    /// (`docs/design/variadic-callable-generics.md`, Rule A).
    pub argument_list_type_params: HashSet<smelt_hir::Symbol>,
    /// Callable-bounded type parameters read as their function type
    /// (`lowering/ty/callable_params.rs`, Rule B of
    /// `docs/design/variadic-callable-generics.md`), with the bound as written
    /// and the parts (`FArgs`, `FRet`) of the view. Keyed by the parameter,
    /// which the overload signatures of one function share with its
    /// implementation (the only declaration that reads it as a view).
    pub callable_view_type_params: HashMap<smelt_hir::Symbol, (TypeId, Vec<smelt_hir::Symbol>)>,
    /// Value types declared by class string index signatures (`[k: string]: T`).
    ///
    /// Populated when a class declaration carries a `TSIndexSignature`, and read
    /// during member/keyed access so `instance[dynamicKey]` and
    /// `instance.declaredButUnnamedMember` resolve to the index signature's value
    /// type instead of failing as an unknown class field. Declared named fields
    /// still take precedence; the index value is only the fallback shape.
    pub class_index_values: Published<HashMap<smelt_hir::Symbol, TypeId>>,
    /// What the `declare module` blocks of the crate add to each interface, by
    /// the block's module and where the addition stands.
    pub(crate) interface_additions:
        HashMap<smelt_hir::Symbol, BTreeMap<(ModuleKey, u32), crate::lowering::InterfaceAddition>>,
    /// Interface call signatures visible to later modules.
    pub interface_call_signatures: Published<HashMap<smelt_hir::Symbol, Vec<FunctionType>>>,
    /// Interface construct signatures (`new (): T`) visible to later modules.
    pub interface_construct_signatures: Published<HashMap<smelt_hir::Symbol, Vec<FunctionType>>>,
    /// Structural fields attached to callable intersection types.
    pub callable_fields: Published<HashMap<TypeId, Vec<Field>>>,
    /// Type aliases whose source surface is a callable object intersection.
    pub callable_object_aliases: Published<HashSet<smelt_hir::Symbol>>,
    /// Modeled host constructor names the crate reassigns via
    /// `globalThis.<Name> =` somewhere (the host-global override pre-pass).
    ///
    /// Populated once, crate-wide, before any module lowers, so a write in one
    /// module (an `isBlob.spec.ts`) switches on the dynamic override machinery
    /// for reads/presence guards/`new` dispatch in the module that defines the
    /// predicate (`isBlob.ts`), even though that module lowers first. A name
    /// absent from this set keeps byte-identical presence folding and native
    /// construction (pay-for-use).
    pub written_host_globals: HashSet<String>,
    /// Whether any source of the crate sets an object integrity level
    /// (`Object.freeze`, `Object.seal`, `Object.preventExtensions`,
    /// `Reflect.preventExtensions`), read or called; see
    /// `scan_sets_integrity_levels`. Only then does `Reflect.deleteProperty` ask
    /// for the level, and a keyed write through an assertion have a guard
    /// (`ExprKind::ObjectIntegrityGuard`).
    pub sets_integrity_levels: bool,
    /// Whether any source of the crate makes an iterator of its own (a
    /// generator, a `[Symbol.iterator]()`) or names `Map` or `Set`; see
    /// `scan_makes_iterators`. Without them, every value that can be iterated
    /// holds its items in a list, which a `for...of` over an untyped value walks.
    pub makes_iterators: bool,
    /// The records whose objects own the properties their type declares and no others,
    /// by name; the objects of every other record may own more
    /// (`smelt_codegen_rust::open_records`). A read of an open one at a computed key
    /// answers what is there (`deferred_index::open_record_read`). Only the lowered
    /// program tells, so this is `None` the first time, when all are taken for closed.
    pub closed_records: Option<HashSet<String>>,
    /// The records, by name, that `Object.keys`, `values` and `entries` have to ask what they
    /// own (`smelt_codegen_rust::OpenRecords::listed`). None the first time, as above.
    pub asked_records: BTreeSet<String>,
    /// The type parameters without an end of instances (`smelt_hir::endless_params`), by the
    /// name of what declares them: `unknown` in every use of the type. Only the lowered
    /// declarations tell, so this is empty the first time.
    pub endless_params: smelt_hir::endless_params::EndlessParams,
    /// Those of the members `stdout`, `stderr`, `env` and `argv` that some source of
    /// the crate names: only these does `process` read as a value carry, which a
    /// program that asks it for its version does not pay for.
    pub named_process_members: HashSet<&'static str>,
    /// Project source files that are NOT part of the crate being lowered.
    ///
    /// Canonical paths of files the manifest's source roots contain (excludes
    /// already removed) that the dependency closure did not reach. Seeded once,
    /// crate-wide, before any module lowers, so the fact is independent of
    /// lowering order.
    ///
    /// It exists to answer one question at a type reference: "is this name
    /// imported from a module that this project owns but the crate does not
    /// have?" A reference like that has no declaration to resolve against, and
    /// a nominal `Type::Class` stand-in is the worst possible answer: a nominal
    /// class erases, an erased union member makes the whole union non-concrete,
    /// and the union reaches the emitter as `SmeltUnknown` far from the reference
    /// with nothing naming the alias.
    ///
    /// Deliberately only the closure GAP: a name imported from a module the
    /// crate does have, from a bare package (`type-fest`), or from a module the
    /// manifest excludes keeps the nominal fallback. See
    /// `standards-generic-arm-and-typeof-indexed-alias.md` (in git history).
    pub project_sources_outside_crate: HashSet<String>,
    /// Rust-facing class names for source class names that are AMBIGUOUS across
    /// the crate, keyed by module then by source class name.
    ///
    /// Class identity in HIR is the class's name symbol (`Type::Class { name }`),
    /// and method resolution goes from that symbol back to the class item. Two
    /// modules exporting a class of the same name therefore interned ONE symbol
    /// for two different classes, and every method of the loser reported
    /// "unknown class method" — Hono's two `Node` classes
    /// (`router/trie-router/node.ts` and `router/reg-exp-router/node.ts`) are
    /// the case that found it, and it stopped the router slice transpiling
    /// outright.
    ///
    /// The transpiler computes this before any module lowers, so the answer
    /// cannot depend on lowering order: a name declared by exactly one module
    /// is absent here and keeps its bare spelling (so every existing golden is
    /// byte-identical), and a name declared by several gets the ordinal suffix
    /// scheme `manifest_module_names` already uses for module bodies — the last
    /// declaring module keeps the bare name, earlier ones become `Node_1`,
    /// `Node_2`, ...
    ///
    /// Only the RUST RENDERING changes. The source spelling stays the recorded
    /// original name (`krate.names`), because that is what reflection reads:
    /// `instanceof` and `__smelt_class` must still answer `Node`.
    pub type_renames: HashMap<ModuleKey, HashMap<String, String>>,
    /// Every type name some module of the crate declares at its top level.
    ///
    /// A block-local declaration (a class in a test callback) must not take
    /// one of these spellings as its Rust name: the top-level declaration may
    /// lower later, in another module, and claim the same symbol, which MIR
    /// rejects as two classes of one name; ts-pattern's
    /// `class A` in a test callback and at the top of another test file).
    pub top_level_type_names: HashSet<String>,
    /// Every member name a class, interface, object type or object literal of a
    /// lowered module declares, the cheap first question of "does the receiver own this call".
    pub declared_member_names: HashSet<String>,
    /// The member names some module of the crate answers with a getter. Every
    /// module's are known before any is lowered, so a read through an interface
    /// whose getter another module supplies finds its name here.
    pub(crate) declared_getter_names: HashSet<String>,
    /// Class expressions whose name is visible only inside their own body.
    ///
    /// `globalThis.File = class File extends Blob {}` binds `File` for the class
    /// body and nowhere else, so another module's `File` is still the host class.
    pub local_class_expressions: HashSet<smelt_hir::Symbol>,
    /// Crate-unique module identity for each module path.
    ///
    /// A module-private helper's Rust item name has to stay distinct after every
    /// source module is emitted into ONE generated crate — several modules
    /// legitimately spell a helper `lazyImplementation` — so the name is
    /// qualified by its module. It must not be qualified by `self.path`, the path
    /// the compiler was handed: that is absolute in a manifest build, so generated
    /// output would not be reproducible across checkouts.
    ///
    /// The transpiler fills this from `manifest_module_names`, the collision-free
    /// module identities it already computes for module BODIES (`node`,
    /// `node_1`, ...), so the qualifier is the same everywhere the crate is
    /// built. Empty when a module is lowered on its own (a unit test,
    /// `dump-hir`), and then the path is used as before.
    pub module_identities: HashMap<String, String>,
    /// The directory of the project's manifest. A name derived from where a
    /// declaration is written spells its module from here
    /// ([`Self::project_relative`]); empty when a module is lowered on its own.
    pub project_dir: std::path::PathBuf,
    /// Module-level `const X = Symbol(..)` bindings, recorded crate-wide by
    /// [`crate::record_module_declarations`] before any module body is lowered:
    /// the symbol's value spelling.
    ///
    /// A unique symbol bound once at module level is a static member name
    /// (`class C { get [K]() {..} }`, `c[K]`). An import cycle can lower a
    /// consumer of `K` before `K`'s own module, so the consumer could not
    /// otherwise know which member `c[K]` names; this table is what lets it.
    pub predeclared_unique_symbols: HashMap<QualifiedExport, String>,
}

/// `path` as seen from the project's directory, with `/` between its parts: the
/// same wherever the project lies. A file outside the project starts with `..`.
///
/// Everything a build writes names a source so.
#[must_use]
pub fn project_relative(project_dir: &std::path::Path, path: &std::path::Path) -> String {
    let from = located(project_dir);
    let to = located(path);
    let (from, to) = (from.components(), to.components());
    let shared = from
        .clone()
        .zip(to.clone())
        .take_while(|(left, right)| left == right)
        .count();
    let up = from.skip(shared).map(|_| "..".into());
    let down = to
        .skip(shared)
        .map(|part| part.as_os_str().to_string_lossy());
    up.chain(down)
        .collect::<Vec<std::borrow::Cow<'_, str>>>()
        .join("/")
}

/// The real place of `path`. What is not on disk is found from the folder that
/// is: a typed version of a package has a path and no file.
fn located(path: &std::path::Path) -> std::path::PathBuf {
    let whole = std::path::absolute(if path.as_os_str().is_empty() {
        std::path::Path::new(".")
    } else {
        path
    })
    .unwrap_or_else(|_| path.to_path_buf());
    whole
        .ancestors()
        .find_map(|there| Some((there.canonicalize().ok()?, whole.strip_prefix(there).ok()?)))
        .map_or_else(|| whole.clone(), |(there, rest)| there.join(rest))
}

impl HirCtx {
    /// [`project_relative`] of this project.
    pub(crate) fn project_relative(&self, path: &str) -> String {
        project_relative(&self.project_dir, std::path::Path::new(path))
    }

    /// Find which declarations a module lowered earlier imports, given the
    /// `paths` of the crate's modules in the order they lower.
    ///
    /// Returns, in that order, the path of each module with such a declaration,
    /// after the path of the first module that imports one from it: right before
    /// that one lowers, the other is due for
    /// [`declare_early_bindings`](crate::declare_early_bindings). The modules must
    /// be recorded already
    /// ([`record_module_declarations`](crate::record_module_declarations)),
    /// which is when an `export default` of an imported binding is known to
    /// copy it ([`crate::ModuleGraph::copy_changing_default_imports`]).
    pub fn find_early_declarations<'a>(
        &mut self,
        paths: impl IntoIterator<Item = &'a str>,
    ) -> Vec<(String, String)> {
        self.module_graph.copy_changing_default_imports();
        let paths = paths.into_iter().collect::<Vec<_>>();
        let order = paths
            .iter()
            .map(|path| self.module_key(path))
            .collect::<Vec<_>>();
        let early = self.module_graph.early_declarations(&order);
        self.early_declarations.clear();
        let mut due = Vec::new();
        for (index, module) in self.module_graph.imported_first(early, &order) {
            let (Some(path), Some(importer), Some(key)) = (
                paths.get(index),
                paths.get(module.first_importer),
                order.get(index),
            ) else {
                continue;
            };
            due.push(((*importer).to_owned(), (*path).to_owned()));
            self.early_declarations.insert(key.clone(), module.names);
        }
        due
    }

    /// Find the module bindings whose value some code can change, from what
    /// each module reads and writes
    /// ([`record_module_references`](crate::record_module_references)), and
    /// drop those facts: nothing else asks them afterwards.
    pub fn find_changing_bindings(&mut self) {
        let references = std::mem::take(&mut self.module_references);
        self.changing_bindings = self.module_graph.changing_bindings(&references);
    }

    /// The calls of prototype members that can run where nothing installs them.
    fn uninstalled_reads(&mut self, loaded: &[crate::LoadedModule<'_>]) -> EarlyReads {
        if self.prototype_members.is_empty() {
            return EarlyReads::default();
        }
        let loaded = loaded
            .iter()
            .flat_map(|module| &module.order)
            .map(|path| self.module_key(path))
            .collect();
        self.module_graph.uninstalled_reads(
            &self.evaluated_together,
            &loaded,
            &self.module_references,
        )
    }

    /// Record the modules each run of the program evaluates, by path.
    pub fn record_runs(&mut self, runs: &[crate::ProgramRun<'_>]) {
        self.evaluated_together = runs
            .iter()
            .map(|run| {
                run.order
                    .iter()
                    .map(|path| self.module_keys.of_path(path).clone())
                    .collect()
            })
            .collect();
    }

    /// Find the reads that can run before the module of the binding they read is
    /// evaluated, given the `paths` of the crate's modules in evaluation order
    /// and what each reads
    /// ([`record_module_references`](crate::record_module_references)), and
    /// the bindings one module assigns that another declares.
    ///
    /// Evaluating a module of `loaded` is an order of its own: the modules that
    /// asked for it may not have finished.
    pub fn find_early_reads<'a>(
        &mut self,
        paths: impl IntoIterator<Item = &'a str>,
        loaded: &[crate::LoadedModule<'_>],
    ) {
        let mut keys = |order: &[&str]| -> Vec<ModuleKey> {
            order.iter().map(|path| self.module_key(path)).collect()
        };
        let mut orders = vec![keys(&paths.into_iter().collect::<Vec<_>>())];
        for module in loaded {
            let (order, running) = (keys(&module.order), keys(&module.running));
            let finished = order.iter().filter(|key| !running.contains(key));
            orders.push(finished.chain(&running).cloned().collect());
            // What asks for the module finds it not evaluated until then.
            let root = order.last().cloned();
            orders.push(running.iter().cloned().chain(root).collect());
            orders.push(order);
        }
        let mut early = EarlyReads::default();
        for order in orders {
            early.add(
                self.module_graph
                    .early_reads(&order, &self.module_references),
            );
        }
        early.add(self.uninstalled_reads(loaded));
        #[expect(
            clippy::iter_over_hash_type,
            reason = "each module loses reads of its own"
        )]
        for (module, reads) in &mut early.reads {
            if let Some(written) = self.class_copies.of(module) {
                reads.retain(|(start, path), _| !written.compares(*start, path));
            }
        }
        self.early_reads = early;
        self.assigned_elsewhere = self
            .module_graph
            .assigned_elsewhere(&self.module_references);
    }

    /// Create a new empty HIR context.
    #[must_use]
    pub fn new() -> Self {
        Self {
            krate: HirCrate::new(),
            type_declarations: crate::type_declarations::TypeDeclarationIndex::default(),
            module_keys: ModuleKeys::default(),
            module_graph: crate::ModuleGraph::default(),
            loaded_modules: crate::loaded_modules::LoadedModules::default(),
            prototype_members: crate::prototype_members::PrototypeMembers::default(),
            class_copies: crate::class_copies::ClassCopies::default(),
            untyped_places: HashMap::new(),
            given_sources: HashMap::new(),
            replaced_classes: HashMap::new(),
            reserved_frames: HashMap::new(),
            evaluated_together: Vec::new(),
            module_files: HashMap::new(),
            module_bindings: HashMap::new(),
            early_declarations: HashMap::new(),
            reserved_items: HashMap::new(),
            body_return_types: HashMap::new(),
            computed_base_classes: HashSet::new(),
            module_references: HashMap::new(),
            early_reads: EarlyReads::default(),
            initializers: AddInitializer::Unnamed,
            changing_bindings: HashSet::new(),
            assigned_elsewhere: HashSet::new(),
            evaluation_markers: HashMap::new(),
            early_read_checks: HashMap::new(),
            set_global_checks: HashMap::new(),
            evaluation_statics: HashMap::new(),
            binding_cells: HashMap::new(),
            evaluation_frames: HashMap::new(),
            module_class_frames: HashMap::new(),
            const_literals: Published::default(),
            ambient_modules: indexmap::IndexSet::new(),
            unchecked_generic_returns: HashSet::new(),
            deferred_returns: HashMap::new(),
            absent_static_storage: HashSet::new(),
            unassigned_module_slots: HashSet::new(),
            assignment_proofs: HashMap::new(),
            exported_literals: crate::lowering::ExportedLiterals::default(),
            record_reads: RecordReadFacts::default(),
            own_method_fields: crate::OwnMethodFields::default(),
            void_answers: VoidAnswers::Dropped,
            abstract_members: crate::AbstractMembers::default(),
            private_names: crate::PrivateNames::default(),
            class_objects: crate::ClassObjects::default(),
            error_options: crate::ErrorOptions::default(),
            type_only_brands: crate::TypeOnlyBrands::default(),
            absent_frame_fields: HashSet::new(),
            item_predicates: HashMap::new(),
            array_tests: HashSet::new(),
            global_object_aliases: HashSet::new(),
            object_namespaces: Published::default(),
            object_consts: Published::default(),
            identity_slots: HashMap::new(),
            identity_slot_log: Vec::new(),
            reassignable_globals: HashSet::new(),
            assertion_view_slots: HashMap::new(),
            nested_written_globals: HashSet::new(),
            namespace_structs: HashMap::new(),
            object_value_collections: Published::default(),
            const_collections: Published::default(),
            enums: Published::default(),
            overloads: Published::default(),
            generic_signatures: HashMap::new(),
            function_rests: Published::default(),
            date_returning_functions: HashSet::new(),
            type_alias_fields: Published::default(),
            class_type_params: HashMap::new(),
            recursive_records: HashMap::new(),
            class_constructor_params: HashMap::new(),
            class_bases: HashMap::new(),
            declared_class_members: HashMap::new(),
            declared_interfaces: HashMap::new(),
            container_classes_declared: false,
            receiver_predicates: HashMap::new(),
            this_members: HashMap::new(),
            derived_records: HashMap::new(),
            element_carried_type_params: HashSet::new(),
            argument_list_type_params: HashSet::new(),
            callable_view_type_params: HashMap::new(),
            interface_extends: Published::default(),
            interface_index_values: Published::default(),
            class_index_values: Published::default(),
            interface_additions: HashMap::new(),
            interface_call_signatures: Published::default(),
            interface_construct_signatures: Published::default(),
            callable_fields: Published::default(),
            callable_object_aliases: Published::default(),
            written_host_globals: HashSet::new(),
            sets_integrity_levels: false,
            makes_iterators: false,
            closed_records: None,
            asked_records: BTreeSet::new(),
            endless_params: smelt_hir::endless_params::EndlessParams::default(),
            named_process_members: HashSet::new(),
            project_sources_outside_crate: HashSet::new(),
            type_renames: HashMap::new(),
            top_level_type_names: HashSet::new(),
            declared_member_names: HashSet::new(),
            declared_getter_names: HashSet::new(),
            local_class_expressions: HashSet::new(),
            module_identities: HashMap::new(),
            project_dir: std::path::PathBuf::new(),
            predeclared_unique_symbols: HashMap::new(),
        }
    }
}

/// What the whole program says a module does with some things, which each parse
/// of it writes as what they are.
#[derive(Debug, Clone, Copy, Default)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "a plain pub would trip rustc's unreachable_pub instead"
)]
pub(crate) struct Rewrites<'c> {
    /// Where its code does not have the type it says.
    pub(crate) untyped: Option<&'c HashSet<(u32, u32)>>,
    /// The modules it asks for.
    pub(crate) loaded: Option<&'c crate::loaded_modules::NamespaceUses>,
    /// The members the program gives to prototypes.
    pub(crate) members: Option<&'c crate::prototype_members::MemberUses>,
    /// The copies of its functions that make a class from a class.
    pub(crate) copies: Option<&'c crate::class_copies::WrittenCopies>,
    /// The class decorators whose answer is known, and whether one can add an
    /// initializer.
    pub(crate) replaced: Option<(&'c crate::replaced_classes::KnownAnswers, AddInitializer)>,
}

impl HirCtx {
    /// The key of the module at `path`, which stays the same for this whole
    /// compile.
    pub fn module_key(&mut self, path: &str) -> ModuleKey {
        self.module_keys.of_path(path).clone()
    }

    /// Records where the code of the module at `path` does not have the type it says: it
    /// names a member that the type of an object leaves out, or gives another result.
    pub fn record_untyped_place(&mut self, path: &str, place: (u32, u32)) {
        let key = self.module_key(path);
        self.untyped_places.entry(key).or_default().insert(place);
    }

    /// What each parse of the module at `path` writes differently.
    pub(crate) fn rewrites(&self, path: &str) -> Rewrites<'_> {
        let Some(key) = self.module_keys.0.get(path) else {
            return Rewrites::default();
        };
        Rewrites {
            untyped: self.untyped_places.get(key),
            loaded: self.loaded_modules.uses(key),
            members: self.prototype_members.uses(key),
            copies: self.class_copies.of(key),
            replaced: (self.replaced_classes.get(key)).map(|known| (known, self.initializers)),
        }
    }

    /// The item of the declaration `declared`, once its module published it.
    pub(crate) fn declared_item(&self, declared: &QualifiedExport) -> Option<ItemId> {
        self.module_bindings
            .get(&declared.module)?
            .get(&declared.name)
            .copied()
    }

    /// Publish the items of a module another frontend lowered, at `path`: each
    /// name is a binding it exports, so a TypeScript import of it binds through
    /// the module like any other.
    pub fn publish_foreign_module(
        &mut self,
        path: &str,
        items: impl IntoIterator<Item = (String, ItemId)>,
    ) {
        let key = self.module_key(path);
        let bindings = items.into_iter().collect::<BTreeMap<_, _>>();
        self.module_graph.record(
            key.clone(),
            crate::ModuleRecord::of_names(bindings.keys().cloned()),
        );
        self.module_bindings.insert(key, bindings);
    }

    /// Decides, over every TypeScript `(path, source)` of the crate, which
    /// arrow-valued class fields lower as methods (decision F of
    /// `docs/design/decisions-2026-12.md`), and which property names the
    /// program observes, for the type-only brands of decision G. Notes too whether
    /// the program reads what a `void` function answers. Without
    /// checker facts no field and no brand qualifies. `is_imported_elsewhere` tells that
    /// code which is not among `sources` can import what they export.
    pub fn decide_own_method_fields(
        &mut self,
        sources: &[(&str, &str)],
        facts: Option<&smelt_ts_model::TsTypeFacts>,
        is_imported_elsewhere: bool,
    ) {
        if facts.is_some_and(smelt_ts_model::TsTypeFacts::reads_void_results) {
            self.void_answers = VoidAnswers::Read;
        }
        self.own_method_fields = crate::analyze_own_method_fields(sources, facts);
        self.abstract_members = crate::analyze_abstract_members(sources, facts);
        self.private_names = crate::analyze_private_names(sources, facts);
        self.type_only_brands = crate::analyze_type_only_brands(sources, facts);
        self.class_objects = crate::analyze_class_objects(sources);
        self.error_options = crate::analyze_error_options(sources, facts, is_imported_elsewhere);
    }

    /// Rewrites the fields of `program` (declared in `path`) that lower as
    /// methods into methods at the same spans, and the abstract members a
    /// subclass answers another way, and spells apart the private names a class
    /// shares with its base, before lowering.
    pub(crate) fn rewrite_own_method_fields<'a>(
        &self,
        program: &mut oxc::ast::ast::Program<'a>,
        allocator: &'a oxc::allocator::Allocator,
        path: &str,
    ) {
        self.own_method_fields.rewrite(program, allocator, path);
        self.abstract_members.rewrite(program, allocator, path);
        self.private_names.rewrite(program, allocator, path);
    }

    /// Whether the member declared at `start` in `path` is an arrow field
    /// rewritten into a method (an own property of every instance).
    pub(crate) fn is_own_method(&self, path: &str, start: u32) -> bool {
        self.own_method_fields.contains(path, start)
    }

    /// The latest interface named `name` among the crate's items: the
    /// declaration lowered last, so a source `.ts` refines the generated
    /// `.d.ts` lowered before it. Indexed (`crate::type_declarations`).
    pub(crate) fn latest_interface(
        &self,
        name: smelt_hir::Symbol,
    ) -> Option<&smelt_hir::Interface> {
        self.type_declarations
            .latest_interface(&self.krate.items, name)
    }

    /// The latest type alias named `name` among the crate's items; see
    /// [`Self::latest_interface`].
    pub(crate) fn latest_type_alias(
        &self,
        name: smelt_hir::Symbol,
    ) -> Option<&smelt_hir::TypeAlias> {
        self.type_declarations
            .latest_type_alias(&self.krate.items, name)
    }

    /// Whether the type declaration named `name` lowered last is an alias
    /// (`true`) or an interface (`false`); `None` when there is neither.
    pub(crate) fn latest_declaration_is_alias(&self, name: smelt_hir::Symbol) -> Option<bool> {
        self.type_declarations
            .latest_is_alias(&self.krate.items, name)
    }

    /// The latest class named `name` among the crate's items; see
    /// [`Self::latest_interface`].
    pub(crate) fn latest_class(&self, name: smelt_hir::Symbol) -> Option<&smelt_hir::Class> {
        self.type_declarations.latest_class(&self.krate.items, name)
    }

    /// The first class named `name` among the crate's items.
    pub(crate) fn first_class(&self, name: smelt_hir::Symbol) -> Option<&smelt_hir::Class> {
        self.type_declarations.first_class(&self.krate.items, name)
    }

    /// Every class and interface item named `name`, in no particular order.
    pub(crate) fn records_named(&self, name: smelt_hir::Symbol) -> Vec<&smelt_hir::Item> {
        self.type_declarations
            .records_named(&self.krate.items, name)
    }

    /// Whether the crate declares a class, interface or type alias named
    /// `name`.
    pub(crate) fn declares_type_named(&self, name: smelt_hir::Symbol) -> bool {
        self.type_declarations
            .declares_type_named(&self.krate.items, name)
    }

    /// Whether the crate declares a class, interface or type alias named `name` at
    /// another place than `at`.
    pub(crate) fn declares_type_elsewhere(&self, name: smelt_hir::Symbol, at: Span) -> bool {
        self.type_declarations
            .declares_type_elsewhere(&self.krate.items, name, at)
    }

    /// Record that `krate.items` was truncated to `len` items.
    pub(crate) fn items_truncated_to(&self, len: usize) {
        self.type_declarations.forget_from(len);
    }

    /// Forget every fact recorded about an item from the `len`th on, after
    /// `krate.items` was truncated to `len` items: a later item takes the id
    /// again, and must not inherit what the discarded one had.
    pub(crate) fn items_discarded_from(&mut self, len: usize) {
        self.items_truncated_to(len);
        let kept = |item: &ItemId| usize::try_from(item.0).is_ok_and(|index| index < len);
        self.reserved_items.retain(|_, item| kept(item));
        self.evaluation_markers.retain(|_, item| kept(item));
        self.early_read_checks
            .retain(|(marker, _), check| kept(marker) && kept(check));
        self.set_global_checks.retain(|_, check| kept(check));
        self.module_class_frames.retain(|_, (item, _)| kept(item));
        self.unchecked_generic_returns.retain(|item| kept(item));
        self.deferred_returns.retain(|item, _| kept(item));
        self.absent_static_storage.retain(|item| kept(item));
        self.unassigned_module_slots.retain(|item| kept(item));
        self.item_predicates.retain(|item, _| kept(item));
        self.array_tests.retain(|item| kept(item));
        self.reassignable_globals.retain(|item| kept(item));
        self.assertion_view_slots.retain(|item, _| kept(item));
        self.nested_written_globals.retain(|item| kept(item));
        self.date_returning_functions.retain(|item| kept(item));
        self.module_bindings.retain(|_, bindings| {
            bindings.retain(|_, item| kept(item));
            true
        });
    }
}

impl Default for HirCtx {
    /// Create a new HIR context (same as `new`).
    fn default() -> Self {
        Self::new()
    }
}
