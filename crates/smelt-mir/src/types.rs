//! Core MIR type definitions and structures.
//!
//! This module defines the fundamental types and structures used in the MIR representation,
//! including functions, basic blocks, locals, and various statements and expressions.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use smelt_hir::{BodyId, Language, Span, Symbol, Type, TypeId, Visibility};

/// Unique identifier for a function in MIR: the function's position in
/// [`Mir::functions`].
///
/// `#[non_exhaustive]` makes the tuple constructor private to this crate: other
/// crates can read `.0` but can only obtain a real id from MIR itself (a
/// function's `id`, a callee, a class member table), so they cannot fabricate
/// one that indexes the wrong function. Inside this crate, ids are handed out
/// only by [`Mir::push_function`] and the lowering's reserved function slots,
/// both of which make `mir.functions[id.0].id == id` true by construction.
/// [`FuncId::SYNTHETIC`] names a body that is not in the table at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub struct FuncId(pub u32);

impl FuncId {
    /// The id of a synthetic function the backend builds around a body that is
    /// not in [`Mir::functions`] (a closure emitted as a function). It indexes
    /// nothing, so [`Mir::function`] answers `None` for it.
    pub const SYNTHETIC: Self = Self(u32::MAX);

    /// This id as a position in [`Mir::functions`].
    #[must_use]
    pub fn index(self) -> usize {
        usize::try_from(self.0).unwrap_or(usize::MAX)
    }
}

impl LocalId {
    /// This id as a position in a body's `locals`.
    #[must_use]
    pub fn index(self) -> usize {
        usize::try_from(self.0).unwrap_or(usize::MAX)
    }
}

impl BlockId {
    /// This id as a position in a body's `blocks`.
    #[must_use]
    pub fn index(self) -> usize {
        usize::try_from(self.0).unwrap_or(usize::MAX)
    }
}

impl ClosureId {
    /// This id as a position in [`Mir::closures`].
    #[must_use]
    pub fn index(self) -> usize {
        usize::try_from(self.0).unwrap_or(usize::MAX)
    }
}

/// Unique identifier for a basic block in MIR.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct BlockId(pub u32);

/// Unique identifier for a local variable in MIR.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct LocalId(pub u32);

/// Unique identifier for a closure in MIR.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ClosureId(pub u32);

/// A replacement argument passed to array splice-style MIR operations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MirListSpliceItem {
    /// Replacement operand or array operand when `spread` is true.
    pub value: Operand,
    /// Whether the source argument used JavaScript spread syntax.
    pub spread: bool,
}

/// What the runtime may call on an object of the program while it does something else.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObjectProtocols {
    /// Whether an object may convert itself to a primitive: some class, interface or
    /// object literal declares a `toString`, a `valueOf` or a `[Symbol.toPrimitive]`.
    /// Where none does, every object converts by the inherited rule and the runtime
    /// carries no other.
    pub convert: bool,
    /// Whether iterating an untyped value may run code: the program has a generator, or
    /// an object with a method that makes an iterator.
    pub iterate: bool,
}

impl ObjectProtocols {
    /// Whether no object has one.
    #[must_use]
    pub const fn is_none(&self) -> bool {
        !self.convert && !self.iterate
    }
}

/// The MIR representation of a crate, containing all functions, classes, and interfaces.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mir {
    /// All functions in the crate.
    pub functions: Vec<MirFunction>,
    /// All classes in the crate.
    pub classes: Vec<MirClass>,
    /// All interfaces in the crate.
    pub interfaces: Vec<MirInterface>,
    /// All closure bodies in the crate.
    pub closures: Vec<MirClosure>,
    /// Module-level mutable globals lifted from source `let`/`var` bindings.
    ///
    /// Populated during HIR lowering from every [`smelt_hir::Item::MutableGlobal`]
    /// in the crate. `Rvalue::GlobalGet`/`Rvalue::GlobalSet` reference entries by
    /// index, and codegen emits one thread-local cell per entry.
    pub globals: Vec<MirGlobal>,
    /// Source path of every file the crate was lowered from, keyed by the
    /// [`smelt_hir::FileId`] its spans carry.
    ///
    /// MIR is flattened, so once lowering is done a diagnostic has a span but
    /// no way to say WHICH file it points into. Every `Span` carries a
    /// `FileId`, and the HIR crate's modules carry `FileId -> path`, so this
    /// preserves that one mapping across the boundary. It exists so an
    /// `EmitError` can name its site: before it, a codegen blocker in a closure
    /// could only report `<unnamed>`, and pinning one in a corpus the size of
    /// Hono took a manifest-level bisection.
    pub file_paths: HashMap<smelt_hir::FileId, String>,
    /// Type interner for interned types.
    pub types: smelt_hir::TypeInterner,
    /// Symbol interner for interned identifiers.
    pub symbols: smelt_hir::SymbolInterner,
    /// Original source spellings for symbols that were normalized internally.
    pub names: smelt_hir::OriginalNameTable,
    /// [`smelt_hir::Crate::literal_texts`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub literal_texts: smelt_hir::literal_texts::LiteralTextNotes,
    /// [`smelt_hir::Crate::column_marks`].
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub column_marks: smelt_hir::column_marks::ColumnMarks,
    /// Those a function declares to return, or its promise to settle to.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub literal_answers: std::collections::BTreeMap<FuncId, smelt_hir::literal_texts::LiteralTexts>,
    /// The literal unions that are enums, which [`smelt_hir::Type::Variants`] names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<smelt_hir::literal_texts::TextUnion>,
    /// Record fields stored as accessors; see
    /// [`smelt_hir::Crate::accessor_fields`].
    #[serde(default)]
    pub accessor_fields: Vec<(Symbol, Symbol)>,
    /// [`smelt_hir::Crate::container_classes`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub container_classes: Vec<(Symbol, String)>,
    /// Whether some module has a state of its own, because code asks for it while
    /// it runs or because evaluating it waits ([`smelt_hir::Module::on_demand`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_module_states: bool,
    /// The names of the getters a record of the program can store.
    #[serde(default)]
    pub stored_getters: crate::GetterNames,
    /// These and the names of the getters the classes declare.
    #[serde(default)]
    pub declared_getters: crate::GetterNames,
    /// The names of the properties of the program with a getter or a setter.
    #[serde(default)]
    pub accessor_names: crate::GetterNames,
    /// Those with a setter.
    #[serde(default)]
    pub setter_names: crate::GetterNames,
    /// [`smelt_hir::Crate::keyed_record_reads`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keyed_record_reads: Vec<(TypeId, TypeId)>,
    /// [`smelt_hir::Crate::open_keyed_records`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub open_keyed_records: Vec<Symbol>,
    /// What the runtime may call on an object of the program.
    #[serde(default, skip_serializing_if = "ObjectProtocols::is_none")]
    pub object_protocols: ObjectProtocols,
    /// Optional record fields whose key presence the program observes, as
    /// `(record name, field name)`, sorted by symbol id: stored as a three-state presence
    /// value instead of an `Option`; see [`crate::presence`].
    #[serde(default)]
    pub presence_fields: Vec<(Symbol, Symbol)>,
    /// Records that keep the properties of a typed JSON decode their type
    /// does not declare, sorted by symbol id; see [`crate::json_extras`].
    #[serde(default)]
    pub json_extras_records: Vec<Symbol>,
    /// The types inherited member copies are emitted at: a base class's method
    /// or constructor re-emitted into a subclass with the base's type
    /// parameters substituted by the subclass's arguments. No function holds
    /// them, so they are listed here for every pass that walks the program's
    /// type positions ([`Mir::visit_types`]): codegen declares the unions and
    /// demands the runtime these copies spell from that walk.
    #[serde(default)]
    pub inherited_member_types: Vec<TypeId>,
    /// Function-item keys (HIR item indexes, as in
    /// [`MirClosure::function_item_key`]) of JavaScript constructors; see
    /// [`smelt_hir::Crate::constructible_functions`].
    #[serde(default)]
    pub constructible_function_items: std::collections::BTreeSet<usize>,
    /// The value of a generic function item with no type argument chosen, by
    /// function-item key, for each item the program reads at an instance
    /// (`smelt_codegen_rust::settle_declared_values`).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub declared_item_values: std::collections::BTreeMap<usize, DeclaredValue>,
    /// Functions no other module can name, from
    /// [`smelt_hir::Crate::private_functions`].
    #[serde(default)]
    pub private_functions: std::collections::BTreeSet<FuncId>,
    /// The parameters of the methods of Python classes, from
    /// [`smelt_hir::Crate::python_methods`].
    #[serde(default)]
    pub python_methods: std::collections::BTreeMap<FuncId, smelt_hir::PyMethodParameters>,
    /// How each test module's tests run, carried from
    /// [`smelt_hir::Crate::test_plans`]: its bodies are the
    /// [`HirOrigin::Body`] of the functions it names.
    #[serde(default)]
    pub test_plans: Vec<smelt_hir::TestPlan>,
    /// Whether the backend's argument-list settle pass already ran
    /// (`smelt_codegen_rust::settle_argument_lists`): every argument-list
    /// type parameter left in the program then lifts.
    #[serde(default)]
    pub argument_lists_settled: bool,
    /// The records whose type argument is erased only because it holds a
    /// function (`smelt_codegen_rust::settle_function_arguments`): `Slot<unknown>`
    /// where the program says `Slot<() => void>`. A union of the parameter keeps
    /// all its arms there; it does not at an `unknown` of the program's own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub function_instances: Vec<TypeId>,
    /// Name and call-site lookups, built on first use; see [`crate::index`].
    #[serde(skip)]
    pub index: crate::index::MirIndex,
}

/// A module-level mutable global lowered from a source `let`/`var` binding.
///
/// Carries the binding's name, primitive type, and literal initializer. Codegen
/// mangles a per-program thread-local cell name from `name` and the global's
/// index so cross-module bindings that share a source name stay distinct.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MirGlobal {
    /// The binding's name symbol.
    pub name: Symbol,
    /// The binding's type.
    pub ty: TypeId,
    /// How the binding's initial value is produced.
    pub init: MirGlobalInit,
}

/// How a mutable global's cell is initialized in generated Rust.
///
/// A `thread_local!` initializer is an arbitrary Rust expression evaluated once
/// per thread on first access, so both forms below are legal there; the split
/// only records whether the value is a constant or has to be computed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum MirGlobalInit {
    /// A constant, emitted inline (and inside a `const` block where the type
    /// allows it).
    Constant(Constant),
    /// A call to the synthesized nullary initializer function the frontend
    /// built from the binding's initializer expression.
    Call(FuncId),
}

/// The value of a generic function item with no type argument chosen. No body
/// constructs its closure: it is what the item's one erased value calls,
/// whichever instance is erased first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeclaredValue {
    /// The wrapper that calls the item.
    pub closure: ClosureId,
    /// Its function type.
    pub ty: TypeId,
}

impl Mir {
    /// Whether `closure` is the declared value of a function item
    /// ([`Self::declared_item_values`]), which no body constructs.
    #[must_use]
    pub fn is_declared_value(&self, closure: &MirClosure) -> bool {
        closure
            .function_item_key
            .and_then(|key| self.declared_item_values.get(&key))
            .is_some_and(|declared| declared.closure == closure.id)
    }

    /// Creates a new empty MIR crate with the given type and symbol interners.
    #[must_use]
    pub fn new(
        types: smelt_hir::TypeInterner,
        symbols: smelt_hir::SymbolInterner,
        names: smelt_hir::OriginalNameTable,
    ) -> Self {
        Self {
            functions: Vec::new(),
            classes: Vec::new(),
            interfaces: Vec::new(),
            closures: Vec::new(),
            globals: Vec::new(),
            file_paths: HashMap::new(),
            types,
            symbols,
            names,
            literal_texts: Vec::new(),
            column_marks: smelt_hir::column_marks::ColumnMarks::new(),
            literal_answers: std::collections::BTreeMap::new(),
            variants: Vec::new(),
            accessor_fields: Vec::new(),
            container_classes: Vec::new(),
            has_module_states: false,
            stored_getters: crate::GetterNames::default(),
            declared_getters: crate::GetterNames::default(),
            accessor_names: crate::GetterNames::default(),
            setter_names: crate::GetterNames::default(),
            keyed_record_reads: Vec::new(),
            open_keyed_records: Vec::new(),
            object_protocols: ObjectProtocols::default(),
            presence_fields: Vec::new(),
            json_extras_records: Vec::new(),
            inherited_member_types: Vec::new(),
            constructible_function_items: std::collections::BTreeSet::new(),
            declared_item_values: std::collections::BTreeMap::new(),
            private_functions: std::collections::BTreeSet::new(),
            python_methods: std::collections::BTreeMap::new(),
            test_plans: Vec::new(),
            argument_lists_settled: false,
            function_instances: Vec::new(),
            index: crate::index::MirIndex::default(),
        }
    }

    /// The class that stands for the built-in container `name` as a base
    /// class, when the program extends that built-in.
    #[must_use]
    pub fn container_class(&self, name: &str) -> Option<Symbol> {
        self.container_classes
            .iter()
            .find(|(_, builtin)| builtin == name)
            .map(|(class, _)| *class)
    }

    /// Adds a function to the MIR and returns its ID.
    ///
    /// The id is the function's position, and it is written into
    /// `function.id` here, whatever the caller put there: the table, not the
    /// caller, decides it, so `functions[id].id == id` holds for every push.
    /// The id saturates to `u32::MAX` if the count does not fit in `u32`.
    pub fn push_function(&mut self, mut function: MirFunction) -> FuncId {
        let id = FuncId(len_to_u32(self.functions.len(), "MIR function count"));
        function.id = id;
        self.functions.push(function);
        id
    }

    /// Adds a closure to the MIR and returns its ID, writing it into
    /// `closure.id` as [`Self::push_function`] does.
    ///
    /// The id saturates to `u32::MAX` if the count does not fit in `u32`.
    /// Lowering builds closures through its own table, so only tests that
    /// assemble MIR by hand call this.
    #[cfg(test)]
    pub(crate) fn push_closure(&mut self, mut closure: MirClosure) -> ClosureId {
        let id = ClosureId(len_to_u32(self.closures.len(), "MIR closure count"));
        closure.id = id;
        self.closures.push(closure);
        id
    }

    /// The function `id` names, or `None` when it is out of range (or
    /// [`FuncId::SYNTHETIC`]).
    #[must_use]
    pub fn function(&self, id: FuncId) -> Option<&MirFunction> {
        self.functions.get(id.index())
    }

    /// The type parameters a call of `function` gives arguments to: its own, or
    /// the constructed class's for a constructor.
    #[must_use]
    pub fn own_type_params<'mir>(
        &'mir self,
        function: &'mir MirFunction,
    ) -> &'mir [smelt_hir::TypeParamDef] {
        let HirOrigin::ClassConstructor { class, .. } = function.origin else {
            return &function.type_params;
        };
        self.classes
            .iter()
            .find(|candidate| candidate.name == class)
            .map_or(&[], |candidate| &candidate.type_params)
    }

    /// The closure `id` names, or `None` when it is out of range.
    #[must_use]
    pub fn closure(&self, id: ClosureId) -> Option<&MirClosure> {
        self.closures.get(id.index())
    }

    /// The mutable global at `index` in [`Self::globals`], or `None` when it
    /// is out of range.
    #[must_use]
    pub fn global(&self, index: u32) -> Option<&MirGlobal> {
        self.globals
            .get(usize::try_from(index).unwrap_or(usize::MAX))
    }
}

/// MIR representation of a closure body and explicit environment.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "orthogonal source closure flags are preserved independently through MIR, as on `MirFunction`"
)]
pub struct MirClosure {
    /// Unique closure identifier.
    pub id: ClosureId,
    /// The expression that makes it, which [`Mir::literal_texts`] may say more of.
    pub span: Span,
    /// The HIR body it was lowered from.
    pub body: BodyId,
    /// Parameter local IDs.
    pub params: Vec<LocalId>,
    /// Index of the packed rest parameter, if this closure came from `...args`.
    pub rest: Option<usize>,
    /// Number of leading parameters a call may not omit (those before the
    /// first optional, defaulted or rest one). Not `Function.length`, which an
    /// optional `b?` does not stop: see the value's own `length`.
    pub required_params: Option<usize>,
    /// All local variables in the closure body.
    pub locals: Vec<LocalDecl>,
    /// Captured environment entries.
    pub captures: Vec<MirClosureCapture>,
    /// Return type produced by the closure.
    pub return_ty: TypeId,
    /// Lowered blocks for the closure body.
    pub blocks: Vec<BasicBlock>,
    /// Entry block ID.
    pub entry: BlockId,
    /// Whether this closure escapes the creating function through a return.
    ///
    /// Escaping closures must own their captured environment in generated Rust.
    /// Non-escaping closures can borrow captures, which preserves source
    /// mutation semantics for iterator-style callbacks.
    pub escapes: bool,
    /// Whether this closure can return through a source-language throw.
    pub can_throw: bool,
    /// Whether invoking this closure constructs suspended generator state.
    pub is_generator: bool,
    /// Whether the source closure is `async` (its function type says so). A
    /// closure that is not, and returns a promise it got, returns that same
    /// promise rather than a new one.
    pub is_async: bool,
    /// Which kind of JavaScript function the value is: the closure's own, or its
    /// function item's for an item wrapper, which only forwards the call.
    #[serde(default)]
    pub kind: FunctionKind,
    /// Stable per-function-item key when this closure is a bare
    /// function-item-as-value wrapper, else `None`.
    ///
    /// Carried over from `ClosureExpr::function_item` (the source `ItemId`
    /// index). When such a wrapper is erased to `SmeltUnknown`, codegen routes
    /// it through a per-item compile-time accessor (`__smelt_fn_value_<key>()`)
    /// that lazily builds and caches one shared erased value, so all references
    /// to the same named function compare equal under JavaScript reference
    /// identity (`===`). The `ItemId` index is crate-unique, so it is a safe
    /// accessor key across all references.
    pub function_item_key: Option<usize>,
    /// The class this closure is the value of, where its item is a class.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class_item: Option<Symbol>,
    /// JavaScript `Function.prototype.name` of this closure value: the HIR
    /// closure's name, or its function item's name for an item wrapper. `None`
    /// is the empty name.
    pub name: Option<Symbol>,
    /// JavaScript `Function.prototype.length` when the source recorded one
    /// (the HIR closure's `length`, else its function item's `length`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<smelt_hir::FunctionLength>,
    /// Where this closure's `this` comes from (carried over from
    /// `ClosureExpr::this_binding`): its own call's receiver, its enclosing
    /// function's (an arrow), or forwarded untouched (a function item's value
    /// wrapper).
    pub this_binding: smelt_hir::ClosureThis,
    /// The language this closure body came from.
    ///
    /// See `MirFunction::language`. A closure body is emitted through its own
    /// synthesized `MirFunction`, so the language has to travel with it.
    pub language: Language,
}

/// The kinds of JavaScript function `console.log` tells apart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FunctionKind {
    /// A plain function, method or arrow function.
    #[default]
    Plain,
    /// An `async` one.
    Async,
    /// A `function*`.
    Generator,
    /// An `async function*`.
    AsyncGenerator,
}

impl FunctionKind {
    /// The kind of a function that is `is_async` and `is_generator`.
    #[must_use]
    pub const fn of(is_async: bool, is_generator: bool) -> Self {
        match (is_async, is_generator) {
            (false, false) => Self::Plain,
            (true, false) => Self::Async,
            (false, true) => Self::Generator,
            (true, true) => Self::AsyncGenerator,
        }
    }

    /// The name of its constructor in JavaScript.
    #[must_use]
    pub const fn constructor_name(self) -> &'static str {
        match self {
            Self::Plain => "Function",
            Self::Async => "AsyncFunction",
            Self::Generator => "GeneratorFunction",
            Self::AsyncGenerator => "AsyncGeneratorFunction",
        }
    }
}

/// One explicit MIR closure capture.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MirClosureCapture {
    /// Source local captured from the enclosing function.
    pub source_local: LocalId,
    /// Local inside the closure body that receives this captured value.
    pub target_local: Option<LocalId>,
    /// Capture symbol for diagnostics and codegen names.
    pub symbol: Symbol,
    /// Captured type.
    pub ty: TypeId,
    /// Capture mode.
    pub mode: smelt_hir::CaptureMode,
}

/// MIR representation of a class definition.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MirClass {
    /// Name of the class.
    pub name: Symbol,
    /// Propagated from HIR for codegen (e.g. emit `#[derive(PartialEq, Eq)]`
    /// for frozen dataclasses).
    pub kind: smelt_hir::ClassKind,
    /// Generic type parameters declared by the class.
    pub type_params: Vec<smelt_hir::TypeParamDef>,
    /// Whether this class is abstract and therefore non-constructible.
    pub is_abstract: bool,
    /// First base class, if any.
    pub base: Option<Symbol>,
    /// The program base classes after the first (HIR `Class::extra_bases`).
    pub extra_bases: Vec<Symbol>,
    /// Type arguments applied to the base class.
    pub base_args: Vec<TypeId>,
    /// Fields defined in the class.
    pub fields: Vec<MirField>,
    /// Class-level fields materialized at definition time.
    pub static_fields: Vec<MirStaticField>,
    /// Materialized typed descriptors.
    pub descriptors: Vec<MirDescriptor>,
    /// Constructor function ID, if any.
    pub constructor: Option<FuncId>,
    /// Method function IDs.
    pub methods: Vec<FuncId>,
    /// Static method function IDs (receiver-free associated functions).
    pub static_methods: Vec<FuncId>,
    /// Abstract method signatures required by this class.
    pub abstract_methods: Vec<smelt_hir::MethodSig>,
    /// Interfaces this class implements.
    pub implements: Vec<Symbol>,
    /// Source-language protocols with typed backend mappings.
    pub protocols: Vec<MirClassProtocol>,
    /// For a synthesized statics frame, the class whose statics it holds
    /// (see `smelt_hir::Class::statics_of`).
    #[serde(default)]
    pub statics_of: Option<Symbol>,
    /// The instance methods that are own properties of every instance
    /// (`smelt_hir::Class::own_methods`).
    #[serde(default)]
    pub own_methods: Vec<smelt_hir::OwnMethod>,
}

/// A class protocol resolved to MIR function identities.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum MirClassProtocol {
    /// Python `__str__` implemented by a concrete method.
    Str {
        /// MIR function implementing the protocol.
        method: FuncId,
    },
    /// Python `__repr__` implemented by a concrete method.
    Repr {
        /// MIR function implementing the protocol.
        method: FuncId,
    },
    /// Python `==` of two instances (`smelt_hir::ClassProtocol::Eq`).
    Eq {
        /// MIR function implementing the protocol.
        method: FuncId,
        /// The class's `__eq__` for an operand of any type, when it has one.
        written: Option<FuncId>,
    },
    /// Python `hash()` of an instance (`smelt_hir::ClassProtocol::Hash`).
    Hash {
        /// MIR function implementing the protocol; `None` for a class whose
        /// instances cannot be hashed.
        method: Option<FuncId>,
    },
    /// `object`'s `__repr__` (`smelt_hir::ClassProtocol::ObjectRepr`).
    ObjectRepr {
        /// The class's qualified name after its module's.
        name: Symbol,
    },
    /// A Python `Enum` (`smelt_hir::ClassProtocol::PyEnum`).
    PyEnum {
        /// What each constant also is, by the value in its field `value`.
        also: Option<smelt_hir::PyEnumData>,
    },
    /// A Python `NamedTuple` (`smelt_hir::ClassProtocol::PyNamedTuple`).
    PyNamedTuple,
    /// A Python `TypedDict` (`smelt_hir::ClassProtocol::PyTypedDict`).
    PyTypedDict {
        /// MIR function that makes a plain dictionary with the same entries.
        as_dict: FuncId,
        /// MIR functions that code without the type calls.
        dynamic: Option<smelt_hir::TypedDictMethods<FuncId>>,
    },
    /// A Python exception class (`smelt_hir::ClassProtocol::PyException`).
    PyException {
        /// The builtin exception class the class's topmost program base
        /// derives from.
        builtin_base: Symbol,
        /// The class's name after its module's.
        shown: Symbol,
        /// MIR function reading the instance's `args`.
        args: FuncId,
        /// MIR function reading what holds its `__context__`.
        context: Option<FuncId>,
    },
}

/// MIR representation of a materialized typed descriptor.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MirDescriptor {
    /// Bound member name.
    pub name: Symbol,
    /// Type produced by reads.
    pub read_ty: TypeId,
    /// Type accepted by writes.
    pub write_ty: Option<TypeId>,
    /// Getter function, when source-mappable.
    pub getter: Option<FuncId>,
    /// Setter function, when source-mappable.
    pub setter: Option<FuncId>,
    /// Whether data-descriptor precedence applies.
    pub data_descriptor: bool,
    /// Whether the descriptor is bound on the constructor.
    pub is_static: bool,
    /// What the descriptor's own fields hold. One left out has its default.
    pub value_fields: Vec<(Symbol, Constant)>,
}

/// MIR representation of an interface definition.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MirInterface {
    /// Name of the interface.
    pub name: Symbol,
    /// Generic type parameters declared by the interface.
    pub type_params: Vec<smelt_hir::TypeParamDef>,
    /// Interfaces extended by this interface.
    pub extends: Vec<smelt_hir::InterfaceHeritage>,
    /// Fields defined in the interface.
    pub fields: Vec<MirField>,
    /// Method signatures in the interface.
    pub methods: Vec<smelt_hir::MethodSig>,
    /// Per-property facts for strict JSON entry decoding; see
    /// [`smelt_hir::FieldDecodeFacts`].
    #[serde(default)]
    pub decode_facts: Vec<smelt_hir::FieldDecodeFacts>,
}

/// MIR representation of a field in a class or interface.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MirField {
    /// Name of the field.
    pub name: Symbol,
    /// Type of the field.
    pub ty: TypeId,
    /// Visibility of the field.
    pub visibility: Visibility,
    /// Whether the source declares the field optional (`f?: T`): a value of
    /// the record may lack the key. Class fields are never optional here (an
    /// instance owns every declared field).
    #[serde(default)]
    pub optional: bool,
    /// Its declaration, which [`Mir::literal_texts`] may say more of.
    pub span: Span,
}

/// MIR representation of a materialized class-level field.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MirStaticField {
    /// Member name.
    pub name: Symbol,
    /// Concrete field type.
    pub ty: TypeId,
    /// Source visibility.
    pub visibility: Visibility,
    /// Materialized primitive value (a mutable static's initial value).
    pub value: Option<smelt_hir::Literal>,
    /// Whether the field is live storage; see `smelt_hir::StaticField::mutable`.
    #[serde(default)]
    pub mutable: bool,
    /// The `Mir::globals` index holding a mutable static's live value (for an
    /// inherited static, the class's own shadow value).
    #[serde(default)]
    pub global: Option<u32>,
    /// For a static the class inherits, its accessor pair; see
    /// `smelt_hir::StaticField::inherited`.
    #[serde(default)]
    pub inherited: Option<MirInheritedStatic>,
}

/// How a class reaches a mutable static it inherits; the MIR form of
/// `smelt_hir::InheritedStaticAccess`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirInheritedStatic {
    /// The `Mir::globals` index of the `bool` saying whether the class has
    /// its own value yet.
    pub own: u32,
    /// The static method answering the class's value.
    pub getter: FuncId,
    /// The static method storing an own value.
    pub setter: FuncId,
}

/// MIR representation of a function with basic blocks and locals.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "orthogonal source function flags are preserved independently through MIR"
)]
pub struct MirFunction {
    /// Unique identifier of this function.
    pub id: FuncId,
    /// Name of the function.
    pub name: Symbol,
    /// Generic type parameters declared by a generic free function.
    ///
    /// Propagated from HIR so codegen can emit real Rust generics
    /// (`fn identity<T>(x: T) -> T`) for a generic free function and keep `T`
    /// in scope while rendering its parameter and return types. Class members
    /// carry no entries here; their generics come from the owning `MirClass`.
    pub type_params: Vec<smelt_hir::TypeParamDef>,
    /// Origin information (from HIR).
    pub origin: HirOrigin,
    /// Whether this is an async function.
    pub is_async: bool,
    /// Whether invoking this function constructs suspended generator state.
    pub is_generator: bool,
    /// Whether this function should be emitted as a native Rust test.
    pub is_test: bool,
    /// Whether this function can return through an uncaught throw path.
    pub can_throw: bool,
    /// Whether this is a module's top-level body: what evaluating the module
    /// runs, rather than a function the source declares.
    #[serde(default)]
    pub is_module_body: bool,
    /// Parameter local IDs.
    pub params: Vec<LocalId>,
    /// Index of the packed rest parameter, if this function came from `...args`.
    pub rest: Option<usize>,
    /// Number of leading parameters a call may not omit (those before the
    /// first optional, defaulted or rest one), from HIR. `None` when the
    /// source did not say. `Function.length` falls back to it when
    /// [`Self::length`] is `None`.
    #[serde(default)]
    pub required_params: Option<usize>,
    /// JavaScript `Function.prototype.length` when it differs from
    /// [`Self::required_params`] (HIR `Function::length`: an optional `b?`
    /// parameter counts toward the length but may be omitted by a call).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<usize>,
    /// Return type of the function.
    pub return_ty: TypeId,
    /// All local variables in the function.
    pub locals: Vec<LocalDecl>,
    /// All basic blocks in the function.
    pub blocks: Vec<BasicBlock>,
    /// Entry block ID.
    pub entry: BlockId,
    /// The language this body came from, which decides what the source meant
    /// wherever the operand and its type do not say: how an absent value is
    /// spelled (`undefined` in JavaScript, `None` in Python) and whether a
    /// number is a JavaScript double.
    ///
    /// Carried per BODY rather than per node because a body comes from exactly
    /// one source file while the sites that need the answer -- `String(x)`, a
    /// template interpolation, a `+` concatenation -- are ordinary rvalues that
    /// no one would widen for it.
    pub language: Language,
}

impl MirFunction {
    /// How this body's language spells an absent value.
    #[must_use]
    pub const fn absent(&self) -> AbsentSpelling {
        AbsentSpelling::of(self.language)
    }

    /// Whether evaluating this module does nothing: its body returns without
    /// running a statement, a call, an `await` or a throw.
    ///
    /// Nothing observes whether such a body runs, or when, so a back end need
    /// not emit it. The answer holds for the body as it stands: ask after the
    /// optimizer, which may have removed the last statement.
    #[must_use]
    pub fn is_idle_module_body(&self) -> bool {
        if !self.is_module_body {
            return false;
        }
        let mut at = self.entry;
        // A chain of jumps longer than the block count repeats a block, so the
        // body never returns: that is not doing nothing.
        for _ in 0..self.blocks.len() {
            let Some(block) = self.blocks.iter().find(|block| block.id == at) else {
                return false;
            };
            if !block
                .statements
                .iter()
                .all(|statement| matches!(statement, Statement::StorageLive(_)))
            {
                return false;
            }
            match &block.terminator {
                Some(Terminator::Goto(next)) => at = *next,
                Some(Terminator::Return(Operand::Const(_))) => return true,
                _ => return false,
            }
        }
        false
    }

    /// Creates a new MIR function with an empty entry block.
    pub(crate) fn new(
        id: FuncId,
        name: Symbol,
        origin: HirOrigin,
        return_ty: TypeId,
        span: Span,
    ) -> Self {
        Self {
            id,
            name,
            type_params: Vec::new(),
            origin,
            is_async: false,
            is_generator: false,
            is_test: false,
            can_throw: false,
            is_module_body: false,
            params: Vec::new(),
            rest: None,
            required_params: None,
            length: None,
            return_ty,
            locals: Vec::new(),
            blocks: vec![BasicBlock {
                id: BlockId(0),
                statements: Vec::new(),
                terminator: None,
                method_walk: false,
                span,
            }],
            entry: BlockId(0),
            // Overwritten by lowering from the body's own file; the default is
            // the TypeScript-shaped answer, matching `absent_spelling`'s own
            // fallback for a synthesized span with no source module.
            language: Language::TypeScript,
        }
    }

    /// Adds a local variable to the function and returns its ID.
    ///
    /// The id saturates to `u32::MAX` if the count does not fit in `u32`.
    pub(crate) fn push_local(&mut self, local: LocalDecl) -> LocalId {
        let id = LocalId(len_to_u32(self.locals.len(), "MIR local count"));
        self.locals.push(local);
        id
    }

    /// Adds a basic block to the function and returns its ID.
    ///
    /// The id saturates to `u32::MAX` if the count does not fit in `u32`.
    pub(crate) fn push_block(&mut self, span: Span) -> BlockId {
        let id = BlockId(len_to_u32(self.blocks.len(), "MIR block count"));
        self.blocks.push(BasicBlock {
            id,
            statements: Vec::new(),
            terminator: None,
            method_walk: false,
            span,
        });
        id
    }
}

/// Convert a length into a `u32` identifier.
fn len_to_u32(len: usize, label: &str) -> u32 {
    u32::try_from(len).unwrap_or_else(|_| {
        let _ = label;
        u32::MAX
    })
}

/// Information about the origin of a MIR function in the HIR.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HirOrigin {
    /// A module-level function body.
    Body(BodyId),
    /// A class constructor.
    ClassConstructor {
        /// The class being constructed.
        class: Symbol,
        /// The constructor body.
        body: BodyId,
    },
    /// A class method.
    ClassMethod {
        /// The class containing the method.
        class: Symbol,
        /// The method name.
        method: Symbol,
        /// The method body.
        body: BodyId,
    },
    /// A `static` class method (associated function, no receiver).
    ClassStaticMethod {
        /// The class containing the static method.
        class: Symbol,
        /// The method name.
        method: Symbol,
        /// The method body.
        body: BodyId,
    },
}

impl HirOrigin {
    /// The body the function was lowered from.
    #[must_use]
    pub const fn body(self) -> BodyId {
        match self {
            Self::Body(body)
            | Self::ClassConstructor { body, .. }
            | Self::ClassMethod { body, .. }
            | Self::ClassStaticMethod { body, .. } => body,
        }
    }
}

/// Declaration of a local variable.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalDecl {
    /// Type of the local.
    pub ty: TypeId,
    /// Kind of the local (parameter, temporary, or user binding).
    pub kind: LocalKind,
    /// Source span of the local.
    pub span: Span,
    /// Whether the local can be read while it is unassigned, which decides
    /// its storage. See [`LocalInit`].
    #[serde(default)]
    pub init: LocalInit,
}

/// Whether a local can be observed before its first assignment.
///
/// Decided by the definite-assignment pass at the end of MIR lowering
/// (`lower::passes::unbound_bindings`) and enforced by the validator
/// (`validate::assignment`), so codegen can trust it: a [`Self::Definite`]
/// local is stored as its plain type, with no flag and no check, and only a
/// [`Self::MaybeUnbound`] one pays for a representation that knows it is
/// empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LocalInit {
    /// Every read is preceded by an assignment on every path into it.
    #[default]
    Definite,
    /// A source binding that a read, or a closure that captures it, can reach
    /// before any assignment: a Python name assigned in only one branch, a
    /// JavaScript `let` read through a closure called in its temporal dead
    /// zone, a recursive closure's binding captured before it is assigned.
    ///
    /// Such a local is read only where it is definitely assigned, which a
    /// [`crate::Rvalue::BindingCheck`] before the read establishes where
    /// nothing else does; it is captured by reference and written only by
    /// [`crate::Statement::Assign`]. Codegen stores it as `SmeltBinding<T>`,
    /// reads it through `bound()` and fills it with `bind`.
    MaybeUnbound,
}

/// The kind of a local variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LocalKind {
    /// A function parameter.
    Param {
        /// Source symbol when this parameter comes from a named source-level declaration.
        ///
        /// Synthetic parameters (for example callback bridge slots) may not have
        /// a user-authored name and keep this value as `None`.
        symbol: Option<Symbol>,
    },
    /// A compiler-generated temporary.
    Temp,
    /// A user-defined binding (variable).
    UserBinding(Symbol),
}

/// A basic block in MIR.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BasicBlock {
    /// The block identifier.
    pub id: BlockId,
    /// Statements executed in order.
    pub statements: Vec<Statement>,
    /// The block terminator, if present.
    pub terminator: Option<Terminator>,
    /// Whether the block is the header of a loop a JavaScript array method
    /// walks its list with (`xs.forEach(..)`), as lowering builds it. The
    /// method reads the length once, at its start; the loop reads it on every
    /// turn. [`crate::opt::MethodWalkBound`] keeps the two alike and clears the
    /// mark.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub method_walk: bool,
    /// Source span associated with the block.
    pub span: Span,
}

/// A memory location used by MIR operations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Place {
    /// A local variable.
    Local(LocalId),
    /// A field on a local variable.
    Field {
        /// The base local.
        base: LocalId,
        /// The field name.
        field: Symbol,
    },
    /// An indexed lookup on a local variable.
    Index {
        /// The base local.
        base: LocalId,
        /// The index expression.
        index: Box<Operand>,
        /// What a negative index means at this site.
        negative: NegativeIndex,
        /// What is proven about the index at this site; see [`IndexBounds`].
        #[serde(default, skip_serializing_if = "IndexBounds::is_total")]
        bounds: IndexBounds,
    },
    /// A field or index projection rooted at a module-level mutable global.
    ///
    /// Distinct from the local-rooted variants because the base is not a local
    /// at all: it is a `thread_local!` cell, and the whole point of the variant
    /// is to mutate the value INSIDE that cell rather than a copy read out of
    /// it. A `GlobalGet` yields a clone, which shares the store for a handle
    /// type (`SmeltRecord`) and deep-copies for a value type (`HashMap`), so a
    /// write through a materialized copy is correct for one and silently lost
    /// for the other. Naming the cell as the assignment root avoids having to
    /// answer which case applies. See
    /// `hono-h6-place-global.md` (in git history).
    ///
    /// Whole-binding assignment is NOT this variant: `x = e` lowers to
    /// `ExprKind::GlobalSet`, which replaces the cell's value and needs no
    /// projection.
    Global {
        /// Index into [`Mir::globals`].
        base: u32,
        /// What is written inside the cell.
        projection: GlobalProjection,
    },
}

/// What a [`Place::Global`] writes inside a mutable global's cell.
///
/// One level only. A nested write (`cache[a][b] = v`) is not this shape: the
/// inner `cache[a]` has to produce a value, and whether that value shares with
/// the cell is the same handle-versus-value question `Place::Global` exists to
/// avoid asking. Nested writes keep their frontend blocker.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum GlobalProjection {
    /// `global.field = value`.
    Field(Symbol),
    /// `global[index] = value`.
    Index {
        /// The index expression.
        index: Box<Operand>,
        /// What a negative index means at this site.
        negative: NegativeIndex,
    },
}

/// How a source language spells a value that is absent.
///
/// Only reached when printing an `Optional<T>` that holds nothing. A Rust
/// `Option` has no place in program output -- `{:?}` on one printed
/// `Some("ada")` / `None`, a shape no source language produces -- so the
/// present arm prints the value inside and the absent arm prints this word.
///
/// This is the language's word; which absent value an optional's `None` is
/// comes from its type (`smelt_hir::Absence`), and [`Self::text_for`] joins
/// the two: a TypeScript `T | null` prints `null`, every other optional the
/// language's own word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AbsentSpelling {
    /// JavaScript/TypeScript: `undefined`.
    Undefined,
    /// Python: `None`.
    None,
}

impl AbsentSpelling {
    /// How `language` spells an absent value.
    #[must_use]
    pub const fn of(language: Language) -> Self {
        match language {
            Language::TypeScript => Self::Undefined,
            Language::Python => Self::None,
        }
    }

    /// The word this language prints for an absent value.
    #[must_use]
    pub const fn text(self) -> &'static str {
        match self {
            Self::Undefined => "undefined",
            Self::None => "None",
        }
    }

    /// The word this language prints for the `None` of an optional whose
    /// type admits `absence`: JavaScript's `null` for a `T | null`, otherwise
    /// [`Self::text`] (Python has one absent value, so it never says `null`).
    #[must_use]
    pub const fn text_for(self, absence: smelt_hir::Absence) -> &'static str {
        match (self, absence) {
            (Self::Undefined, smelt_hir::Absence::Null) => "null",
            _ => self.text(),
        }
    }

    /// The word this language prints for an explicit NULL value.
    ///
    /// JavaScript distinguishes the two — `String(null)` is `"null"` while
    /// `String(undefined)` is `"undefined"` — and Python has only one absent
    /// value, so both words are `None` there. The distinction is observable
    /// wherever the value still carries its runtime tag
    /// (`SmeltUnknown::Null` vs `SmeltUnknown::Undefined`); a typed `Optional`
    /// has erased it and uses [`Self::text`], which is the common case in
    /// TypeScript (`find`, `Map.get`, an optional property, `?.`).
    #[must_use]
    pub const fn null_text(self) -> &'static str {
        match self {
            Self::Undefined => "null",
            Self::None => "None",
        }
    }
}

/// What a negative element index means at an indexed place.
///
/// JavaScript and Python disagree, and the disagreement is not observable from
/// the index value or the collection type: `xs[-1]` is `undefined` in
/// JavaScript but the LAST ELEMENT in Python. The rule therefore belongs to the
/// source language of the site, which only HIR lowering knows -- a single crate
/// can mix TypeScript and Python modules, so codegen cannot infer it and must
/// not guess.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NegativeIndex {
    /// Python: a negative index counts back from the collection's end, so it is
    /// normalized to `len + index` before the slot is addressed.
    FromEnd,
    /// JavaScript: a negative subscript addresses no element at all. It is a
    /// property key, not a position, so an element read answers `undefined`
    /// rather than wrapping around to a real slot.
    OutOfRange,
}

/// What is known about an element index at a [`Place::Index`] read.
///
/// The read itself is total in both source languages: an index outside
/// `0..len` answers the missing value (`undefined`, the number hole). A hand
/// port writes `xs[i]` where the loop structure proves the index in range and
/// `xs.get(i)` elsewhere; this is that distinction, made by an analysis
/// (`opt::index_bounds`) instead of by eye.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum IndexBounds {
    /// Nothing is proven: the read handles every index.
    #[default]
    Total,
    /// Nothing is proven, and the value is used as an object: an index with no
    /// element throws JavaScript's `TypeError`, whose message this is, where
    /// [`Self::Total`] answers the missing value. Only set on a list base read.
    Required(String),
    /// On every execution reaching this read, the index is an integer with
    /// `0 <= index < len(base)`. Only set on a list base read with a
    /// `FixedInt` index. Codegen indexes with Rust's checked `[]`,
    /// so a wrong fact panics instead of reading a wrong value.
    ProvenInBounds,
}

impl Place {
    /// Whether reading this throws where there is no element.
    #[must_use]
    pub const fn requires_element(&self) -> bool {
        matches!(
            self,
            Self::Index {
                bounds: IndexBounds::Required(_),
                ..
            }
        )
    }
}

impl IndexBounds {
    /// Whether this is the default, omitted when serialized.
    #[must_use]
    pub const fn is_total(&self) -> bool {
        matches!(self, Self::Total)
    }

    /// Whether the index is proven to name an element.
    #[must_use]
    pub const fn is_proven(&self) -> bool {
        matches!(self, Self::ProvenInBounds)
    }
}

/// An operand in MIR.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Operand {
    /// Copy from a place.
    Copy(Place),
    /// Move from a place.
    Move(Place),
    /// Constant literal.
    Const(Constant),
}

/// A literal constant value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Constant {
    /// Boolean constant.
    Bool(bool),
    /// Integer constant.
    Int(i64),
    /// Floating-point constant.
    Float(f64),
    /// JavaScript bigint constant, as canonical decimal digits (see
    /// `smelt_hir::Literal::BigInt`).
    BigInt(String),
    /// Python `int` constant (`smelt_hir::Type::PyInt`), as canonical decimal
    /// digits: a Python integer literal is unbounded (`2**100` folds to one, and
    /// `100000000000000000000` is a valid literal).
    PyInt(String),
    /// String constant.
    String(String),
    /// A JavaScript string constant holding a lone surrogate, as its UTF-16
    /// code units (see `smelt_hir::Literal::StringUnits`).
    StringUnits(Vec<u16>),
    /// The arm of a [`smelt_hir::Type::Variants`] with this text.
    Variant(u32, String),
    /// JavaScript symbol constant.
    Symbol(String),
    /// JavaScript `undefined` constant.
    Undefined,
    /// JavaScript's `null` literal, Python's `None`.
    None,
}

impl Constant {
    /// The type of the constant in a body written in `language`, where the program has
    /// it: a string literal is that language's string type.
    #[must_use]
    pub fn type_in(&self, types: &smelt_hir::TypeInterner, language: Language) -> Option<TypeId> {
        let own = match self {
            Self::Bool(_) => Type::Bool,
            Self::Int(_) => Type::Int,
            Self::Float(_) => Type::Float,
            Self::BigInt(_) => Type::BigInt,
            Self::PyInt(_) => Type::PyInt,
            Self::String(_) if language == Language::Python => Type::PyStr,
            Self::String(_) | Self::StringUnits(_) => Type::String,
            Self::Variant(union, _) => Type::Variants(*union),
            Self::None | Self::Undefined => Type::None(self.absence(language)?),
            Self::Symbol(_) => Type::Symbol,
        };
        types.lookup(&own)
    }

    /// The absent value an absent constant holds in a body written in
    /// `language`, or `None` for any other constant: JavaScript's `null`
    /// literal is `null`; `undefined` and Python's `None` (the one absent
    /// value Python has, `smelt_hir::Absence::Undefined`) are `undefined`.
    #[must_use]
    pub const fn absence(&self, language: Language) -> Option<smelt_hir::Absence> {
        match (self, language) {
            (Self::None, Language::TypeScript) => Some(smelt_hir::Absence::Null),
            (Self::None, Language::Python) | (Self::Undefined, _) => {
                Some(smelt_hir::Absence::Undefined)
            }
            _ => None,
        }
    }

    /// The list slot this constant names as an index: `0` for `xs[0]` and for
    /// `xs[-0]`, which is the same property. `None` for a constant that names no
    /// slot (`1.5`, `-1`, a string).
    #[must_use]
    pub fn list_slot(&self) -> Option<u64> {
        /// JavaScript's `Number.MAX_SAFE_INTEGER`; no list is longer.
        const LAST: f64 = 9_007_199_254_740_991.0;
        if let Self::Int(position) = self {
            return u64::try_from(*position).ok();
        }
        let Self::Float(key) = self else {
            return None;
        };
        if key.fract() != 0.0_f64 || !(0.0_f64..=LAST).contains(key) {
            return None;
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::as_conversions,
            reason = "a whole number from 0 to 2^53 - 1 converts exactly"
        )]
        Some(*key as u64)
    }
}

/// Generates [`Rvalue`]: the forms only MIR has, then every operation in the op
/// table.
macro_rules! define_rvalue {
    ($(
        $name:ident $({ $($field:ident : $kind:tt $(@ $role:tt)?),* $(,)? })?
        $($fact:ident $fact_value:tt)*
        => $display:tt;
    )*) => {
        /// An MIR rvalue.
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
        pub enum Rvalue {
            /// Use an existing operand directly.
            Use(Operand),
            /// A shared handle that was read from the place this is assigned to,
            /// and changed since. It is stored only if that read converted the
            /// value: then the handle is a copy, not the object the place holds.
            ///
            /// Only the backend knows: a class instance seen at wider type
            /// arguments (`Parser<unknown>` over a `Parser<number>`) converts
            /// its fields on read, one built at them does not.
            ///
            /// A plain value read from a property that may be an accessor is
            /// stored back this way too. The program changed the value, it did
            /// not write the property: no setter runs, and a getter keeps
            /// answering its own. The property takes the value only when it holds
            /// one.
            StoreBack(Operand),
            /// `dict[key].push(item)` through the entry, in place.
            ///
            /// Neither the old nor the new group is copied. `absent` says what a
            /// missing key does: without a message the key is inserted with the
            /// value type's default first, so this is
            /// `groups.entry(key).or_default().push(item)`. `entry` always
            /// reads a [`Place::Index`] into a dict; it is an operand so that a
            /// walk sees the base and key like any other projected read.
            DictEntryPush {
                /// The dict entry to append to.
                entry: Operand,
                /// Item to append.
                item: Operand,
                /// The message of the `TypeError` a missing key throws
                /// ([`Rvalue::PresentValue`]), or `None` to insert a default.
                absent: Option<String>,
            },
            /// Suspend the current generator and expose a value to its caller.
            GeneratorYield {
                /// Value exposed by the suspension point.
                value: Operand,
                /// Lexical catch continuation active at the suspension point.
                unwind: Option<ExceptionHandler>,
                /// Innermost finally continuation active at the suspension point.
                cleanup: Option<GeneratorCleanup>,
                /// For one step of `yield*` (HIR `GeneratorYieldDelegated`):
                /// the delegate the resume command is forwarded to. The yield
                /// then evaluates to the delegate's next step, a throw from
                /// the delegate takes `unwind`, and a delegate completing a
                /// forwarded `return(v)` returns through `cleanup`.
                delegate: Option<Operand>,
            },
            /// Construct a list.
            List(Vec<Operand>),
            /// Construct a set.
            Set(Vec<Operand>),
            /// Construct a dictionary.
            Dict(Vec<(Operand, Operand)>),
            /// Construct a tuple.
            Tuple(Vec<Operand>),
            /// Apply a binary operator.
            Binary {
                /// The operator.
                op: smelt_hir::BinOp,
                /// Left-hand operand.
                lhs: Operand,
                /// Right-hand operand.
                rhs: Operand,
            },
            /// Apply a unary operator.
            Unary {
                /// The operator.
                op: smelt_hir::UnaryOp,
                /// The operand.
                operand: Operand,
            },
            /// Call a method shared by every concrete arm of a tagged union.
            UnionMethod {
                /// Tagged-union receiver whose active arm selects the implementation.
                receiver: Operand,
                /// Shared source method name.
                method: Symbol,
                /// The method's own type arguments.
                type_args: smelt_hir::TypeArguments,
                /// Call arguments evaluated before dispatch.
                args: Vec<Operand>,
            },
            /// Call a method through a type parameter's class or interface bound
            /// (`a.speak()` with `a: A` and `A extends Animal`).
            ///
            /// The call is typed by the bound's declaration but dispatched by the
            /// receiver's concrete type, so it has no single static callee: codegen
            /// renders it through the generated bound trait (`A: AnimalLike`) when the
            /// parameter is a real Rust generic, and as a dynamic member call when the
            /// parameter erased.
            BoundMethod {
                /// Receiver whose static type is the bounded type parameter.
                receiver: Operand,
                /// The bound's class or interface name.
                bound: Symbol,
                /// Source method name.
                method: Symbol,
                /// The method's own type arguments.
                type_args: smelt_hir::TypeArguments,
                /// Call arguments, receiver excluded.
                args: Vec<Operand>,
            },
            /// Read a property through a type parameter's class or interface bound
            /// (`a.legs` with `a: A` and `A extends Animal`); see [`Self::BoundMethod`].
            BoundField {
                /// Receiver whose static type is the bounded type parameter.
                receiver: Operand,
                /// The bound's class or interface name.
                bound: Symbol,
                /// Source property name.
                field: Symbol,
            },
            /// Construct a class instance.
            Struct {
                /// The class being constructed.
                class: Symbol,
                /// Field initializers.
                fields: Vec<(Symbol, Operand)>,
            },
            /// Construct an imported class value whose implementation is not part of this crate.
            ExternalClassInstance {
                /// The imported class being constructed.
                class: Symbol,
                /// Constructor arguments, kept so their expressions are lowered before erasure.
                args: Vec<Operand>,
            },
            /// Construct a closure value from a MIR closure body and captured operands.
            Closure {
                /// Closure table identifier.
                id: ClosureId,
                /// Captured operands in closure capture order.
                captures: Vec<Operand>,
            },
            /// Read a module-level mutable global by index into `Mir::globals`.
            GlobalGet {
                /// Index into `Mir::globals`.
                global: u32,
            },
            /// Store into a module-level mutable global; evaluates to the stored value.
            GlobalSet {
                /// Index into `Mir::globals`.
                global: u32,
                /// The value to store.
                value: Operand,
            },
            /// Append to the string a module-level mutable global holds, inside
            /// its cell; evaluates to nothing.
            ///
            /// Produced only by [`crate::opt::AppendInPlace`], from the read,
            /// concatenation and [`Self::GlobalSet`] that `g += piece` lowers to.
            GlobalTextPush {
                /// Index into `Mir::globals`.
                global: u32,
                /// The text added at the end.
                piece: Operand,
            },
            /// Await a future and produce its output.
            Await(Operand),
            $(
                /// Described at its entry in `op_table.rs`.
                $name $({
                    $(
                        /// Described at the entry in `op_table.rs`.
                        $field: smelt_hir::op_field_ty!(Operand, MirListSpliceItem, $kind),
                    )*
                })?,
            )*
        }
    };
}

smelt_hir::for_each_op!(define_rvalue);

/// A MIR statement.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Statement {
    /// Assign to a local.
    Assign {
        /// The destination local.
        dest: LocalId,
        /// The assigned value.
        value: Rvalue,
    },
    /// Assign to a place.
    AssignPlace {
        /// The destination place.
        place: Place,
        /// The assigned value.
        value: Rvalue,
    },
    /// Read-modify-write of one dictionary entry through a single container probe.
    ///
    /// Produced only by [`crate::opt::DictEntryUpdate`], which fuses the
    /// read/compute/write-back triple a source `d[k] = f(d[k] ?? seed)` lowers
    /// to. The statement means, in order:
    ///
    /// 1. locate the entry `base[index]`, inserting `default` when `index` is
    ///    absent;
    /// 2. bind the entry's value (existing or freshly seeded) to `current`;
    /// 3. evaluate `value` and store it back into the same entry.
    ///
    /// `index` and `default` are evaluated BEFORE the entry is borrowed;
    /// `value` is evaluated while it is held, so the pass that forms this
    /// statement proves `value` cannot reach the container (see that module's
    /// correctness conditions).
    DictEntryUpdate {
        /// Local holding the dictionary. A local rather than a [`Place`]
        /// because the backend's entry accessors (`SmeltJsMap`/`SmeltRecord`
        /// `entry_or_insert`, `HashMap::entry`) are only reachable through a
        /// directly named container, exactly as in [`Rvalue::ListPush`].
        base: LocalId,
        /// Key selecting the entry, evaluated once instead of twice.
        index: Operand,
        /// Value seeded into an absent entry before it is read. An operand, not
        /// an [`Rvalue`], because the backend passes it to the entry accessor
        /// as a closure that may run under the container's own borrow.
        default: Operand,
        /// Local bound to the entry's value for the duration of `value`. A
        /// declared MIR local rather than a fresh binding so it keeps its type
        /// and so the shared local read/write accounting still sees the write.
        current: LocalId,
        /// New value stored back into the entry. An [`Rvalue`], not an
        /// [`Operand`], because the modify step is the whole point: it runs
        /// inside the single probe and may read `current`.
        value: Rvalue,
    },
    /// The start of a new instance of a source binding, as rustc's MIR
    /// `StorageLive`: the binding's next value lives in fresh storage, and a
    /// closure created before this point keeps the instance it captured.
    ///
    /// ECMAScript gives every evaluation of a `let`/`const` declaration its own
    /// binding, so `while (..) { let c = ..; fns.push(() => c); c = .. }`
    /// collects closures over distinct `c`s. One MIR local stands for all of
    /// them, which only matters when the declaration runs more than once and a
    /// closure captures the binding: lowering emits this statement just before
    /// such a declaration's assignment, and only there. Codegen gives a local
    /// stored in a shared capture cell a new cell here; for every other
    /// storage, and for every analysis, it is a no-op. It reads and writes no
    /// value, so it does not count as a definition of the local.
    StorageLive(LocalId),
}

/// A MIR terminator.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Terminator {
    /// Jump to another block.
    Goto(BlockId),
    /// Call a callee and continue in the target block.
    Call {
        /// The callee to invoke.
        callee: Callee,
        /// Call arguments.
        args: Vec<Operand>,
        /// Destination for the result.
        dest: LocalId,
        /// Successor block after the call.
        target: BlockId,
        /// Exception handler used when a throwing callee returns an error.
        unwind: Option<ExceptionHandler>,
    },
    /// Await a future and continue in the target block.
    Await {
        /// Future operand to await.
        future: Operand,
        /// Destination for the resolved value.
        dest: LocalId,
        /// Successor block after the await resolves.
        target: BlockId,
        /// Exception handler used when an awaited rejecting future returns an error.
        unwind: Option<ExceptionHandler>,
    },
    /// Branch on a boolean condition.
    Switch {
        /// The condition value.
        cond: Operand,
        /// Block taken when the condition is true.
        then_block: BlockId,
        /// Block taken when the condition is false.
        else_block: BlockId,
    },
    /// Branch on constant labels.
    Match {
        /// The value being matched.
        scrutinee: Operand,
        /// Match arms.
        arms: Vec<MatchArm>,
        /// Default block when no arm matches.
        default: Option<BlockId>,
    },
    /// Return from the function.
    ///
    /// Where the function's own promise is made from its body, returning a
    /// promise settles it: the exit awaits the promise, and no handler sees it
    /// reject, because the `catch` around JavaScript's `try { return p }` does
    /// not either.
    Return(Operand),
    /// Raise an exception-like value and stop normal control flow.
    Throw(Operand),
}

impl Terminator {
    /// Return the control-flow successor blocks of this terminator.
    ///
    /// Exception handlers count as successors so dataflow analyses see the
    /// throwing edge of a `Call`/`Await`. `Return` and `Throw` have none.
    #[must_use]
    pub fn successors(&self) -> Vec<BlockId> {
        match self {
            Self::Goto(target) => vec![*target],
            Self::Call { target, unwind, .. } | Self::Await { target, unwind, .. } => unwind
                .iter()
                .map(|handler| handler.catch_block)
                .chain(std::iter::once(*target))
                .collect(),
            Self::Switch {
                then_block,
                else_block,
                ..
            } => vec![*then_block, *else_block],
            Self::Match { arms, default, .. } => {
                arms.iter().map(|arm| arm.target).chain(*default).collect()
            }
            Self::Return(_) | Self::Throw(_) => Vec::new(),
        }
    }
}

/// MIR edge for source-language exceptions from throwing calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExceptionHandler {
    /// Block reached when the call throws.
    pub catch_block: BlockId,
    /// Optional local receiving the thrown payload.
    pub exception_local: Option<LocalId>,
}

/// MIR edge used when an abrupt generator command must execute `finally` first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeneratorCleanup {
    /// Entry block of the active finally clause.
    pub block: BlockId,
    /// Block reached after the finally clause completes normally.
    pub after: BlockId,
}

/// A single match arm.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchArm {
    /// The matched label.
    pub label: Constant,
    /// The target block.
    pub target: BlockId,
}

/// A callable target.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Callee {
    /// A statically known function, at the type arguments of this call: its own
    /// type parameters', or its class's for a constructor.
    Static(FuncId, smelt_hir::TypeArguments),
    /// An indirect call through a runtime value.
    Indirect(Operand),
    /// A builtin function.
    Builtin(BuiltinFn),
    /// An operation that can throw (see [`Rvalue::is_fallible`]), carried here
    /// for the call terminator's unwind edge. Its operands are its own fields;
    /// the call's `args` are empty.
    ///
    /// The second field is set for an op that cannot throw by itself but runs a
    /// source callback inside a `try` (see `LoweringCtx::place_callback_op`): a
    /// throw from the callback needs the same unwind edge. It is the type the op
    /// renders at, which a fallible op states for itself.
    Op(Box<Rvalue>, Option<TypeId>),
    /// A base class's constructor run as an initializer over a derived instance
    /// (a derived constructor's `super(..)`; see
    /// `smelt_hir::ExprKind::BaseConstructorInit`).
    ///
    /// The call's first argument is the receiver (the derived `this`), the rest
    /// are the base constructor's arguments; the call evaluates to the
    /// initialised receiver. The `FuncId` names the BASE constructor, whose
    /// body codegen re-emits over the derived `Self`.
    BaseInit(FuncId),
}

impl Callee {
    /// How many of a call's arguments come before the one for the first parameter: a
    /// base initializer is given the instance first, which is no parameter of the
    /// constructor it names.
    #[must_use]
    pub const fn leading_arguments(&self) -> usize {
        match self {
            Self::BaseInit(_) => 1,
            Self::Static(..) | Self::Indirect(_) | Self::Builtin(_) | Self::Op(..) => 0,
        }
    }
}

/// How a `console` call reads its arguments.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConsoleArgs {
    /// Each is printed.
    Printed,
    /// The first may be a format string (`"%s: %d"`) that only the running
    /// program knows. A format written in the call is applied by the frontend.
    Format,
    /// As [`Self::Format`], and the one operand is the list of the arguments.
    Spread,
}

/// Builtin functions recognized by MIR.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BuiltinFn {
    /// Print to the console.
    ///
    /// Carries how the SOURCE LANGUAGE spells an absent value, because both
    /// frontends lower to this one builtin and they disagree: printing a
    /// `string | undefined` that holds nothing is `undefined` in JavaScript and
    /// `None` in Python. The disagreement is not observable from the operand or
    /// its type, so -- exactly like [`NegativeIndex`] -- the rule belongs to the
    /// site's language, which only lowering still knows.
    ConsoleLog {
        /// How this call site's language spells an absent value.
        absent: AbsentSpelling,
        /// Whether it goes to standard error (`console.error`, `console.warn`).
        stderr: bool,
        /// How the call reads its arguments.
        args: ConsoleArgs,
    },
    /// Write exact text to stdout.
    ConsoleWrite,
    /// Write exact text to stderr.
    ConsoleErrorWrite,
    /// Commit a list mutated through an assertion of an erased value back
    /// into that value: `(er as unknown[]).push(x)` with `er: unknown`.
    ///
    /// Arguments: the erased receiver (as read before the mutation) and the
    /// mutated list. The receiver's array takes the list's elements in place,
    /// so a typed list it is a live view of sees them too; rebinding the
    /// receiver to a new array would leave every other handle on the old one.
    ErasedListWriteBack,
    /// Throw a new error of a builtin class through the panic channel, which
    /// every `try` around a call catches (`catch_unwind`), instead of the
    /// error channel. Arguments: the class name and the message, as string
    /// constants.
    ///
    /// The function it is in keeps its signature: no `Result`, so neither it
    /// nor any caller gets an error channel only for a throw no valid program
    /// reaches (the check of a binding read before it is initialized,
    /// `lowering::early_reads` in the TypeScript frontend).
    PanicThrow,
    /// Give the prototype object of a built-in a member. Arguments: the name of
    /// the built-in, that of the member, the member, and whether `for..in`
    /// lists it. Gives the member.
    AddPrototypeMember,
    /// Take one away from it. Arguments: both names.
    RemovePrototypeMember,
    /// Add what the prototypes of an object list to the keys a `for..in` over
    /// it visits. Arguments: the keys, and the object or the name of its
    /// built-in.
    ListedPrototypeMembers,
}
