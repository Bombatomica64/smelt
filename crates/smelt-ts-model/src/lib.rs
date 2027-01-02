//! Plain-data model of TypeScript 7 type facts.
//!
//! `smelt-ts-types` embeds the tsrs checker (an unpublished git dependency)
//! and produces these facts; Smelt's TypeScript frontend and reports consume
//! them. Keeping the data in its own dependency-free crate lets the
//! frontend stay publishable while still reading the checker's answers: the
//! frontend depends on this crate only, and the transpiler hands it the facts
//! when the checker is available.
//!
//! [`TsTypeFacts`] maps an exact source span (UTF-8 byte offsets, the same
//! spans oxc reports) to the type the checker resolved for the node there.
//! [`model`] describes those types.

mod asked_by;
pub mod model;

use std::collections::{HashMap, HashSet};

pub use asked_by::AskedBy;
pub use model::{TsType, TsTypeId, TsTypeKind, TsTypeTable};

/// Byte span `(start, end)` of a node's tokens.
pub type SpanKey = (u32, u32);

/// Per input path, each call of an overloaded function, by the call's span.
pub type OverloadCalls = HashMap<String, HashMap<SpanKey, OverloadCall>>;

/// Type of each value-position node in one file, keyed by token span.
pub type FileTypes = HashMap<SpanKey, TsTypeId>;

/// Severity of a [`TsDiagnostic`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum TsDiagnosticCategory {
    /// A type or syntax error; the program is not valid TypeScript.
    Error,
    /// A warning.
    Warning,
    /// A suggestion.
    Suggestion,
    /// An informational message.
    Message,
}

/// One TypeScript diagnostic.
#[derive(Clone, PartialEq, Eq, Debug)]
#[expect(
    clippy::exhaustive_structs,
    reason = "plain data built by the checker bridge in another crate"
)]
pub struct TsDiagnostic {
    /// Program path of the file, or `None` for global diagnostics.
    pub file: Option<String>,
    /// Byte offset where the diagnostic starts.
    pub start: Option<u32>,
    /// Byte offset where it ends.
    pub end: Option<u32>,
    /// TypeScript error code (`2322` for TS2322).
    pub code: i32,
    /// Severity.
    pub category: TsDiagnosticCategory,
    /// Message text with its elaboration chain flattened, as `tsc` prints it.
    pub message: String,
}

/// Everything the TypeScript checker resolved for one set of sources.
#[derive(Debug, Clone, Default)]
pub struct TsTypeFacts {
    /// Arena of every type referenced by the facts.
    pub types: TsTypeTable,
    /// Diagnostics for the whole program, in checker order.
    pub diagnostics: Vec<TsDiagnostic>,
    /// Per input path, the type of each value-position node keyed by token span.
    by_span: HashMap<String, FileTypes>,
    /// Per input path, the evaluated type of each type annotation node.
    type_nodes: HashMap<String, FileTypes>,
    /// Per input path, the final type of each evolving-array variable
    /// (`const xs = []` grown by pushes), keyed by its declaration name.
    evolved_arrays: HashMap<String, FileTypes>,
    /// Per input path, each call of an overloaded function, by the call's span.
    overload_calls: OverloadCalls,
    /// Per input path, the instantiation a generic function value takes
    /// where it is consumed, keyed by the producing call's span (see
    /// [`Self::consumed_instance_type_id_at`]).
    consumed_instances: HashMap<String, FileTypes>,
    /// Per input path, the type arguments of each generic call and `new`.
    instantiations: HashMap<String, FileInstantiations>,
    /// By input path, the slots of generic function values (see
    /// [`Self::generic_value_slot`]).
    generic_value_slots: HashMap<String, FileTypes>,
    /// By input path, the property each bracket access names (see
    /// [`Self::declared_key`]).
    declared_keys: HashMap<String, FileKeys>,
    /// By input path, the functions with a declared receiver (see
    /// [`Self::declares_receiver`]).
    receiver_functions: HashMap<String, HashSet<SpanKey>>,
    /// The parameters an unchecked absent value reaches (see
    /// [`Self::unchecked_absences`]).
    unchecked_parameters: ParameterAbsences,
    /// The members a value can lack although its type requires them (see
    /// [`Self::member_may_be_missing`]).
    missing_members: HashSet<(String, u32)>,
    /// Whose prototype members read by name are on, by file and by where the
    /// name starts (see [`Self::prototype_owner`]).
    prototype_owners: PrototypeOwners,
    /// What the library declares of the members the program replaces (see
    /// [`Self::built_in_signature`]).
    built_in_signatures: BuiltInSignatures,
    /// The written tuple types with a shared value, by path and start (see
    /// [`Self::tuple_is_shared`]).
    shared_tuples: HashSet<(String, u32)>,
    /// The element reads of such tuples whose use is no plain use of the
    /// element's type, by path and end (see [`Self::tuple_read`]).
    tuple_reads: TupleReads,
    /// See [`Self::reads_void_results`].
    reads_void_results: bool,
    /// By input path, see [`Self::placed_result`].
    placed_results: HashMap<String, FileTypes>,
}

/// By input path and end offset, a read of an element of a shared tuple.
type TupleReads = HashMap<(String, u32), TupleRead>;

/// A use of the element at a position of a shared tuple.
///
/// A tuple changed as an array can hold another type at that position, or
/// nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TupleRead {
    /// It takes any value (`String(p[0])`): it sees what the position holds.
    Anything,
    /// It is a member of the element (`p[0].length`), which nothing has when the
    /// position is gone.
    Member,
}

/// By file path and the start of the parameter's name (or pattern), the absent
/// values it can be given.
pub type ParameterAbsences = HashMap<(String, u32), Absences>;

/// Which of JavaScript's two absent values a place can be given.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Absences {
    /// `null` can arrive.
    pub null: bool,
    /// `undefined` can arrive.
    pub undefined: bool,
}

impl Absences {
    /// `null` when `null`, and `undefined` when `undefined`.
    #[must_use]
    pub const fn new(null: bool, undefined: bool) -> Self {
        Self { null, undefined }
    }

    /// Whether neither can arrive.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        !self.null && !self.undefined
    }

    /// Those of either.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self {
            null: self.null || other.null,
            undefined: self.undefined || other.undefined,
        }
    }

    /// Those that are not in `other`.
    #[must_use]
    pub const fn without(self, other: Self) -> Self {
        Self {
            null: self.null && !other.null,
            undefined: self.undefined && !other.undefined,
        }
    }
}

/// The built-in each member read by name is on the prototype of, by file and by
/// where the name starts.
pub type PrototypeOwners = HashMap<String, HashMap<u32, String>>;

/// By a built-in and a member of its prototype, the text of an interface that
/// declares that member alone.
pub type BuiltInSignatures = HashMap<(String, String), String>;

/// The built-in whose prototype has what the global interface `name` declares:
/// several interfaces describe the instances of one class.
#[must_use]
pub fn prototype_host(name: &str) -> &str {
    match name {
        "ReadonlyArray" => "Array",
        "ReadonlyMap" => "Map",
        "ReadonlySet" => "Set",
        "CallableFunction" | "NewableFunction" => "Function",
        other => other,
    }
}

/// The declared property each bracket access of a file names, by the access's
/// span.
pub type FileKeys = HashMap<SpanKey, String>;

/// The type arguments the checker resolved for each generic call or `new` of a
/// file, by its span.
pub type FileInstantiations = HashMap<SpanKey, Instantiation>;

/// The type arguments the checker resolved for one call or `new`: explicit,
/// inferred or a default.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_structs,
    reason = "plain data built by the checker bridge in another crate"
)]
pub struct Instantiation {
    /// Each type parameter the resolved signature declares, in order, with the
    /// type it stands for. A constructor's are its class's.
    pub arguments: Vec<(String, TsTypeId)>,
    /// Whether that signature is one overload of several, whose type parameters
    /// are not those of the implementation behind it.
    pub overload: bool,
    /// Whether every value the function returns is a new empty array, which holds
    /// nothing of any of these types.
    pub answers_nothing: bool,
}

/// A call of an overload: the input path, the call's span, what it resolved to.
pub type OverloadCallSite<'facts> = (&'facts str, SpanKey, &'facts OverloadCall);

/// One call of an overloaded function, as the checker resolved it.
#[derive(Debug, Clone)]
#[expect(
    clippy::exhaustive_structs,
    reason = "plain data built by the checker bridge in another crate"
)]
pub struct OverloadCall {
    /// The input path declaring the overload, and where its name starts.
    pub overload: (String, u32),
    /// The overload's signature, instantiated for this call. A return that is
    /// a generic function takes the instance its value is consumed at
    /// ([`TsTypeFacts::consumed_instance_type_id_at`]), when it has one.
    pub signature: model::TsSignature,
    /// The checker's type of each argument the call passes; `None` when one
    /// is a spread.
    pub arguments: Option<Vec<TsTypeId>>,
}

impl TsTypeFacts {
    /// Assembles facts from their parts (the checker bridge's constructor).
    #[must_use]
    pub fn new(
        types: TsTypeTable,
        diagnostics: Vec<TsDiagnostic>,
        by_span: HashMap<String, FileTypes>,
        type_nodes: HashMap<String, FileTypes>,
    ) -> Self {
        Self {
            types,
            diagnostics,
            by_span,
            type_nodes,
            evolved_arrays: HashMap::new(),
            overload_calls: HashMap::new(),
            consumed_instances: HashMap::new(),
            instantiations: HashMap::new(),
            generic_value_slots: HashMap::new(),
            declared_keys: HashMap::new(),
            receiver_functions: HashMap::new(),
            unchecked_parameters: HashMap::new(),
            missing_members: HashSet::new(),
            prototype_owners: PrototypeOwners::new(),
            built_in_signatures: BuiltInSignatures::new(),
            shared_tuples: HashSet::new(),
            tuple_reads: HashMap::new(),
            reads_void_results: false,
            placed_results: HashMap::new(),
        }
    }

    /// Adds the type arguments of generic calls (see [`Self::instantiation`]).
    #[must_use]
    pub fn with_instantiations(mut self, found: HashMap<String, FileInstantiations>) -> Self {
        self.instantiations = found;
        self
    }

    /// The type arguments of the call or `new` spanning `start..end` in `path`;
    /// `None` when the signature it resolved to declares no type parameter.
    #[must_use]
    pub fn instantiation(&self, path: &str, start: u32, end: u32) -> Option<&Instantiation> {
        self.instantiations.get(path)?.get(&(start, end))
    }

    /// Adds the result types of functions handed on by name (see
    /// [`Self::placed_result`]).
    #[must_use]
    pub fn with_placed_results(mut self, results: HashMap<String, FileTypes>) -> Self {
        self.placed_results = results;
        self
    }

    /// What the places the function at `start..end` in `path` is handed to by name
    /// expect it to answer, when it writes no result type and that is the inferred one
    /// under a name (`Box` for `const f = () => b; page.x = f`).
    #[must_use]
    pub fn placed_result(&self, path: &str, start: u32, end: u32) -> Option<TsTypeId> {
        self.placed_results.get(path)?.get(&(start, end)).copied()
    }

    /// Adds the slots of generic function values (see
    /// [`Self::generic_value_slot`]).
    #[must_use]
    pub fn with_generic_value_slots(mut self, slots: HashMap<String, FileTypes>) -> Self {
        self.generic_value_slots = slots;
        self
    }

    /// The function type of the slot that takes the generic function named at
    /// `start..end` in `path` as a value (`identity` in `twice(2, identity)`:
    /// `(value: number) => number`); `None` where nothing instantiates it.
    #[must_use]
    pub fn generic_value_slot(&self, path: &str, start: u32, end: u32) -> Option<TsTypeId> {
        self.generic_value_slots
            .get(path)?
            .get(&(start, end))
            .copied()
    }

    /// Adds the parameters unchecked absent values reach (see
    /// [`Self::unchecked_absences`]).
    #[must_use]
    pub fn with_unchecked_parameters(mut self, parameters: ParameterAbsences) -> Self {
        self.unchecked_parameters = parameters;
        self
    }

    /// The absent values the parameter whose name starts at `start` in `path`
    /// can be given through `any`, past what its type says: both for
    /// `part(JSON.parse(text))`, only `null` for `part(null as any)`, and for a
    /// call that passes on a parameter, those of that parameter.
    #[must_use]
    pub fn unchecked_absences(&self, path: &str, start: u32) -> Absences {
        self.unchecked_parameters
            .get(&(path.to_owned(), start))
            .copied()
            .unwrap_or_default()
    }

    /// Adds whether the program reads `void` results (see
    /// [`Self::reads_void_results`]).
    #[must_use]
    pub const fn with_void_results(mut self, are_read: bool) -> Self {
        self.reads_void_results = are_read;
        self
    }

    /// Whether some call of a `() => void` is read as a value. Such a function type
    /// takes a function that answers one, which the call then gives.
    #[must_use]
    pub const fn reads_void_results(&self) -> bool {
        self.reads_void_results
    }

    /// Adds the members a value can lack (see [`Self::member_may_be_missing`]).
    #[must_use]
    pub fn with_missing_members(mut self, members: HashSet<(String, u32)>) -> Self {
        self.missing_members = members;
        self
    }

    /// Whether an object used at its declaring type can lack the member whose
    /// name starts at `start` in `path`, which that type requires: an object
    /// literal that leaves it out was asserted to the type (`{} as Options`),
    /// or to one whose values are used at this one.
    #[must_use]
    pub fn member_may_be_missing(&self, path: &str, start: u32) -> bool {
        !self.missing_members.is_empty() && self.missing_members.contains(&(path.to_owned(), start))
    }

    /// Adds whose prototype members read by name are on (see
    /// [`Self::prototype_owner`]).
    #[must_use]
    pub fn with_prototype_owners(mut self, owners: PrototypeOwners) -> Self {
        self.prototype_owners = owners;
        self
    }

    /// Adds what the library declares of the members the program replaces (see
    /// [`Self::built_in_signature`]).
    #[must_use]
    pub fn with_built_in_signatures(mut self, signatures: BuiltInSignatures) -> Self {
        self.built_in_signatures = signatures;
        self
    }

    /// The text of the interface that declares `member`, one the program gives
    /// to the prototype of `host`: `interface Map<K, V> { get(key: K): V |
    /// undefined; }` for `Map.prototype.get = ..`. `None` where the member has
    /// several signatures, which say no type of a function that states none.
    #[must_use]
    pub fn built_in_signature(&self, host: &str, member: &str) -> Option<&str> {
        self.built_in_signatures
            .get(&(host.to_owned(), member.to_owned()))
            .map(String::as_str)
    }

    /// The built-in whose prototype has the member that the name at `start` in
    /// `path` reads: `Array` for `last` in `xs.last()`. Known for the names the
    /// program gives to some prototype, and `None` when the object has a member
    /// of its own by the name.
    #[must_use]
    pub fn prototype_owner(&self, path: &str, start: u32) -> Option<&str> {
        self.prototype_owners
            .get(path)?
            .get(&start)
            .map(String::as_str)
    }

    /// Adds the written tuple types with a shared value (see
    /// [`Self::tuple_is_shared`]) and how elements of such tuples are used (see
    /// [`Self::tuple_read`]).
    #[must_use]
    pub fn with_shared_tuples(mut self, tuples: HashSet<(String, u32)>, reads: TupleReads) -> Self {
        self.shared_tuples = tuples;
        self.tuple_reads = reads;
        self
    }

    /// Whether the program can tell a tuple of the type written at `start` in
    /// `path` from a copy of it: `[number, number]` where some value of that
    /// type is written through, compared by identity, or read at a computed
    /// index. Such a tuple is the JavaScript array it is.
    #[must_use]
    pub fn tuple_is_shared(&self, path: &str, start: u32) -> bool {
        !self.shared_tuples.is_empty() && self.shared_tuples.contains(&(path.to_owned(), start))
    }

    /// What the read of a shared tuple's element that ends at `end` in `path` is
    /// used for, when that is no plain use of the element's type.
    #[must_use]
    pub fn tuple_read(&self, path: &str, end: u32) -> Option<TupleRead> {
        if self.tuple_reads.is_empty() {
            return None;
        }
        self.tuple_reads.get(&(path.to_owned(), end)).copied()
    }

    /// Adds the properties bracket accesses name (see [`Self::declared_key`]).
    #[must_use]
    pub fn with_declared_keys(mut self, keys: HashMap<String, FileKeys>) -> Self {
        self.declared_keys = keys;
        self
    }

    /// The property the bracket access spanning `start..end` in `path` names,
    /// when its key is one constant string and the object's type declares that
    /// property: `run` for `h["run"]`, and for `h[key]` with a `key` whose type
    /// is `"run"`. The access is then `h.run`. The key of a destructured property
    /// (`{ [key]: local }`) is one too, at the span of its expression.
    ///
    /// `None` when the key can be several strings, when evaluating it could do
    /// anything, and when only an index signature, or nothing, answers it.
    #[must_use]
    pub fn declared_key(&self, path: &str, start: u32, end: u32) -> Option<&str> {
        self.declared_keys
            .get(path)?
            .get(&(start, end))
            .map(String::as_str)
    }

    /// Adds the functions with a declared receiver (see
    /// [`Self::declares_receiver`]).
    #[must_use]
    pub fn with_receiver_functions(mut self, functions: HashMap<String, HashSet<SpanKey>>) -> Self {
        self.receiver_functions = functions;
        self
    }

    /// Whether the `function` expression or object-literal method spanning
    /// `start..end` in `path` has a `this` parameter: its own, or that of the
    /// function type its place expects (`{ get() { return this.n; } }` for an
    /// interface with `get(this: Box): number`).
    #[must_use]
    pub fn declares_receiver(&self, path: &str, start: u32, end: u32) -> bool {
        self.receiver_functions
            .get(path)
            .is_some_and(|functions| functions.contains(&(start, end)))
    }

    /// Adds the resolved calls of overloaded functions (see
    /// [`Self::overload_call`]).
    #[must_use]
    pub fn with_overload_calls(mut self, calls: OverloadCalls) -> Self {
        self.overload_calls = calls;
        self
    }

    /// The overload the call spanning `start..end` in `path` resolved to;
    /// `None` when its callee is not an overloaded function of the program.
    #[must_use]
    pub fn overload_call(&self, path: &str, start: u32, end: u32) -> Option<&OverloadCall> {
        self.overload_calls.get(path)?.get(&(start, end))
    }

    /// Every call that resolved to `overload`, in a stable order.
    #[must_use]
    pub fn calls_of_overload(&self, overload: &(String, u32)) -> Vec<OverloadCallSite<'_>> {
        let mut calls = self
            .overload_calls
            .iter()
            .flat_map(|(file, calls)| {
                calls
                    .iter()
                    .map(|(span, call)| (file.as_str(), *span, call))
            })
            .filter(|(_, _, call)| call.overload == *overload)
            .collect::<Vec<_>>();
        calls.sort_unstable_by_key(|(file, span, _)| (*file, *span));
        calls
    }

    /// Adds the evolved types of evolving-array variables (see
    /// [`Self::evolved_array_type_id_at`]).
    #[must_use]
    pub fn with_evolved_arrays(mut self, evolved_arrays: HashMap<String, FileTypes>) -> Self {
        self.evolved_arrays = evolved_arrays;
        self
    }

    /// Adds the consumed instantiations of generic function values (see
    /// [`Self::consumed_instance_type_id_at`]).
    #[must_use]
    pub fn with_consumed_instances(mut self, instances: HashMap<String, FileTypes>) -> Self {
        self.consumed_instances = instances;
        self
    }

    /// The function type the value of the call spanning `start..end` in
    /// `path` is instantiated at by the call that consumes it, when the call's
    /// own type is a GENERIC function (`take(2)` is
    /// `<T>(array: T) => T[number][]`).
    ///
    /// A generic function value has no Rust type: no closure is generic. The
    /// checker instantiates it where it is used, and that instance is the
    /// value's type there:
    ///
    /// - called at once (`chunk(2)(xs)`): the signature that call resolved to,
    ///   as a function type;
    /// - passed as an argument (`pipe(xs, take(2))`): the parameter type the
    ///   consuming call resolved, when it is a non-generic function type.
    ///
    /// `None` for every other call, including a generic value bound to a
    /// name or consumed where the checker keeps it generic.
    #[must_use]
    pub fn consumed_instance_type_id_at(
        &self,
        path: &str,
        start: u32,
        end: u32,
    ) -> Option<TsTypeId> {
        self.consumed_instances
            .get(path)?
            .get(&(start, end))
            .copied()
    }

    /// The type TypeScript evolved for the variable whose declaration name
    /// spans `start..end` in `path`, when it is declared `= []` without an
    /// annotation and grown afterwards (`xs.push(v)`).
    ///
    /// TypeScript reports `any[]` at the declaration itself and only shows the
    /// evolved type (`T[]`) at later reads; this is that type at the last read
    /// in source order. `None` when nothing was pushed (`never[]`), the element
    /// stays `any`, or the variable is never read.
    #[must_use]
    pub fn evolved_array_type_id_at(&self, path: &str, start: u32, end: u32) -> Option<TsTypeId> {
        self.evolved_arrays.get(path)?.get(&(start, end)).copied()
    }

    /// The type TypeScript evaluates the type annotation spanning
    /// `start..end` in `path` to (`getTypeFromTypeNode`): utility types,
    /// conditional, indexed-access and mapped types come back evaluated
    /// wherever their arguments are not free type parameters.
    #[must_use]
    pub fn type_node_at(&self, path: &str, start: u32, end: u32) -> Option<&TsType> {
        self.types.get(self.type_node_id_at(path, start, end)?)
    }

    /// Like [`Self::type_node_at`] but returns the interned id.
    #[must_use]
    pub fn type_node_id_at(&self, path: &str, start: u32, end: u32) -> Option<TsTypeId> {
        self.type_nodes.get(path)?.get(&(start, end)).copied()
    }

    /// The checker's type for the node spanning `start..end` in `path`.
    ///
    /// `path` is the path the file was analysed under and the offsets are
    /// UTF-8 byte offsets of the node's tokens (oxc's `Span`). Returns `None`
    /// when no value-position node has exactly that span.
    #[must_use]
    pub fn type_at(&self, path: &str, start: u32, end: u32) -> Option<&TsType> {
        let id = *self.by_span.get(path)?.get(&(start, end))?;
        self.types.get(id)
    }

    /// Like [`Self::type_at`] but returns the interned id.
    #[must_use]
    pub fn type_id_at(&self, path: &str, start: u32, end: u32) -> Option<TsTypeId> {
        self.by_span.get(path)?.get(&(start, end)).copied()
    }

    /// Whether facts were collected for `path`.
    #[must_use]
    pub fn has_file(&self, path: &str) -> bool {
        self.by_span.contains_key(path)
    }

    /// Diagnostics that are errors.
    pub fn errors(&self) -> impl Iterator<Item = &TsDiagnostic> {
        self.diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.category == TsDiagnosticCategory::Error)
    }
}
