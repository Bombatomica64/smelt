// The cycle collector: frees the reference cycles `Rc` counting cannot.
//
// A generated program frees memory by ownership and `Rc` counts
// (`docs/design/memory.md`). Counting frees a value when its count reaches
// zero, which never happens for values that hold each other (`child.parent =
// this; this.children.push(child)`). JavaScript frees them together once
// nothing outside the cycle reaches them. This module finds them by trial
// deletion (Bacon and Rajan, "Concurrent Cycle Collection in Reference Counted
// Systems", 2001; CPython's collector): a count that the references between
// the objects themselves do not explain is a reference from outside. It runs
// over the program's own `std::rc::Rc` allocations rather than a handle type
// of its own, which keeps every representation the rest of the program relies
// on (`Rc<dyn View>` unsizing, `Weak` back-edges, `Rc::new_cyclic`, `Rc<dyn
// Any>` downcasts, identity by address) exactly as it is.
//
// # The registry
//
// Every object of a record type that may sit on a cycle is in the registry of
// its thread from the moment it is made (`smelt_cc_new`): one `Weak` handle, at
// a slot whose number the object keeps BESIDE its `RefCell` (`SmeltCcSlot`).
// The slot is given back when the object dies, so a dead object holds no memory
// and the number never names two live ones. Copying, dropping or following a
// handle does nothing: only making and freeing an object costs anything, a
// push and a pop.
//
// What has no room for a slot is found by its address:
//
// * a closure: an `Rc<dyn Fn>` cannot report its captures either, so one the
//   emitter proves may sit on a cycle is registered where it is created, with
//   the edges its captures own (`smelt_cc_capture` / `smelt_cc_closure`);
// * an erased object or array, in a program where those alone can form a
//   cycle: it becomes a candidate when a handle on it is dropped while others
//   remain (`smelt_cc_release`), Bacon and Rajan's rule for what can be the
//   last way into a garbage cycle.
//
// # The nodes of a collection (`smelt_cc_collect`)
//
// The registered objects by slot number, then the closures, then the shared
// cells met on the way. A cell without a slot (the buffer of a list, the store
// of a map) that one handle holds is part of the value that owns the handle:
// its edges are its owner's. Only one that several handles hold is a node, and
// only those, the cells that closures capture (a closure cannot be cleared, so they have
// to be) and the closures are looked up by address, so a graph of records
// and the lists they own is collected with plain vectors.
//
// For each node the collector takes its strong count and subtracts the edges
// into it from the nodes. What is left are references from outside. A node with
// one, or one that cannot be read (a cell mutably borrowed right now), is live,
// and so is everything it reaches. The rest is garbage: each garbage cell is
// cleared (its edges moved into a sink), which breaks every cycle, and ordinary
// `Rc` counting frees the lot.
//
// # Why this is sound (`proofs/src/Registry.antt`)
//
// * A traced edge is only ever an `Rc` the value owns, each reported once.
//   An edge a value does not report (an untyped capture, a view, an origin, a
//   side table) is simply an external reference, so its target stays live:
//   missing edges can leak, never free a live value.
// * A closure's recorded captures are verified when it is registered: the
//   strong count of each target must have risen by exactly the number of
//   edges recorded to it, which only the closure's own captures can do. A
//   capture the closure did not take (a `Weak` back-edge, an unused binding)
//   is dropped from the record.
// * Clearing touches only garbage, which no running frame can borrow: a frame
//   reaches a value only through a strong handle somewhere outside the
//   garbage. `Weak` back-edges (W1-W7, A1) point from a value its target owns,
//   so their holder is garbage too, and nothing upgrades them again.
//
// # When it runs (safe points)
//
// A collection starts when the objects made since the last one, less those that
// died, reach a threshold that grows with the live set, so its cost is amortized
// and a program whose objects die by counting never collects. It is started only
// where an object is made or a closure registered (and, for erased values, where a
// handle is released), never re-entered: the drops that free garbage run with
// `collecting` set. Every step tolerates the moment it runs in: the object being
// made is held by the frame that makes it, reading only `try_borrow`s, the clear
// only touches garbage, and the cascade runs only `Drop` impls of generated values
// and runtime containers, none of which takes a thread-local borrow other than this
// collector's, which is released first.

// @smelt:item SmeltCcTrace when cycle_collection
//~ A value that may own strong `Rc` edges into the cycle collector's graph.
trait SmeltCcTrace {
    //~ Report every traced `Rc` this value owns, each exactly once.
    fn smelt_cc_edges(&self, edges: &mut SmeltCcEdges);
    //~ Move the traced edges out into `sink`; only called on garbage.
    fn smelt_cc_clear(&mut self, sink: &mut SmeltCcSink) { let _ = sink; }
}

//~ The pointee of a traced `Rc`: one node of the collector's graph.
trait SmeltCcCell {
    //~ Report this node's edges; `false` when they cannot be read now (the
    //~ cell is mutably borrowed), which makes the node live.
    fn smelt_cc_cell_edges(&self, edges: &mut SmeltCcEdges) -> bool;
    //~ Move this garbage node's edges into `sink`.
    fn smelt_cc_cell_clear(&self, sink: &mut SmeltCcSink);
    //~ Where the object keeps its place in the registry, if it has one. It is
    //~ beside the `RefCell`, so an edge is read while its target is borrowed.
    fn smelt_cc_slot(&self) -> Option<&SmeltCcSlot> { None }
}

impl<T: SmeltCcTrace> SmeltCcCell for ::std::cell::RefCell<T> {
    fn smelt_cc_cell_edges(&self, edges: &mut SmeltCcEdges) -> bool {
        let Ok(value) = self.try_borrow() else { return false };
        value.smelt_cc_edges(edges);
        true
    }
    fn smelt_cc_cell_clear(&self, sink: &mut SmeltCcSink) {
        if let Ok(mut value) = self.try_borrow_mut() { value.smelt_cc_clear(sink); }
    }
}

//~ The slot number of an object that has none.
const SMELT_CC_NO_SLOT: u32 = u32::MAX;

//~ An object's place in the registry, given back when the object dies.
struct SmeltCcSlot(::std::cell::Cell<u32>);

impl Default for SmeltCcSlot { fn default() -> Self { Self(::std::cell::Cell::new(SMELT_CC_NO_SLOT)) } }

impl Drop for SmeltCcSlot {
    fn drop(&mut self) {
        let at = self.0.get();
        if at == SMELT_CC_NO_SLOT { return; }
        let _ = SMELT_CC.try_with(|state| {
            let Ok(mut state) = state.try_borrow_mut() else { return };
            let next = state.free;
            let Some(entry) = state.slots.get_mut(at as usize) else { return };
            *entry = SmeltCcEntry::Free(next);
            state.free = at;
            state.made = state.made.saturating_sub(1);
        });
    }
}

//~ One slot of the registry.
enum SmeltCcEntry {
    Object(::std::rc::Weak<dyn SmeltCcCell>),
    //~ Given back; the next free slot, or `SMELT_CC_NO_SLOT`.
    Free(u32),
}

//~ Values moved out of garbage nodes, dropped once every node is cleared.
struct SmeltCcSink(Vec<Box<dyn ::std::any::Any>>);

impl SmeltCcSink {
    //~ Keep `value` until the collection ends.
    fn keep<T: 'static>(&mut self, value: T) { self.0.push(Box::new(value)); }
}

//~ A weak handle on a closure, by its count alone.
trait SmeltCcCount {
    //~ The closure's strong count.
    fn smelt_cc_strong(&self) -> usize;
}

impl<F: ?Sized + 'static> SmeltCcCount for ::std::rc::Weak<F> {
    fn smelt_cc_strong(&self) -> usize { Self::strong_count(self) }
}

//~ What a capture of a registered closure points at.
enum SmeltCcTarget {
    Cell(::std::rc::Weak<dyn SmeltCcCell>),
    //~ A closure; only a registered one is a node.
    Closure(Box<dyn SmeltCcCount>),
}

impl SmeltCcTarget {
    //~ The target's strong count, as the program sees it.
    fn strong(&self) -> usize {
        match self {
            Self::Cell(cell) => cell.strong_count(),
            Self::Closure(closure) => closure.smelt_cc_strong(),
        }
    }
}

//~ How many cells held by one handle are read inside each other. A deeper one is a node,
//~ so that no nesting exhausts the stack.
const SMELT_CC_NESTING: usize = 64;

//~ The edges traced values report.
#[derive(Default)]
struct SmeltCcEdges {
    //~ `true` while a closure's captures are recorded, `false` in a collection.
    recording: bool,
    //~ The captures recorded, by address.
    captures: Vec<(usize, SmeltCcTarget)>,
    //~ The nodes the edges lead to, those of one node after those of another.
    to: Vec<u32>,
    //~ The number of the first shared cell.
    first_shared: usize,
    //~ The cells met that have no slot and more than one handle.
    shared: Vec<::std::rc::Rc<dyn SmeltCcCell>>,
    shared_at: ::std::collections::HashMap<usize, usize, SmeltCcAddressHash>,
    nesting: usize,
    //~ Whether a cell that is part of the node being read was borrowed.
    unread: bool,
}

#[allow(dead_code)]
impl SmeltCcEdges {
    //~ An owned edge to the cell `cell` points at.
    fn cell<C: SmeltCcCell + 'static>(&mut self, cell: &::std::rc::Rc<C>) {
        if self.recording {
            let weak: ::std::rc::Weak<dyn SmeltCcCell> = ::std::rc::Rc::downgrade(cell) as ::std::rc::Weak<C>;
            self.captures.push((::std::rc::Rc::as_ptr(cell).cast::<()>() as usize, SmeltCcTarget::Cell(weak)));
        } else if ::std::rc::Rc::strong_count(cell) == 1 && self.nesting < SMELT_CC_NESTING && cell.smelt_cc_slot().is_none() {
            // This edge is the only reference to the cell: what it owns, its owner owns.
            self.nesting += 1;
            if !cell.smelt_cc_cell_edges(self) { self.unread = true; }
            self.nesting -= 1;
        } else {
            self.reach(&**cell, || cell.clone());
        }
    }
    //~ An owned edge to `cell`, a node of its own.
    fn reach<C: SmeltCcCell + ?Sized>(&mut self, cell: &C, hold: impl FnOnce() -> ::std::rc::Rc<dyn SmeltCcCell>) {
        if let Some(at) = cell.smelt_cc_slot().map(|slot| slot.0.get()).filter(|at| *at != SMELT_CC_NO_SLOT) {
            self.to.push(at);
        } else {
            let at = self.shared_cell(::std::ptr::from_ref(cell).cast::<()>() as usize, hold);
            self.node(at);
        }
    }
    //~ The number of the shared cell at `address`, held for the rest of the collection.
    fn shared_cell(&mut self, address: usize, hold: impl FnOnce() -> ::std::rc::Rc<dyn SmeltCcCell>) -> usize {
        *self.shared_at.entry(address).or_insert_with(|| { self.shared.push(hold()); self.first_shared + self.shared.len() - 1 })
    }
    //~ An edge to the node numbered `at`. One past the numbers is not reported, which
    //~ keeps its target live.
    fn node(&mut self, at: usize) { if let Ok(at) = u32::try_from(at) { self.to.push(at); } }
    //~ An owned edge to the closure `closure`. Only a registered one is a
    //~ node: what another captures is unknown, so it is an external holder.
    fn closure<F: ?Sized + 'static>(&mut self, closure: &::std::rc::Rc<F>) {
        let address = ::std::rc::Rc::as_ptr(closure).cast::<()>() as usize;
        if self.recording { self.captures.push((address, SmeltCcTarget::Closure(Box::new(::std::rc::Rc::downgrade(closure))))); } else { self.closure_at(address); }
    }
    fn closure_at(&mut self, address: usize) {
        if let Some(at) = SMELT_CC.with(|state| state.borrow().closures.get(&address).map(|closure| closure.node)) { self.node(at); }
    }
}

//~ A registered closure: a weak handle on it and the edges its captures own.
struct SmeltCcClosure {
    this: Box<dyn SmeltCcCount>,
    captures: Vec<(usize, SmeltCcTarget)>,
    //~ Its number in the collection that is running.
    node: usize,
}

//~ A closure's capture edges, recorded before it is created, each with its
//~ target's strong count then.
struct SmeltCcCaptures(Vec<(usize, SmeltCcTarget, usize)>);

//~ The fewest objects made between two collections.
const SMELT_CC_MIN_THRESHOLD: usize = 4096;

//~ The collector's state, one per thread.
struct SmeltCcState {
    //~ The registry: every live object of a collected record type.
    slots: Vec<SmeltCcEntry>,
    //~ The first free slot, or `SMELT_CC_NO_SLOT`.
    free: u32,
    //~ Registered closures by allocation address; each entry's weak handle
    //~ keeps the address from being reused while the entry exists.
    closures: ::std::collections::HashMap<usize, SmeltCcClosure, SmeltCcAddressHash>,
// @smelt:if erased_cycles
    //~ Erased objects and arrays released to a non-zero count, by address,
    //~ which the weak handle reserves too. One that is here is not queued
    //~ again: reading the elements of a live list in a loop releases the same
    //~ survivors again and again.
    candidates: ::std::collections::HashMap<usize, ::std::rc::Weak<dyn SmeltCcCell>, SmeltCcAddressHash>,
    //~ The cell of the last release, which a repeat release skips.
    last_released: usize,
// @smelt:end
    //~ What was registered since the last collection, less what died.
    made: usize,
    threshold: usize,
    collecting: bool,
    //~ Nodes freed so far, for the tests that probe the collector.
    freed: usize,
    collections: usize,
}

thread_local! {
    static SMELT_CC: ::std::cell::RefCell<SmeltCcState> = ::std::cell::RefCell::new(SmeltCcState {
        slots: Vec::new(),
        free: SMELT_CC_NO_SLOT,
        closures: ::std::collections::HashMap::default(),
// @smelt:if erased_cycles
        candidates: ::std::collections::HashMap::default(),
        last_released: 0,
// @smelt:end
        made: 0,
        threshold: SMELT_CC_MIN_THRESHOLD,
        collecting: false,
        freed: 0,
        collections: 0,
    });
}

impl SmeltCcState {
    //~ Count one registration; whether a collection is due.
    const fn count(&mut self) -> bool { self.made += 1; !self.collecting && self.made >= self.threshold }
    //~ Forget what died without saying so: an entry found by its address.
    fn sweep(&mut self) {
        let before = self.addressed();
        self.closures.retain(|_, closure| closure.this.smelt_cc_strong() > 0);
// @smelt:if erased_cycles
        self.candidates.retain(|_, cell| cell.strong_count() > 0);
        self.last_released = 0;
// @smelt:end
        self.made = self.made.saturating_sub(before - self.addressed());
    }
    //~ How many entries are found by their address.
    fn addressed(&self) -> usize { self.closures.len()/*@if erased_cycles*/ + self.candidates.len()/*@end*/ }
    //~ Chain the free slots anew, the lowest first, without those at the end; the
    //~ number of objects.
    fn compact(&mut self) -> usize {
        while matches!(self.slots.last(), Some(SmeltCcEntry::Free(_))) { self.slots.pop(); }
        self.slots.shrink_to(self.slots.len().saturating_mul(2));
        self.free = SMELT_CC_NO_SLOT;
        let mut objects = 0;
        for (at, entry) in self.slots.iter_mut().enumerate().rev() {
            if let SmeltCcEntry::Free(next) = entry {
                *next = self.free;
                self.free = u32::try_from(at).unwrap_or(SMELT_CC_NO_SLOT);
            } else { objects += 1; }
        }
        objects
    }
}

//~ A new object in the registry. This is where collections start: the object is
//~ complete, and the handle the frame holds keeps it and what it owns live.
#[allow(dead_code)]
fn smelt_cc_new<C: SmeltCcCell + 'static>(cell: C) -> ::std::rc::Rc<C> {
    let cell = ::std::rc::Rc::new(cell);
    let weak: ::std::rc::Weak<dyn SmeltCcCell> = ::std::rc::Rc::downgrade(&cell) as ::std::rc::Weak<C>;
    let due = SMELT_CC.try_with(|state| {
        let Ok(mut state) = state.try_borrow_mut() else { return false };
        let state = &mut *state;
        let mut at = state.free;
        if let Some(entry) = state.slots.get_mut(at as usize) {
            if let SmeltCcEntry::Free(next) = *entry { state.free = next; }
            *entry = SmeltCcEntry::Object(weak);
        } else {
            at = u32::try_from(state.slots.len()).unwrap_or(SMELT_CC_NO_SLOT);
            // With every number taken, the object is left to its counts.
            if at == SMELT_CC_NO_SLOT { return false; }
            state.slots.push(SmeltCcEntry::Object(weak));
        }
        if let Some(slot) = cell.smelt_cc_slot() { slot.0.set(at); }
        state.count()
    });
    if due == Ok(true) { smelt_cc_due(); }
    cell
}

//~ The threshold is reached: collect, unless the count was mostly of closures and
//~ erased values that have died since.
#[cold]
fn smelt_cc_due() {
    let due = SMELT_CC.try_with(|state| {
        let Ok(mut state) = state.try_borrow_mut() else { return false };
        state.sweep();
        state.made >= state.threshold / 2
    });
    if due == Ok(true) { smelt_cc_collect(); }
}

// @smelt:if erased_cycles
//~ A handle on an erased object or array is being dropped: when others still
//~ hold its cell, the cell may now be the last way into a garbage cycle (a
//~ candidate). A cell that `owns` no traced edge is skipped (Bacon and Rajan's
//~ "acyclic" nodes, CPython's untracked containers): a cycle through it needs an
//~ outgoing edge, and the drop that strands such a cycle happens once the cycle
//~ exists, so it is a release of a node that has one.
fn smelt_cc_release<C: SmeltCcCell + 'static>(cell: &::std::rc::Rc<C>, owns: impl FnOnce(&C) -> bool) {
    if ::std::rc::Rc::strong_count(cell) <= 1 || !owns(cell) { return; }
    let address = ::std::rc::Rc::as_ptr(cell).cast::<()>() as usize;
    let due = SMELT_CC.try_with(|state| {
        let Ok(mut state) = state.try_borrow_mut() else { return false };
        if state.last_released == address { return false; }
        state.last_released = address;
        let ::std::collections::hash_map::Entry::Vacant(entry) = state.candidates.entry(address) else { return false };
        let weak: ::std::rc::Weak<dyn SmeltCcCell> = ::std::rc::Rc::downgrade(cell) as ::std::rc::Weak<C>;
        entry.insert(weak);
        state.count()
    });
    if due == Ok(true) { smelt_cc_due(); }
}
// @smelt:end

//~ Record the edges a closure's captures will own, before it is created.
#[allow(dead_code)]
fn smelt_cc_capture(record: impl FnOnce(&mut SmeltCcEdges)) -> SmeltCcCaptures {
    let mut edges = SmeltCcEdges { recording: true, ..SmeltCcEdges::default() };
    record(&mut edges);
    SmeltCcCaptures(edges.captures.into_iter().map(|(address, target)| { let before = target.strong(); (address, target, before) }).collect())
}

//~ Register `closure`, just created, with the capture edges recorded for it.
//~ A target whose strong count did not rise by exactly the number of edges
//~ recorded to it is not owned by the closure that way, and is dropped.
#[allow(dead_code)]
fn smelt_cc_closure<F: ?Sized + 'static>(captures: SmeltCcCaptures, closure: ::std::rc::Rc<F>) -> ::std::rc::Rc<F> {
    let owned = |address: usize, after: usize, before: usize| after == before + captures.0.iter().filter(|(other, _, _)| *other == address).count();
    let rejected: Vec<usize> = captures.0.iter().filter(|(address, target, before)| !owned(*address, target.strong(), *before)).map(|(address, _, _)| *address).collect();
    // An edge to a closure that is not registered leads nowhere the collector
    // can follow (such a closure is never a node), so it is not kept: a
    // closure whose only edges are those is not registered at all.
    let registered = |address: usize| SMELT_CC.try_with(|state| state.try_borrow().is_ok_and(|state| state.closures.contains_key(&address))).unwrap_or(false);
    let kept: Vec<(usize, SmeltCcTarget)> = captures.0.into_iter().filter(|(address, target, _)| !rejected.contains(address) && (!matches!(target, SmeltCcTarget::Closure(_)) || registered(*address))).map(|(address, target, _)| (address, target)).collect();
    if kept.is_empty() { return closure; }
    let address = ::std::rc::Rc::as_ptr(&closure).cast::<()>() as usize;
    let entry = SmeltCcClosure { this: Box::new(::std::rc::Rc::downgrade(&closure)), captures: kept, node: 0 };
    let due = SMELT_CC.try_with(|state| {
        let Ok(mut state) = state.try_borrow_mut() else { return false };
        state.closures.insert(address, entry);
        state.count()
    });
    if due == Ok(true) { smelt_cc_due(); }
    closure
}

//~ A hasher for allocation addresses: they are distinct and aligned, so a
//~ multiply spreads them well.
#[derive(Default, Clone, Copy)]
struct SmeltCcAddressHash;

impl ::std::hash::BuildHasher for SmeltCcAddressHash {
    type Hasher = SmeltCcAddressHasher;
    fn build_hasher(&self) -> SmeltCcAddressHasher { SmeltCcAddressHasher(0) }
}

struct SmeltCcAddressHasher(u64);

impl ::std::hash::Hasher for SmeltCcAddressHasher {
    fn finish(&self) -> u64 { self.0 }
    fn write(&mut self, bytes: &[u8]) { for byte in bytes { self.0 = (self.0 << 8 | u64::from(*byte)).wrapping_mul(0x9E37_79B9_7F4A_7C15); } }
    fn write_usize(&mut self, value: usize) { self.0 = (value as u64 >> 3).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(26); }
}

//~ The nodes of one collection: the slots, the closures, the shared cells.
#[derive(Default)]
struct SmeltCcGraph {
    edges: SmeltCcEdges,
    //~ Where the edges of each node start in `edges.to`.
    first: Vec<usize>,
    //~ The references to each node that no edge explains.
    outside: Vec<usize>,
    live: Vec<bool>,
}

impl SmeltCcGraph {
    //~ The next node, which `handles` references hold, with the edges `report` reads;
    //~ it answers whether it could.
    fn read(&mut self, handles: usize, report: impl FnOnce(&mut SmeltCcEdges) -> bool) {
        self.first.push(self.edges.to.len());
        self.outside.push(handles);
        self.edges.unread = false;
        let readable = report(&mut self.edges) && !self.edges.unread;
        self.live.push(!readable);
    }
    //~ Every node, with its edges.
    fn discover(&mut self, state: &SmeltCcState) {
        self.edges.first_shared = state.slots.len() + state.closures.len();
// @smelt:if erased_cycles
        for (address, cell) in &state.candidates { if let Some(cell) = cell.upgrade() { self.edges.shared_cell(*address, || cell); } }
// @smelt:end
        for entry in &state.slots {
            let object = if let SmeltCcEntry::Object(object) = entry { object.upgrade() } else { None };
            if let Some(object) = object {
                self.read(::std::rc::Rc::strong_count(&object) - 1, |edges| object.smelt_cc_cell_edges(edges));
            } else { self.read(0, |_| true); }
        }
        for (address, closure) in &state.closures {
            self.read(closure.this.smelt_cc_strong(), |edges| {
                for (target, capture) in &closure.captures {
                    match capture {
                        SmeltCcTarget::Cell(cell) => if let Some(held) = cell.upgrade() { edges.reach(&*held, || held.clone()); },
                        SmeltCcTarget::Closure(_) => edges.closure_at(*target),
                    }
                }
// @smelt:if unknown
                smelt_cc_identity_edge(*address, edges);
// @smelt:else
//=                 let _ = address;
// @smelt:end
                true
            });
        }
        let mut at = 0;
        while let Some(cell) = self.edges.shared.get(at).cloned() {
            self.read(0, |edges| cell.smelt_cc_cell_edges(edges));
            at += 1;
        }
        // Counted last, when only the collector's own handle is left over.
        for (outside, cell) in self.outside.iter_mut().skip(self.edges.first_shared).zip(&self.edges.shared) { *outside = ::std::rc::Rc::strong_count(cell) - 1; }
        self.first.push(self.edges.to.len());
    }
    //~ Trial deletion: take the edges off every count; a node with a reference
    //~ left, or one that could not be read, is live with everything it reaches.
    fn mark_live(&mut self) {
        // An edge too many would wrap to a large count, which keeps the node.
        for to in &self.edges.to { self.outside[*to as usize] = self.outside[*to as usize].wrapping_sub(1); }
        let mut reached: Vec<usize> = Vec::new();
        for root in 0..self.live.len() {
            if self.outside[root] == 0 && !self.live[root] { continue; }
            self.live[root] = true;
            self.outside[root] = 0;
            reached.push(root);
            while let Some(at) = reached.pop() {
                for to in &self.edges.to[self.first[at]..self.first[at + 1]] {
                    let to = *to as usize;
                    if !self.live[to] { self.live[to] = true; reached.push(to); }
                }
            }
        }
    }
    //~ The garbage cells, and how many nodes are garbage.
    fn garbage(self, state: &SmeltCcState) -> (Vec<::std::rc::Rc<dyn SmeltCcCell>>, usize) {
        let mut cells = Vec::new();
        for (entry, live) in state.slots.iter().zip(&self.live) {
            if !live && let SmeltCcEntry::Object(object) = entry { cells.extend(object.upgrade()); }
        }
        let closures = self.live[state.slots.len()..self.edges.first_shared].iter().filter(|live| !**live).count();
        cells.extend(self.edges.shared.into_iter().zip(&self.live[self.edges.first_shared..]).filter(|(_, live)| !**live).map(|(cell, _)| cell));
        let freed = cells.len() + closures;
        (cells, freed)
    }
}

//~ Run one collection now (unless one is running), and answer how many nodes
//~ it freed.
#[allow(dead_code)]
#[cold]
fn smelt_cc_collect() -> usize {
    let Ok(Some((cells, freed))) = SMELT_CC.try_with(|state| {
        {
            let Ok(mut state) = state.try_borrow_mut() else { return None };
            if state.collecting { return None; }
            state.collecting = true;
            state.sweep();
            let first = state.slots.len();
            for (at, closure) in state.closures.values_mut().enumerate() { closure.node = first + at; }
        }
        let state = state.borrow();
        let mut graph = SmeltCcGraph::default();
        graph.discover(&state);
        graph.mark_live();
        Some(graph.garbage(&state))
    }) else { return 0 };
    // Clear every garbage cell; dropping the handles and the sink frees them.
    let mut sink = SmeltCcSink(Vec::new());
    for cell in &cells { cell.smelt_cc_cell_clear(&mut sink); }
    drop(cells);
    drop(sink);
    let _ = SMELT_CC.try_with(|state| {
        let mut state = state.borrow_mut();
        state.sweep();
        let survivors = state.compact() + state.addressed();
        // The next collection reads every slot, the free ones included.
        state.threshold = SMELT_CC_MIN_THRESHOLD.max(survivors).max(state.slots.len() / 2);
        state.made = 0;
        state.freed += freed;
        state.collections += 1;
        state.collecting = false;
    });
    freed
}

//~ How many nodes the collector has freed on this thread, and in how many
//~ collections.
#[allow(dead_code)]
fn smelt_cc_stats() -> (usize, usize) { SMELT_CC.with(|state| { let state = state.borrow(); (state.freed, state.collections) }) }

impl SmeltCcTrace for String { fn smelt_cc_edges(&self, _edges: &mut SmeltCcEdges) {} }
impl SmeltCcTrace for f64 { fn smelt_cc_edges(&self, _edges: &mut SmeltCcEdges) {} }
impl SmeltCcTrace for i64 { fn smelt_cc_edges(&self, _edges: &mut SmeltCcEdges) {} }
impl SmeltCcTrace for i32 { fn smelt_cc_edges(&self, _edges: &mut SmeltCcEdges) {} }
impl SmeltCcTrace for u32 { fn smelt_cc_edges(&self, _edges: &mut SmeltCcEdges) {} }
impl SmeltCcTrace for usize { fn smelt_cc_edges(&self, _edges: &mut SmeltCcEdges) {} }
impl SmeltCcTrace for bool { fn smelt_cc_edges(&self, _edges: &mut SmeltCcEdges) {} }
impl SmeltCcTrace for () { fn smelt_cc_edges(&self, _edges: &mut SmeltCcEdges) {} }
// @smelt:if py_tuple_keys
impl SmeltCcTrace for [(); 0] { fn smelt_cc_edges(&self, _edges: &mut SmeltCcEdges) {} }
// @smelt:end

impl<T: SmeltCcTrace + 'static> SmeltCcTrace for Option<T> {
    fn smelt_cc_edges(&self, edges: &mut SmeltCcEdges) { if let Some(value) = self { value.smelt_cc_edges(edges); } }
    fn smelt_cc_clear(&mut self, sink: &mut SmeltCcSink) { if let Some(value) = self.take() { sink.keep(value); } }
}

impl<T: SmeltCcTrace + 'static> SmeltCcTrace for Vec<T> {
    fn smelt_cc_edges(&self, edges: &mut SmeltCcEdges) { for value in self { value.smelt_cc_edges(edges); } }
    fn smelt_cc_clear(&mut self, sink: &mut SmeltCcSink) { sink.keep(::std::mem::take(self)); }
}

//~ A function value (`Rc<dyn Fn(..)>`, any signature, references included):
//~ an edge to the closure, followed when the closure is registered. A bare
//~ slot is not cleared here (no closure of an arbitrary signature can be
//~ built generically): an `Option`, a list or a binding clears by taking its
//~ contents, and a record clears a function field with its generated default.
impl<F: ?Sized + 'static> SmeltCcTrace for ::std::rc::Rc<F> {
    fn smelt_cc_edges(&self, edges: &mut SmeltCcEdges) { edges.closure(self); }
}

// @smelt:item-end

// @smelt:item impl_SmeltCcTrace_for_JsString when cycle_collection & js_string
impl SmeltCcTrace for JsString { fn smelt_cc_edges(&self, _edges: &mut SmeltCcEdges) {} }

// @smelt:item-end

// @smelt:item impl_SmeltCcTrace_for_SmeltList_T when cycle_collection & smelt_list
//~ A list's buffer is a node; the handle owns one edge to it.
impl<T: SmeltCcTrace + 'static> SmeltCcTrace for SmeltList<T> {
    fn smelt_cc_edges(&self, edges: &mut SmeltCcEdges) { edges.cell(&self.values); }
}

// @smelt:item-end

// @smelt:item impl_SmeltCcTrace_for_SmeltJsSet_T when cycle_collection & js_keyed
//~ A set's store is a node; the handle owns one edge to it.
impl<T: SmeltCcTrace + 'static> SmeltCcTrace for SmeltJsSet<T> {
    fn smelt_cc_edges(&self, edges: &mut SmeltCcEdges) { edges.cell(&self.store); }
}

impl<T: SmeltCcTrace + 'static> SmeltCcTrace for SmeltJsSetStore<T> {
    fn smelt_cc_edges(&self, edges: &mut SmeltCcEdges) { for value in self.entries.iter() { value.smelt_cc_edges(edges); } }
    fn smelt_cc_clear(&mut self, sink: &mut SmeltCcSink) { sink.keep(::std::mem::replace(self, Self::new())); }
}

// @smelt:item-end

// @smelt:item impl_SmeltCcTrace_for_SmeltBinding_T when cycle_collection & binding
impl<T: SmeltCcTrace + 'static> SmeltCcTrace for SmeltBinding<T> {
    fn smelt_cc_edges(&self, edges: &mut SmeltCcEdges) { self.0.smelt_cc_edges(edges); }
    fn smelt_cc_clear(&mut self, sink: &mut SmeltCcSink) { self.0.smelt_cc_clear(sink); }
}

// @smelt:item-end

// @smelt:item impl_SmeltCcTrace_for_erased_values when cycle_collection & unknown
//~ A map's store is a node; the handle owns one edge to it.
impl<K: SmeltCcTrace + 'static, V: SmeltCcTrace + 'static> SmeltCcTrace for SmeltJsMap<K, V> {
    fn smelt_cc_edges(&self, edges: &mut SmeltCcEdges) { edges.cell(&self.store); }
}

impl<K: SmeltCcTrace + 'static, V: SmeltCcTrace + 'static> SmeltCcTrace for SmeltJsMapStore<K, V> {
    fn smelt_cc_edges(&self, edges: &mut SmeltCcEdges) { for (key, value) in self.entries.iter() { key.smelt_cc_edges(edges); value.smelt_cc_edges(edges); } }
    fn smelt_cc_clear(&mut self, sink: &mut SmeltCcSink) { sink.keep(::std::mem::take(&mut self.entries).into_vec()); self.index = SmeltMapIndex::General(SmeltJsSlotIndex::new()); }
}

//~ An erased object or array owns an edge to its store; a function or a
//~ promise is opaque (its captures are not known), so it is not traced.
impl SmeltCcTrace for SmeltUnknown {
    fn smelt_cc_edges(&self, edges: &mut SmeltCcEdges) {
        match self {
            Self::Object(object) => edges.cell(&object.store),
            Self::Array(array) => edges.cell(&array.values),
            // Only a registered closure is followed; any other function value
            // is opaque (it keeps what it reaches live).
            Self::Function(function) => edges.closure(function),
            _ => {}
        }
    }
    fn smelt_cc_clear(&mut self, sink: &mut SmeltCcSink) {
        if matches!(self, Self::Object(_) | Self::Array(_) | Self::Function(_)) { sink.keep(::std::mem::replace(self, Self::Undefined)); }
    }
}

// @smelt:if erased_cycles
//~ The most elements a release scans to prove a container edge-free; a
//~ longer container stays a candidate, so a drop never costs O(n).
const SMELT_CC_LEAF_SCAN: usize = 64;

//~ Whether some of the `count` erased `values` may own a traced edge.
fn smelt_cc_any_edges<'values>(count: usize, mut values: impl Iterator<Item = &'values SmeltUnknown>) -> bool {
    count > SMELT_CC_LEAF_SCAN || values.any(|value| matches!(value, SmeltUnknown::Object(_) | SmeltUnknown::Array(_) | SmeltUnknown::Function(_)))
}
// @smelt:end

impl<K: SmeltCcTrace + 'static, V: SmeltCcTrace + 'static> SmeltCcTrace for SmeltFieldStore<K, V> {
    fn smelt_cc_edges(&self, edges: &mut SmeltCcEdges) { for entry in self.entries.iter() { entry.key.smelt_cc_edges(edges); entry.value.smelt_cc_edges(edges); } }
    fn smelt_cc_clear(&mut self, sink: &mut SmeltCcSink) { sink.keep(::std::mem::take(&mut self.entries).into_vec()); self.index = None; self.internal = 0; self.internal_prints = 0; }
}

// @smelt:if reference_origins
//~ An erased object's store cell: its entries are the edges. A typed record
//~ it is a live view of, or a snapshot not yet built, is held by the cell but
//~ not reported, so whatever those reach stays live.
impl<K: SmeltCcTrace + 'static, V: SmeltCcTrace + 'static> SmeltCcCell for SmeltStoreCell<K, V> {
    fn smelt_cc_cell_edges(&self, edges: &mut SmeltCcEdges) -> bool { self.cell.smelt_cc_cell_edges(edges) }
    fn smelt_cc_cell_clear(&self, sink: &mut SmeltCcSink) { self.cell.smelt_cc_cell_clear(sink); }
}
// @smelt:end

// @smelt:item-end

// @smelt:item impl_SmeltCcCell_for_SmeltFunctionIdentityState when cycle_collection & unknown
//~ A function identity's own properties (`f.prototype`, `f.placeholder`):
//~ a constructor's `prototype` object points back at the function through
//~ `constructor`, a cycle through the callable table (identity -> properties
//~ -> prototype -> function -> table entry -> identity) that `instanceof` or a
//~ `prototype` read creates on any constructor function value.
//~
//~ The table entry holding the identity lives exactly as long as the
//~ callable allocation it describes, so the collector reports it as an edge
//~ OF that callable (`smelt_cc_identity_edge`). Each linked allocation holds
//~ its own clone of the identity: a registered closure reports the one its
//~ entry holds, and a clone held by anything else (an unregistered linked
//~ allocation, a transient handle) is an external reference that keeps the
//~ identity, and whatever its properties reach, live.
impl SmeltCcCell for SmeltFunctionIdentityState {
    fn smelt_cc_cell_edges(&self, edges: &mut SmeltCcEdges) -> bool {
        let Ok(properties) = self.properties.try_borrow() else { return false };
        if let Some(object) = properties.as_ref() { edges.cell(&object.store); }
        true
    }
    fn smelt_cc_cell_clear(&self, sink: &mut SmeltCcSink) {
        if let Ok(mut properties) = self.properties.try_borrow_mut() { sink.keep(properties.take()); }
    }
}

//~ The edge from the registered closure at `address` to the function
//~ identity its callable-table entry holds, when it has one.
fn smelt_cc_identity_edge(address: usize, edges: &mut SmeltCcEdges) {
    let identity = SMELT_CALLABLES.try_with(|table| table.try_borrow().ok().and_then(|table| table.get(address).and_then(|meta| meta.identity.clone()))).ok().flatten();
    if let Some(identity) = identity { edges.cell(&identity.0); }
}
// @smelt:item-end

// @smelt:item impl_SmeltCcTrace_for_SmeltAccessor_T when cycle_collection & accessors
//~ A property stored with its getter owns the value it holds, or its functions.
impl<T: SmeltCcTrace + 'static> SmeltCcTrace for SmeltAccessor<T> {
    fn smelt_cc_edges(&self, edges: &mut SmeltCcEdges) {
        match self {
            Self::Value(value) | Self::Absent(value) => value.smelt_cc_edges(edges),
            Self::Getter(getter, _) => edges.closure(getter),
            Self::Property(getter, setter) => { edges.closure(getter); edges.closure(setter); }
        }
    }
}
// @smelt:item-end

// @smelt:item impl_SmeltCcTrace_for_SmeltErasedFunction when cycle_collection & erased_function
//~ An erased function owns its callback (followed when it is a registered
//~ closure) and its property object.
impl SmeltCcTrace for SmeltErasedFunction {
    fn smelt_cc_edges(&self, edges: &mut SmeltCcEdges) {
        edges.closure(&self.callback);
        if let Some(object) = &self.object { edges.cell(&object.store); }
    }
    fn smelt_cc_clear(&mut self, sink: &mut SmeltCcSink) {
        let cleared: ::std::rc::Rc<dyn Fn(Vec<SmeltUnknown>) -> SmeltUnknown> = ::std::rc::Rc::new(|_| SmeltUnknown::Undefined);
        sink.keep(::std::mem::replace(&mut self.callback, cleared));
        sink.keep(self.object.take());
    }
}
// @smelt:item-end

#[cfg(test)]
mod cycle_collector_tests {
    use super::*;
    use ::std::cell::RefCell;
    use ::std::rc::{Rc, Weak};

    /// A hand-written collected class: `parent` and `children`, as the emitter
    /// derives them for `class Node { parent; children: Node[] }`.
    struct Node(Rc<NodeShared>);
    struct NodeShared { slot: SmeltCcSlot, rest: RefCell<NodeInner> }
    struct NodeInner { parent: Option<Node>, children: SmeltList<Node>, payload: Vec<f64> }
    impl Clone for Node { fn clone(&self) -> Self { Self(Rc::clone(&self.0)) } }
    impl ::std::ops::Deref for NodeShared { type Target = RefCell<NodeInner>; fn deref(&self) -> &Self::Target { &self.rest } }
    impl SmeltCcCell for NodeShared {
        fn smelt_cc_cell_edges(&self, edges: &mut SmeltCcEdges) -> bool { self.rest.smelt_cc_cell_edges(edges) }
        fn smelt_cc_cell_clear(&self, sink: &mut SmeltCcSink) { self.rest.smelt_cc_cell_clear(sink); }
        fn smelt_cc_slot(&self) -> Option<&SmeltCcSlot> { Some(&self.slot) }
    }
    impl SmeltCcTrace for Node { fn smelt_cc_edges(&self, edges: &mut SmeltCcEdges) { edges.cell(&self.0); } }
    impl SmeltCcTrace for NodeInner {
        fn smelt_cc_edges(&self, edges: &mut SmeltCcEdges) { self.parent.smelt_cc_edges(edges); self.children.smelt_cc_edges(edges); }
        fn smelt_cc_clear(&mut self, sink: &mut SmeltCcSink) { self.parent.smelt_cc_clear(sink); self.children.smelt_cc_clear(sink); }
    }
    fn node_of(children: SmeltList<Node>) -> Node { Node(smelt_cc_new(NodeShared { slot: SmeltCcSlot::default(), rest: RefCell::new(NodeInner { parent: None, children, payload: vec![0.0; 8] }) })) }
    fn node() -> Node { node_of(SmeltList::new(Vec::new())) }
    fn adopt(parent: &Node, child: Node) { child.0.borrow_mut().parent = Some(parent.clone()); parent.0.borrow().children.borrow_mut().push(child); }

    /// An erased constructor function registered as a closure (it captures a
    /// traced cell), whose `prototype` has been materialized.
    fn constructor_with_prototype(state: &Node) -> Rc<dyn Fn(Vec<SmeltUnknown>) -> Result<SmeltUnknown, Box<dyn std::error::Error>>> {
        let captures = smelt_cc_capture(|edges| edges.cell(&state.0));
        let held = state.clone();
        let function: Rc<dyn Fn(Vec<SmeltUnknown>) -> Result<SmeltUnknown, Box<dyn std::error::Error>>> = Rc::new(move |_| { let _ = &held; Ok(SmeltUnknown::Undefined) });
        let function = smelt_cc_closure(captures, function);
        smelt_mark_constructor(&function);
        let _ = smelt_function_value_property(&function, "prototype");
        function
    }

    /// `instanceof` or a `prototype` read gives a constructor a prototype
    /// whose `constructor` points back at it through the function's identity
    /// (held by the callable table): once nothing else holds the function, a
    /// collection frees it.
    #[test]
    fn a_constructor_prototype_pointing_back_at_its_function_is_freed() {
        let captured = node();
        let function = constructor_with_prototype(&captured);
        let probe = Rc::downgrade(&function);
        drop(function);
        drop(captured);
        assert!(probe.upgrade().is_some(), "counting alone keeps the function through its prototype");
        smelt_cc_collect();
        assert!(probe.upgrade().is_none(), "the collection must free the function and its prototype");
    }

    /// A constructor still held keeps its prototype and the prototype's
    /// `constructor` through every collection.
    #[test]
    fn a_live_constructor_keeps_its_prototype() {
        let captured = node();
        let function = constructor_with_prototype(&captured);
        drop(captured);
        smelt_cc_collect();
        smelt_cc_collect();
        let SmeltUnknown::Object(prototype) = smelt_function_value_property(&function, "prototype") else { panic!("a constructor has a prototype object") };
        let constructor = prototype.get("constructor");
        assert!(matches!(constructor, Some(SmeltUnknown::Function(ref back)) if Rc::ptr_eq(back, &function)), "the prototype's constructor is the function");
    }

    /// A parent and its children, unreachable together, are freed by one
    /// collection; plain counting never frees them.
    #[test]
    fn a_dropped_parent_child_cycle_is_freed() {
        let root = node();
        let probe: Weak<NodeShared> = Rc::downgrade(&root.0);
        for _ in 0..3 { adopt(&root, node()); }
        drop(root);
        assert!(probe.upgrade().is_some(), "counting alone keeps the cycle");
        smelt_cc_collect();
        assert!(probe.upgrade().is_none(), "the collection must free the cycle");
    }

    /// A cycle still reached from outside survives every collection intact.
    #[test]
    fn a_reachable_cycle_survives_with_its_edges() {
        let root = node();
        for _ in 0..3 { adopt(&root, node()); }
        let first_child = root.0.borrow().children.borrow()[0].clone();
        drop(first_child);
        smelt_cc_collect();
        smelt_cc_collect();
        assert_eq!(root.0.borrow().children.len(), 3, "a live list keeps its children");
        let child = root.0.borrow().children.borrow()[1].clone();
        assert!(child.0.borrow().parent.as_ref().is_some_and(|parent| Rc::ptr_eq(&parent.0, &root.0)), "a live child keeps its parent");
    }

    /// Holding only a child keeps the whole tree: `child.parent` may be the
    /// only path to the root, which is why the edge cannot be weak.
    #[test]
    fn a_child_held_alone_keeps_its_parent() {
        let root = node();
        let probe = Rc::downgrade(&root.0);
        for _ in 0..3 { adopt(&root, node()); }
        let child = root.0.borrow().children.borrow()[2].clone();
        drop(root);
        smelt_cc_collect();
        assert!(probe.upgrade().is_some(), "the parent is reachable from the held child");
        assert_eq!(child.0.borrow().parent.as_ref().map(|parent| parent.0.borrow().children.len()), Some(3));
        drop(child);
        smelt_cc_collect();
        assert!(probe.upgrade().is_none(), "once the child goes too, the tree is garbage");
    }

    /// A cell mutably borrowed while the collector runs is live and unread.
    #[test]
    fn a_borrowed_cell_is_never_cleared() {
        let root = node();
        let probe = Rc::downgrade(&root.0);
        adopt(&root, node());
        let guard_holder = root.clone();
        drop(root);
        let guard = guard_holder.0.borrow_mut();
        smelt_cc_collect();
        drop(guard);
        assert!(probe.upgrade().is_some());
        assert_eq!(guard_holder.0.borrow().children.len(), 1);
    }

    /// A self-recursive closure reaching itself through its binding cell, then
    /// left by its frame, is registered and freed.
    #[test]
    fn a_registered_self_recursive_closure_is_freed() {
        let cell: Rc<RefCell<SmeltBinding<Rc<dyn Fn(f64) -> f64>>>> = Rc::new(RefCell::new(SmeltBinding::unbound()));
        let captures = smelt_cc_capture(|edges| edges.cell(&cell));
        let closure: Rc<dyn Fn(f64) -> f64> = smelt_cc_closure(captures, Rc::new({ let cell = cell.clone(); move |x: f64| if x <= 0.0 { 0.0 } else { (cell.borrow().bound())(x - 1.0) } }));
        cell.borrow_mut().bind(closure.clone());
        let probe = Rc::downgrade(&cell);
        assert_eq!(closure(3.0), 0.0);
        drop(cell);
        smelt_cc_collect();
        assert!(probe.upgrade().is_some(), "the returned closure is still held");
        assert_eq!(closure(2.0), 0.0);
        drop(closure);
        smelt_cc_collect();
        assert!(probe.upgrade().is_none(), "the closure and its cell are garbage together");
    }

    /// A capture the closure does not own (a `Weak`) is dropped from the
    /// record, so the target's count is never over-attributed.
    #[test]
    fn a_capture_the_closure_does_not_own_is_not_an_edge() {
        let cell: Rc<RefCell<SmeltBinding<Rc<dyn Fn(f64) -> f64>>>> = Rc::new(RefCell::new(SmeltBinding::unbound()));
        let captures = smelt_cc_capture(|edges| edges.cell(&cell));
        let closure: Rc<dyn Fn(f64) -> f64> = smelt_cc_closure(captures, Rc::new({ let weak = Rc::downgrade(&cell); move |x: f64| { let _ = &weak; x } }));
        let address = Rc::as_ptr(&closure).cast::<()>() as usize;
        let registered = SMELT_CC.with(|state| state.borrow().closures.contains_key(&address));
        assert!(!registered, "no owned capture: nothing to register");
        cell.borrow_mut().bind(closure);
        smelt_cc_collect();
        assert!(cell.borrow().0.is_some(), "the live cell keeps its closure");
    }

    /// A closure stored in a map it captures is freed with the map.
    #[test]
    fn a_closure_in_the_map_it_captures_is_freed() {
        let mut map: SmeltJsMap<JsString, Rc<dyn Fn() -> f64>> = SmeltJsMap::new();
        let captures = smelt_cc_capture(|edges| map.smelt_cc_edges(edges));
        let closure: Rc<dyn Fn() -> f64> = smelt_cc_closure(captures, Rc::new({ let map = map.clone(); move || f64::from(u32::try_from(map.len()).unwrap_or(u32::MAX)) }));
        map.insert(JsString::from("size"), closure);
        let probe = Rc::downgrade(&map.store);
        drop(map);
        smelt_cc_collect();
        assert!(probe.upgrade().is_none());
    }

    #[test]
    fn a_closure_in_the_set_it_captures_is_freed() {
        let mut set: SmeltJsSet<Rc<dyn Fn() -> f64>> = SmeltJsSet::new();
        let captures = smelt_cc_capture(|edges| set.smelt_cc_edges(edges));
        let closure: Rc<dyn Fn() -> f64> = smelt_cc_closure(captures, Rc::new({ let set = set.clone(); move || f64::from(u32::try_from(set.len()).unwrap_or(u32::MAX)) }));
        set.insert(closure);
        let probe = Rc::downgrade(&set.store);
        smelt_cc_collect();
        assert!(probe.upgrade().is_some(), "the frame holds the set");
        drop(set);
        smelt_cc_collect();
        assert!(probe.upgrade().is_none());
    }

    /// An object with the references a shared case gives it: those it reports, and those it does not.
    #[derive(Default)]
    struct ItemInner { reported: Vec<Item>, hidden: Vec<Rc<ItemShared>> }
    #[derive(Default)]
    struct ItemShared { slot: SmeltCcSlot, rest: RefCell<ItemInner> }
    struct Item(Rc<ItemShared>);
    impl SmeltCcTrace for Item { fn smelt_cc_edges(&self, edges: &mut SmeltCcEdges) { edges.cell(&self.0); } }
    impl SmeltCcTrace for ItemInner {
        fn smelt_cc_edges(&self, edges: &mut SmeltCcEdges) { self.reported.smelt_cc_edges(edges); }
        fn smelt_cc_clear(&mut self, sink: &mut SmeltCcSink) { sink.keep(::std::mem::take(self)); }
    }
    impl SmeltCcCell for ItemShared {
        fn smelt_cc_cell_edges(&self, edges: &mut SmeltCcEdges) -> bool { self.rest.smelt_cc_cell_edges(edges) }
        fn smelt_cc_cell_clear(&self, sink: &mut SmeltCcSink) { self.rest.smelt_cc_cell_clear(sink); }
        fn smelt_cc_slot(&self) -> Option<&SmeltCcSlot> { Some(&self.slot) }
    }

    /// The shared cases of `proofs/src/Registry.antt`, run on the Rust.
    #[test]
    fn the_shared_cases_hold() {
        let file: serde_json::Value = serde_json::from_str(include_str!("../../../../proofs/cases/registry.json")).expect("the cases are JSON");
        let cases = file["cases"].as_array().expect("a list of cases");
        assert!(!cases.is_empty());
        for case in cases {
            let mut objects: ::std::collections::HashMap<&str, Rc<ItemShared>> = ::std::collections::HashMap::new();
            let references: Vec<Vec<&str>> = case["references"].as_array().expect("references").iter().map(|one| one.as_array().expect("a reference").iter().map(|part| part.as_str().expect("a name")).collect()).collect();
            for name in references.iter().flat_map(|one| &one[..2]).filter(|name| **name != "outside") { objects.entry(name).or_insert_with(|| smelt_cc_new(ItemShared::default())); }
            let mut outside = Vec::new();
            for one in &references {
                let target = objects[one[1]].clone();
                if one[0] == "outside" { outside.push(target); continue; }
                let mut source = objects[one[0]].rest.borrow_mut();
                match one.get(2) { None => source.reported.push(Item(target)), Some(&"hidden") => source.hidden.push(target), Some(other) => panic!("unknown kind of reference `{other}`") }
            }
            let asked = objects[case["object"].as_str().expect("an object")].slot.0.get();
            // The names go; what is left are the references of the case. A borrow needs no count.
            let weak: ::std::collections::HashMap<&str, Weak<ItemShared>> = objects.iter().map(|(name, object)| (*name, Rc::downgrade(object))).collect();
            let borrowed: Vec<&ItemShared> = case["borrowed"].as_array().into_iter().flatten().map(|name| &*objects[name.as_str().expect("a name")]).collect();
            let guards: Vec<_> = borrowed.iter().map(|object| object.rest.borrow_mut()).collect();
            let named = objects.values().map(|object| object.slot.0.get()).collect::<Vec<_>>();
            let live = SMELT_CC.with(|state| {
                let mut graph = SmeltCcGraph::default();
                graph.discover(&state.borrow());
                // The test's own handle on each object is no reference of the case.
                for slot in &named { graph.outside[*slot as usize] -= 1; }
                graph.mark_live();
                graph.live[asked as usize]
            });
            drop(guards);
            assert_eq!(if live { "kept" } else { "freed" }, case["answer"].as_str().expect("an answer"), "case {}", case["name"]);
            drop(objects);
            for object in weak.values().filter_map(Weak::upgrade) { object.rest.borrow_mut().hidden.clear(); }
            drop(outside);
            smelt_cc_collect();
            assert!(weak.values().all(|object| object.upgrade().is_none()), "case {}: everything is freed once nothing refers to it", case["name"]);
        }
    }

    /// What the collector has counted towards its next collection.
    fn made() -> usize { SMELT_CC.with(|state| state.borrow().made) }

    /// The slot `node` has.
    fn slot(node: &Node) -> u32 { node.0.slot.0.get() }

    /// Following and copying handles is no work for the collector: it neither counts
    /// nor collects, however many live objects a loop passes.
    #[test]
    fn walking_live_objects_is_no_work() {
        let root = node();
        for _ in 0..8 { adopt(&root, node()); }
        let before = (made(), smelt_cc_stats());
        for _ in 0..(2 * SMELT_CC_MIN_THRESHOLD) {
            let child = root.0.borrow().children.borrow()[3].clone();
            let parent = child.0.borrow().parent.clone();
            drop((child, parent));
        }
        assert_eq!((made(), smelt_cc_stats()), before);
    }

    /// Objects that die by counting give their slot back at once: any number of them
    /// beside a large live set takes one slot and starts no collection.
    #[test]
    fn short_lived_objects_beside_a_large_live_set_start_no_collection() {
        let live: Vec<Node> = (0..3 * SMELT_CC_MIN_THRESHOLD).map(|_| node()).collect();
        let slots = || SMELT_CC.with(|state| state.borrow().slots.len());
        let before = (slots(), smelt_cc_stats());
        for _ in 0..(8 * live.len()) { drop(node()); }
        assert_eq!((slots(), smelt_cc_stats()), (before.0 + 1, before.1));
        assert!(live.iter().enumerate().all(|(at, object)| slot(object) as usize == at), "every live object keeps its slot");
    }

    /// A slot used again names the new object alone: the collection that follows frees
    /// the new one's cycle and no other object.
    #[test]
    fn a_slot_used_again_names_the_new_object() {
        let kept = node();
        let first = node();
        let given = slot(&first);
        drop(first);
        let second = node();
        assert_eq!(slot(&second), given);
        assert_ne!(slot(&second), slot(&kept));
        adopt(&second, kept.clone());
        adopt(&second, node());
        let probe = Rc::downgrade(&second.0);
        drop(second);
        smelt_cc_collect();
        assert!(probe.upgrade().is_some(), "`kept` still reaches its parent");
        kept.0.borrow_mut().parent = None;
        smelt_cc_collect();
        assert!(probe.upgrade().is_none());
        assert_eq!(Rc::strong_count(&kept.0), 1, "only the frame is left");
        let third = node();
        assert_ne!(slot(&third), slot(&kept));
    }

    /// Two objects that exchange their content, as a converted record does with the one already
    /// lent, keep their own slots: each is found where it is, and freed once nothing holds it.
    #[test]
    fn swapped_objects_keep_their_slots() {
        let (held, other) = (node(), node());
        adopt(&held, node());
        other.0.borrow_mut().parent = Some(other.clone());
        let slots = (slot(&held), slot(&other));
        held.0.swap(&other.0);
        assert_eq!((slot(&held), slot(&other)), slots);
        let probes = [Rc::downgrade(&held.0), Rc::downgrade(&other.0)];
        drop(other);
        smelt_cc_collect();
        assert!(probes.iter().all(|probe| probe.upgrade().is_some()), "`held` has the parent field, which leads to `other`");
        drop(held);
        smelt_cc_collect();
        assert!(probes.iter().all(|probe| probe.upgrade().is_none()), "the child still named `held` as its parent");
    }

    /// A collection that starts while an object is being made keeps it, and keeps what the frame
    /// holds for it.
    #[test]
    fn a_collection_while_an_object_is_made_keeps_it() {
        let mut parents = Vec::new();
        for _ in 0..SMELT_CC_MIN_THRESHOLD - 1 { let root = node(); root.0.borrow_mut().parent = Some(root.clone()); parents.push(Rc::downgrade(&root.0)); }
        let argument = SmeltList::new(Vec::new());
        let (_, before) = smelt_cc_stats();
        let made = node_of(argument);
        let (_, after) = smelt_cc_stats();
        assert_eq!(after, before + 1, "making the object started the collection");
        assert!(parents.iter().all(|parent| parent.upgrade().is_none()), "the waiting cycles are freed");
        adopt(&made, node());
        smelt_cc_collect();
        assert_eq!(made.0.borrow().children.len(), 1);
    }

    /// An edge to an object that is mutably borrowed is still an edge: the borrowed
    /// object is live, and so is what only it reaches.
    #[test]
    fn what_a_borrowed_object_reaches_is_kept() {
        let root = node();
        adopt(&root, node());
        let child = Rc::downgrade(&root.0.borrow().children.borrow()[0].0);
        let inner = root.0.borrow_mut();
        smelt_cc_collect();
        drop(inner);
        assert!(child.upgrade().is_some_and(|child| child.borrow().parent.is_some()), "the child is whole");
        drop(root);
        smelt_cc_collect();
        assert!(child.upgrade().is_none());
    }

    /// An object that only garbage refers to is live while the list it owns is borrowed: the
    /// count alone would not say so.
    #[test]
    fn a_borrowed_list_keeps_an_owner_that_only_garbage_refers_to() {
        let (garbage, owner) = (node(), node());
        garbage.0.borrow_mut().parent = Some(garbage.clone());
        garbage.0.borrow().children.borrow_mut().push(owner.clone());
        let is_live = || SMELT_CC.with(|state| {
            let mut graph = SmeltCcGraph::default();
            graph.discover(&state.borrow());
            // The handles of this test are no references.
            for held in [&garbage, &owner] { graph.outside[slot(held) as usize] -= 1; }
            graph.mark_live();
            [&garbage, &owner].map(|held| graph.live[slot(held) as usize])
        });
        assert_eq!(is_live(), [false, false]);
        let inner = owner.0.borrow();
        let borrowed = inner.children.borrow_mut();
        assert_eq!(is_live(), [false, true]);
        drop(borrowed);
    }

    /// A borrowed buffer is part of its owner, which is then live.
    #[test]
    fn the_owner_of_a_borrowed_list_is_kept() {
        let root = node();
        adopt(&root, node());
        let held = root.clone();
        let inner = held.0.borrow();
        let children = inner.children.borrow_mut();
        smelt_cc_collect();
        assert_eq!(children.len(), 1);
        drop(children);
        drop(inner);
        assert_eq!(root.0.borrow().children.len(), 1);
    }

    /// A list that two objects hold belongs to neither: both can be garbage with it, and one
    /// handle on it from outside keeps its elements.
    #[test]
    fn a_list_two_objects_share_is_freed_with_both() {
        let shared = SmeltList::new(Vec::new());
        let (left, right) = (node_of(shared.clone()), node_of(shared.clone()));
        shared.borrow_mut().extend([left.clone(), right.clone()]);
        let probes = [Rc::downgrade(&left.0), Rc::downgrade(&right.0)];
        drop((left, right));
        smelt_cc_collect();
        assert!(probes.iter().all(|probe| probe.upgrade().is_some()), "the list is held here");
        assert_eq!(shared.len(), 2);
        drop(shared);
        smelt_cc_collect();
        assert!(probes.iter().all(|probe| probe.upgrade().is_none()));
    }

    /// Registered closures that died by counting do not start a collection.
    #[test]
    fn dead_closures_start_no_collection() {
        let captured = node();
        let (_, before) = smelt_cc_stats();
        for _ in 0..(3 * SMELT_CC_MIN_THRESHOLD) {
            let captures = smelt_cc_capture(|edges| edges.cell(&captured.0));
            let closure: Rc<dyn Fn() -> usize> = smelt_cc_closure(captures, Rc::new({ let held = captured.clone(); move || Rc::strong_count(&held.0) }));
            assert_eq!(closure(), 2);
        }
        assert_eq!(smelt_cc_stats().1, before);
        assert!(SMELT_CC.with(|state| state.borrow().closures.len()) <= SMELT_CC_MIN_THRESHOLD, "dead entries are swept");
    }

    /// Releasing erased objects that are already candidates is not work: a loop that
    /// clones and drops handles on live values must not start collections,
    /// each of which re-scans every survivor. `last_released` alone only
    /// skips a repeat of the SAME cell, so two alternating cells defeat it.
    #[test]
    fn releasing_queued_survivors_starts_no_collection() {
        let object = || SmeltUnknown::Object(SmeltObject::new(vec![(JsString::from("list"), SmeltUnknown::Array(SmeltArray::new(Vec::new())))]));
        let (first, second) = (object(), object());
        drop((first.clone(), second.clone()));
        smelt_cc_collect();
        let before = (made(), smelt_cc_stats());
        for _ in 0..(4 * SMELT_CC_MIN_THRESHOLD) {
            drop(first.clone());
            drop(second.clone());
        }
        assert_eq!((made(), smelt_cc_stats()), before, "re-releasing two queued survivors must not count");
    }

    /// Garbage whose root is a queued survivor is still freed: its last
    /// release adds no work, but the next collection examines it.
    #[test]
    fn a_queued_survivor_that_becomes_garbage_is_freed_by_the_next_collection() {
        let object = SmeltUnknown::Object(SmeltObject::new(Vec::<(JsString, SmeltUnknown)>::new()));
        let SmeltUnknown::Object(store) = &object else { unreachable!() };
        let probe = Rc::downgrade(&store.store);
        smelt_object_put(store, "own", object.clone());
        drop(object.clone());
        smelt_cc_collect();
        drop(object);
        assert!(probe.upgrade().is_some(), "counting alone keeps the cycle");
        smelt_cc_collect();
        assert!(probe.upgrade().is_none(), "the queued root is examined and freed");
    }

    /// Erased objects referencing each other are freed.
    #[test]
    fn erased_objects_referencing_each_other_are_freed() {
        let first = SmeltUnknown::Object(SmeltObject::new(Vec::<(JsString, SmeltUnknown)>::new()));
        let second = SmeltUnknown::Object(SmeltObject::new(Vec::<(JsString, SmeltUnknown)>::new()));
        let (SmeltUnknown::Object(first_object), SmeltUnknown::Object(second_object)) = (&first, &second) else { unreachable!() };
        smelt_object_put(first_object, "b", second.clone());
        smelt_object_put(second_object, "a", first.clone());
        let probe = Rc::downgrade(&first_object.store);
        drop(first);
        drop(second);
        smelt_cc_collect();
        assert!(probe.upgrade().is_none());
    }

    /// Candidates queued on this thread so far.
    fn queued() -> usize { SMELT_CC.with(|state| state.borrow().candidates.len()) }

    #[test]
    fn releasing_an_edge_free_container_queues_nothing() {
        let numbers = SmeltUnknown::Array(SmeltArray::new(vec![SmeltUnknown::Number(1.0); 8]));
        let record = SmeltUnknown::Object(SmeltObject::new(vec![(JsString::from("value"), SmeltUnknown::Number(2.0))]));
        let before = queued();
        for _ in 0..3 { drop(numbers.clone()); drop(record.clone()); }
        assert_eq!(queued(), before, "an edge-free node cannot sit on a cycle");
        // Past the scan bound the node stays a candidate: a drop is never O(n).
        let long = SmeltUnknown::Array(SmeltArray::new(vec![SmeltUnknown::Number(1.0); SMELT_CC_LEAF_SCAN + 1]));
        drop(long.clone());
        assert_eq!(queued(), before + 1);
        // One container element is an edge.
        let nested = SmeltUnknown::Array(SmeltArray::new(vec![numbers.clone()]));
        drop(nested.clone());
        assert_eq!(queued(), before + 2);
        drop((numbers, record, long, nested));
    }

    #[test]
    fn a_cycle_closed_after_an_edge_free_release_is_freed() {
        let object = SmeltUnknown::Object(SmeltObject::new(Vec::<(JsString, SmeltUnknown)>::new()));
        let SmeltUnknown::Object(store) = &object else { unreachable!() };
        let probe = Rc::downgrade(&store.store);
        // Released while edge-free: skipped.
        drop(object.clone());
        // The cycle closes later; the drop that strands it is a release of a
        // node that now owns an edge.
        smelt_object_put(store, "own", object.clone());
        drop(object);
        assert!(probe.upgrade().is_some(), "counting alone keeps the cycle");
        smelt_cc_collect();
        assert!(probe.upgrade().is_none(), "the collection must free the cycle");
    }
}
