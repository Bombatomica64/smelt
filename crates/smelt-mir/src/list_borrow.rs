//! Which list element reads may keep the list borrowed across the code that
//! runs in their statement.
//!
//! # Why this exists
//!
//! A JavaScript array lowers to `SmeltList<T>`, a shared `Rc<RefCell<Vec<T>>>`.
//! Reading `items[i]` takes the `RefCell` borrow; the borrow lives until the end
//! of the Rust statement the read is rendered in. When that statement is a call
//! (`getValue(items[i], i)`), the list stays borrowed while the callee runs, and
//! a callee that writes the list (`items.push(..)`) panics "already borrowed"
//! where JavaScript runs on. Copying the element does not help by itself: the
//! copy is made under the same statement-long borrow.
//!
//! A hand port of es-toolkit's `sumBy` does not copy at all:
//! `fn sum_by<T>(items: &[T], get_value: impl Fn(&T) -> f64) -> f64` borrows
//! the input for the whole loop and hands the callback `&T`. Mutating the input
//! from the callback is not expressible against that signature; the team
//! restructures the rare caller that does it. This module is the whole-program
//! half of that decision: it finds the statements where code that may write a
//! list runs while an element of the list is read, so codegen can give exactly
//! those reads a borrow that ends before the code runs, and borrow everywhere
//! else.
//!
//! # The question, per list local
//!
//! For a body `B` and a list local `L`, the answer is [`ElementBorrow::Release`]
//! when some statement of `B` reads an element of `L` and runs source code (a
//! call, a callback, a dispatched method, an `await`) that may write `L`'s
//! buffer; otherwise it is [`ElementBorrow::Hold`]. Release is the fallback:
//! unsure answers release.
//!
//! The code a statement runs is summarised as an [`Effect`]: which lists it may
//! write (its own parameters, captures, lists minted by the body, or anything
//! else) and which function values it may invoke without knowing them (its own
//! parameters and captures). Static callees and closures created in the same
//! body are expanded through their effects, computed as a least fixpoint over
//! every function and closure.
//!
//! A function value `B` receives as a parameter (`getValue`) is not known in
//! `B`. The question becomes a [requirement](ReqKey) on `B`'s callers: every
//! value bound to that parameter must not write the list at stake. Smelt sees
//! the whole program, so each requirement is checked at every call site that
//! binds the parameter, following wrappers (`meanBy` passing its own `getValue`
//! on) until it reaches the closures themselves, their captures and the lists
//! those may alias. A parameter bound where Smelt cannot see it (a closure
//! parameter, a method that may be dispatched) fails the requirement. A free
//! function called only from outside the program has no binding site to check:
//! its callers are Rust code holding the hand port's contract, the borrow the
//! signature states.
//!
//! # Aliasing
//!
//! Two list locals of one body may name one buffer unless the analysis proves
//! otherwise: a list minted in the body ([`rvalue_mints_fresh_list`]) is not a
//! parameter or a capture (those were bound before it existed), and two lists
//! minted at different statements are different buffers. Everything else may
//! alias. A list `analyze_list_escapes` finds confined to its frame is reached
//! by no other code at all, up to the statement that hands it to the code it
//! runs (`[1, 2].map((x, i, all) => all.pop())`).
//!
//! A list the body minted is also out of every other code's reach while each
//! of its uses reads an element or the length, or passes it to a static callee
//! that only reads it and keeps no handle ([`ReadOnlyArguments`]: such a
//! callee hands it to no callback either). No code can write a list it cannot
//! name, so a requirement whose list is such a list holds at that binding
//! (`meanBy(Array.from(items), iteratee(f))` binds an untraceable `f` to a copy
//! only `meanBy` and `sumBy` read).
//!
//! # Function values that flow through calls
//!
//! A function value may reach the invoking body through a call result
//! (`iteratee(predicate)` returning `predicate`, or a closure it builds), a
//! cast (`value as any`), a `??` fallback or a `this` binding. Each of those
//! passes the value through: a cast or `??` names its operand, and a static
//! call's result is resolved through the callee's `return` operands, with the
//! callee's parameters bound to the call's arguments ([`Frame`]).
//!
//! # Loops over a `Map`, `Set`, record or `dict`
//!
//! The size check of such a loop asks the same question of another container:
//! may the code of the loop write the collection it walks
//! ([`collection_walks_that_write`])? So does a loop over a `Map`, `Set` or
//! record, which steps over the storage itself when nothing writes it. The effects, their fixpoint, the
//! requirements and the alias rule are the ones above, with the writes to
//! dicts and sets counted instead of those to lists ([`Written`]).
//!
//! # Soundness direction
//!
//! Every unmodelled construct answers [`ElementBorrow::Release`]: an
//! unresolvable callee, a method dispatched at run time, an `await` or `yield`,
//! a getter, a function value read out of a container, a list mutated through
//! a projection. Release costs one element copy; a wrong hold costs a panic.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

#[cfg(test)]
mod call_cases;
mod captured_reads;
mod collection_walk;
mod list_writes;
mod method_walk;
mod operation_code;
mod record_stores;
mod spread_reads;

pub(crate) use captured_reads::closure_creators;
pub use captured_reads::{CapturedReads, captured_reads, operand_base};
pub use collection_walk::{CollectionStep, collection_walks_that_write, enumerations_that_delete};
pub(crate) use list_writes::{ListWrites, looked_up_in};
pub use method_walk::{MethodWalk, method_walks_that_write};

pub(crate) use operation_code::Runs;
use operation_code::{rvalue_compared_operands, rvalue_property_key};
use record_stores::{RecordStores, StoredReads, members};
use smelt_hir::{Language, PrimitiveCastOp, Symbol, Type, TypeId};
pub(crate) use spread_reads::{SpreadRead, Taking, record_name, spread_reads};

use crate::getter_names::ReadKey;
use crate::getters::{Getters, makes_erased_getters, stores_getters};
use crate::list_escape::{
    BodyKey, ListLocalClass, ReadOnlyArguments, analyze_list_escapes, overridable_methods,
    rvalue_called_operands, rvalue_mints_fresh_list, rvalue_mutated_list_operands,
    rvalue_passed_through_operands, rvalue_runs_source_code,
};
use crate::{
    BasicBlock, BuiltinFn, Callee, ClosureId, Constant, FuncId, GlobalProjection, LocalDecl,
    LocalId, LocalKind, Mir, MirField, Operand, Place, Read, Rvalue, Statement, Terminator,
};

/// How codegen may read an element of one list local in one body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementBorrow {
    /// No statement that reads an element of the list runs code that may
    /// write it: the read may hold the list's borrow for its statement.
    Hold,
    /// Some statement reads an element and runs code that may write the list:
    /// every element read must release the borrow before the statement goes on.
    Release,
}

/// Why a list's element reads must release their borrow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HazardRoute {
    /// Code that runs may write a list it is handed as an argument (a callback
    /// receiving `(value, index, array)`, a helper mutating its parameter).
    ArgumentMutated,
    /// A closure that runs writes a list it captured, which may be the list
    /// being read (a caller's alias of it).
    CapturedAlias,
    /// The statement itself writes a list that may be the one read
    /// (`arr[j] = arr[i]`, `xs.push(ys[i])` where `xs` may be `ys`).
    StatementWrite,
    /// Code that runs writes a list reached through a container, a global or
    /// a call result, which may be any list.
    SharedState,
    /// The code that runs cannot be named: a method dispatched at run time, a
    /// function value Smelt cannot trace, an unresolvable callee, an `await`.
    Dynamic,
}

impl HazardRoute {
    /// A short stable label for reports.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ArgumentMutated => "argument-mutated",
            Self::CapturedAlias => "captured-alias",
            Self::StatementWrite => "statement-write",
            Self::SharedState => "shared-state",
            Self::Dynamic => "dynamic",
        }
    }
}

/// The verdict on one element read in a statement that runs source code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SiteVerdict {
    /// The list is confined to its frame: no other code can reach it.
    Confined,
    /// The code the statement runs is known and writes no list the read may
    /// name.
    Resolved,
    /// The statement invokes a function value of its body's parameters or
    /// captures; every binding of it the program contains was checked.
    /// `bindings` counts the call or creation sites checked, transitively;
    /// zero means the function is called only from outside the program.
    CallerChecked {
        /// Binding sites checked.
        bindings: u16,
    },
    /// The read must release its borrow.
    Hazard(HazardRoute),
}

/// One element read in a statement that runs source code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ElementSite {
    /// The body holding the statement.
    pub body: BodyKey,
    /// The list whose element is read.
    pub list: LocalId,
    /// The verdict on this read alone.
    pub verdict: SiteVerdict,
}

/// The lists of each body whose element reads release their borrow, or the
/// callbacks whose walk does.
type ReleaseTable = HashMap<BodyKey, HashMap<LocalId, HazardRoute>>;

/// The element-borrow facts of a whole program.
#[derive(Debug, Clone, Default)]
pub struct ListBorrowFacts {
    /// Per body, the lists whose element reads must release their borrow.
    release: ReleaseTable,
    /// Per body, the callbacks that may write the list an array method walks
    /// with them (`xs.map(callback)`).
    walks: ReleaseTable,
    /// Every element read in a statement that runs source code.
    sites: Vec<ElementSite>,
    /// The record fields a statement reads while it may store into the same
    /// object.
    stored_reads: StoredReads,
}

impl ListBorrowFacts {
    /// Analyse every function and closure of `mir`.
    #[must_use]
    pub fn compute(mir: &Mir) -> Self {
        let mut analysis = Analysis::new(mir);
        analysis.solve_effects();
        analysis.verdicts()
    }

    /// [`Self::compute`], and what each statement may write, by one analysis.
    pub(crate) fn with_writes(mir: &Mir) -> (Self, ListWrites) {
        let mut analysis = Analysis::new(mir);
        analysis.solve_effects();
        (
            analysis.verdicts(),
            ListWrites::of(&analysis, mir).and_maps(mir),
        )
    }

    /// How element reads of `list` in `body` may borrow.
    #[must_use]
    pub fn element_borrow(&self, body: BodyKey, list: LocalId) -> ElementBorrow {
        if self.release_route(body, list).is_some() {
            ElementBorrow::Release
        } else {
            ElementBorrow::Hold
        }
    }

    /// Why element reads of `list` in `body` release their borrow, if they do.
    #[must_use]
    pub fn release_route(&self, body: BodyKey, list: LocalId) -> Option<HazardRoute> {
        self.release.get(&body)?.get(&list).copied()
    }

    /// How an array method called in `body` with the callback in `callback`
    /// (`xs.map(callback)`) may borrow the list it walks: `Hold` for the whole
    /// walk, or `Release` before each call.
    #[must_use]
    pub fn walk_borrow(&self, body: BodyKey, callback: LocalId) -> ElementBorrow {
        let releases = self
            .walks
            .get(&body)
            .is_some_and(|callbacks| callbacks.contains_key(&callback));
        if releases {
            ElementBorrow::Release
        } else {
            ElementBorrow::Hold
        }
    }

    /// Every element read in a statement that runs source code, with its
    /// verdict, in body order.
    #[must_use]
    pub fn sites(&self) -> &[ElementSite] {
        &self.sites
    }
}

/// A statement position inside one body: block index and statement index
/// (`u32::MAX` for the terminator).
pub(crate) type Site = (u32, u32);

/// Where a local's value may come from, as seen inside its body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Origin {
    /// Parameter at this position.
    Param(usize),
    /// Closure capture at this position.
    Capture(usize),
    /// A list buffer minted by the statement at this site.
    Fresh(Site),
    /// A closure value created by the statement at this site.
    Closure(Site),
    /// The result of the static call terminating the block at this site.
    Returned(Site),
    /// Anything else: a container read, a global, an unresolvable result.
    Other,
}

impl Origin {
    /// Whether a value of this origin existed before the body minted anything:
    /// it may be any list the caller can name.
    const fn pre_existing(self) -> bool {
        matches!(
            self,
            Self::Param(_) | Self::Capture(_) | Self::Returned(_) | Self::Other
        )
    }

    /// Whether a value of this origin may be a list the body minted and
    /// published, read back.
    const fn may_be_republished(self) -> bool {
        matches!(self, Self::Returned(_) | Self::Other)
    }
}

/// The code a statement or body may run, as it bears on list buffers, in the
/// terms of one root body.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Effect {
    /// Parameters whose list may be written.
    mut_params: BTreeSet<usize>,
    /// Captures whose list may be written.
    mut_captures: BTreeSet<usize>,
    /// Lists minted in the root body that may be written. Dropped from a
    /// body's summary: a caller cannot name them.
    mut_fresh: BTreeSet<Site>,
    /// Parameters holding function values that may be invoked.
    inv_params: BTreeSet<usize>,
    /// Captures holding function values that may be invoked.
    inv_captures: BTreeSet<usize>,
    /// Anything else the code may do, by route: it is treated as writing any
    /// list it can reach.
    top: BTreeSet<HazardRoute>,
    /// Whether the code calls a closure this analysis followed.
    calls_closure: bool,
    /// The records the code may store a field into. Says nothing about lists.
    stores: RecordStores,
}

impl Written {
    /// Whether `value` builds a container of this kind that no one else holds.
    const fn mints(self, value: &Rvalue) -> bool {
        match self {
            Self::Lists => rvalue_mints_fresh_list(value),
            Self::Collections => matches!(
                value,
                Rvalue::Dict(..)
                    | Rvalue::Set(..)
                    | Rvalue::DictCopy { .. }
                    | Rvalue::SetCopy { .. }
                    | Rvalue::ListToSet { .. }
                    | Rvalue::ListPairsToDict { .. }
            ),
            Self::Removals => Self::Lists.mints(value) || Self::Collections.mints(value),
        }
    }
}

impl Effect {
    /// Whether the code touches no list and invokes nothing.
    fn is_empty(&self) -> bool {
        self.mut_params.is_empty()
            && self.mut_captures.is_empty()
            && self.mut_fresh.is_empty()
            && self.inv_params.is_empty()
            && self.inv_captures.is_empty()
            && self.top.is_empty()
    }

    /// Union `other` into `self`.
    fn merge(&mut self, other: Self) {
        self.mut_params.extend(other.mut_params);
        self.mut_captures.extend(other.mut_captures);
        self.mut_fresh.extend(other.mut_fresh);
        self.inv_params.extend(other.inv_params);
        self.inv_captures.extend(other.inv_captures);
        self.top.extend(other.top);
        self.calls_closure |= other.calls_closure;
        self.stores.merge(&other.stores);
    }
}

/// A function value bound outside the body that invokes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum FnRoot {
    /// The body's parameter at this position.
    Param(usize),
    /// The closure's capture at this position.
    Capture(usize),
}

/// The list a requirement protects, as the requiring body names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Target {
    /// The body's parameter at this position.
    Param(usize),
    /// The closure's capture at this position.
    Capture(usize),
    /// Any list that exists when the value is invoked.
    Any,
}

/// "Every value bound to `root` of `body` must not write `target`."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct ReqKey {
    /// The body that invokes the value.
    body: BodyKey,
    /// Where the value enters that body.
    root: FnRoot,
    /// The list at stake.
    target: Target,
}

/// A list an effect must not write, as the root body names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LocalTarget {
    /// This local's buffer.
    Local(LocalId),
    /// Any list that exists when the code runs.
    Any,
}

/// One body: its locals and blocks, with every local's [`Origin`]s.
struct BodyFacts<'mir> {
    /// Which body.
    key: BodyKey,
    /// Local declarations.
    locals: &'mir [LocalDecl],
    /// Blocks.
    blocks: &'mir [BasicBlock],
    /// Per local index, where its value may come from.
    origins: Vec<BTreeSet<Origin>>,
    /// Per local index, whether `analyze_list_escapes` confines it.
    confined: Vec<bool>,
    /// The operands of every `return`.
    returns: Vec<&'mir Operand>,
    /// The temporaries that only ever hold an object the body made, and where.
    made: HashMap<LocalId, Vec<Site>>,
}

/// What [`BodyFacts::new`] needs of a function or a closure.
struct BodyParts<'mir> {
    /// Which body.
    key: BodyKey,
    /// Parameter locals, in order.
    params: &'mir [LocalId],
    /// Capture target locals, in capture order.
    captures: Vec<Option<LocalId>>,
    /// Local declarations.
    locals: &'mir [LocalDecl],
    /// Blocks.
    blocks: &'mir [BasicBlock],
}

impl<'mir> BodyFacts<'mir> {
    /// Build the facts of one body. `resolves(func)` answers whether a static
    /// call of `func` may be resolved through its `return`s.
    fn new(
        parts: BodyParts<'mir>,
        confined: Vec<bool>,
        written: Written,
        resolves: impl Fn(FuncId) -> bool,
    ) -> Self {
        let BodyParts {
            key,
            params,
            captures,
            locals,
            blocks,
        } = parts;
        let mut origins: Vec<BTreeSet<Origin>> = vec![BTreeSet::new(); locals.len()];
        for (position, param) in params.iter().enumerate() {
            insert(&mut origins, *param, Origin::Param(position));
        }
        for (position, target) in captures.iter().enumerate() {
            if let Some(local) = target {
                insert(&mut origins, *local, Origin::Capture(position));
            }
        }
        // Each definition contributes an origin, or passes another local's
        // value through: iterate the copies to the least fixpoint (they can
        // form loops).
        let mut copies: Vec<(LocalId, LocalId)> = Vec::new();
        let mut returns = Vec::new();
        let mut made: HashMap<LocalId, Vec<Site>> = HashMap::new();
        let mut held = HashSet::new();
        for_each_site(blocks, |site, statement, terminator| {
            let defined = statement
                .and_then(Statement::defs)
                .or_else(|| terminator.and_then(Terminator::defs));
            if let Some(local) = defined {
                if site_value(statement, terminator).is_some_and(record_stores::makes_object) {
                    made.entry(local).or_default().push(site);
                } else {
                    held.insert(local);
                }
            }
            match statement {
                Some(
                    Statement::Assign { dest, value }
                    | Statement::AssignPlace {
                        place: Place::Local(dest),
                        value,
                    },
                ) => define(&mut origins, &mut copies, *dest, (value, written), site),
                Some(Statement::DictEntryUpdate { current, .. }) => {
                    insert(&mut origins, *current, Origin::Other);
                }
                Some(Statement::AssignPlace { .. } | Statement::StorageLive(_)) | None => {}
            }
            match terminator {
                Some(Terminator::Call {
                    callee: Callee::Static(func, _),
                    dest,
                    ..
                }) if resolves(*func) => insert(&mut origins, *dest, Origin::Returned(site)),
                Some(Terminator::Call { dest, .. } | Terminator::Await { dest, .. }) => {
                    insert(&mut origins, *dest, Origin::Other);
                }
                Some(Terminator::Return(operand)) => returns.push(operand),
                Some(
                    Terminator::Goto(_)
                    | Terminator::Switch { .. }
                    | Terminator::Match { .. }
                    | Terminator::Throw(_),
                )
                | None => {}
            }
        });
        loop {
            let mut changed = false;
            for (dest, source) in &copies {
                let from = origins
                    .get(local_index(*source))
                    .cloned()
                    .unwrap_or_default();
                if let Some(slot) = origins.get_mut(local_index(*dest)) {
                    for origin in from {
                        changed |= slot.insert(origin);
                    }
                }
            }
            if !changed {
                break;
            }
        }
        // A variable of the source may be set by a closure, too.
        let is_temp = |local: &LocalId| {
            let decl = locals.get(local.index());
            decl.is_some_and(|found| matches!(found.kind, LocalKind::Temp))
        };
        made.retain(|local, _| is_temp(local) && !held.contains(local));
        Self {
            key,
            locals,
            blocks,
            origins,
            confined,
            returns,
            made,
        }
    }

    /// The origins of `local`.
    fn origins(&self, local: LocalId) -> &BTreeSet<Origin> {
        static EMPTY: BTreeSet<Origin> = BTreeSet::new();
        self.origins.get(local_index(local)).unwrap_or(&EMPTY)
    }

    /// The type of `local`.
    fn local_ty(&self, local: LocalId) -> Option<TypeId> {
        self.locals.get(local_index(local)).map(|decl| decl.ty)
    }

    /// The statement or terminator at `site`.
    fn at(&self, site: Site) -> SiteCode<'mir> {
        let Some(block) = usize::try_from(site.0)
            .ok()
            .and_then(|block| self.blocks.get(block))
        else {
            return (None, None);
        };
        if site.1 == u32::MAX {
            return (None, block.terminator.as_ref());
        }
        let statement = usize::try_from(site.1)
            .ok()
            .and_then(|index| block.statements.get(index));
        (statement, None)
    }

    /// The closure created at `site`: its id and capture operands.
    fn closure_at(&self, site: Site) -> Option<CreatedClosure<'mir>> {
        if let Rvalue::Closure { id, captures } = self.at(site).0?.value()? {
            Some(CreatedClosure { id: *id, captures })
        } else {
            None
        }
    }

    /// The static call terminating the block at `site`: callee and arguments.
    fn call_at(&self, site: Site) -> Option<StaticCall<'mir>> {
        if let Terminator::Call {
            callee: Callee::Static(func, _),
            args,
            ..
        } = self.at(site).1?
        {
            Some((*func, args.as_slice()))
        } else {
            None
        }
    }

    /// Whether `left` and `right` may name one list buffer (see the module
    /// docs).
    fn may_alias(&self, left: LocalId, right: LocalId) -> bool {
        left == right || origins_may_alias(self.origins(left), self.origins(right))
    }

    /// Whether `local` is a list confined to this frame.
    fn is_confined(&self, local: LocalId) -> bool {
        self.confined
            .get(local_index(local))
            .copied()
            .unwrap_or(false)
    }
}

/// Whether lists of these origins may be one buffer: two pre-existing lists
/// may be; a list minted in the body is not one that existed before it, but
/// may have been published and read back.
fn origins_may_alias(left: &BTreeSet<Origin>, right: &BTreeSet<Origin>) -> bool {
    let shares_mint = left
        .iter()
        .any(|origin| matches!(origin, Origin::Fresh(_)) && right.contains(origin));
    let pre_existing = |set: &BTreeSet<Origin>| set.iter().any(|origin| origin.pre_existing());
    let republished = |set: &BTreeSet<Origin>| set.iter().any(|origin| origin.may_be_republished());
    let minted =
        |set: &BTreeSet<Origin>| set.iter().any(|origin| matches!(origin, Origin::Fresh(_)));
    shares_mint
        || (pre_existing(left) && pre_existing(right))
        || (republished(left) && minted(right))
        || (republished(right) && minted(left))
}

/// The statement or the terminator at one [`Site`].
type SiteCode<'mir> = (Option<&'mir Statement>, Option<&'mir Terminator>);

/// A static call: its callee and its arguments.
type StaticCall<'mir> = (FuncId, &'mir [Operand]);

/// Per requirement: binding sites checked, or the route of a failure.
type Solved = HashMap<ReqKey, Result<u32, HazardRoute>>;

/// Per requirement: its own binding sites and its direct failure.
type DirectOutcomes = HashMap<ReqKey, (u32, Option<HazardRoute>)>;

/// A closure value as its creating statement builds it.
#[derive(Clone, Copy)]
struct CreatedClosure<'mir> {
    /// The closure body.
    id: ClosureId,
    /// The capture operands, in the creating body's terms.
    captures: &'mir [Operand],
}

/// Record the origins `value`, assigned to `dest` at `site`, gives it.
fn define(
    origins: &mut [BTreeSet<Origin>],
    copies: &mut Vec<(LocalId, LocalId)>,
    dest: LocalId,
    (value, written): (&Rvalue, Written),
    site: Site,
) {
    if matches!(value, Rvalue::Closure { .. }) {
        insert(origins, dest, Origin::Closure(site));
        return;
    }
    if written.mints(value) {
        insert(origins, dest, Origin::Fresh(site));
        return;
    }
    let passed = rvalue_passed_through_operands(value);
    if passed.is_empty() {
        insert(origins, dest, Origin::Other);
    }
    for operand in passed {
        match operand {
            Operand::Copy(Place::Local(source)) | Operand::Move(Place::Local(source)) => {
                copies.push((dest, *source));
            }
            Operand::Copy(_) | Operand::Move(_) => insert(origins, dest, Origin::Other),
            Operand::Const(_) => {}
        }
    }
}

/// Add `origin` to `local`'s set.
fn insert(origins: &mut [BTreeSet<Origin>], local: LocalId, origin: Origin) {
    if let Some(slot) = origins.get_mut(local_index(local)) {
        slot.insert(origin);
    }
}

/// A [`LocalId`] as a slice index.
fn local_index(local: LocalId) -> usize {
    usize::try_from(local.0).unwrap_or(usize::MAX)
}

/// Visit every statement and terminator of `blocks` with its [`Site`].
pub(crate) fn for_each_site<'b>(
    blocks: &'b [BasicBlock],
    mut visit: impl FnMut(Site, Option<&'b Statement>, Option<&'b Terminator>),
) {
    for (block_position, block) in blocks.iter().enumerate() {
        let block_index = u32::try_from(block_position).unwrap_or(u32::MAX);
        for (statement_position, statement) in block.statements.iter().enumerate() {
            let statement_index = u32::try_from(statement_position).unwrap_or(u32::MAX);
            visit((block_index, statement_index), Some(statement), None);
        }
        if let Some(terminator) = &block.terminator {
            visit((block_index, u32::MAX), None, Some(terminator));
        }
    }
}

/// A body seen from the root body an effect is stated for: the root itself,
/// or a callee whose parameters are bound to a call's arguments in its
/// caller's frame.
#[derive(Clone, Copy)]
struct Frame<'a, 'mir> {
    /// The body this frame runs.
    body: &'a BodyFacts<'mir>,
    /// For a callee: the call's arguments in the calling frame.
    caller: Option<Bound<'a, 'mir>>,
    /// How many calls and closures resolution went through to reach here.
    depth: usize,
}

impl<'a, 'mir> Frame<'a, 'mir> {
    /// The root frame of `body`.
    const fn root(body: &'a BodyFacts<'mir>) -> Self {
        Self {
            body,
            caller: None,
            depth: 0,
        }
    }

    /// This frame, one resolution step deeper.
    const fn deeper(self) -> Self {
        Self {
            depth: self.depth.saturating_add(1),
            ..self
        }
    }
}

/// Call arguments, in the frame that evaluates them.
#[derive(Clone, Copy)]
struct Bound<'a, 'mir> {
    /// The frame the arguments belong to.
    frame: &'a Frame<'a, 'mir>,
    /// The arguments.
    args: &'a [Operand],
}

/// How deep call and closure resolution goes before answering "unknown".
const RESOLUTION_DEPTH: usize = 8;

/// A field or accessor: its class or interface, and its name.
type Member = (Symbol, Symbol);

/// The function a read of a member runs.
#[derive(Debug, Clone, Copy)]
enum Accessor {
    /// This getter.
    Known(FuncId),
    /// One the analysis cannot name.
    Unknown,
}

/// The members a read or a write of runs source code.
type Accessors = HashMap<Member, Accessor>;

/// The containers whose writes an analysis counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Written {
    /// Lists.
    Lists,
    /// Dicts and sets, and every other container that is not a list.
    Collections,
    /// Containers of any kind, by the writes that can take a property away: a
    /// store into an entry or an element leaves every key where it was.
    Removals,
}

/// A verdict, and the requirements it still rests on.
type RestingVerdict = (SiteVerdict, Vec<ReqKey>);

/// The whole-program analysis state.
struct Analysis<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// The containers whose writes count.
    written: Written,
    /// Every function body by `FuncId` index, then every closure body.
    bodies: Vec<BodyFacts<'mir>>,
    /// Functions a static call cannot resolve to their body (async,
    /// generator, overridable).
    unresolvable: HashSet<usize>,
    /// Functions whose parameters may be bound other than by a positional
    /// static call: those, class members (dispatched on a receiver), and
    /// rest-parameter functions.
    dynamic_entry: HashSet<usize>,
    /// `(class, field)` pairs read through a getter ([`accessors`]).
    accessors: Accessors,
    /// Every member read that can run a getter.
    getters: Getters,
    /// Whether an erased record of the program can hold a getter.
    erased_getters: bool,
    /// Whether an object of the program can store a getter as its own property.
    stored_getters: bool,
    /// The classes and interfaces no list is an instance of.
    not_lists: HashSet<Symbol>,
    /// The declared type of every `(class or interface, field)`, inherited
    /// ones included.
    field_types: HashMap<Member, TypeId>,
    /// Classes an instance of which may convert itself to a primitive.
    converting_classes: HashSet<Symbol>,
    /// Classes an instance of which may answer a comparison itself.
    comparing_classes: HashSet<Symbol>,
    /// Which static call arguments a callee only reads and keeps no handle on.
    read_only: ReadOnlyArguments,
    /// Every body's effect, at the current fixpoint iteration.
    effects: HashMap<BodyKey, Effect>,
}

impl<'mir> Analysis<'mir> {
    /// The analysis of the writes to lists.
    fn new(mir: &'mir Mir) -> Self {
        Self::of(mir, Written::Lists)
    }

    /// Gather every body and the program-wide tables.
    fn of(mir: &'mir Mir, written: Written) -> Self {
        let mut confined: HashMap<BodyKey, Vec<bool>> = HashMap::new();
        for body in analyze_list_escapes(mir) {
            let slots = confined.entry(body.key).or_default();
            for fact in &body.locals {
                let position = local_index(fact.local);
                if slots.len() <= position {
                    slots.resize(position.saturating_add(1), false);
                }
                if let Some(slot) = slots.get_mut(position) {
                    *slot = fact.class != ListLocalClass::Escaping;
                }
            }
        }
        let overridable = overridable_methods(mir);
        let mut unresolvable = HashSet::new();
        let mut dynamic_entry = HashSet::new();
        for (position, function) in mir.functions.iter().enumerate() {
            if function.is_async || function.is_generator || overridable.contains(&position) {
                unresolvable.insert(position);
                dynamic_entry.insert(position);
            }
            if function.rest.is_some() {
                dynamic_entry.insert(position);
            }
        }
        for class in &mir.classes {
            for func in class
                .methods
                .iter()
                .chain(&class.static_methods)
                .chain(class.constructor.iter())
            {
                if let Ok(position) = usize::try_from(func.0) {
                    dynamic_entry.insert(position);
                }
            }
        }
        let resolves = |func: FuncId| {
            usize::try_from(func.0).is_ok_and(|position| {
                position < mir.functions.len() && !unresolvable.contains(&position)
            })
        };
        let mut bodies = Vec::new();
        for function in &mir.functions {
            let key = BodyKey::Function(function.id);
            let parts = BodyParts {
                key,
                params: &function.params,
                captures: Vec::new(),
                locals: &function.locals,
                blocks: &function.blocks,
            };
            bodies.push(BodyFacts::new(
                parts,
                confined.remove(&key).unwrap_or_default(),
                written,
                resolves,
            ));
        }
        for closure in &mir.closures {
            let key = BodyKey::Closure(closure.id);
            let parts = BodyParts {
                key,
                params: &closure.params,
                captures: closure
                    .captures
                    .iter()
                    .map(|capture| capture.target_local)
                    .collect(),
                locals: &closure.locals,
                blocks: &closure.blocks,
            };
            bodies.push(BodyFacts::new(
                parts,
                confined.remove(&key).unwrap_or_default(),
                written,
                resolves,
            ));
        }
        Self {
            mir,
            written,
            bodies,
            unresolvable,
            dynamic_entry,
            accessors: accessors(mir),
            getters: Getters::of_mir(mir),
            erased_getters: makes_erased_getters(mir),
            stored_getters: stores_getters(mir),
            not_lists: not_lists(mir),
            field_types: field_types(mir),
            converting_classes: classes_with(mir, &CONVERSION_MEMBERS),
            comparing_classes: classes_with(mir, &COMPARISON_MEMBERS),
            read_only: ReadOnlyArguments::compute(mir),
            effects: HashMap::new(),
        }
    }

    /// The body of function `func`.
    fn function_body(&self, func: FuncId) -> Option<&BodyFacts<'mir>> {
        self.bodies.get(usize::try_from(func.0).ok()?)
    }

    /// Iterate every body's effect to the least fixpoint.
    fn solve_effects(&mut self) {
        loop {
            let mut changed = false;
            for position in 0..self.bodies.len() {
                let Some(body) = self.bodies.get(position) else {
                    continue;
                };
                let frame = Frame::root(body);
                let mut effect = Effect::default();
                for_each_site(body.blocks, |_, statement, terminator| {
                    effect.merge(self.site_effect(frame, statement, terminator));
                    let own = self.own_store(body, statement, terminator);
                    // What the caller holds is older than what the body makes.
                    if !own.is_into_made(body, |_| true) {
                        effect.stores.merge(&own.stores);
                    }
                });
                effect.mut_fresh.clear();
                let key = body.key;
                if self.effects.get(&key) != Some(&effect) {
                    self.effects.insert(key, effect);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }

    /// Classify every element read in a statement that runs source code.
    fn verdicts(&self) -> ListBorrowFacts {
        let mut sites = Vec::new();
        let mut pending: Vec<PendingSite> = Vec::new();
        let mut release = ReleaseTable::new();
        let mut walks = ReleaseTable::new();
        for body in &self.bodies {
            let frame = Frame::root(body);
            for_each_site(body.blocks, |_, statement, terminator| {
                let effect = self.site_effect(frame, statement, terminator);
                if effect.is_empty() && !site_runs_code(statement, terminator) {
                    return;
                }
                for list in self.element_reads(body, statement, terminator) {
                    let read = SiteRead {
                        body,
                        frame,
                        effect: &effect,
                        statement,
                        terminator,
                    };
                    let verdict = match self.read_verdict(read, LocalTarget::Local(list)) {
                        Ok((verdict, requirements)) => {
                            if !requirements.is_empty() {
                                pending.push(PendingSite {
                                    read: PendingRead::Element(sites.len()),
                                    requirements,
                                });
                            }
                            verdict
                        }
                        Err(route) => {
                            note_release(&mut release, body.key, list, route);
                            SiteVerdict::Hazard(route)
                        }
                    };
                    sites.push(ElementSite {
                        body: body.key,
                        list,
                        verdict,
                    });
                }
                if let Some((list, callback)) = walked_list(statement, terminator) {
                    let read = SiteRead {
                        body,
                        frame,
                        effect: &effect,
                        statement,
                        terminator,
                    };
                    match self.read_verdict(read, operand_target(list)) {
                        Ok((_, requirements)) if requirements.is_empty() => {}
                        Ok((_, requirements)) => pending.push(PendingSite {
                            read: PendingRead::Walk(body.key, callback),
                            requirements,
                        }),
                        Err(route) => note_release(&mut walks, body.key, callback, route),
                    }
                }
            });
        }
        let solved = self.solve_requirements(
            pending
                .iter()
                .flat_map(|site| site.requirements.iter().copied()),
        );
        for PendingSite { read, requirements } in pending {
            let mut bindings = 0u32;
            let mut failure = None;
            for requirement in &requirements {
                match solved.get(requirement) {
                    Some(Ok(count)) => bindings = bindings.saturating_add(*count),
                    Some(Err(route)) => failure = failure.or(Some(*route)),
                    None => failure = failure.or(Some(HazardRoute::Dynamic)),
                }
            }
            match read {
                PendingRead::Element(position) => {
                    let Some(site) = sites.get_mut(position) else {
                        continue;
                    };
                    site.verdict = match failure {
                        Some(route) => {
                            note_release(&mut release, site.body, site.list, route);
                            SiteVerdict::Hazard(route)
                        }
                        None => SiteVerdict::CallerChecked {
                            bindings: u16::try_from(bindings).unwrap_or(u16::MAX),
                        },
                    };
                }
                PendingRead::Walk(body, callback) => {
                    if let Some(route) = failure {
                        note_release(&mut walks, body, callback, route);
                    }
                }
            }
        }
        ListBorrowFacts {
            release,
            walks,
            sites,
            stored_reads: self.stored_reads(),
        }
    }

    /// Whether the code `read`'s statement runs may write the list `target`:
    /// the verdict with the requirements it still rests on, or the route of a
    /// write.
    fn read_verdict(
        &self,
        read: SiteRead<'_, '_>,
        target: LocalTarget,
    ) -> Result<RestingVerdict, HazardRoute> {
        let body = read.body;
        if let LocalTarget::Local(list) = target
            && ((body.is_confined(list) && !self.hands_over(read, list))
                || self.unpublished(body, list))
        {
            return Ok((SiteVerdict::Confined, Vec::new()));
        }
        let requirements = Self::interpret(body, read.effect, target).map_err(|route| {
            let LocalTarget::Local(list) = target else {
                return route;
            };
            if route != HazardRoute::CapturedAlias {
                route
            } else if Self::interpret(
                body,
                &self.statement_writes(read.frame, read.statement),
                target,
            )
            .is_err()
            {
                HazardRoute::StatementWrite
            } else if self.passes_alias(body, read.statement, read.terminator, list) {
                HazardRoute::ArgumentMutated
            } else {
                route
            }
        })?;
        let verdict = if requirements.is_empty() {
            SiteVerdict::Resolved
        } else {
            SiteVerdict::CallerChecked { bindings: 0 }
        };
        Ok((verdict, requirements))
    }

    /// Whether `effect`, stated for `body`, may write `target`: the route of a
    /// write, or the requirements on `body`'s callers that rule one out.
    fn interpret(
        body: &BodyFacts<'_>,
        effect: &Effect,
        target: LocalTarget,
    ) -> Result<Vec<ReqKey>, HazardRoute> {
        if let Some(route) = effect.top.iter().next() {
            return Err(*route);
        }
        let (pre_existing, republished, minted) = match target {
            LocalTarget::Any => (true, true, None),
            LocalTarget::Local(list) => {
                let origins = body.origins(list);
                (
                    origins.iter().any(|origin| origin.pre_existing()),
                    origins.iter().any(|origin| origin.may_be_republished()),
                    Some(origins),
                )
            }
        };
        if pre_existing && !(effect.mut_params.is_empty() && effect.mut_captures.is_empty()) {
            return Err(HazardRoute::CapturedAlias);
        }
        let hits_mint = effect.mut_fresh.iter().any(|site| {
            republished || minted.is_none_or(|origins| origins.contains(&Origin::Fresh(*site)))
        });
        if hits_mint {
            return Err(HazardRoute::CapturedAlias);
        }
        let lifted = lift_target(body, target);
        Ok(effect
            .inv_params
            .iter()
            .map(|param| FnRoot::Param(*param))
            .chain(
                effect
                    .inv_captures
                    .iter()
                    .map(|capture| FnRoot::Capture(*capture)),
            )
            .map(|root| ReqKey {
                body: body.key,
                root,
                target: lifted,
            })
            .collect())
    }

    /// The list locals whose elements `statement`/`terminator` reads: one
    /// (`xs[i]`), or all of them to convert them (`xs.join()`).
    fn element_reads(
        &self,
        body: &BodyFacts<'_>,
        statement_at: Option<&Statement>,
        terminator_at: Option<&Terminator>,
    ) -> Vec<LocalId> {
        let mut lists = Vec::new();
        let mut visit = |operand: &Operand| {
            if let Operand::Copy(Place::Index { base, .. })
            | Operand::Move(Place::Index { base, .. }) = operand
                && self.is_list(body, *base)
                && !lists.contains(base)
            {
                lists.push(*base);
            }
        };
        if let Some(statement) = statement_at {
            statement.reads(|read| {
                if let Read::Operand(operand) = read {
                    visit(operand);
                }
            });
        }
        if let Some(terminator) = terminator_at {
            terminator.reads(&mut visit);
            if let Terminator::Call {
                callee: Callee::Op(value, _),
                ..
            } = terminator
            {
                value.reads(&mut visit);
            }
        }
        let converted = site_value(statement_at, terminator_at)
            .into_iter()
            .flat_map(rvalue_converted_operands)
            .filter_map(Operand::local)
            .filter(|local| self.is_list(body, *local));
        for list in converted {
            if !lists.contains(&list) {
                lists.push(list);
            }
        }
        lists
    }

    /// Whether `local` of `body` is list-typed.
    fn is_list(&self, body: &BodyFacts<'_>, local: LocalId) -> bool {
        body.local_ty(local)
            .is_some_and(|ty| matches!(self.mir.types.get(ty), Some(Type::List(_))))
    }

    /// Whether a store into an element of a container of type `ty` is a write
    /// that counts.
    fn counts_store(&self, ty: Option<TypeId>) -> bool {
        let is_list = matches!(
            ty.and_then(|known| self.mir.types.get(known)),
            Some(Type::List(_))
        );
        match self.written {
            Written::Lists => self.may_be_list(ty),
            Written::Collections => !is_list,
            Written::Removals => self.may_be_erased_list(ty),
        }
    }

    /// Whether a store into a property of a value of type `ty` is a write that
    /// counts: a property of a record is an entry (`totals.sum = 1`), one of a
    /// class instance is its own field. One of a list is its length or an element
    /// that a text names.
    fn counts_property(&self, ty: Option<TypeId>) -> bool {
        match self.written {
            Written::Lists => self.may_be_list(ty),
            Written::Collections => !matches!(
                ty.and_then(|known| self.mir.types.get(known)),
                Some(Type::Class { .. })
            ),
            Written::Removals => self.may_be_erased_list(ty),
        }
    }

    /// Whether a value of type `ty` may be a list, unless the type rules it out.
    /// The match names every type, so that one added later has to answer.
    ///
    /// A tuple is one: `const xs: number[] = pair` shares its buffer. A dictionary
    /// is not: a list that is cast to one is copied into it.
    fn may_be_list(&self, ty: Option<TypeId>) -> bool {
        let Some(known) = ty.and_then(|id| self.mir.types.get(id)) else {
            return true;
        };
        match known {
            Type::List(_)
            | Type::Tuple(_)
            | Type::Unknown
            | Type::PyValue
            | Type::TypeParam { .. }
            | Type::Mapped(_)
            | Type::IndexedAccess { .. } => true,
            Type::Optional(inner, _) => self.may_be_list(Some(*inner)),
            Type::Union(arms) => arms.iter().any(|arm| self.may_be_list(Some(*arm))),
            Type::Class { name, .. } => !self.not_lists.contains(name),
            Type::Bool
            | Type::Int
            | Type::PyInt
            | Type::Float
            | Type::FixedInt(_)
            | Type::BigInt
            | Type::String
            | Type::PyStr
            | Type::Variants(_)
            | Type::Symbol
            | Type::PropKey
            | Type::Never
            | Type::None(_)
            | Type::Set(_)
            | Type::Dict(..)
            | Type::JsMap(..)
            | Type::Function(_)
            | Type::Future(_)
            | Type::Generator { .. }
            | Type::GeneratorResult { .. } => false,
        }
    }

    /// Whether a value of type `ty` may be a list whose type does not say so: a
    /// store into its `length` takes elements away.
    fn may_be_erased_list(&self, ty: Option<TypeId>) -> bool {
        !matches!(
            ty.and_then(|known| self.mir.types.get(known)),
            Some(
                Type::Class { .. }
                    | Type::Dict(..)
                    | Type::JsMap(..)
                    | Type::List(_)
                    | Type::Set(_)
                    | Type::Tuple(_)
            )
        )
    }

    /// The operands whose container `value` writes in place, of those that
    /// count.
    fn written_operands<'v>(&self, body: &BodyFacts<'_>, value: &'v Rvalue) -> Vec<&'v Operand> {
        match self.written {
            Written::Lists => {
                // The other receiver of `Reflect.set` is the object it writes.
                let other = if let Rvalue::ReflectSet { receiver, .. } = value {
                    receiver.as_ref()
                } else {
                    None
                };
                rvalue_mutated_list_operands(value)
                    .into_iter()
                    .chain(
                        value
                            .mutated_receiver()
                            .into_iter()
                            .chain(other)
                            .filter(|operand| {
                                operand
                                    .local()
                                    .is_none_or(|local| self.may_be_list(body.local_ty(local)))
                            }),
                    )
                    .collect()
            }
            Written::Collections => value
                .mutated_receiver()
                .into_iter()
                .filter(|operand| {
                    let ty = operand.local().and_then(|local| body.local_ty(local));
                    self.counts_store(ty)
                })
                .collect(),
            Written::Removals => value
                .mutated_receiver()
                .filter(|_| {
                    !matches!(
                        value,
                        Rvalue::SetAdd { .. }
                            | Rvalue::DictSet { .. }
                            | Rvalue::DictSetDefault { .. }
                            | Rvalue::DictAssign { .. }
                            | Rvalue::DictUpdate { .. }
                            | Rvalue::ListPush { .. }
                            | Rvalue::ListExtend { .. }
                            | Rvalue::ListFill { .. }
                    )
                })
                .into_iter()
                .collect(),
        }
    }

    /// Whether the statement hands a list that may alias `list` to the code
    /// it runs (names a hazard's route only).
    fn passes_alias(
        &self,
        body: &BodyFacts<'_>,
        statement: Option<&Statement>,
        terminator: Option<&Terminator>,
        list: LocalId,
    ) -> bool {
        given_operands(statement, terminator)
            .into_iter()
            .any(|operand| {
                operand
                    .local()
                    .is_some_and(|local| self.is_list(body, local) && body.may_alias(local, list))
            })
    }

    /// Whether the code the statement of `read` runs is given `list` itself:
    /// a list no other code could name until now is in that code's reach.
    fn hands_over(&self, read: SiteRead<'_, '_>, list: LocalId) -> bool {
        given_operands(read.statement, read.terminator)
            .into_iter()
            .any(|operand| operand.local() == Some(list))
            && !site_value(read.statement, read.terminator)
                .is_some_and(|value| self.walks_privately(read.body, value, list))
    }

    /// The effect of one statement or terminator of `frame`'s body.
    fn site_effect(
        &self,
        frame: Frame<'_, '_>,
        statement_at: Option<&Statement>,
        terminator_at: Option<&Terminator>,
    ) -> Effect {
        let mut effect = Effect::default();
        if let Some(statement) = statement_at {
            match statement {
                Statement::AssignPlace { place, value } => {
                    self.place_write(frame, place, &mut effect);
                    self.rvalue_effect(frame, value, &mut effect);
                }
                Statement::Assign { value, .. } => {
                    self.rvalue_effect(frame, value, &mut effect);
                }
                Statement::DictEntryUpdate { base, value, .. } => {
                    let counts = match self.written {
                        Written::Lists => self.may_be_list(frame.body.local_ty(*base)),
                        Written::Collections => true,
                        Written::Removals => false,
                    };
                    if counts {
                        Self::mutate_local(frame, *base, &mut effect);
                    }
                    self.rvalue_effect(frame, value, &mut effect);
                }
                Statement::StorageLive(_) => {}
            }
            statement.reads(|read| {
                if let Read::Operand(operand) = read {
                    self.getter_read(frame, operand, &mut effect);
                }
            });
        }
        if let Some(terminator) = terminator_at {
            terminator.reads(|operand| self.getter_read(frame, operand, &mut effect));
            match terminator {
                Terminator::Call { callee, args, .. } => match callee {
                    Callee::Static(func, _) => self.static_call(frame, *func, args, &mut effect),
                    Callee::Indirect(value) => {
                        self.invoke(
                            frame,
                            value,
                            Some(Bound {
                                frame: &frame,
                                args,
                            }),
                            &mut effect,
                        );
                    }
                    Callee::Builtin(builtin) => {
                        self.builtin_call(frame, *builtin, args, &mut effect);
                    }
                    Callee::Op(value, _) => self.rvalue_effect(frame, value, &mut effect),
                    Callee::BaseInit(_) => {
                        effect.top.insert(HazardRoute::Dynamic);
                    }
                },
                Terminator::Await { .. } => {
                    effect.top.insert(HazardRoute::Dynamic);
                }
                Terminator::Goto(_)
                | Terminator::Switch { .. }
                | Terminator::Match { .. }
                | Terminator::Return(_)
                | Terminator::Throw(_) => {}
            }
        }
        effect
    }

    /// The lists `statement` writes itself, not through code it runs: an
    /// element or projection store and an in-place list operation. Names a
    /// hazard's route only.
    fn statement_writes(&self, frame: Frame<'_, '_>, statement: Option<&Statement>) -> Effect {
        let mut effect = Effect::default();
        if let Some(Statement::AssignPlace { place, value }) = statement {
            self.place_write(frame, place, &mut effect);
            for operand in self.written_operands(frame.body, value) {
                Self::mutate(frame, operand, &mut effect);
            }
        } else if let Some(
            Statement::Assign { value, .. } | Statement::DictEntryUpdate { value, .. },
        ) = statement
        {
            for operand in self.written_operands(frame.body, value) {
                Self::mutate(frame, operand, &mut effect);
            }
        }
        effect.top.clear();
        effect
    }

    /// A read of a field stored as an accessor runs its getter.
    fn getter_read(&self, frame: Frame<'_, '_>, operand: &Operand, effect: &mut Effect) {
        if let Some(place) = operand.place()
            && self.key_runs_code(frame.body, place)
        {
            effect.top.insert(HazardRoute::Dynamic);
        }
        if let Operand::Copy(place) | Operand::Move(place) = operand
            && let Some(getter) = self.accessor(frame.body, place)
        {
            match getter {
                Accessor::Known(func) => self.static_call(frame, func, &[], effect),
                Accessor::Unknown => {
                    effect.top.insert(HazardRoute::Dynamic);
                }
            }
        }
    }

    /// The accessor `place` names; `None` for a place that is only read. The
    /// getter behind an interface, or behind a class that has subclasses, is one
    /// ([`Getters`]) that is not known.
    fn accessor(&self, body: &BodyFacts<'_>, place: &Place) -> Option<Accessor> {
        let (base, key) = match place {
            Place::Field { base, field } => (*base, ReadKey::Named(*field)),
            Place::Index { base, index, .. } => (
                *base,
                ReadKey::of_operand(&self.mir.types, index, |local| body.local_ty(local)),
            ),
            Place::Local(_) | Place::Global { .. } => return None,
        };
        let ty = body.local_ty(base)?;
        let receiver = self.mir.types.get(ty);
        if matches!(receiver, Some(Type::Dict(..))) && !self.erased_getters {
            return None;
        }
        let declared = match (receiver, key.name()) {
            (Some(Type::Class { name, .. }), Some(field)) => {
                self.accessors.get(&(*name, field)).copied()
            }
            _ => None,
        };
        declared.or_else(|| {
            self.getters
                .read_may_run(&self.mir.types, ty, key)
                .then_some(Accessor::Unknown)
        })
    }

    /// Whether the key of `place` is an object that says itself which property it
    /// names. TypeScript lets no other object than an untyped one be a key.
    fn key_runs_code(&self, body: &BodyFacts<'_>, place: &Place) -> bool {
        let (Place::Index { index, .. }
        | Place::Global {
            projection: GlobalProjection::Index { index, .. },
            ..
        }) = place
        else {
            return false;
        };
        self.is_own_key(body, index)
    }

    /// Whether `key`, made the name of a property, may run a conversion the source
    /// wrote.
    fn is_own_key(&self, body: &BodyFacts<'_>, key: &Operand) -> bool {
        let Some(place) = key.place() else {
            return false;
        };
        let ty = self.place_ty(body, place);
        match ty.and_then(|known| self.mir.types.get(known)) {
            Some(Type::Unknown) => true,
            Some(Type::Class { name, .. }) => {
                self.converting_classes.contains(name) || self.comparing_classes.contains(name)
            }
            _ => false,
        }
    }

    /// The write a projected assignment makes.
    fn place_write(&self, frame: Frame<'_, '_>, place: &Place, effect: &mut Effect) {
        if self.key_runs_code(frame.body, place) {
            effect.top.insert(HazardRoute::Dynamic);
        }
        match place {
            Place::Index { base, .. } if self.counts_store(frame.body.local_ty(*base)) => {
                Self::mutate_local(frame, *base, effect);
            }
            Place::Field { .. } if self.accessor(frame.body, place).is_some() => {
                effect.top.insert(HazardRoute::Dynamic);
            }
            Place::Field { base, .. } if self.counts_property(frame.body.local_ty(*base)) => {
                Self::mutate_local(frame, *base, effect);
            }
            Place::Global { base, projection } => {
                let global_ty = usize::try_from(*base)
                    .ok()
                    .and_then(|position| self.mir.globals.get(position))
                    .map(|global| global.ty);
                let counts = match projection {
                    GlobalProjection::Index { .. } => self.counts_store(global_ty),
                    GlobalProjection::Field(_) => self.counts_property(global_ty),
                };
                if counts {
                    effect.top.insert(HazardRoute::SharedState);
                }
            }
            Place::Local(_) | Place::Index { .. } | Place::Field { .. } => {}
        }
    }

    /// The writes and calls `value` makes.
    fn rvalue_effect(&self, frame: Frame<'_, '_>, value: &Rvalue, effect: &mut Effect) {
        for operand in self.written_operands(frame.body, value) {
            Self::mutate(frame, operand, effect);
        }
        if self.written == Written::Collections
            && matches!(
                value,
                Rvalue::DefineProperties { .. }
                    | Rvalue::ReflectDefine { .. }
                    | Rvalue::ReflectSet { .. }
            )
        {
            // The target may be the erased form of any record.
            effect.top.insert(HazardRoute::SharedState);
        }
        let converts_in_source = !self.converts_by_rule(frame.body, value)
            && rvalue_converted_operands(value)
                .into_iter()
                .any(|operand| self.converts_in_source(frame.body, operand));
        let compares_in_source = !self.comparing_classes.is_empty()
            && rvalue_compared_operands(value)
                .into_iter()
                .any(|operand| self.compares_in_source(frame.body, operand));
        // A `Map` takes its keys as they are.
        let is_map = |operand: &Operand| {
            let ty = self.operand_ty(frame.body, operand);
            matches!(
                ty.and_then(|known| self.mir.types.get(known)),
                Some(Type::JsMap(..))
            )
        };
        let names_in_source = rvalue_property_key(value)
            .is_some_and(|(object, key)| !is_map(object) && self.is_own_key(frame.body, key));
        if converts_in_source || compares_in_source || names_in_source {
            // An object's own `toString`, `valueOf`, `toJSON`, `__str__` or
            // `__eq__`: the value picks it at run time.
            effect.top.insert(HazardRoute::Dynamic);
        }
        let types = &self.mir.types;
        let runs_unnamed = match Runs::by(value) {
            Runs::Nothing => false,
            Runs::Invokes(callee, args) => {
                let bound = args.map(|given| Bound {
                    frame: &frame,
                    args: given,
                });
                self.invoke(frame, callee, bound, effect);
                false
            }
            Runs::Calls(called) => {
                for operand in called {
                    if self.may_be_callable(frame.body, operand) {
                        self.invoke(frame, operand, None, effect);
                    }
                }
                false
            }
            Runs::OwnGetters(read) => self.stored_getters && self.is_object(frame.body, &read),
            Runs::Spreads(sources) => sources.iter().any(|source| {
                self.operand_ty(frame.body, source)
                    .is_none_or(|ty| self.getters.spread_may_run(self.mir, ty))
            }),
            Runs::Accessors(read) => self.erased_getters && self.is_object(frame.body, &read),
            Runs::Member(receiver, field) => self
                .operand_ty(frame.body, receiver)
                .is_none_or(|ty| self.getters.read_may_run(types, ty, ReadKey::Named(field))),
            Runs::Element(receiver, index) => {
                let key = ReadKey::of_operand(types, index, |local| frame.body.local_ty(local));
                self.operand_ty(frame.body, receiver)
                    .is_none_or(|ty| self.getters.read_may_run(types, ty, key))
            }
            Runs::Anything => true,
        };
        if runs_unnamed {
            effect.top.insert(HazardRoute::Dynamic);
        }
    }

    /// The type of `operand`; `None` where it is not known.
    fn operand_ty(&self, body: &BodyFacts<'_>, operand: &Operand) -> Option<TypeId> {
        self.place_ty(body, operand.place()?)
    }

    /// Whether one of `operands` may be an object with properties of its own.
    fn is_object(&self, body: &BodyFacts<'_>, operands: &[&Operand]) -> bool {
        operands.iter().any(|operand| {
            operand.place().is_some_and(|place| {
                let ty = self.place_ty(body, place);
                !matches!(
                    ty.and_then(|known| self.mir.types.get(known)),
                    Some(
                        Type::Bool
                            | Type::Int
                            | Type::PyInt
                            | Type::Float
                            | Type::FixedInt(_)
                            | Type::BigInt
                            | Type::String
                            | Type::PyStr
                            | Type::Symbol
                            | Type::PropKey
                            | Type::None(_)
                    )
                )
            })
        })
    }

    /// Whether comparing `operand` may run a comparison the source wrote.
    fn compares_in_source(&self, body: &BodyFacts<'_>, operand: &Operand) -> bool {
        operand.place().is_some_and(|place| {
            self.place_ty(body, place)
                .is_none_or(|known| self.type_runs(known, &self.comparing_classes, 0))
        })
    }

    /// Whether the conversion `value` makes runs no program code, whatever is converted: a
    /// truth value in JavaScript, and a number where no object of the program converts itself.
    /// Python's `bool(x)` may call `x.__bool__`.
    fn converts_by_rule(&self, body: &BodyFacts<'_>, value: &Rvalue) -> bool {
        let language = match body.key {
            BodyKey::Function(id) => self.mir.functions.get(id.index()).map(|own| own.language),
            BodyKey::Closure(id) => self.mir.closures.get(id.index()).map(|own| own.language),
        };
        let Rvalue::PrimitiveCast { op, .. } = value else {
            return false;
        };
        (*op == PrimitiveCastOp::ToBool && language == Some(Language::TypeScript))
            || (*op == PrimitiveCastOp::ToJsNumber && !self.mir.objects_convert_themselves)
    }

    /// Whether converting `operand` to a primitive may run a conversion the
    /// source wrote.
    fn converts_in_source(&self, body: &BodyFacts<'_>, operand: &Operand) -> bool {
        match operand {
            Operand::Const(_) => false,
            Operand::Copy(place) | Operand::Move(place) => self
                .place_ty(body, place)
                .is_none_or(|known| self.type_runs(known, &self.converting_classes, 0)),
        }
    }

    /// The declared type of the value `place` reads, when it has one.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only a type that holds values gives one to a read into it"
    )]
    fn place_ty(&self, body: &BodyFacts<'_>, place: &Place) -> Option<TypeId> {
        let base_ty = |base: &LocalId| body.local_ty(*base).and_then(|ty| self.mir.types.get(ty));
        match place {
            Place::Local(local) => body.local_ty(*local),
            Place::Index { base, index, .. } => match base_ty(base)? {
                Type::List(item) | Type::Dict(_, item) => Some(*item),
                Type::Tuple(items) => {
                    if let Operand::Const(Constant::Int(position)) = **index {
                        let at = usize::try_from(position).ok()?;
                        items.get(at).copied()
                    } else {
                        None
                    }
                }
                _ => None,
            },
            Place::Field { base, field } => match base_ty(base)? {
                Type::Class { name, .. } => self.field_types.get(&(*name, *field)).copied(),
                Type::Dict(_, item) => Some(*item),
                _ => None,
            },
            Place::Global { .. } => None,
        }
    }

    /// Whether a value of type `ty`, or one it holds, may bring its own
    /// conversion or comparison: a dynamic or generic value, or an instance of one
    /// of `classes`, which have such a method in their hierarchy.
    fn type_runs(&self, ty: TypeId, classes: &HashSet<Symbol>, depth: usize) -> bool {
        let inner = |item: &TypeId| self.type_runs(*item, classes, depth.saturating_add(1));
        if depth > RESOLUTION_DEPTH {
            return true;
        }
        match self.mir.types.get(ty) {
            Some(
                Type::Bool
                | Type::Int
                | Type::PyInt
                | Type::Float
                | Type::FixedInt(_)
                | Type::BigInt
                | Type::String
                | Type::Variants(_)
                | Type::PyStr
                | Type::Symbol
                | Type::PropKey
                | Type::None(_)
                | Type::Never
                | Type::Function(_),
            ) => false,
            Some(Type::List(item) | Type::Set(item) | Type::Optional(item, _)) => inner(item),
            Some(Type::Dict(key, value) | Type::JsMap(key, value)) => inner(key) || inner(value),
            Some(Type::Tuple(items) | Type::Union(items)) => items.iter().any(inner),
            Some(Type::Class { name, .. }) => classes.contains(name),
            _ => true,
        }
    }

    /// Whether `operand` may hold a function value: anything but a scalar,
    /// a string or a collection.
    fn may_be_callable(&self, body: &BodyFacts<'_>, operand: &Operand) -> bool {
        let Some(local) = operand.local() else {
            return false;
        };
        !matches!(
            body.local_ty(local).and_then(|ty| self.mir.types.get(ty)),
            Some(
                Type::Bool
                    | Type::Int
                    | Type::PyInt
                    | Type::Float
                    | Type::FixedInt(_)
                    | Type::BigInt
                    | Type::String
                    | Type::Variants(_)
                    | Type::PyStr
                    | Type::Symbol
                    | Type::PropKey
                    | Type::None(_)
                    | Type::List(_)
                    | Type::Set(_)
                    | Type::Dict(..)
                    | Type::JsMap(..)
                    | Type::Tuple(_)
            )
        )
    }

    /// A builtin's effect: console output reads; the erased write-back writes
    /// the lists it is handed.
    fn builtin_call(
        &self,
        frame: Frame<'_, '_>,
        builtin: BuiltinFn,
        args: &[Operand],
        effect: &mut Effect,
    ) {
        let _ = self;
        match builtin {
            BuiltinFn::ConsoleLog { .. }
            | BuiltinFn::ConsoleWrite
            | BuiltinFn::ConsoleErrorWrite
            | BuiltinFn::PanicThrow => {}
            // The prototype object holds the member from then on.
            BuiltinFn::AddPrototypeMember => {
                for arg in args {
                    Self::mutate(frame, arg, effect);
                }
            }
            BuiltinFn::RemovePrototypeMember | BuiltinFn::ListedPrototypeMembers => {}
            BuiltinFn::ErasedListWriteBack => {
                for arg in args {
                    Self::mutate(frame, arg, effect);
                }
                effect.top.insert(HazardRoute::SharedState);
            }
        }
    }

    /// The effect of a static call of `func` with `args`, made in `frame`.
    fn static_call(
        &self,
        frame: Frame<'_, '_>,
        func: FuncId,
        args: &[Operand],
        effect: &mut Effect,
    ) {
        let resolvable = usize::try_from(func.0).ok().and_then(|position| {
            let function = self.mir.functions.get(position)?;
            (!self.unresolvable.contains(&position)
                && function.rest.is_none()
                && args.len() <= function.params.len())
            .then_some(())
        });
        if resolvable.is_none() {
            effect.top.insert(HazardRoute::Dynamic);
            return;
        }
        let Some(callee) = self.effects.get(&BodyKey::Function(func)) else {
            return;
        };
        effect.top.extend(callee.top.iter().copied());
        effect.calls_closure |= callee.calls_closure;
        effect.stores.merge(&callee.stores);
        for param in &callee.mut_params {
            // An omitted argument takes its default, which no caller names.
            if let Some(arg) = args.get(*param) {
                Self::mutate(frame, arg, effect);
            }
        }
        for param in &callee.inv_params {
            if let Some(arg) = args.get(*param) {
                self.invoke(frame.deeper(), arg, None, effect);
            }
        }
    }

    /// The effect of invoking the function value `callee` of `frame`, with
    /// `args` in their own frame (`None`: arguments the root does not see).
    fn invoke(
        &self,
        frame: Frame<'_, '_>,
        callee: &Operand,
        args: Option<Bound<'_, '_>>,
        effect: &mut Effect,
    ) {
        let local = match callee {
            Operand::Const(_) => return,
            Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => *local,
            Operand::Copy(_) | Operand::Move(_) => {
                effect.top.insert(HazardRoute::Dynamic);
                return;
            }
        };
        if frame.depth > RESOLUTION_DEPTH {
            effect.top.insert(HazardRoute::Dynamic);
            return;
        }
        let next = frame.deeper();
        for origin in frame.body.origins(local) {
            match (origin, frame.caller) {
                (Origin::Param(param), Some(call)) => {
                    if let Some(arg) = call.args.get(*param) {
                        let caller = Frame {
                            depth: next.depth,
                            ..*call.frame
                        };
                        self.invoke(caller, arg, args, effect);
                    }
                }
                (Origin::Param(param), None) => {
                    effect.inv_params.insert(*param);
                }
                (Origin::Capture(capture), None) => {
                    effect.inv_captures.insert(*capture);
                }
                (Origin::Closure(site), _) => match frame.body.closure_at(*site) {
                    Some(created) => self.expand_closure(next, created, args, effect),
                    None => {
                        effect.top.insert(HazardRoute::Dynamic);
                    }
                },
                (Origin::Returned(site), _) => self.invoke_returned(next, *site, args, effect),
                (Origin::Capture(_) | Origin::Fresh(_) | Origin::Other, _) => {
                    effect.top.insert(HazardRoute::Dynamic);
                }
            }
        }
    }

    /// The effect of invoking a function value the static call at `site` of
    /// `frame` returned: each `return` operand of the callee, in a frame that
    /// binds its parameters to the call's arguments.
    fn invoke_returned(
        &self,
        frame: Frame<'_, '_>,
        site: Site,
        args: Option<Bound<'_, '_>>,
        effect: &mut Effect,
    ) {
        let Some((func, call_args)) = frame.body.call_at(site) else {
            effect.top.insert(HazardRoute::Dynamic);
            return;
        };
        let Some(callee) = self.function_body(func) else {
            effect.top.insert(HazardRoute::Dynamic);
            return;
        };
        let callee_frame = Frame {
            body: callee,
            caller: Some(Bound {
                frame: &frame,
                args: call_args,
            }),
            depth: frame.depth,
        };
        for operand in &callee.returns {
            self.invoke(callee_frame, operand, args, effect);
        }
    }

    /// The effect of running `created`, a closure built in `frame`, invoked
    /// with `args`.
    fn expand_closure(
        &self,
        frame: Frame<'_, '_>,
        created: CreatedClosure<'_>,
        args: Option<Bound<'_, '_>>,
        effect: &mut Effect,
    ) {
        effect.calls_closure = true;
        let Some(closure) = self.effects.get(&BodyKey::Closure(created.id)) else {
            return;
        };
        effect.top.extend(closure.top.iter().copied());
        effect.stores.merge(&closure.stores);
        for param in &closure.mut_params {
            match args {
                Some(call) => {
                    if let Some(arg) = call.args.get(*param) {
                        Self::mutate(*call.frame, arg, effect);
                    }
                }
                None => {
                    effect.top.insert(HazardRoute::ArgumentMutated);
                }
            }
        }
        for capture in &closure.mut_captures {
            match created.captures.get(*capture) {
                Some(operand) => Self::mutate(frame, operand, effect),
                None => {
                    effect.top.insert(HazardRoute::Dynamic);
                }
            }
        }
        for param in &closure.inv_params {
            match args.and_then(|call| Some((call.frame, call.args.get(*param)?))) {
                Some((outer, arg)) => {
                    let arg_frame = Frame {
                        depth: frame.depth,
                        ..*outer
                    };
                    self.invoke(arg_frame, arg, None, effect);
                }
                None => {
                    effect.top.insert(HazardRoute::Dynamic);
                }
            }
        }
        for capture in &closure.inv_captures {
            match created.captures.get(*capture) {
                Some(operand) => self.invoke(frame, operand, None, effect),
                None => {
                    effect.top.insert(HazardRoute::Dynamic);
                }
            }
        }
    }

    /// Record a write to the list `operand` of `frame` names.
    fn mutate(frame: Frame<'_, '_>, operand: &Operand, effect: &mut Effect) {
        match operand {
            Operand::Const(_) => {}
            Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => {
                Self::mutate_local(frame, *local, effect);
            }
            Operand::Copy(_) | Operand::Move(_) => {
                effect.top.insert(HazardRoute::SharedState);
            }
        }
    }

    /// Record a write to `local`'s list, in the root's terms.
    fn mutate_local(frame: Frame<'_, '_>, local: LocalId, effect: &mut Effect) {
        for origin in frame.body.origins(local) {
            match (origin, frame.caller) {
                (Origin::Param(param), Some(call)) => {
                    if let Some(arg) = call.args.get(*param) {
                        Self::mutate(*call.frame, arg, effect);
                    }
                }
                (Origin::Param(param), None) => {
                    effect.mut_params.insert(*param);
                }
                (Origin::Capture(capture), None) => {
                    effect.mut_captures.insert(*capture);
                }
                (Origin::Fresh(site), None) => {
                    effect.mut_fresh.insert(*site);
                }
                // A list a callee minted is no list the root named before
                // the call, but it may have been published: any list.
                (
                    Origin::Capture(_)
                    | Origin::Fresh(_)
                    | Origin::Closure(_)
                    | Origin::Returned(_)
                    | Origin::Other,
                    _,
                ) => {
                    effect.top.insert(HazardRoute::SharedState);
                }
            }
        }
    }

    /// Check every requirement reachable from `roots`: per requirement, the
    /// binding sites checked, or the route of a failure.
    fn solve_requirements(&self, roots: impl Iterator<Item = ReqKey>) -> Solved {
        let mut children: HashMap<ReqKey, Vec<ReqKey>> = HashMap::new();
        let mut direct = DirectOutcomes::new();
        let mut queue: VecDeque<ReqKey> = roots.collect();
        while let Some(requirement) = queue.pop_front() {
            if direct.contains_key(&requirement) {
                continue;
            }
            let mut found = Vec::new();
            let outcome = self.check_requirement(requirement, &mut found);
            direct.insert(requirement, outcome);
            queue.extend(found.iter().filter(|child| !direct.contains_key(child)));
            children.insert(requirement, found);
        }
        // A requirement fails when it fails directly or any requirement it
        // rests on fails: propagate failures to their dependents.
        let mut dependents: HashMap<ReqKey, Vec<ReqKey>> = HashMap::new();
        for (parent, kids) in &children {
            for kid in kids {
                dependents.entry(*kid).or_default().push(*parent);
            }
        }
        let mut failed: HashMap<ReqKey, HazardRoute> = direct
            .iter()
            .filter_map(|(key, (_, failure))| failure.map(|route| (*key, route)))
            .collect();
        let mut work: VecDeque<ReqKey> = failed.keys().copied().collect();
        while let Some(key) = work.pop_front() {
            let route = failed.get(&key).copied().unwrap_or(HazardRoute::Dynamic);
            for parent in dependents.get(&key).into_iter().flatten() {
                if !failed.contains_key(parent) {
                    failed.insert(*parent, route);
                    work.push_back(*parent);
                }
            }
        }
        // A passing requirement counts its own binding sites and those of
        // every requirement it rests on.
        let mut solved = HashMap::new();
        for key in direct.keys() {
            if let Some(route) = failed.get(key) {
                solved.insert(*key, Err(*route));
                continue;
            }
            let mut seen = HashSet::new();
            let mut stack = vec![*key];
            let mut count = 0u32;
            while let Some(next) = stack.pop() {
                if !seen.insert(next) {
                    continue;
                }
                count =
                    count.saturating_add(direct.get(&next).map_or(0, |(bindings, _)| *bindings));
                stack.extend(children.get(&next).into_iter().flatten().copied());
            }
            solved.insert(*key, Ok(count));
        }
        solved
    }

    /// Check one requirement at every site that binds its value: the number
    /// of binding sites and the route of a direct failure. Requirements it
    /// rests on are pushed to `children`.
    fn check_requirement(
        &self,
        requirement: ReqKey,
        children: &mut Vec<ReqKey>,
    ) -> (u32, Option<HazardRoute>) {
        match (requirement.body, requirement.root) {
            (BodyKey::Function(func), FnRoot::Param(param)) => {
                let dynamic = usize::try_from(func.0)
                    .map_or(true, |position| self.dynamic_entry.contains(&position));
                if dynamic {
                    return (0, Some(HazardRoute::Dynamic));
                }
                let mut bindings = 0u32;
                for caller in &self.bodies {
                    let mut failure = None;
                    for_each_site(caller.blocks, |_, _, terminator| {
                        let Some(Terminator::Call {
                            callee: Callee::Static(callee, _),
                            args,
                            ..
                        }) = terminator
                        else {
                            return;
                        };
                        if *callee != func || failure.is_some() {
                            return;
                        }
                        bindings = bindings.saturating_add(1);
                        let Some(value) = args.get(param) else {
                            return;
                        };
                        let target = match requirement.target {
                            Target::Param(list) => match args.get(list) {
                                Some(operand) => operand_target(operand),
                                // An omitted list argument takes its default,
                                // which no caller names.
                                None => return,
                            },
                            Target::Capture(_) | Target::Any => LocalTarget::Any,
                        };
                        if let Err(route) = self.check_value(caller, value, target, children) {
                            failure = Some(route);
                        }
                    });
                    if failure.is_some() {
                        return (bindings, failure);
                    }
                }
                (bindings, None)
            }
            (BodyKey::Closure(id), FnRoot::Capture(capture)) => {
                let mut bindings = 0u32;
                for creator in &self.bodies {
                    let mut failure = None;
                    for_each_site(creator.blocks, |_, statement, _| {
                        let Some(Rvalue::Closure {
                            id: created,
                            captures,
                        }) = statement.and_then(Statement::value)
                        else {
                            return;
                        };
                        if *created != id || failure.is_some() {
                            return;
                        }
                        bindings = bindings.saturating_add(1);
                        let Some(value) = captures.get(capture) else {
                            failure = Some(HazardRoute::Dynamic);
                            return;
                        };
                        let target = match requirement.target {
                            Target::Capture(list) => {
                                captures.get(list).map_or(LocalTarget::Any, operand_target)
                            }
                            Target::Param(_) | Target::Any => LocalTarget::Any,
                        };
                        if let Err(route) = self.check_value(creator, value, target, children) {
                            failure = Some(route);
                        }
                    });
                    if failure.is_some() {
                        return (bindings, failure);
                    }
                }
                (bindings, None)
            }
            // A closure's parameters are bound by whoever invokes the closure
            // value, which no static site names; a function has no captures.
            (BodyKey::Closure(_), FnRoot::Param(_))
            | (BodyKey::Function(_), FnRoot::Capture(_)) => (0, Some(HazardRoute::Dynamic)),
        }
    }

    /// Whether `list` of `body` is a list the body minted and never handed to
    /// anything that could keep it or pass it on: every use of every variable that
    /// names it reads an element or the length, walks it with a callback that is
    /// not given the list ([`Self::walks_privately`]), or passes it to a static
    /// callee that only reads it and keeps no handle (which also rules out handing
    /// it to a callback). A list that is copied to a second variable is not one.
    ///
    /// No code but the body's own statements can name such a list, so no code
    /// a statement runs can write it.
    fn unpublished(&self, body: &BodyFacts<'_>, list: LocalId) -> bool {
        // The uses below are the operations on lists.
        if self.written != Written::Lists {
            return false;
        }
        let origins = body.origins(list);
        if origins.is_empty()
            || !origins
                .iter()
                .all(|origin| matches!(origin, Origin::Fresh(_)))
        {
            return false;
        }
        // Every variable that may hold the list: `const other = list` names it too.
        let named: HashSet<LocalId> = (0..)
            .map(LocalId)
            .zip(&body.origins)
            .filter(|(_, held)| !held.is_disjoint(origins))
            .map(|(local, _)| local)
            .collect();
        let names = |operand: &Operand| operand.local().is_some_and(|local| named.contains(&local));
        let mut published = false;
        for_each_site(body.blocks, |_, statement_at, terminator_at| {
            if published {
                return;
            }
            if let Some(statement) = statement_at {
                // A move leaves the list one name.
                if matches!(
                    statement,
                    Statement::Assign {
                        value: Rvalue::Use(Operand::Move(Place::Local(_))),
                        ..
                    }
                ) {
                    return;
                }
                let only_reads = statement
                    .value()
                    .map(|value| self.only_reads(body, value, list));
                statement.reads(|read| match read {
                    Read::Base(local) => published |= named.contains(&local),
                    Read::Operand(operand) => {
                        published |= names(operand)
                            && !only_reads.as_ref().is_some_and(|only| only(operand));
                    }
                });
            }
            if let Some(terminator) = terminator_at {
                match terminator {
                    Terminator::Call {
                        callee: Callee::Static(func, _),
                        args,
                        ..
                    } => {
                        for (position, arg) in args.iter().enumerate() {
                            if names(arg)
                                && !self.read_only.argument_is_read_only(
                                    *func,
                                    position,
                                    args.len(),
                                )
                            {
                                published = true;
                            }
                        }
                    }
                    Terminator::Call {
                        callee: Callee::Op(value, _),
                        ..
                    } => {
                        let only_reads = self.only_reads(body, value, list);
                        value.reads(|operand| published |= names(operand) && !only_reads(operand));
                        terminator
                            .reads(|operand| published |= names(operand) && !only_reads(operand));
                    }
                    Terminator::Call { .. }
                    | Terminator::Goto(_)
                    | Terminator::Await { .. }
                    | Terminator::Switch { .. }
                    | Terminator::Match { .. }
                    | Terminator::Return(_)
                    | Terminator::Throw(_) => {
                        terminator.reads(|operand| published |= names(operand));
                    }
                }
            }
        });
        !published
    }

    /// Whether an operand of `value` that names a list has its length read and
    /// nothing else, or is `list` where `value` walks it privately.
    fn only_reads(
        &self,
        body: &BodyFacts<'_>,
        value: &Rvalue,
        list: LocalId,
    ) -> impl Fn(&Operand) -> bool + use<> {
        let measures = matches!(value, Rvalue::Len { .. } | Rvalue::IsEmpty { .. });
        let walks = self.walks_privately(body, value, list);
        move |operand| measures || (walks && operand.local() == Some(list))
    }

    /// Whether `value` is an array method that walks `list` with a callback
    /// whose parameters leave no room for the list itself: JavaScript passes
    /// it after the element and the index, and the callback of `(x) => ..` or
    /// `(x, i) => ..` drops it. No code gets a handle on the list from such a
    /// walk, unless the list is also the reducer's seed.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "two methods hand the walked list to their callback; no other value walks one"
    )]
    fn walks_privately(&self, body: &BodyFacts<'_>, value: &Rvalue, list: LocalId) -> bool {
        let (walked, callback, array_position) = match value {
            Rvalue::ListCallback {
                list: walked,
                callback,
                ..
            } => (walked, callback, 2),
            Rvalue::ListReduce {
                list: walked,
                callback,
                initial,
                ..
            } => {
                if initial
                    .as_ref()
                    .is_some_and(|seed| seed.local() == Some(list))
                {
                    return false;
                }
                (walked, callback, 3)
            }
            _ => return false,
        };
        let Some(called) = callback.local().filter(|called| *called != list) else {
            return false;
        };
        let callback_type = body.local_ty(called).and_then(|ty| self.mir.types.get(ty));
        walked.local() == Some(list)
            && (matches!(
                callback_type,
                Some(Type::Function(function))
                    if function.rest.is_none() && function.params.len() <= array_position
            ) || self.ignores_argument(body, called, array_position))
    }

    /// Whether every closure `called` may hold is made in this body and leaves
    /// the argument at `position` unread. A contextual type gives a callback
    /// the parameters it does not declare (`xs.map((x) => ..)` at `(x, i, all)`).
    fn ignores_argument(&self, body: &BodyFacts<'_>, called: LocalId, position: usize) -> bool {
        let origins = body.origins(called);
        !origins.is_empty()
            && origins.iter().all(|origin| {
                let Origin::Closure(site) = origin else {
                    return false;
                };
                body.closure_at(*site)
                    .and_then(|created| self.mir.closures.get(usize::try_from(created.id.0).ok()?))
                    .is_some_and(|closure| {
                        closure.rest.is_none()
                            && closure.params.get(position).is_none_or(|param| {
                                !closure.blocks.iter().any(|block| {
                                    block.statements.iter().any(|at| at.reads_local(*param))
                                        || block
                                            .terminator
                                            .as_ref()
                                            .is_some_and(|at| at.reads_local(*param))
                                })
                            })
                    })
            })
    }

    /// Check that the function value `value`, as `body` binds it, writes no
    /// list `target` may name when invoked with arguments `body` does not see.
    fn check_value(
        &self,
        body: &BodyFacts<'_>,
        value: &Operand,
        target: LocalTarget,
        children: &mut Vec<ReqKey>,
    ) -> Result<(), HazardRoute> {
        if let LocalTarget::Local(list) = target
            && self.unpublished(body, list)
        {
            return Ok(());
        }
        let mut effect = Effect::default();
        self.invoke(Frame::root(body), value, None, &mut effect);
        children.extend(Self::interpret(body, &effect, target)?);
        Ok(())
    }
}

/// The `(class, member)` pairs a read of runs source code, with the function
/// that runs when it is known: the record fields stored as accessors, and the
/// getters of a class for that class and every class below it. A getter in a
/// class hierarchy may be another class's at run time, so it is not known.
fn accessors(mir: &Mir) -> Accessors {
    let mut found: Accessors = mir
        .accessor_fields
        .iter()
        .map(|field| (*field, Accessor::Unknown))
        .collect();
    let bases: HashSet<Symbol> = mir
        .classes
        .iter()
        .flat_map(crate::MirClass::program_bases)
        .collect();
    for class in &mir.classes {
        let alone = class.program_bases().is_empty() && !bases.contains(&class.name);
        let mut pending = vec![class.name];
        let mut seen = HashSet::new();
        while let Some(name) = pending.pop() {
            if !seen.insert(name) {
                continue;
            }
            for owner in mir.classes.iter().filter(|owner| owner.name == name) {
                for member in &owner.descriptors {
                    if member.getter.is_some() || member.setter.is_some() {
                        let getter = member.getter.filter(|_| alone);
                        found.insert(
                            (class.name, member.name),
                            getter.map_or(Accessor::Unknown, Accessor::Known),
                        );
                    }
                }
                pending.extend(owner.program_bases());
            }
        }
    }
    found
}

/// The fields a class or an interface declares, and what it extends.
type FieldsAndBases<'mir> = (&'mir [MirField], Vec<Symbol>);

/// The declared type of each field, by class or interface and field name. An
/// inherited field has the type that the nearest base declares.
fn field_types(mir: &Mir) -> HashMap<Member, TypeId> {
    let classes = mir
        .classes
        .iter()
        .map(|class| (class.name, (class.fields.as_slice(), class.program_bases())));
    let interfaces = mir.interfaces.iter().map(|interface| {
        let parents = interface.extends.iter().map(|heritage| heritage.parent);
        (
            interface.name,
            (interface.fields.as_slice(), parents.collect()),
        )
    });
    let declared: HashMap<Symbol, FieldsAndBases<'_>> = classes.chain(interfaces).collect();
    let mut found = HashMap::new();
    for owner in declared.keys() {
        let mut seen = HashSet::new();
        let mut open = VecDeque::from([*owner]);
        while let Some(name) = open.pop_front() {
            if !seen.insert(name) {
                continue;
            }
            if let Some((fields, bases)) = declared.get(&name) {
                for field in *fields {
                    found.entry((*owner, field.name)).or_insert(field.ty);
                }
                open.extend(bases);
            }
        }
    }
    found
}

/// The names of the members JavaScript and Python convert an object with.
const CONVERSION_MEMBERS: [&str; 6] = [
    "toString",
    "valueOf",
    "toJSON",
    "__str__",
    "__repr__",
    "__format__",
];

/// The names of the members Python compares and looks up an object with.
const COMPARISON_MEMBERS: [&str; 7] = [
    "__eq__", "__ne__", "__lt__", "__le__", "__gt__", "__ge__", "__hash__",
];

/// The classes and interfaces that no list is an instance of: a class of the
/// program that extends none from outside it, and an interface that requires a
/// member an array does not have.
fn not_lists(mir: &Mir) -> HashSet<Symbol> {
    let is_foreign = |name: Symbol| {
        mir.symbols.source(name).is_none_or(|text| {
            text != "length"
                && smelt_stdlib::erased_array_prototype_method(text).is_none()
                && !smelt_stdlib::is_object_prototype_member(text)
        })
    };
    let declared: HashSet<Symbol> = mir.classes.iter().map(|class| class.name).collect();
    let bases: HashMap<Symbol, Vec<Symbol>> = mir
        .classes
        .iter()
        .map(|class| {
            (
                class.name,
                class
                    .base
                    .iter()
                    .chain(&class.extra_bases)
                    .copied()
                    .collect(),
            )
        })
        .collect();
    let of_program = |class: &Symbol| {
        let mut seen = HashSet::new();
        let mut open = vec![*class];
        while let Some(name) = open.pop() {
            if !declared.contains(&name) {
                return false;
            }
            if seen.insert(name) {
                open.extend(bases.get(&name).into_iter().flatten());
            }
        }
        true
    };
    let requires_other = members(mir)
        .into_iter()
        .filter(|(_, own)| {
            own.iter()
                .any(|(name, needed)| *needed && is_foreign(*name))
        })
        .map(|(name, _)| name)
        .filter(|name| !declared.contains(name));
    let with_methods = mir
        .interfaces
        .iter()
        .filter(|interface| {
            interface
                .methods
                .iter()
                .any(|method| is_foreign(method.name))
        })
        .map(|interface| interface.name);
    let classes = declared.iter().copied().filter(of_program);
    requires_other.chain(with_methods).chain(classes).collect()
}

/// The classes an instance of which may run source code by one of `members`:
/// those that declare one (a method, or a field holding one)
/// and every class related to one by inheritance, since a value of a base
/// type may be an instance of the class below it.
fn classes_with(mir: &Mir, members: &[&str]) -> HashSet<Symbol> {
    let converts = |name: Symbol| {
        mir.symbols
            .source(name)
            .is_some_and(|text| members.contains(&text))
    };
    let mut found: HashSet<Symbol> = mir
        .classes
        .iter()
        .filter(|class| {
            class.fields.iter().any(|field| converts(field.name))
                || class.abstract_methods.iter().any(|sig| converts(sig.name))
                || class.methods.iter().any(|method| {
                    usize::try_from(method.0)
                        .ok()
                        .and_then(|position| mir.functions.get(position))
                        .is_none_or(|function| converts(function.name))
                })
        })
        .map(|class| class.name)
        .collect();
    loop {
        let before = found.len();
        for class in &mir.classes {
            let parents = || {
                class
                    .base
                    .iter()
                    .chain(&class.extra_bases)
                    .chain(&class.implements)
            };
            if found.contains(&class.name) {
                found.extend(parents());
            } else if parents().any(|parent| found.contains(parent)) {
                found.insert(class.name);
            }
        }
        if found.len() == before {
            return found;
        }
    }
}

/// The operands `value` converts to a primitive, or walks converting what they
/// hold (`String(x)`, `xs.join()`, `JSON.stringify(x)`, `a + b`, `f"{x}"`).
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the values that convert are listed; the others convert nothing"
)]
fn rvalue_converted_operands(value: &Rvalue) -> Vec<&Operand> {
    match value {
        Rvalue::PrimitiveCast { operand, .. } => vec![operand],
        Rvalue::StringJoin { items, .. } => vec![items],
        Rvalue::ListSort {
            list,
            comparator: None,
            key: None,
            ..
        }
        | Rvalue::ListSorted {
            list, key: None, ..
        } => vec![list],
        Rvalue::GlobalTextPush { piece, .. } => vec![piece],
        Rvalue::JsonStringify {
            value: converted, ..
        }
        | Rvalue::ConsoleText {
            value: converted, ..
        }
        | Rvalue::PyStr { value: converted }
        | Rvalue::PyRepr { value: converted }
        | Rvalue::PyFormat {
            value: converted, ..
        }
        | Rvalue::PyFormatDynamic {
            value: converted, ..
        } => vec![converted],
        Rvalue::Binary { op, lhs, rhs } => match op {
            smelt_hir::BinOp::Eq
            | smelt_hir::BinOp::NotEq
            | smelt_hir::BinOp::StrictEq
            | smelt_hir::BinOp::StrictNotEq
            | smelt_hir::BinOp::JsStrictEq
            | smelt_hir::BinOp::JsStrictNotEq
            | smelt_hir::BinOp::And
            | smelt_hir::BinOp::Or => Vec::new(),
            _ => vec![lhs, rhs],
        },
        _ => Vec::new(),
    }
}

/// One statement that reads a list and runs source code.
#[derive(Clone, Copy)]
struct SiteRead<'facts, 'mir> {
    /// The body holding the statement.
    body: &'facts BodyFacts<'mir>,
    /// That body as the root frame.
    frame: Frame<'facts, 'mir>,
    /// What the statement's code may do.
    effect: &'facts Effect,
    /// The statement, when the site is one.
    statement: Option<&'mir Statement>,
    /// The terminator, when the site is one.
    terminator: Option<&'mir Terminator>,
}

/// Which read a [`PendingSite`] decides.
enum PendingRead {
    /// The element read at this index of the site list.
    Element(usize),
    /// The walk this body makes with the callback in this local.
    Walk(BodyKey, LocalId),
}

/// One read whose verdict waits on requirements.
struct PendingSite {
    /// The read.
    read: PendingRead,
    /// The requirements it rests on.
    requirements: Vec<ReqKey>,
}

/// Record that a read of `local` in `body` releases its borrow, for the first
/// `route` found.
fn note_release(table: &mut ReleaseTable, body: BodyKey, local: LocalId, route: HazardRoute) {
    table.entry(body).or_default().entry(local).or_insert(route);
}

/// The operation this site evaluates.
fn site_value<'mir>(
    statement: Option<&'mir Statement>,
    terminator: Option<&'mir Terminator>,
) -> Option<&'mir Rvalue> {
    if let Some(Terminator::Call {
        callee: Callee::Op(value, _),
        ..
    }) = terminator
    {
        return Some(value);
    }
    statement.and_then(Statement::value)
}

/// The operands the code a statement or terminator runs is given.
fn given_operands<'mir>(
    statement: Option<&'mir Statement>,
    terminator: Option<&'mir Terminator>,
) -> Vec<&'mir Operand> {
    let mut given: Vec<&Operand> = Vec::new();
    if let Some(Terminator::Call { args, .. }) = terminator {
        given.extend(args);
    }
    if let Some(value) = site_value(statement, terminator) {
        given.extend(rvalue_called_operands(value));
    }
    given
}

/// The list an array method walks at this site while it calls source code,
/// with the callback's local.
///
/// A callback that is no local (a field read in place) has no entry; codegen
/// releases the borrow for it.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the methods that walk a list with a callback are listed"
)]
fn walked_list<'mir>(
    statement: Option<&'mir Statement>,
    terminator: Option<&'mir Terminator>,
) -> Option<(&'mir Operand, LocalId)> {
    let value = site_value(statement, terminator)?;
    match value {
        Rvalue::ListCallback { list, callback, .. }
        | Rvalue::ListReduce { list, callback, .. }
        | Rvalue::PythonListExtrema {
            list,
            key: Some(callback),
            ..
        }
        | Rvalue::PyExtremum {
            list,
            key: Some(callback),
            ..
        } => Some((list, callback.local()?)),
        _ => None,
    }
}

/// The list an argument or capture operand names.
const fn operand_target(operand: &Operand) -> LocalTarget {
    match operand {
        Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => {
            LocalTarget::Local(*local)
        }
        Operand::Copy(_) | Operand::Move(_) | Operand::Const(_) => LocalTarget::Any,
    }
}

/// Whether a statement or terminator runs source code at all.
fn site_runs_code(statement: Option<&Statement>, terminator: Option<&Terminator>) -> bool {
    let statement_runs = statement
        .and_then(Statement::value)
        .is_some_and(rvalue_runs_source_code);
    let terminator_runs = match terminator {
        Some(Terminator::Call { callee, .. }) => match callee {
            Callee::Builtin(_) => false,
            Callee::Op(value, _) => rvalue_runs_source_code(value),
            Callee::Static(_, _) | Callee::Indirect(_) | Callee::BaseInit(_) => true,
        },
        Some(Terminator::Await { .. }) => true,
        _ => false,
    };
    statement_runs || terminator_runs
}

/// `target`, a list of `body`, as `body`'s callers name it.
fn lift_target(body: &BodyFacts<'_>, target: LocalTarget) -> Target {
    let LocalTarget::Local(local) = target else {
        return Target::Any;
    };
    let mut origins = body.origins(local).iter();
    match (origins.next(), origins.next()) {
        (Some(Origin::Param(param)), None) => Target::Param(*param),
        (Some(Origin::Capture(capture)), None) => Target::Capture(*capture),
        _ => Target::Any,
    }
}

#[cfg(test)]
mod tests;
