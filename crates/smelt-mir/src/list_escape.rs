//! Escape analysis for list-typed MIR locals.
//!
//! # Why this exists
//!
//! `Type::List` lowers to `SmeltList<T>`, which is `{ id: usize, values:
//! Rc<RefCell<Vec<T>>> }`. That shape costs **two** heap allocations per list
//! — the `RcBox` (strong/weak counts, borrow flag, `Vec` header) plus the
//! element buffer — where a plain `Vec<T>` costs one. Callgrind on the
//! es-toolkit benchmark corpus puts `malloc`/`free` at roughly a third of the
//! run time in the array-heavy cases, so halving the allocation count for
//! lists that provably do not need a shared buffer is worth pricing.
//!
//! The Rust backend reads these classes to keep a frame-owned list in a plain
//! `Vec<T>` (`smelt-codegen-rust`'s `vec_list_locals`), and the
//! `list-escape-report` command prints the population.
//!
//! # The classes
//!
//! Every list-typed local in a body ([`MirFunction`] or [`MirClosure`]) is put
//! in exactly one class:
//!
//! * [`ListLocalClass::Escaping`] — a handle on this list's buffer can be
//!   observed from outside the local's own frame, so the buffer must stay
//!   shared.
//! * [`ListLocalClass::Aliased`] — not escaping, but more than one local in the
//!   same frame names the same buffer, so a write through one name must be
//!   visible through the other. A plain `Vec<T>` cannot express that without
//!   the codegen also proving one of the names dead.
//! * [`ListLocalClass::LocalImmutable`] / [`ListLocalClass::LocalMutated`] — neither. Exactly one local names the buffer
//!   for its whole lifetime and nothing outside the frame can see it. This is
//!   the tierable population, reported split by whether the list is ever
//!   mutated in place.
//! * [`ListLocalClass::HandedOff`] — as local as the two above until a *move*
//!   of its only name hands the buffer out (`return xs`, `out.push(chunk)`,
//!   `[yes, no]`). A move is the name's last use, so the frame never observes
//!   the buffer after it: the frame may keep a `Vec<T>` and build the shared
//!   buffer from it at the move.
//!
//! # Soundness direction
//!
//! **When the analysis cannot prove a list is `Local`, it says `Escaping`.**
//! A wrong `Local` would later produce generated Rust where a mutation is
//! silently lost — far worse than a missed optimization — so every unmodelled
//! construct falls to `Escaping`.
//!
//! Concretely, the analysis is a whitelist on two axes, and *anything* outside
//! the whitelist escapes:
//!
//! 1. **Definitions.** A list local's group is `Escaping` unless every
//!    definition of every member mints a fresh, unshared buffer (see
//!    [`rvalue_mints_fresh_list`]) or is a recorded alias edge.
//! 2. **Uses.** Every read of a list local is assigned an [`OperandRole`] by
//!    [`operand_roles`], which matches on the `Rvalue` variant. The match ends
//!    in a wildcard arm that gives every operand [`OperandRole::Escapes`], so a
//!    newly added `Rvalue` variant degrades to "escaping" rather than to a
//!    silently wrong `Local`.
//!
//! ## Escaping because it genuinely escapes
//!
//! These constructs really do publish the buffer, and no amount of extra
//! analysis precision would change the verdict:
//!
//! * returned ([`Terminator::Return`]) or thrown ([`Terminator::Throw`]);
//! * passed as a call argument ([`Terminator::Call`], [`Rvalue::ClosureCall`],
//!   [`Rvalue::ClosureCallSpread`], [`Rvalue::ExternalClassInstance`],
//!   [`Rvalue::HostConstruct`], [`Rvalue::AsyncOp`], `await`);
//! * the **receiver** of [`Rvalue::ListCallback`] (`map`/`filter`/`forEach`/…)
//!   and [`Rvalue::ListReduce`] — JavaScript passes the array itself to the
//!   callback (`cb(item, index, array)`), and codegen emits that argument, so
//!   the callback can retain a handle. A comparator (`sort`) and
//!   `Array.from({length}, cb)` do not receive the array and stay read-only;
//! * captured by a closure ([`Rvalue::Closure`] captures);
//! * stored into a container — a list/set/dict/tuple/struct literal, a
//!   `push`/`unshift`/`insert`/`fill`/`with` element position, `DictSet`'s
//!   value, `SetAdd`'s item, or any [`Statement::AssignPlace`] whose place is a
//!   field or index projection;
//! * erased to `SmeltUnknown` ([`Rvalue::UnknownCast`], [`Rvalue::BoxPrimitive`]);
//! * written to a module global ([`Rvalue::GlobalSet`]);
//! * transitively: unified with any of the above through an alias edge.
//!
//! ## Escaping only because the analysis cannot prove otherwise
//!
//! These are *conservative* verdicts. A more precise analysis could recover
//! some of them; they are reported under
//! [`EscapeReason::UnprovenDefinition`] / [`EscapeReason::UnmodelledUse`] so
//! the count of "genuinely escaping" is not inflated by them:
//!
//! * **parameters** — a caller-supplied list may be aliased anywhere; proving
//!   otherwise needs interprocedural analysis this pass does not do;
//! * **call and `await` results** — the callee may have kept a handle;
//! * **container reads** — a list read out of a field, index, `DictGet`,
//!   `ListPop`/`ListShift`/`ListNext`, or a `find`-shaped search is by
//!   construction a handle on a buffer that also lives inside the container;
//! * **copy destinations** — these are recorded as alias edges, so the *group*
//!   survives, but a group merged with an unproven source escapes with it;
//! * **closure capture targets** — the local inside a closure body that
//!   receives a capture is treated exactly like a parameter;
//! * **globals read back** ([`Rvalue::GlobalGet`]) and any other rvalue not in
//!   [`rvalue_mints_fresh_list`];
//! * **any operand of an `Rvalue` variant not enumerated in
//!   [`operand_roles`]** — the wildcard arm.
//!
//! # Mutation
//!
//! A `Local` list is reported as mutated when at least one of these reaches it
//! in a receiver position: [`Rvalue::ListPush`], [`Rvalue::ListExtend`],
//! [`Rvalue::ListInsert`], [`Rvalue::ListUnshift`], [`Rvalue::ListReverse`],
//! [`Rvalue::ListClear`], [`Rvalue::ListSort`], [`Rvalue::ListPop`],
//! [`Rvalue::ListShift`], [`Rvalue::ListRemove`], [`Rvalue::ListFill`],
//! [`Rvalue::ListCopyWithin`], [`Rvalue::ListSplice`] with `mutate: true`,
//! [`Rvalue::ListResize`], [`Rvalue::ListNext`] (it advances the iteration cursor), and
//! `AssignPlace { place: Place::Index { .. } }` (`arr[i] = v`).
//!
//! An immutable `Local` list is the cheapest possible win — it needs neither a
//! shared buffer nor interior mutability. A mutated `Local` list still only
//! needs a plain `Vec<T>` plus `&mut` access.

mod summary;

use std::collections::{HashMap, HashSet};

use smelt_hir::{Type, TypeId};

use self::summary::{ArgumentEffect, CallSummaries, ParamEffect, SummaryFacts};
use crate::{
    Callee, ClosureId, FuncId, GlobalProjection, LocalId, LocalKind, Mir, MirClosure, MirFunction,
    Operand, Place, Rvalue, Statement, Terminator,
};

/// The class assigned to one list-typed local.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ListLocalClass {
    /// A handle on the buffer can be observed outside this frame.
    Escaping,
    /// Confined to this frame, but more than one local names the buffer.
    Aliased,
    /// Confined to this frame and named by exactly one local, never mutated.
    LocalImmutable,
    /// Confined to this frame and named by exactly one local, mutated in place.
    LocalMutated,
    /// Named by exactly one local until a *move* of that local hands the
    /// buffer out of the frame (a return, a store into a container, a call
    /// argument), after which the frame no longer names it.
    ///
    /// Up to the hand-off nothing outside the frame can observe the buffer,
    /// and after it the frame holds no handle, so the frame may keep the
    /// elements in a plain `Vec<T>` and wrap them into the shared buffer only
    /// at the moving operand. The move is the soundness hinge: a `Copy`
    /// operand leaves the local live and is an ordinary escape.
    HandedOff,
}

impl ListLocalClass {
    /// Whether the function's own frame owns the buffer: no other name, and
    /// no observer outside the frame before a move hands it out.
    #[must_use]
    pub const fn is_frame_owned(self) -> bool {
        matches!(
            self,
            Self::LocalImmutable | Self::LocalMutated | Self::HandedOff
        )
    }

    /// A short stable label used in report tables.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Escaping => "escaping",
            Self::Aliased => "aliased",
            Self::LocalImmutable => "local-immutable",
            Self::LocalMutated => "local-mutated",
            Self::HandedOff => "handed-off",
        }
    }
}

/// Why a list local was classified [`ListLocalClass::Escaping`].
///
/// The first four variants are genuine escapes. The last two are conservative:
/// the analysis could not prove confinement, so it assumed the worst.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EscapeReason {
    /// Returned from, or thrown out of, the body.
    Returned,
    /// Passed as an argument to a call, an `await`, or a constructor.
    CallArgument,
    /// Captured by a closure environment.
    Captured,
    /// Stored into a container, a struct field, an index, or a global.
    StoredInContainer,
    /// Erased to `SmeltUnknown`.
    Erased,
    /// At least one definition in the group could not be proven to mint a
    /// fresh, unshared buffer (parameter, call result, container read, ...).
    UnprovenDefinition,
    /// Read by an `Rvalue` variant the role table does not model.
    UnmodelledUse,
}

impl EscapeReason {
    /// A short stable label used in report tables.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Returned => "returned",
            Self::CallArgument => "call-argument",
            Self::Captured => "closure-capture",
            Self::StoredInContainer => "stored-in-container",
            Self::Erased => "erased-to-unknown",
            Self::UnprovenDefinition => "unproven-definition",
            Self::UnmodelledUse => "unmodelled-use",
        }
    }

    /// Whether this reason is a real escape rather than a conservative guess.
    ///
    /// A genuine escape through a moved operand is a hand-off
    /// ([`ListLocalClass::HandedOff`]); a conservative one never is.
    #[must_use]
    pub const fn is_genuine(self) -> bool {
        matches!(
            self,
            Self::Returned
                | Self::CallArgument
                | Self::Captured
                | Self::StoredInContainer
                | Self::Erased
        )
    }
}

/// The classification of one list-typed local.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListLocalFact {
    /// The classified local.
    pub local: LocalId,
    /// The buffer group this local belongs to, named by its lowest-numbered
    /// member.
    ///
    /// Locals in one group name one buffer, so they always share a class.
    /// Counting *groups* rather than locals is what turns the report into a
    /// count of allocation sites: lowering routes a single source array through
    /// a chain of moved temporaries, and each of those is a separate `LocalId`
    /// for one `Rc<RefCell<Vec<T>>>`.
    pub group: LocalId,
    /// Source name when the local came from a user binding or named parameter.
    pub name: Option<String>,
    /// The class this local landed in.
    pub class: ListLocalClass,
    /// Why it escapes, when it does; for a `HandedOff` list, how it is handed
    /// off. `None` for `Aliased` and `Local` lists.
    pub reason: Option<EscapeReason>,
    /// Whether the list is mutated in place anywhere in the body.
    pub mutated: bool,
}

/// Which MIR body a set of facts came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BodyKey {
    /// A top-level or member function.
    Function(FuncId),
    /// A closure body.
    Closure(ClosureId),
}

/// The list-escape facts for one MIR body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BodyListEscape {
    /// Which body these facts describe.
    pub key: BodyKey,
    /// A human-readable body name for reports.
    pub name: String,
    /// Whether this body is emitted as a native Rust test.
    ///
    /// Reports use this to separate the product population from the test
    /// population: a confined list inside a `#[test]` is not code any runtime
    /// optimization would speed up. Closure bodies are always `false` because
    /// [`MirClosure`] does not record which function it was lowered from.
    pub is_test: bool,
    /// One fact per list-typed local that is defined or read in this body.
    pub locals: Vec<ListLocalFact>,
}

impl BodyListEscape {
    /// Number of locals in this body that landed in `class`.
    #[must_use]
    pub fn count(&self, class: ListLocalClass) -> usize {
        self.locals
            .iter()
            .filter(|fact| fact.class == class)
            .count()
    }

    /// Number of locals in this body that are confined to the frame.
    #[must_use]
    pub fn local_count(&self) -> usize {
        self.count(ListLocalClass::LocalImmutable)
            .saturating_add(self.count(ListLocalClass::LocalMutated))
    }
}

/// Which arguments of statically resolved calls a callee only reads.
///
/// Built from the interprocedural escape summaries, with values that may hold
/// a list without being typed as one (`unknown`, an optional list) tracked as
/// lists. A callee parameter is read-only when the callee neither keeps a
/// handle on the argument past the call nor writes through it in place. Such
/// a callee cannot tell a list from a copy of it that keeps its identity, so
/// a caller may hand it a converted copy (a `SmeltList<T>` erased into a
/// `SmeltUnknown`) without changing what either side observes.
#[derive(Debug, Clone)]
pub struct ReadOnlyArguments {
    /// The carrier-tracking summaries.
    summaries: CallSummaries,
}

impl ReadOnlyArguments {
    /// Summarize every function of `mir`.
    #[must_use]
    pub fn compute(mir: &Mir) -> Self {
        Self {
            summaries: CallSummaries::compute(mir, true, summarize_function),
        }
    }

    /// Whether `callee` only reads its argument at `index` of a call passing
    /// `arg_count` arguments. Unresolvable callees (async, generator,
    /// overridable) and broken positional mappings answer `false`.
    #[must_use]
    pub fn argument_is_read_only(&self, callee: FuncId, index: usize, arg_count: usize) -> bool {
        self.summaries.resolved(callee).is_some_and(|facts| {
            facts.argument_effect(index, arg_count) == ArgumentEffect::Confined { mutated: false }
        })
    }

    /// Whether `callee` never writes through its argument at `index` and
    /// keeps no handle on it except as its own result (`toArray(x)` returning
    /// `x`). A caller handing it a copy then holds that copy only through the
    /// call's result, and cannot tell it from the list while it never hands
    /// that result on to anything that could keep or change it.
    #[must_use]
    pub fn argument_only_returned_unmutated(
        &self,
        callee: FuncId,
        index: usize,
        arg_count: usize,
    ) -> bool {
        self.summaries
            .resolved(callee)
            .is_some_and(|facts| facts.argument_only_returned_unmutated(index, arg_count))
    }
}

/// Classify every list-typed local in every function and closure of `mir`.
///
/// Bodies with no list-typed locals are omitted. Results are ordered by body
/// (functions first, then closures) and by `LocalId` inside each body, so
/// reports diff cleanly between runs.
#[must_use]
pub fn analyze_list_escapes(mir: &Mir) -> Vec<BodyListEscape> {
    analyze_bodies(mir, false)
}

/// [`analyze_list_escapes`], asked who holds a list where it is handed on at
/// another element type, for optional and erased values that may hold one too.
///
/// Such a use makes another list of a moved one, so it hands the list off
/// instead of naming it a second time, and an absent value is no list anybody
/// could hold.
#[must_use]
pub fn analyze_list_holders(mir: &Mir) -> Vec<BodyListEscape> {
    analyze_bodies(mir, true)
}

/// Classify the lists of every body; `holders` as [`analyze_list_holders`] asks.
fn analyze_bodies(mir: &Mir, holders: bool) -> Vec<BodyListEscape> {
    let summaries = CallSummaries::compute(mir, holders, summarize_function);
    let mut out = Vec::new();
    for function in &mir.functions {
        let body = FunctionBody::from_function(function);
        let facts = analyze_body(mir, &summaries, &body, holders);
        if !facts.is_empty() {
            out.push(BodyListEscape {
                key: BodyKey::Function(function.id),
                is_test: function.is_test,
                name: mir
                    .symbols
                    .get(function.name)
                    .unwrap_or("<unknown>")
                    .to_owned(),
                locals: facts,
            });
        }
    }
    for closure in &mir.closures {
        let body = FunctionBody::from_closure(closure);
        let facts = analyze_body(mir, &summaries, &body, holders);
        if !facts.is_empty() {
            out.push(BodyListEscape {
                key: BodyKey::Closure(closure.id),
                is_test: false,
                name: format!("<closure #{}>", closure.id.0),
                locals: facts,
            });
        }
    }
    out
}

/// The parts of a function or closure body the analysis needs.
///
/// Functions and closures carry the same locals/blocks shape but are distinct
/// types; this view lets one walk serve both. `entry_locals` holds the locals
/// that arrive already-defined from outside the frame (parameters, and for a
/// closure the capture targets), which the analysis treats as unproven
/// definitions.
struct FunctionBody<'mir> {
    /// Local declarations, indexed by [`LocalId`].
    locals: &'mir [crate::LocalDecl],
    /// The body's basic blocks.
    blocks: &'mir [crate::BasicBlock],
    /// Locals bound before the first block runs.
    entry_locals: Vec<LocalId>,
}

impl<'mir> FunctionBody<'mir> {
    /// View a [`MirFunction`]: its parameters are the externally-defined locals.
    fn from_function(function: &'mir MirFunction) -> Self {
        Self {
            locals: &function.locals,
            blocks: &function.blocks,
            entry_locals: function.params.clone(),
        }
    }

    /// View a [`MirClosure`]: parameters *and* capture targets arrive from
    /// outside, so both count as externally defined.
    fn from_closure(closure: &'mir MirClosure) -> Self {
        let mut entry_locals = closure.params.clone();
        entry_locals.extend(
            closure
                .captures
                .iter()
                .filter_map(|capture| capture.target_local),
        );
        Self {
            locals: &closure.locals,
            blocks: &closure.blocks,
            entry_locals,
        }
    }

    /// The interned type of a local, if the index is in range.
    fn local_ty(&self, local: LocalId) -> Option<TypeId> {
        self.locals
            .get(usize::try_from(local.0).unwrap_or(usize::MAX))
            .map(|decl| decl.ty)
    }

    /// The source spelling of a local, when it has one.
    fn local_name(&self, mir: &Mir, local: LocalId) -> Option<String> {
        let decl = self
            .locals
            .get(usize::try_from(local.0).unwrap_or(usize::MAX))?;
        let symbol = match decl.kind {
            LocalKind::UserBinding(symbol)
            | LocalKind::Param {
                symbol: Some(symbol),
            } => symbol,
            LocalKind::Param { symbol: None } | LocalKind::Temp => return None,
        };
        mir.symbols.get(symbol).map(ToOwned::to_owned)
    }
}

/// What one operand read does to the list it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OperandRole {
    /// Read for its value; no handle survives the operation.
    Read,
    /// Receiver read; the buffer may be written through in place, but no handle
    /// leaves the frame.
    Receiver {
        /// Whether the operation writes to the receiver's buffer.
        mutating: bool,
    },
    /// The rvalue's result names the *same* buffer as this operand.
    ResultAlias {
        /// Whether the operation also writes to that buffer.
        mutating: bool,
    },
    /// A handle on this operand's buffer becomes reachable from outside.
    Escapes(EscapeReason),
}

/// One read of a bare local by an rvalue operand.
#[derive(Debug, Clone, Copy)]
struct LocalRead {
    /// The local read.
    local: LocalId,
    /// What the read does to the list it names.
    role: OperandRole,
    /// Whether the operand moves the local (its last use).
    moved: bool,
}

/// Whether `value` reads its operand at `position` (in [`Rvalue::reads`]
/// order) only for its elements: the operation keeps no handle on that list's
/// buffer and does not write through it ([`OperandRole::Read`] or a
/// non-mutating [`OperandRole::Receiver`] in the op table).
///
/// An operand the table gives no role, or any other role, answers `false`, so
/// an unmodelled operation never looks like a pure read.
pub(crate) fn reads_list_elements_only(value: &Rvalue, position: usize) -> bool {
    // An identity comparison (`a is b`, `===`) reads the list's identity, not
    // its elements: a copy is a distinct object, so it cannot be replaced by
    // its source there.
    if matches!(
        value,
        Rvalue::Binary {
            op: smelt_hir::BinOp::JsStrictEq | smelt_hir::BinOp::JsStrictNotEq,
            ..
        }
    ) {
        return false;
    }
    let mut operands = Vec::new();
    value.reads(|operand| operands.push(std::ptr::from_ref(operand)));
    let Some(target) = operands.get(position).copied() else {
        return false;
    };
    operand_roles(value).into_iter().any(|(operand, role)| {
        std::ptr::eq(operand, target)
            && matches!(
                role,
                OperandRole::Read | OperandRole::Receiver { mutating: false }
            )
    })
}

/// A [`LocalId`] index as a slice index, saturating rather than wrapping.
fn index_of(local: u32) -> usize {
    usize::try_from(local).unwrap_or(usize::MAX)
}

/// Per-body union-find over list locals plus the escape verdict for each group.
struct Groups {
    /// Union-find parent pointers, indexed by `LocalId.0`.
    parent: Vec<u32>,
    /// Escape reason for each root, when the group escapes.
    escaped: HashMap<u32, EscapeReason>,
    /// Escape reason for each root, ignoring the two body-boundary sources that
    /// [`summary`] must not count: the conservative seeding of parameters and
    /// closure capture targets, and a plain [`Terminator::Return`].
    ///
    /// A caller cares about those two separately — "the callee returns this
    /// parameter" is what makes an argument escape, while "the callee returns a
    /// buffer it minted itself" is what makes a call result fresh — so they are
    /// tracked in [`Groups::entry`] and [`Groups::returned`] instead of being
    /// folded into one verdict here.
    escaped_external: HashMap<u32, EscapeReason>,
    /// How each root's buffer is handed out of the frame by a moved operand,
    /// when that is its only way out ([`ListLocalClass::HandedOff`]).
    ///
    /// Kept apart from [`Groups::escaped`] because the per-body verdict differs
    /// (the frame owns the buffer up to the move), while the summary does not:
    /// a hand-off still publishes the buffer, so it is recorded in
    /// [`Groups::escaped_external`] (or [`Groups::returned`]) exactly as the
    /// same escape through a copied operand is.
    handed_off: HashMap<u32, EscapeReason>,
    /// Roots that contain a parameter or a closure capture target.
    entry: HashMap<u32, bool>,
    /// Roots that reach a [`Terminator::Return`] operand.
    returned: HashMap<u32, bool>,
    /// Whether each root's buffer is written in place anywhere.
    mutated: HashMap<u32, bool>,
    /// Roots whose buffer is named by more than one *concurrently live* local.
    ///
    /// A group property, not a per-local one: every local in a group names the
    /// same buffer, so they must all agree on the verdict. Keeping it per-local
    /// would let two names for one buffer report different classes and would
    /// make a per-buffer count ill-defined.
    aliased: HashMap<u32, bool>,
}

impl Groups {
    /// One singleton group per local slot.
    fn new(len: usize) -> Self {
        Self {
            parent: (0..u32::try_from(len).unwrap_or(u32::MAX)).collect(),
            escaped: HashMap::new(),
            escaped_external: HashMap::new(),
            handed_off: HashMap::new(),
            entry: HashMap::new(),
            returned: HashMap::new(),
            mutated: HashMap::new(),
            aliased: HashMap::new(),
        }
    }

    /// Union-find root of `local`, with path halving.
    fn find(&mut self, local: u32) -> u32 {
        let mut current = local;
        while let Some(&parent) = self.parent.get(index_of(current)) {
            if parent == current {
                return current;
            }
            let grand = self.parent.get(index_of(parent)).copied().unwrap_or(parent);
            if let Some(slot) = self.parent.get_mut(index_of(current)) {
                *slot = grand;
            }
            current = grand;
        }
        current
    }

    /// Merge the groups of two locals that name the same buffer.
    ///
    /// `concurrent` says whether both names can be live at the same time. It is
    /// false for an [`Operand::Move`], which [`crate::opt`]'s move-on-last-use
    /// pass only emits when the source local is dead immediately afterwards —
    /// so the buffer is *transferred*, not shared, and a plain `Vec<T>` would
    /// express it fine. HIR lowering emits `Copy` everywhere, so every `Move`
    /// in optimized MIR carries that pass's liveness guarantee. Without this
    /// distinction the measurement would be worthless: lowering routes even
    /// `const xs = [1, 2, 3]` through a temporary, and every list in the corpus
    /// would report as `Aliased`.
    fn union(&mut self, left: u32, right: u32, concurrent: bool) {
        // The lower id always wins so the representative is deterministic and
        // the reported group name does not depend on visit order.
        let (found_left, found_right) = (self.find(left), self.find(right));
        let (left_root, right_root) = (found_left.min(found_right), found_left.max(found_right));
        if left_root == right_root {
            if concurrent {
                self.aliased.insert(left_root, true);
            }
            return;
        }
        if let Some(slot) = self.parent.get_mut(index_of(right_root)) {
            *slot = left_root;
        }
        // Carry the merged group's verdicts onto the surviving root.
        if let Some(reason) = self.escaped.remove(&right_root) {
            self.escaped.entry(left_root).or_insert(reason);
        }
        if let Some(reason) = self.escaped_external.remove(&right_root) {
            self.escaped_external.entry(left_root).or_insert(reason);
        }
        if let Some(reason) = self.handed_off.remove(&right_root) {
            self.handed_off.entry(left_root).or_insert(reason);
        }
        if self.entry.remove(&right_root) == Some(true) {
            self.entry.insert(left_root, true);
        }
        if self.returned.remove(&right_root) == Some(true) {
            self.returned.insert(left_root, true);
        }
        if self.mutated.remove(&right_root) == Some(true) {
            self.mutated.insert(left_root, true);
        }
        if self.aliased.remove(&right_root) == Some(true) || concurrent {
            self.aliased.insert(left_root, true);
        }
    }

    /// Record that `local`'s whole group escapes. A genuine reason replaces a
    /// conservative one; otherwise the first recorded reason is kept, so a
    /// genuine escape seen before a conservative one is what the report shows.
    fn escape(&mut self, local: u32, reason: EscapeReason) {
        let root = self.find(local);
        Self::record(&mut self.escaped, root, reason);
        Self::record(&mut self.escaped_external, root, reason);
    }

    /// Record that a move of `local` hands its group's buffer out of the frame
    /// for the genuine `reason`: the summary sees the same escape a copied
    /// operand would publish, the per-body verdict a hand-off.
    fn hand_off(&mut self, local: u32, reason: EscapeReason) {
        let root = self.find(local);
        self.handed_off.entry(root).or_insert(reason);
        Self::record(&mut self.escaped_external, root, reason);
    }

    /// Record that a moved `local` is handed back to the caller by a
    /// [`Terminator::Return`]: [`Groups::escape_via_return`] for the summary,
    /// a hand-off for the per-body verdict.
    fn hand_off_via_return(&mut self, local: u32) {
        let root = self.find(local);
        self.returned.insert(root, true);
        self.handed_off
            .entry(root)
            .or_insert(EscapeReason::Returned);
    }

    /// Insert `reason` for `root` under the "a genuine escape may replace a
    /// conservative one, never the reverse" precedence rule.
    fn record(map: &mut HashMap<u32, EscapeReason>, root: u32, reason: EscapeReason) {
        match map.get(&root) {
            // A genuine escape is more informative than a conservative guess,
            // so it may replace one; the reverse never happens.
            Some(existing) if existing.is_genuine() || !reason.is_genuine() => {}
            _ => {
                map.insert(root, reason);
            }
        }
    }

    /// Record that `local` arrives already bound from outside the frame.
    ///
    /// This is an escape for the per-body verdict but *not* for the summary: a
    /// callee that merely reads its parameter does not make the caller's
    /// argument escape.
    fn seed_entry(&mut self, local: u32) {
        let root = self.find(local);
        self.entry.insert(root, true);
        Self::record(&mut self.escaped, root, EscapeReason::UnprovenDefinition);
    }

    /// Record that `local`'s group is handed back to the caller by a
    /// [`Terminator::Return`].
    ///
    /// An escape for the per-body verdict, and for a *parameter* it is also an
    /// escape in the summary — but a body that returns a buffer it minted
    /// itself is precisely what makes the caller's result uniquely owned, so
    /// this is kept out of [`Groups::escaped_external`].
    fn escape_via_return(&mut self, local: u32) {
        let root = self.find(local);
        self.returned.insert(root, true);
        Self::record(&mut self.escaped, root, EscapeReason::Returned);
    }

    /// Record that `local`'s buffer is written in place.
    fn mutate(&mut self, local: u32) {
        let root = self.find(local);
        self.mutated.insert(root, true);
    }

    /// The verdict on list local `local` (source name `name`): its group, and
    /// the class and escape reason the group's recorded facts put it in.
    ///
    /// Any escape makes it `Escaping`; otherwise a second concurrently live
    /// name makes it `Aliased`; otherwise it is local, mutated or not.
    fn fact(&mut self, local: LocalId, name: Option<String>) -> ListLocalFact {
        let root = self.find(local.0);
        let escaped = self.escaped.get(&root).copied();
        let handed_off = self.handed_off.get(&root).copied();
        let mutated = self.mutated.get(&root).copied().unwrap_or(false);
        let aliased = self.aliased.get(&root).copied().unwrap_or(false);
        let class = match (escaped, aliased, handed_off, mutated) {
            (Some(_), _, _, _) => ListLocalClass::Escaping,
            (None, true, _, _) => ListLocalClass::Aliased,
            (None, false, Some(_), _) => ListLocalClass::HandedOff,
            (None, false, None, true) => ListLocalClass::LocalMutated,
            (None, false, None, false) => ListLocalClass::LocalImmutable,
        };
        let reason = escaped.or(handed_off);
        ListLocalFact {
            local,
            group: LocalId(root),
            name,
            class,
            reason,
            mutated,
        }
    }

    /// What this body does to the buffer bound to list parameter `param`, as
    /// a caller's argument sees it.
    ///
    /// It escapes when its group carries any escape other than the
    /// conservative entry seeding, a plain return included, since returning a
    /// parameter hands the caller's buffer back out.
    fn param_effect(&mut self, param: LocalId) -> ParamEffect {
        let root = self.find(param.0);
        let escapes_external = self.escaped_external.contains_key(&root);
        ParamEffect {
            escapes: escapes_external || self.returned.get(&root).copied().unwrap_or(false),
            escapes_external,
            mutated: self.mutated.get(&root).copied().unwrap_or(false),
        }
    }

    /// Whether `local`'s buffer was minted in this body and is published
    /// nowhere but through a return: its group holds no entry local and has
    /// no escape other than the return itself.
    fn minted_here(&mut self, local: LocalId) -> bool {
        let root = self.find(local.0);
        !self.escaped_external.contains_key(&root)
            && !self.entry.get(&root).copied().unwrap_or(false)
    }
}

/// Classify the list-typed locals of one body, refining statically resolved
/// calls with `summaries`; `holders` as [`analyze_list_holders`] asks.
fn analyze_body(
    mir: &Mir,
    summaries: &CallSummaries,
    body: &FunctionBody<'_>,
    holders: bool,
) -> Vec<ListLocalFact> {
    let mut walk = BodyWalk::new(mir, summaries, body);
    walk.holders = holders;
    walk.run();
    walk.finish()
}

/// Derive the interprocedural summary of one function body under the summaries
/// currently known for its callees.
///
/// One walk serves both jobs: the group state it leaves behind records the
/// parameter-seeded and returned groups separately from the genuine escapes
/// (see [`Groups::escaped_external`]), so the per-body verdict and the summary
/// can be read off the same run.
fn summarize_function(
    mir: &Mir,
    summaries: &CallSummaries,
    function: &MirFunction,
) -> SummaryFacts {
    let body = FunctionBody::from_function(function);
    let mut walk = BodyWalk::new(mir, summaries, &body);
    walk.run();
    walk.summarize(function)
}

/// The mutable state of one body's walk.
///
/// Bundling the group state, the "seen anywhere" marks, and the body view into
/// one receiver keeps every rule below a method on the same value, so the
/// def/use rules read as a single pass instead of a chain of six-argument
/// helpers threading the same four references.
struct BodyWalk<'a> {
    /// Interners, used to decide which locals are list-typed.
    mir: &'a Mir,
    /// The body being walked.
    body: &'a FunctionBody<'a>,
    /// Escape summaries for statically resolvable callees.
    summaries: &'a CallSummaries,
    /// Union-find groups plus their escape/mutation verdicts.
    groups: Groups,
    /// Locals that appear anywhere in the body. Slots that are only declared
    /// are dead, and counting them would inflate the population with lists the
    /// program never allocates.
    touched: Vec<bool>,
    /// Whether the walk answers [`analyze_list_holders`].
    holders: bool,
    /// The lists it found made of another list, `(made, source)`.
    converted: Vec<(LocalId, LocalId)>,
}

impl<'a> BodyWalk<'a> {
    /// Start a walk with every list local in its own singleton group.
    fn new(mir: &'a Mir, summaries: &'a CallSummaries, body: &'a FunctionBody<'a>) -> Self {
        Self {
            mir,
            body,
            summaries,
            groups: Groups::new(body.locals.len()),
            touched: vec![false; body.locals.len()],
            holders: false,
            converted: Vec::new(),
        }
    }

    /// Whether a local holds a `Type::List`, or, when the summaries track
    /// carriers, a value that may hold a list buffer without being typed as
    /// one: the erased carrier (`unknown`) or an optional of either.
    fn is_list(&self, local: LocalId) -> bool {
        self.payload_ty(local)
            .is_some_and(|payload| match self.mir.types.get(payload) {
                Some(Type::List(_)) => true,
                Some(Type::Unknown) => self.summaries.tracks_carriers(),
                _ => false,
            })
    }

    /// The type of the value `local` holds: of an optional's payload where the
    /// summaries track carriers.
    fn payload_ty(&self, local: LocalId) -> Option<TypeId> {
        let declared = self.body.local_ty(local)?;
        Some(match self.mir.types.get(declared) {
            Some(Type::Optional(inner, _)) if self.summaries.tracks_carriers() => *inner,
            _ => declared,
        })
    }

    /// Record that a list local appears somewhere in the body.
    fn touch(&mut self, local: LocalId) {
        if let Some(slot) = self
            .touched
            .get_mut(usize::try_from(local.0).unwrap_or(usize::MAX))
        {
            *slot = true;
        }
    }

    /// Apply every def/use rule in the body.
    fn run(&mut self) {
        // A parameter or a closure capture target arrives already bound to a
        // buffer the caller may still hold. That is the conservative half of
        // the verdict: proving otherwise needs interprocedural information this
        // pass does not have.
        for param in self.body.entry_locals.clone() {
            if self.is_list(param) {
                self.touch(param);
                self.groups.seed_entry(param.0);
            }
        }

        for block in self.body.blocks {
            for statement in &block.statements {
                self.visit_statement(statement);
            }
            self.visit_terminator(block.terminator.as_ref());
        }
    }

    /// Apply the def/use rules of one statement.
    fn visit_statement(&mut self, statement: &Statement) {
        match statement {
            Statement::Assign { dest, value } => self.visit_rvalue(value, Some(*dest)),
            // Assigning through a bare local is an ordinary definition.
            Statement::AssignPlace {
                place: Place::Local(dest),
                value,
            } => self.visit_rvalue(value, Some(*dest)),
            // `obj.f = v` / `arr[i] = v` publishes the assigned value into a
            // container, so the rvalue's result escapes instead of aliasing a
            // destination. The base is a receiver: `arr[i] = v` writes through
            // it but does not leak a handle on it.
            Statement::AssignPlace {
                place: Place::Field { base, .. },
                value,
            } => {
                self.mutate_receiver(*base);
                self.visit_rvalue(value, None);
            }
            Statement::AssignPlace {
                place: Place::Index { base, index, .. },
                value,
            } => {
                self.mutate_receiver(*base);
                // A list used as an index is not a shape the backend models;
                // stay conservative rather than guess.
                self.escape_operand(index, EscapeReason::UnmodelledUse);
                self.visit_rvalue(value, None);
            }
            // A write into a module-level mutable global publishes the value
            // into a `thread_local!` cell that outlives every function body, so
            // the assigned value escapes unconditionally. There is no base
            // LOCAL to mark as a mutated receiver -- the receiver is the cell.
            Statement::AssignPlace {
                place: Place::Global { projection, .. },
                value,
            } => {
                if let GlobalProjection::Index { index, .. } = projection {
                    self.escape_operand(index, EscapeReason::UnmodelledUse);
                }
                self.visit_rvalue(value, None);
            }
            // The fused entry update reaches into a dict through `base`, binds
            // the entry to `current` (a handle on a value that also lives
            // inside the container), and stores `value` back into it.
            Statement::DictEntryUpdate {
                base,
                index,
                default,
                current,
                value,
            } => {
                self.mutate_receiver(*base);
                if self.is_list(*current) {
                    self.touch(*current);
                    self.groups
                        .escape(current.0, EscapeReason::UnprovenDefinition);
                }
                self.escape_operand(index, EscapeReason::StoredInContainer);
                self.escape_operand(default, EscapeReason::StoredInContainer);
                self.visit_rvalue(value, None);
            }
            // A new binding instance moves no value.
            Statement::StorageLive(_) => {}
        }
    }

    /// Apply the rules of one terminator.
    fn visit_terminator(&mut self, terminator: Option<&Terminator>) {
        let Some(found) = terminator else { return };
        match found {
            // A call result may be a handle the callee kept; an awaited value
            // comes from a future built elsewhere. Neither is provably fresh.
            Terminator::Call {
                callee, args, dest, ..
            } => self.visit_call(callee, args, *dest),
            Terminator::Await { future, dest, .. } => {
                self.escape_operand(future, EscapeReason::CallArgument);
                self.define_from_outside(*dest);
            }
            // A return hands the buffer to the caller. It is kept apart from
            // the other escapes because a body that returns a buffer it minted
            // itself is what makes the *caller's* result uniquely owned.
            Terminator::Return(operand) => self.return_operand(operand),
            // A throw publishes the value onto the unwind path, where no
            // summary describes what happens to it.
            Terminator::Throw(operand) => {
                self.escape_operand(operand, EscapeReason::Returned);
            }
            // Branch conditions only test a value; no handle survives.
            Terminator::Switch { cond: operand, .. }
            | Terminator::Match {
                scrutinee: operand, ..
            } => {
                if let Some(local) = operand.local()
                    && self.is_list(local)
                {
                    self.touch(local);
                }
            }
            Terminator::Goto(_) => {}
        }
    }

    /// Apply the rules of a [`Terminator::Call`].
    ///
    /// When the callee is a body this analysis has a usable summary for, each
    /// argument is refined by that summary: a parameter the callee provably
    /// does not let escape leaves the argument confined (merely mutated, if the
    /// callee writes through it), and a callee that provably returns a
    /// uniquely owned fresh list makes the destination a fresh definition
    /// rather than an unproven one.
    ///
    /// Every other callee shape — an indirect call through a runtime function
    /// value, a builtin, an out-of-range or overridable or `async`/generator
    /// target, or a mismatched argument list — is an **unknown callee**: every
    /// argument escapes and the destination is unproven. See the
    /// [`summary`] module docs for the full list.
    fn visit_call(&mut self, callee: &Callee, args: &[Operand], dest: LocalId) {
        let resolved = match callee {
            Callee::Static(func, _) => self.summaries.resolved(*func),
            // The callee value itself is handed to the dispatcher, and nothing
            // names the body that will run.
            Callee::Indirect(operand) => {
                self.escape_operand(operand, EscapeReason::CallArgument);
                None
            }
            // An op's operands are its arguments, and no summary models it.
            Callee::Op(op, _) => {
                op.reads(|operand| self.escape_operand(operand, EscapeReason::CallArgument));
                None
            }
            // The receiver flows through the base initializer and back out, and
            // no summary models that, so every argument conservatively escapes.
            Callee::Builtin(_) | Callee::BaseInit(_) => None,
        };
        let Some(summary) = resolved else {
            for arg in args {
                self.escape_operand(arg, EscapeReason::CallArgument);
            }
            self.define_from_outside(dest);
            return;
        };
        let effects = args
            .iter()
            .enumerate()
            .map(|(index, _)| summary.argument_effect(index, args.len()))
            .collect::<Vec<_>>();
        let returns_fresh = summary.returns_fresh_list();
        for (arg, effect) in args.iter().zip(effects) {
            match effect {
                ArgumentEffect::Escapes => {
                    self.escape_operand(arg, EscapeReason::CallArgument);
                }
                ArgumentEffect::Confined { mutated } => self.read_operand(arg, mutated),
            }
        }
        if returns_fresh {
            // The callee minted this buffer and published it nowhere else, so
            // the caller is its only owner: a fresh definition, exactly like a
            // literal or a `slice()`.
            if self.is_list(dest) {
                self.touch(dest);
            }
        } else {
            self.define_from_outside(dest);
        }
    }

    /// Note an argument the callee provably does not retain.
    ///
    /// Mirrors [`BodyWalk::escape_operand`]'s place handling: a projected read
    /// only touches the base, because the list being passed is not a local.
    fn read_operand(&mut self, operand: &Operand, mutated: bool) {
        match operand.place() {
            Some(&Place::Local(named)) if self.is_list(named) => {
                self.touch(named);
                if mutated {
                    self.groups.mutate(named.0);
                }
            }
            Some(&Place::Field { base, .. } | &Place::Index { base, .. }) if self.is_list(base) => {
                self.touch(base);
            }
            // Nothing to track: a constant, a non-list local or base, or a place
            // rooted at a module global (no local is involved). Spelled out so a
            // new place form must be classified here, not silently skipped.
            Some(
                Place::Local(_) | Place::Field { .. } | Place::Index { .. } | Place::Global { .. },
            )
            | None => {}
        }
    }

    /// Note the operand a [`Terminator::Return`] hands back to the caller.
    fn return_operand(&mut self, operand: &Operand) {
        match operand.place() {
            Some(&Place::Local(named)) if self.is_list(named) => {
                self.touch(named);
                if matches!(operand, Operand::Move(_)) {
                    self.groups.hand_off_via_return(named.0);
                } else {
                    self.groups.escape_via_return(named.0);
                }
            }
            // Returning `obj.items` hands back a buffer that also lives inside
            // the container, which no summary can call uniquely owned.
            Some(&Place::Field { base, .. } | &Place::Index { base, .. }) if self.is_list(base) => {
                self.touch(base);
            }
            // Nothing to track: a constant, a non-list local or base, or a place
            // rooted at a module global (no local is involved). Spelled out so a
            // new place form must be classified here, not silently skipped.
            Some(
                Place::Local(_) | Place::Field { .. } | Place::Index { .. } | Place::Global { .. },
            )
            | None => {}
        }
    }

    /// Note a destination bound to a value the analysis cannot prove fresh.
    fn define_from_outside(&mut self, dest: LocalId) {
        if self.is_list(dest) {
            self.touch(dest);
            self.groups.escape(dest.0, EscapeReason::UnprovenDefinition);
        }
    }

    /// Note an in-place write through a container base.
    fn mutate_receiver(&mut self, base: LocalId) {
        if self.is_list(base) {
            self.touch(base);
            self.groups.mutate(base.0);
        }
    }

    /// Mark every list local an operand names as escaping for `reason`.
    ///
    /// A genuine escape through a moved local is a hand-off instead: the
    /// operand is the local's last use (see [`Groups::union`] on what a
    /// `Move` guarantees), so the frame stops naming the buffer there.
    fn escape_operand(&mut self, operand: &Operand, reason: EscapeReason) {
        match operand.place() {
            Some(&Place::Local(named)) if self.is_list(named) => {
                self.touch(named);
                self.escape_local(named, reason, matches!(operand, Operand::Move(_)));
            }
            // A projected read pulls a value *out* of the base; the base itself
            // is only read.
            Some(&Place::Field { base, .. } | &Place::Index { base, .. }) if self.is_list(base) => {
                self.touch(base);
            }
            // Nothing to track: a constant, a non-list local or base, or a place
            // rooted at a module global (no local is involved). Spelled out so a
            // new place form must be classified here, not silently skipped.
            Some(
                Place::Local(_) | Place::Field { .. } | Place::Index { .. } | Place::Global { .. },
            )
            | None => {}
        }
    }

    /// Record that list local `local`, read by a moved operand when `moved`,
    /// escapes for `reason`: a hand-off when the move publishes it for a
    /// genuine reason, an escape otherwise.
    fn escape_local(&mut self, local: LocalId, reason: EscapeReason, moved: bool) {
        if moved && reason.is_genuine() {
            self.groups.hand_off(local.0, reason);
        } else {
            self.groups.escape(local.0, reason);
        }
    }

    /// Apply the role table of `value`.
    ///
    /// `dest` is the local the result is bound to, when there is one. `None`
    /// means the result is stored somewhere the analysis treats as outside the
    /// frame, which turns [`OperandRole::ResultAlias`] into an escape.
    fn visit_rvalue(&mut self, value: &Rvalue, dest: Option<LocalId>) {
        // Keyed by the operand's address, the identity `reads` hands back: a
        // container literal has one operand per element, and searching the
        // table for each read was quadratic in the literal's length. The
        // first entry for an address wins, as a front-to-back search did.
        let mut roles: HashMap<usize, OperandRole> = HashMap::new();
        for (operand, role) in operand_roles(value) {
            roles
                .entry(std::ptr::from_ref(operand).addr())
                .or_insert(role);
        }
        // `(local, concurrent)`: `concurrent` is false for a move, which
        // transfers the buffer instead of creating a second live name.
        let mut alias_sources: Vec<(LocalId, bool)> = Vec::new();
        let mut reads: Vec<LocalRead> = Vec::new();
        let mut bases: Vec<LocalId> = Vec::new();
        value.reads(|operand| {
            // Any operand the role table did not name is unmodelled, so it
            // escapes. This is what makes a newly added `Rvalue` variant (or a
            // newly added operand on an existing one) fail safe.
            let role = roles
                .get(&std::ptr::from_ref(operand).addr())
                .copied()
                .unwrap_or(OperandRole::Escapes(EscapeReason::UnmodelledUse));
            match operand.place() {
                Some(Place::Local(local)) => {
                    if let OperandRole::ResultAlias { .. } = role {
                        alias_sources.push((*local, matches!(operand, Operand::Copy(_))));
                    }
                    reads.push(LocalRead {
                        local: *local,
                        role,
                        moved: matches!(operand, Operand::Move(_)),
                    });
                }
                // A read through a projection also touches the base local, and
                // reaching into a container through a list base is a plain read.
                Some(Place::Field { base, .. } | Place::Index { base, .. }) => bases.push(*base),
                // A global-rooted place is only ever an assignment target, so
                // it names no local to record as a read.
                Some(Place::Global { .. }) => {}
                None => {}
            }
        });

        for base in bases {
            if self.is_list(base) {
                self.touch(base);
            }
        }
        for LocalRead { local, role, moved } in reads {
            if !self.is_list(local) {
                continue;
            }
            self.touch(local);
            match role {
                OperandRole::Read => {}
                OperandRole::Receiver { mutating } | OperandRole::ResultAlias { mutating } => {
                    if mutating {
                        self.groups.mutate(local.0);
                    }
                }
                OperandRole::Escapes(reason) => self.escape_local(local, reason, moved),
            }
        }
        alias_sources.retain(|(local, _)| self.is_list(*local));

        let Some(target) = dest else {
            // The result is stored into a container, so anything the result
            // would have aliased is published with it.
            for (source, concurrent) in alias_sources {
                self.escape_local(source, EscapeReason::StoredInContainer, !concurrent);
            }
            return;
        };
        if !self.is_list(target) {
            // A non-list destination cannot carry the buffer forward.
            return;
        }
        self.touch(target);
        if self.holders {
            let slot = self.payload_ty(target);
            let (same, converted): (Vec<_>, Vec<_>) = alias_sources
                .into_iter()
                .partition(|(source, _)| self.payload_ty(*source) == slot);
            for (source, concurrent) in &converted {
                self.escape_local(*source, EscapeReason::StoredInContainer, !concurrent);
                self.converted.push((target, *source));
            }
            // The value of `x = (kept = list)` is the list as well, so storing
            // it in the module variable leaves a second name for it.
            if let Rvalue::GlobalSet { value: stored, .. } = value
                && let Some(source) = stored.local().filter(|local| self.is_list(*local))
            {
                self.groups
                    .escape(source.0, EscapeReason::StoredInContainer);
            }
            if same.is_empty() && !converted.is_empty() {
                return;
            }
            alias_sources = same;
        }
        if alias_sources.is_empty() {
            let absent =
                self.holders && matches!(value, Rvalue::Use(operand) if operand.place().is_none());
            if !absent && !rvalue_mints_fresh_list(value) {
                self.groups
                    .escape(target.0, EscapeReason::UnprovenDefinition);
            }
            return;
        }
        for (source, concurrent) in alias_sources {
            self.groups.union(target.0, source.0, concurrent);
        }
    }

    /// A list made of another one is a list of its own where nobody else held
    /// that one, and may be linked to it otherwise.
    fn settle_converted(&mut self) {
        let mut open = std::mem::take(&mut self.converted);
        loop {
            let before = open.len();
            open.retain(|(made, source)| {
                let own = self.groups.fact(*source, None).class.is_frame_owned();
                if !own {
                    self.groups.escape(made.0, EscapeReason::UnprovenDefinition);
                }
                own
            });
            if open.len() == before {
                return;
            }
        }
    }

    /// Collect one fact per list-typed local that the body actually uses.
    fn finish(mut self) -> Vec<ListLocalFact> {
        self.settle_converted();
        let mut facts = Vec::new();
        for index in 0..self.body.locals.len() {
            let local = LocalId(u32::try_from(index).unwrap_or(u32::MAX));
            if !self.is_list(local) || !self.touched.get(index).copied().unwrap_or(false) {
                continue;
            }
            let name = self.body.local_name(self.mir, local);
            facts.push(self.groups.fact(local, name));
        }
        facts
    }

    /// Read the interprocedural summary off a finished walk.
    ///
    /// A parameter escapes when its group carries any escape that is not the
    /// conservative entry seeding — including a plain `Return`, since returning
    /// a parameter really does hand the caller's buffer back out. A body
    /// returns a fresh list when every `Return` operand's group was minted
    /// inside this body (no entry local reached it) and is published nowhere
    /// else.
    fn summarize(mut self, function: &MirFunction) -> SummaryFacts {
        let returns_fresh_list = self.returns_fresh_list(function);
        SummaryFacts::new(
            function,
            |param| {
                if !self.is_list(*param) {
                    // A non-list parameter cannot carry a list buffer, and a
                    // non-list argument never consults this entry. Reporting
                    // it as escaping keeps the summary conservative if it ever
                    // is.
                    return ParamEffect {
                        escapes: true,
                        escapes_external: true,
                        mutated: false,
                    };
                }
                self.groups.param_effect(*param)
            },
            returns_fresh_list,
        )
    }

    /// Whether every `Return` in this body hands back a uniquely owned buffer.
    ///
    /// False unless the declared return type is a list — a call whose
    /// destination is not list-typed never consults this — and false as soon as
    /// one return operand is anything but a list local whose group is free of
    /// entry locals and of every escape other than the return itself.
    fn returns_fresh_list(&mut self, function: &MirFunction) -> bool {
        if !matches!(self.mir.types.get(function.return_ty), Some(Type::List(_))) {
            return false;
        }
        let returned: Vec<Operand> = function
            .blocks
            .iter()
            .filter_map(|block| match block.terminator.as_ref() {
                Some(Terminator::Return(operand)) => Some(operand.clone()),
                _ => None,
            })
            .collect();
        returned.iter().all(|operand| match operand.local() {
            Some(local) if self.is_list(local) => self.groups.minted_here(local),
            // A constant, or a buffer read out through a projection: not
            // provably minted here.
            _ => false,
        })
    }
}

/// Pairs one op field's operands with its stated role.
macro_rules! push_op_role {
    ($roles:ident, one, $field:ident, $role:expr) => {
        $roles.push(($field, $role));
    };
    ($roles:ident, opt, $field:ident, $role:expr) => {
        if let Some(operand) = $field {
            $roles.push((operand, $role));
        }
    };
    ($roles:ident, many, $field:ident, $role:expr) => {
        for operand in $field {
            $roles.push((operand, $role));
        }
    };
    ($roles:ident, splice, $field:ident, $role:expr) => {
        for item in $field {
            $roles.push((&item.value, $role));
        }
    };
}

/// Generates [`rvalue_mints_fresh_list`] and `operand_roles`: the forms only MIR
/// has by hand, the rest from the op table's `fresh` facts and field roles.
macro_rules! define_list_facts {
    ($(
        $(#[$meta:meta])*
        $name:ident $({ $($(#[$field_meta:meta])* $field:ident : $kind:tt $(@ $role:tt)?),* $(,)? })?
        $($fact:ident $fact_value:tt)*
        => $display:tt;
    )*) => {
        /// Whether this rvalue's result is a brand-new list buffer nothing else names.
        ///
        /// Deliberately a short whitelist. Leaving a genuinely fresh producer out only
        /// under-counts the tierable population; putting a non-fresh one in would be
        /// unsound, so only operations whose runtime helper allocates a new `Vec` are
        /// listed. In particular the JavaScript in-place mutators (`sort`, `reverse`,
        /// `fill`, `copyWithin`) return *the receiver* and so are handled as
        /// [`OperandRole::ResultAlias`] instead of appearing here.
        #[must_use]
        #[expect(
            unused_variables,
            reason = "each arm binds every field; a fact reads the ones it needs"
        )]
        pub const fn rvalue_mints_fresh_list(value: &Rvalue) -> bool {
            match value {
                Rvalue::List(_) => true,
                $(
                    Rvalue::$name $({ $($field,)* })? => {
                        smelt_hir::op_fresh!($($fact $fact_value)*)
                    }
                )*
                // Every hand-written variant but `List` is not provably fresh.
                // Listed, not `_`: a variant added later must be vetted here,
                // and answering `false` keeps its verdict a conservative
                // `Escaping` rather than a silently wrong `Local`.
                Rvalue::Use(..)
                | Rvalue::StoreBack(..)
                | Rvalue::DictEntryPush { .. }
                | Rvalue::GeneratorYield { .. }
                | Rvalue::Set(..)
                | Rvalue::Dict(..)
                | Rvalue::Tuple(..)
                | Rvalue::Binary { .. }
                | Rvalue::Unary { .. }
                | Rvalue::UnionMethod { .. }
                | Rvalue::BoundMethod { .. }
                | Rvalue::BoundField { .. }
                | Rvalue::Struct { .. }
                | Rvalue::ExternalClassInstance { .. }
                | Rvalue::Closure { .. }
                | Rvalue::GlobalGet { .. }
                | Rvalue::GlobalSet { .. }
                | Rvalue::GlobalTextPush { .. }
                | Rvalue::Await(..) => false,
            }
        }

        /// Whether the op table states that evaluating `value` runs source code
        /// it is not handed as an operand, or stores somewhere its `mutates`
        /// operand does not name (`side_effect(true)`). Every hand-written
        /// variant answers `false` here; [`rvalue_runs_source_code`] adds them.
        #[must_use]
        #[expect(
            unused_variables,
            reason = "each arm binds every field; a fact reads the ones it needs"
        )]
        const fn rvalue_states_side_effect(value: &Rvalue) -> bool {
            match value {
                $(
                    Rvalue::$name $({ $($field,)* })? => {
                        smelt_hir::op_side_effect!($($fact $fact_value)*)
                    }
                )*
                Rvalue::Use(..)
                | Rvalue::StoreBack(..)
                | Rvalue::DictEntryPush { .. }
                | Rvalue::GeneratorYield { .. }
                | Rvalue::List(..)
                | Rvalue::Set(..)
                | Rvalue::Dict(..)
                | Rvalue::Tuple(..)
                | Rvalue::Binary { .. }
                | Rvalue::Unary { .. }
                | Rvalue::UnionMethod { .. }
                | Rvalue::BoundMethod { .. }
                | Rvalue::BoundField { .. }
                | Rvalue::Struct { .. }
                | Rvalue::ExternalClassInstance { .. }
                | Rvalue::Closure { .. }
                | Rvalue::GlobalGet { .. }
                | Rvalue::GlobalSet { .. }
                | Rvalue::GlobalTextPush { .. }
                | Rvalue::Await(..) => false,
            }
        }

        /// The role of each operand this rvalue reads, for operands the analysis models.
        ///
        /// Returned as `(&Operand, role)` pairs so [`BodyWalk::visit_rvalue`] can match them
        /// against [`Rvalue::reads`] by pointer identity — that keeps the
        /// canonical operand walk as the single enumeration point while still letting
        /// positions differ in role. **Any operand not named here gets
        /// [`OperandRole::Escapes`]**, including every operand of every variant that
        /// falls into the wildcard arm, so the table fails safe.
        #[expect(
            unused_variables,
            unused_mut,
            reason = "each arm binds every field; a field with no role contributes nothing"
        )]
        fn operand_roles(value: &Rvalue) -> Vec<(&Operand, OperandRole)> {
            const READ: OperandRole = OperandRole::Read;
            const RECV: OperandRole = OperandRole::Receiver { mutating: false };
            const RECV_MUT: OperandRole = OperandRole::Receiver { mutating: true };
            const ALIAS: OperandRole = OperandRole::ResultAlias { mutating: false };
            const ALIAS_MUT: OperandRole = OperandRole::ResultAlias { mutating: true };
            const STORED: OperandRole = OperandRole::Escapes(EscapeReason::StoredInContainer);
            const CALLED: OperandRole = OperandRole::Escapes(EscapeReason::CallArgument);
            const ERASED: OperandRole = OperandRole::Escapes(EscapeReason::Erased);

            match value {
                // Plain propagation: the destination names the source's buffer.
                Rvalue::Use(operand) => vec![(operand, ALIAS)],
                Rvalue::DictEntryPush { entry, item, .. } => {
                    vec![(entry, RECV_MUT), (item, STORED)]
                }
                // Scalar-producing inspections of arbitrary values.
                Rvalue::Binary { lhs, rhs, .. } => vec![(lhs, READ), (rhs, READ)],
                Rvalue::Unary { operand, .. } => vec![(operand, READ)],
                Rvalue::GlobalTextPush { piece, .. } => vec![(piece, READ)],
                // Genuine escapes, named explicitly so the reported reason distinguishes
                // "really escapes" from "could not prove otherwise". The verdict would
                // be the same without these arms; only the reason label would blur.
                Rvalue::List(items) | Rvalue::Set(items) | Rvalue::Tuple(items) => {
                    items.iter().map(|item| (item, STORED)).collect()
                }
                Rvalue::Dict(entries) => entries
                    .iter()
                    .flat_map(|(key, entry)| [(key, STORED), (entry, STORED)])
                    .collect(),
                Rvalue::Struct { fields, .. } => {
                    fields.iter().map(|(_, field)| (field, STORED)).collect()
                }
                Rvalue::GlobalSet { value: stored, .. } | Rvalue::StoreBack(stored) => {
                    vec![(stored, STORED)]
                }
                Rvalue::Closure { captures, .. } => captures
                    .iter()
                    .map(|capture| (capture, OperandRole::Escapes(EscapeReason::Captured)))
                    .collect(),
                Rvalue::ExternalClassInstance { args, .. } => {
                    args.iter().map(|arg| (arg, CALLED)).collect()
                }
                Rvalue::UnionMethod { receiver, args, .. } | Rvalue::BoundMethod { receiver, args, .. } => {
                    let mut roles = vec![(receiver, CALLED)];
                    roles.extend(args.iter().map(|arg| (arg, CALLED)));
                    roles
                }
                Rvalue::Await(operand) => vec![(operand, CALLED)],
                $(
                    Rvalue::$name $({ $($field,)* })? => {
                        let mut roles = Vec::new();
                        $($($(push_op_role!(roles, $kind, $field, $role);)?)*)?
                        roles
                    }
                )*
                // No modelled role: every operand these read falls to
                // `OperandRole::Escapes`. Listed, not `_`, so a variant added
                // later is given its roles deliberately; an empty list is the
                // fail-safe answer.
                Rvalue::GeneratorYield { .. } | Rvalue::BoundField { .. } | Rvalue::GlobalGet { .. } => {
                    Vec::new()
                }
            }
        }
    };
}

smelt_hir::for_each_op!(define_list_facts);

/// The operands `value` stores into a container, field, index or global.
///
/// A handle on each one is reachable from that destination after the
/// statement runs (`list.push(item)` stores `item`; `[a, b]` stores both).
///
/// Read from the same role table the list analysis uses (the op table's
/// `@STORED` fields and the hand-written container literals), so a new
/// storing operation is classified once for every client.
#[must_use]
pub fn rvalue_stored_operands(value: &Rvalue) -> Vec<&Operand> {
    operand_roles(value)
        .into_iter()
        .filter(|(_, role)| matches!(role, OperandRole::Escapes(EscapeReason::StoredInContainer)))
        .map(|(operand, _)| operand)
        .collect()
}

/// The list operands `value` writes in place: a mutating receiver
/// (`xs.push(v)`, `xs.sort()`) or the source of a mutating alias.
///
/// Read from the same role table as the escape analysis, so a new in-place
/// operation is classified once for every client.
#[must_use]
pub fn rvalue_mutated_list_operands(value: &Rvalue) -> Vec<&Operand> {
    operand_roles(value)
        .into_iter()
        .filter(|(_, role)| {
            matches!(
                role,
                OperandRole::Receiver { mutating: true }
                    | OperandRole::ResultAlias { mutating: true }
            )
        })
        .map(|(operand, _)| operand)
        .collect()
}

/// The receiver operands of `value`: the value an operation is performed ON
/// (`xs.entries()`, `xs.push(v)`, `s.length`), mutating or not.
///
/// Read from the op table's `@RECV`/`@RECV_MUT` fields, so a new operation is
/// classified once for every client.
#[must_use]
pub fn rvalue_receiver_operands(value: &Rvalue) -> Vec<&Operand> {
    operand_roles(value)
        .into_iter()
        .filter(|(_, role)| matches!(role, OperandRole::Receiver { .. }))
        .map(|(operand, _)| operand)
        .collect()
}

/// The operands whose value `value` evaluates to.
///
/// The source of a plain copy, either arm of `??`, the receiver an in-place
/// mutator returns (`xs.sort()`), the operand an erasing cast wraps, the
/// function a `this` binding wraps. A handle the result holds is a handle on
/// one of these.
#[must_use]
pub fn rvalue_passed_through_operands(value: &Rvalue) -> Vec<&Operand> {
    let mut operands: Vec<&Operand> = operand_roles(value)
        .into_iter()
        .filter(|(_, role)| matches!(role, OperandRole::ResultAlias { .. }))
        .map(|(operand, _)| operand)
        .collect();
    if let Rvalue::UnknownCast { value: inner, .. } | Rvalue::BoxPrimitive { value: inner } = value
    {
        operands.push(inner);
    }
    if let Rvalue::BindThis { callee, .. } | Rvalue::BindOwnThis { callee } = value {
        operands.push(callee);
    }
    operands
}

/// The operands `value` hands to a call it makes.
///
/// The callee and arguments of a closure call, the callback of `map`/`sort`/`reduce`, the receiver and
/// arguments of a method dispatched at run time (the op table's `@CALLED`
/// fields).
#[must_use]
pub fn rvalue_called_operands(value: &Rvalue) -> Vec<&Operand> {
    operand_roles(value)
        .into_iter()
        .filter(|(_, role)| matches!(role, OperandRole::Escapes(EscapeReason::CallArgument)))
        .map(|(operand, _)| operand)
        .collect()
}

/// Whether evaluating `value` may run source code.
///
/// It may when it calls something it is handed (`@CALLED` operands), the op table states a side effect (a
/// constructor, an awaited operation), or it is one of the hand-written forms
/// that dispatch, suspend or run a getter (`UnionMethod`, `BoundMethod`,
/// `BoundField`, `ExternalClassInstance`, `Await`, `GeneratorYield`).
#[must_use]
pub fn rvalue_runs_source_code(value: &Rvalue) -> bool {
    matches!(
        value,
        Rvalue::UnionMethod { .. }
            | Rvalue::BoundMethod { .. }
            | Rvalue::BoundField { .. }
            | Rvalue::ExternalClassInstance { .. }
            | Rvalue::Await(..)
            | Rvalue::GeneratorYield { .. }
    ) || rvalue_states_side_effect(value)
        || !rvalue_called_operands(value).is_empty()
}

/// What an rvalue does with a whole value it reads as an operand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ValueUse {
    /// Inspected (an operator operand, a non-mutating receiver): no handle
    /// on the value survives the operation.
    Looked,
    /// Handed to a call the operation makes.
    Called,
    /// Written in place (a mutating receiver).
    Mutated,
    /// The result is the value itself (a plain copy, a `??` arm).
    Copied,
    /// Kept somewhere that outlives the operation, for this reason.
    Kept(EscapeReason),
}

/// How `value` uses each operand it reads, from the same role table as the
/// escape analysis. An operand the table gives no role is absent: callers
/// treat it as unmodelled.
pub(crate) fn rvalue_value_uses(value: &Rvalue) -> Vec<(&Operand, ValueUse)> {
    operand_roles(value)
        .into_iter()
        .map(|(operand, role)| {
            let used = match role {
                OperandRole::Read | OperandRole::Receiver { mutating: false } => ValueUse::Looked,
                OperandRole::Receiver { mutating: true }
                | OperandRole::ResultAlias { mutating: true } => ValueUse::Mutated,
                OperandRole::ResultAlias { mutating: false } => ValueUse::Copied,
                OperandRole::Escapes(EscapeReason::CallArgument) => ValueUse::Called,
                OperandRole::Escapes(reason) => ValueUse::Kept(reason),
            };
            (operand, used)
        })
        .collect()
}

/// Indices of the functions a call may reach through an override, so their
/// static summaries do not describe the code that runs (see the summary
/// module).
pub(crate) fn overridable_methods(mir: &Mir) -> HashSet<usize> {
    summary::overridable_methods(mir)
}

#[cfg(test)]
mod tests;
