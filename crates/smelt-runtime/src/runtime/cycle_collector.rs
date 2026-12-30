// The cycle collector: frees the reference cycles `Rc` counting cannot.
//
// A generated program frees memory by ownership and `Rc` counts
// (`docs/design/memory.md`). Counting frees a value when its count reaches
// zero, which never happens for values that hold each other (`child.parent =
// this; this.children.push(child)`). JavaScript frees them together once
// nothing outside the cycle reaches them. This module is the synchronous
// trial-deletion collector of Bacon and Rajan ("Concurrent Cycle Collection in
// Reference Counted Systems", 2001), the algorithm CPython and the
// `bacon-rajan-cc` crate use, run over the program's own `std::rc::Rc`
// allocations rather than a handle type of its own. That keeps every
// representation the rest of the program relies on (`Rc<dyn View>` unsizing,
// `Weak` back-edges, `Rc::new_cyclic`, `Rc<dyn Any>` downcasts, identity by
// address) exactly as it is, and only the types the emitter proves may sit on a
// cycle pay anything.
//
// # The pieces
//
// * `SmeltCcTrace`: a value reports the strong `Rc` edges it OWNS
//   (`smelt_cc_edges`) and, on a value found to be garbage, moves those edges
//   out (`smelt_cc_clear`). The emitter derives it for every collected record
//   and class from the field types it already knows; the runtime implements it
//   for its containers.
// * `SmeltCcCell`: the pointee of a traced `Rc` (a `RefCell<T>`, an erased
//   object's store): a *node* of the graph.
// * Closures: a `Rc<dyn Fn>` cannot report its captures, so a closure the
//   emitter proves may sit on a cycle is *registered* where it is created, with
//   the edges its captures own (`smelt_cc_capture` / `smelt_cc_closure`).
// * Candidate roots: a collected handle whose count is decremented to a
//   non-zero value (`smelt_cc_release`, from the handle's `Drop`) and every
//   registered closure. Bacon and Rajan's rule: only such a value can be the
//   last external entry into a garbage cycle. A node that owns no traced edge
//   when it is released is skipped (their "acyclic" nodes, CPython's untracked
//   containers): a cycle through it needs an outgoing edge, and the drop that
//   strands such a cycle happens once the cycle exists, so it is a release of
//   a node that has one. A value cloned out of a shared, edge-free record or
//   array (a sort comparing records, a flatten copying shared rows) therefore
//   costs one bounded scan, not a candidate and a share of a collection.
//
// # Collection (`smelt_cc_collect`)
//
// From the candidates, the collector discovers every node reachable through
// traced edges, holding one strong handle on each so nothing moves while it
// looks. A node's *external* count is its strong count minus the collector's
// own handle minus the traced edges into it from discovered nodes. A node with
// an external count, or one it cannot read (a cell mutably borrowed right now),
// is live, and so is everything it reaches. The rest is garbage: nothing
// outside the set reaches it. Each garbage node is cleared (its traced edges
// moved into a sink), which breaks every cycle, and the sink and the handles
// are dropped: ordinary `Rc` counting then frees the lot.
//
// # Why this is sound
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
// A collection starts when the candidate work since the last one exceeds a
// threshold that grows with the live set (twice what survived, at least
// `SMELT_CC_MIN_THRESHOLD`), so its cost is amortized like the side-table
// sweeps (`SmeltAddressTable`). Only a release that adds a candidate is work:
// a cell already queued (every survivor stays queued) is skipped, as Bacon and
// Rajan's "buffered" flag does, so a loop that clones and drops handles on live
// values pays a set lookup instead of a scan of the live heap. It is started from `smelt_cc_release` and
// closure registration, never re-entered: the drops that free garbage run with
// `collecting` set, so a handle released during that cascade only queues a
// candidate. Every step tolerates the moment it runs in: the discovery only
// `try_borrow`s (a cell borrowed by a running frame is live and unread), the
// clear only touches garbage, and the cascade runs only `Drop` impls of
// generated values and runtime containers, none of which takes a thread-local
// borrow other than this collector's, which is released first.

// @smelt:item SmeltCcTrace when cycle_collection
//~ A value that may own strong `Rc` edges into the cycle collector's graph.
trait SmeltCcTrace {
    //~ Report every traced `Rc` this value owns, each exactly once.
    fn smelt_cc_edges(&self, edges: &mut SmeltCcEdges);
    //~ Move the traced edges out into `sink`; only called on garbage.
    fn smelt_cc_clear(&mut self, sink: &mut SmeltCcSink) { let _ = sink; }
    //~ Whether this value may own a traced edge right now. `false` only when
    //~ it certainly owns none; the default answers `true`.
    fn smelt_cc_has_edges(&self) -> bool { true }
}

//~ The most elements a release scans to prove a container edge-free; a
//~ longer container stays a candidate, so a drop never costs O(n).
const SMELT_CC_LEAF_SCAN: usize = 64;

//~ Whether `values` may hold a traced edge: `false` only for a short run of
//~ values each of which owns none.
fn smelt_cc_any_edges<T: SmeltCcTrace>(values: &[T]) -> bool {
    values.len() > SMELT_CC_LEAF_SCAN || values.iter().any(SmeltCcTrace::smelt_cc_has_edges)
}

//~ The pointee of a traced `Rc`: one node of the collector's graph.
trait SmeltCcCell {
    //~ Report this node's edges; `false` when they cannot be read now (the
    //~ cell is mutably borrowed), which makes the node live.
    fn smelt_cc_cell_edges(&self, edges: &mut SmeltCcEdges) -> bool;
    //~ Move this garbage node's edges into `sink`.
    fn smelt_cc_cell_clear(&self, sink: &mut SmeltCcSink);
    //~ Whether this node may own a traced edge right now (an unreadable one
    //~ may). A node with none cannot sit on a cycle (see the module docs).
    fn smelt_cc_cell_may_have_edges(&self) -> bool { true }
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
    fn smelt_cc_cell_may_have_edges(&self) -> bool { self.try_borrow().map_or(true, |value| value.smelt_cc_has_edges()) }
}

//~ Values moved out of garbage nodes, dropped once every node is cleared.
struct SmeltCcSink(Vec<Box<dyn ::std::any::Any>>);

impl SmeltCcSink {
    //~ Keep `value` until the collection ends.
    fn keep<T: 'static>(&mut self, value: T) { self.0.push(Box::new(value)); }
}

//~ A strong or weak handle on a closure, by its count alone.
trait SmeltCcCount {
    //~ The closure's strong count.
    fn smelt_cc_strong(&self) -> usize;
    //~ A strong handle on the closure, while it is alive.
    fn smelt_cc_hold(&self) -> Option<Box<dyn SmeltCcCount>>;
}

impl<F: ?Sized + 'static> SmeltCcCount for ::std::rc::Rc<F> {
    fn smelt_cc_strong(&self) -> usize { Self::strong_count(self) }
    fn smelt_cc_hold(&self) -> Option<Box<dyn SmeltCcCount>> { Some(Box::new(Self::clone(self))) }
}

impl<F: ?Sized + 'static> SmeltCcCount for ::std::rc::Weak<F> {
    fn smelt_cc_strong(&self) -> usize { Self::strong_count(self) }
    fn smelt_cc_hold(&self) -> Option<Box<dyn SmeltCcCount>> { self.upgrade().map(|strong| Box::new(strong) as Box<dyn SmeltCcCount>) }
}

//~ A node a traced edge points at, by allocation address.
enum SmeltCcTarget {
    //~ A cell, held strongly (discovery) or weakly (a closure's record).
    Cell(::std::rc::Rc<dyn SmeltCcCell>),
    WeakCell(::std::rc::Weak<dyn SmeltCcCell>),
    //~ A closure; only a registered one is a node.
    Closure(Box<dyn SmeltCcCount>),
}

impl SmeltCcTarget {
    //~ The target's strong count, as the program sees it.
    fn strong(&self) -> usize {
        match self {
            Self::Cell(cell) => ::std::rc::Rc::strong_count(cell),
            Self::WeakCell(cell) => cell.strong_count(),
            Self::Closure(closure) => closure.smelt_cc_strong(),
        }
    }
}

//~ The edges a traced value reports, in the order it reports them.
struct SmeltCcEdges {
    //~ `true` while recording a closure's captures (weak handles), `false`
    //~ while discovering the graph (strong handles).
    recording: bool,
    found: Vec<(usize, SmeltCcTarget)>,
}

#[allow(dead_code)]
impl SmeltCcEdges {
    const fn new(recording: bool) -> Self { Self { recording, found: Vec::new() } }
    //~ An owned edge to the cell `cell` points at.
    fn cell<C: SmeltCcCell + 'static>(&mut self, cell: &::std::rc::Rc<C>) {
        let address = ::std::rc::Rc::as_ptr(cell).cast::<()>() as usize;
        let target = if self.recording {
            let weak: ::std::rc::Weak<dyn SmeltCcCell> = ::std::rc::Rc::downgrade(cell) as ::std::rc::Weak<C>;
            SmeltCcTarget::WeakCell(weak)
        } else {
            let strong: ::std::rc::Rc<dyn SmeltCcCell> = cell.clone();
            SmeltCcTarget::Cell(strong)
        };
        self.found.push((address, target));
    }
    //~ An owned edge to the closure `closure`.
    fn closure<F: ?Sized + 'static>(&mut self, closure: &::std::rc::Rc<F>) {
        let address = ::std::rc::Rc::as_ptr(closure).cast::<()>() as usize;
        let target: Box<dyn SmeltCcCount> = if self.recording { Box::new(::std::rc::Rc::downgrade(closure)) } else { Box::new(closure.clone()) };
        self.found.push((address, SmeltCcTarget::Closure(target)));
    }
}

//~ A registered closure: a weak handle on it and the edges its captures own.
struct SmeltCcClosure {
    this: Box<dyn SmeltCcCount>,
    captures: Vec<(usize, SmeltCcTarget)>,
}

//~ A closure's capture edges, recorded before it is created.
struct SmeltCcCaptures(Vec<(usize, SmeltCcTarget, usize)>);

//~ The fewest candidate events between two collections.
const SMELT_CC_MIN_THRESHOLD: usize = 4096;

//~ The collector's state, one per thread.
struct SmeltCcState {
    //~ Cells released to a non-zero count since they were last examined.
    candidates: Vec<::std::rc::Weak<dyn SmeltCcCell>>,
    //~ Registered closures by allocation address; each entry's weak handle
    //~ keeps the address from being reused while the entry exists.
    closures: ::std::collections::HashMap<usize, SmeltCcClosure, SmeltCcAddressHash>,
    //~ The cell of the last release, which a repeat release skips.
    last_released: usize,
    //~ The address of every cell in `candidates` (Bacon and Rajan's
    //~ "buffered" flag). Releasing a cell that is already a candidate adds
    //~ nothing to examine, so it is not work: without this, reading the
    //~ elements of a live list in a loop (each read clones a handle and drops
    //~ it) queued the same survivors again and again and re-scanned the whole
    //~ live heap every `threshold` reads. A candidate's `Weak` keeps its
    //~ allocation, so an address here is never reused by another cell.
    queued: ::std::collections::HashSet<usize, SmeltCcAddressHash>,
    //~ Candidate events (releases, registrations) since the last collection.
    work: usize,
    threshold: usize,
    collecting: bool,
    //~ Nodes freed so far, for the tests that probe the collector.
    freed: usize,
    collections: usize,
}

thread_local! {
    static SMELT_CC: ::std::cell::RefCell<SmeltCcState> = ::std::cell::RefCell::new(SmeltCcState {
        candidates: Vec::new(),
        closures: ::std::collections::HashMap::default(),
        last_released: 0,
        queued: ::std::collections::HashSet::with_hasher(SmeltCcAddressHash),
        work: 0,
        threshold: SMELT_CC_MIN_THRESHOLD,
        collecting: false,
        freed: 0,
        collections: 0,
    });
}

//~ Count one candidate event and collect when the threshold is reached.
fn smelt_cc_work(queue: impl FnOnce(&mut SmeltCcState)) {
    let due = SMELT_CC.try_with(|state| {
        let Ok(mut state) = state.try_borrow_mut() else { return false };
        queue(&mut state);
        state.work += 1;
        !state.collecting && state.work >= state.threshold
    });
    if due == Ok(true) { smelt_cc_collect(); }
}

//~ A traced handle is being dropped: when others still hold its cell, the
//~ cell may now be the last way into a garbage cycle (a candidate root).
#[allow(dead_code)]
fn smelt_cc_release<C: SmeltCcCell + 'static>(cell: &::std::rc::Rc<C>) {
    if ::std::rc::Rc::strong_count(cell) <= 1 || !cell.smelt_cc_cell_may_have_edges() { return; }
    let address = ::std::rc::Rc::as_ptr(cell).cast::<()>() as usize;
    let due = SMELT_CC.try_with(|state| {
        let Ok(mut state) = state.try_borrow_mut() else { return false };
        //~ A handle cloned and dropped in a loop releases the same cell again
        //~ and again; one candidate entry is enough.
        if state.last_released == address { return false; }
        state.last_released = address;
        if !state.queued.insert(address) { return false; }
        let weak: ::std::rc::Weak<dyn SmeltCcCell> = ::std::rc::Rc::downgrade(cell) as ::std::rc::Weak<C>;
        state.candidates.push(weak);
        state.work += 1;
        !state.collecting && state.work >= state.threshold
    });
    if due == Ok(true) { smelt_cc_collect(); }
}

//~ Record the edges a closure's captures will own, before it is created.
#[allow(dead_code)]
fn smelt_cc_capture(record: impl FnOnce(&mut SmeltCcEdges)) -> SmeltCcCaptures {
    let mut edges = SmeltCcEdges::new(true);
    record(&mut edges);
    SmeltCcCaptures(edges.found.into_iter().map(|(address, target)| { let before = target.strong(); (address, target, before) }).collect())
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
    let entry = SmeltCcClosure { this: Box::new(::std::rc::Rc::downgrade(&closure)), captures: kept };
    smelt_cc_work(move |state| { state.closures.insert(address, entry); });
    closure
}

//~ A hasher for allocation addresses: they are distinct and aligned, so a
//~ multiply spreads them well, and the collector hashes one per edge.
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

//~ One node the collection discovered; its edges are `edges[first..last]`
//~ of the graph.
struct SmeltCcNode {
    address: usize,
    held: SmeltCcHeld,
    first: usize,
    last: usize,
    internal: usize,
    live: bool,
}

//~ The collector's strong handle on a node.
enum SmeltCcHeld {
    Cell(::std::rc::Rc<dyn SmeltCcCell>),
    Closure(Box<dyn SmeltCcCount>),
}

impl SmeltCcHeld {
    fn strong(&self) -> usize {
        match self {
            Self::Cell(cell) => ::std::rc::Rc::strong_count(cell),
            Self::Closure(closure) => closure.smelt_cc_strong(),
        }
    }
}

//~ The nodes one collection discovered, by allocation address.
struct SmeltCcGraph {
    nodes: Vec<SmeltCcNode>,
    edges: Vec<usize>,
    index: ::std::collections::HashMap<usize, usize, SmeltCcAddressHash>,
    pending: Vec<usize>,
}

impl SmeltCcGraph {
    //~ The node at `address`, added (and queued for discovery) when new.
    fn intern(&mut self, address: usize, held: impl FnOnce() -> Option<SmeltCcHeld>) -> Option<usize> {
        if let Some(at) = self.index.get(&address) { return Some(*at); }
        let held = held()?;
        let at = self.nodes.len();
        self.nodes.push(SmeltCcNode { address, held, first: 0, last: 0, internal: 0, live: false });
        self.index.insert(address, at);
        self.pending.push(at);
        Some(at)
    }
    //~ Read the edges of node `at` into `found`; `false` when unreadable.
    fn edges_of(&self, at: usize, found: &mut SmeltCcEdges) -> bool {
        match &self.nodes[at].held {
            SmeltCcHeld::Cell(cell) => cell.smelt_cc_cell_edges(found),
            SmeltCcHeld::Closure(_) => {
                SMELT_CC.with(|state| {
                    let state = state.borrow();
                    let Some(closure) = state.closures.get(&self.nodes[at].address) else { return };
                    for (address, target) in &closure.captures {
                        let held = match target {
                            SmeltCcTarget::WeakCell(cell) => cell.upgrade().map(SmeltCcTarget::Cell),
                            SmeltCcTarget::Closure(closure) => closure.smelt_cc_hold().map(SmeltCcTarget::Closure),
                            SmeltCcTarget::Cell(cell) => Some(SmeltCcTarget::Cell(cell.clone())),
                        };
                        if let Some(held) = held { found.found.push((*address, held)); }
                    }
                });
                // @smelt:if unknown
                smelt_cc_identity_edge(self.nodes[at].address, found);
                // @smelt:end
                true
            }
        }
    }
}

impl SmeltCcGraph {
    //~ Discovery: every node reachable through traced edges, with its edges.
    fn discover(&mut self) {
        let mut found = SmeltCcEdges::new(false);
        while let Some(at) = self.pending.pop() {
            found.found.clear();
            let readable = self.edges_of(at, &mut found);
            let first = self.edges.len();
            if !readable { self.nodes[at].live = true; }
            for (address, target) in found.found.drain(..) {
                let target = match target {
                    SmeltCcTarget::Cell(cell) => self.intern(address, || Some(SmeltCcHeld::Cell(cell))),
                    SmeltCcTarget::WeakCell(cell) => self.intern(address, || cell.upgrade().map(SmeltCcHeld::Cell)),
                    // Only a registered closure is a node: an unregistered one's
                    // captures are unknown, so it is an external holder.
                    SmeltCcTarget::Closure(closure) => self.intern(address, || SMELT_CC.with(|state| state.borrow().closures.contains_key(&address)).then(|| SmeltCcHeld::Closure(closure))),
                };
                if let Some(target) = target { self.edges.push(target); }
            }
            self.nodes[at].first = first;
            self.nodes[at].last = self.edges.len();
        }
    }
    //~ Trial deletion: subtract the internal edges from every count; a node
    //~ with an external reference, and everything it reaches, is live.
    fn mark_live(&mut self) {
        for target in &self.edges { self.nodes[*target].internal += 1; }
        let mut live: Vec<usize> = Vec::new();
        for (at, node) in self.nodes.iter_mut().enumerate() {
            // The collector's own handle is one of the strong references.
            let external = node.held.strong().saturating_sub(1).saturating_sub(node.internal);
            if external > 0 || node.live { node.live = true; live.push(at); }
        }
        while let Some(at) = live.pop() {
            for edge in self.nodes[at].first..self.nodes[at].last {
                let target = self.edges[edge];
                if !self.nodes[target].live { self.nodes[target].live = true; live.push(target); }
            }
        }
    }
}

//~ Run one collection now (unless one is running), and answer how many nodes
//~ it freed.
#[allow(dead_code)]
fn smelt_cc_collect() -> usize {
    let Ok(Some((candidates, closures))) = SMELT_CC.try_with(|state| {
        let Ok(mut state) = state.try_borrow_mut() else { return None };
        if state.collecting { return None; }
        state.collecting = true;
        state.work = 0;
        state.last_released = 0;
        state.queued.clear();
        state.closures.retain(|_, closure| closure.this.smelt_cc_strong() > 0);
        let closures: Vec<(usize, Box<dyn SmeltCcCount>)> = state.closures.iter().filter_map(|(address, closure)| closure.this.smelt_cc_hold().map(|held| (*address, held))).collect();
        Some((::std::mem::take(&mut state.candidates), closures))
    }) else { return 0 };
    let mut graph = SmeltCcGraph { nodes: Vec::new(), edges: Vec::new(), index: ::std::collections::HashMap::default(), pending: Vec::new() };
    for candidate in candidates {
        let address = candidate.as_ptr().cast::<()>() as usize;
        graph.intern(address, || candidate.upgrade().map(SmeltCcHeld::Cell));
    }
    for (address, held) in closures { graph.intern(address, || Some(SmeltCcHeld::Closure(held))); }
    graph.discover();
    graph.mark_live();
    let SmeltCcGraph { nodes, .. } = graph;
    // Clear every garbage cell; dropping the sink and the handles frees them.
    let mut sink = SmeltCcSink(Vec::new());
    let mut freed = 0;
    let mut survivors: Vec<::std::rc::Weak<dyn SmeltCcCell>> = Vec::new();
    for node in &nodes {
        match &node.held {
            SmeltCcHeld::Cell(cell) if node.live => survivors.push(::std::rc::Rc::downgrade(cell)),
            SmeltCcHeld::Closure(_) if node.live => {}
            SmeltCcHeld::Cell(cell) => { freed += 1; cell.smelt_cc_cell_clear(&mut sink); }
            SmeltCcHeld::Closure(_) => freed += 1,
        }
    }
    let live_count = survivors.len();
    drop(nodes);
    drop(sink);
    let _ = SMELT_CC.try_with(|state| {
        let mut state = state.borrow_mut();
        state.queued.extend(survivors.iter().map(|cell| cell.as_ptr().cast::<()>() as usize));
        state.candidates.extend(survivors);
        state.closures.retain(|_, closure| closure.this.smelt_cc_strong() > 0);
        let live_closures = state.closures.len();
        state.threshold = SMELT_CC_MIN_THRESHOLD.max(live_count.saturating_add(live_closures).saturating_mul(2));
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

impl SmeltCcTrace for String { fn smelt_cc_edges(&self, _edges: &mut SmeltCcEdges) {} fn smelt_cc_has_edges(&self) -> bool { false } }
impl SmeltCcTrace for f64 { fn smelt_cc_edges(&self, _edges: &mut SmeltCcEdges) {} fn smelt_cc_has_edges(&self) -> bool { false } }
impl SmeltCcTrace for i64 { fn smelt_cc_edges(&self, _edges: &mut SmeltCcEdges) {} fn smelt_cc_has_edges(&self) -> bool { false } }
impl SmeltCcTrace for i32 { fn smelt_cc_edges(&self, _edges: &mut SmeltCcEdges) {} fn smelt_cc_has_edges(&self) -> bool { false } }
impl SmeltCcTrace for u32 { fn smelt_cc_edges(&self, _edges: &mut SmeltCcEdges) {} fn smelt_cc_has_edges(&self) -> bool { false } }
impl SmeltCcTrace for usize { fn smelt_cc_edges(&self, _edges: &mut SmeltCcEdges) {} fn smelt_cc_has_edges(&self) -> bool { false } }
impl SmeltCcTrace for bool { fn smelt_cc_edges(&self, _edges: &mut SmeltCcEdges) {} fn smelt_cc_has_edges(&self) -> bool { false } }
impl SmeltCcTrace for () { fn smelt_cc_edges(&self, _edges: &mut SmeltCcEdges) {} fn smelt_cc_has_edges(&self) -> bool { false } }
// @smelt:if py_tuple_keys
impl SmeltCcTrace for [(); 0] { fn smelt_cc_edges(&self, _edges: &mut SmeltCcEdges) {} fn smelt_cc_has_edges(&self) -> bool { false } }
// @smelt:end

impl<T: SmeltCcTrace + 'static> SmeltCcTrace for Option<T> {
    fn smelt_cc_edges(&self, edges: &mut SmeltCcEdges) { if let Some(value) = self { value.smelt_cc_edges(edges); } }
    fn smelt_cc_clear(&mut self, sink: &mut SmeltCcSink) { if let Some(value) = self.take() { sink.keep(value); } }
    fn smelt_cc_has_edges(&self) -> bool { self.as_ref().is_some_and(SmeltCcTrace::smelt_cc_has_edges) }
}

impl<T: SmeltCcTrace + 'static> SmeltCcTrace for Vec<T> {
    fn smelt_cc_edges(&self, edges: &mut SmeltCcEdges) { for value in self { value.smelt_cc_edges(edges); } }
    fn smelt_cc_clear(&mut self, sink: &mut SmeltCcSink) { sink.keep(::std::mem::take(self)); }
    fn smelt_cc_has_edges(&self) -> bool { smelt_cc_any_edges(self) }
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
impl SmeltCcTrace for JsString { fn smelt_cc_edges(&self, _edges: &mut SmeltCcEdges) {} fn smelt_cc_has_edges(&self) -> bool { false } }

// @smelt:item-end

// @smelt:item impl_SmeltCcTrace_for_SmeltList_T when cycle_collection & smelt_list
//~ A list's buffer is a node; the handle owns one edge to it.
impl<T: SmeltCcTrace + 'static> SmeltCcTrace for SmeltList<T> {
    fn smelt_cc_edges(&self, edges: &mut SmeltCcEdges) { edges.cell(&self.values); }
}

// @smelt:item-end

// @smelt:item impl_SmeltCcTrace_for_SmeltBinding_T when cycle_collection & binding
impl<T: SmeltCcTrace + 'static> SmeltCcTrace for SmeltBinding<T> {
    fn smelt_cc_edges(&self, edges: &mut SmeltCcEdges) { self.0.smelt_cc_edges(edges); }
    fn smelt_cc_clear(&mut self, sink: &mut SmeltCcSink) { self.0.smelt_cc_clear(sink); }
    fn smelt_cc_has_edges(&self) -> bool { self.0.smelt_cc_has_edges() }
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
    fn smelt_cc_has_edges(&self) -> bool { self.entries.len() > SMELT_CC_LEAF_SCAN || self.entries.iter().any(|(key, value)| key.smelt_cc_has_edges() || value.smelt_cc_has_edges()) }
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
    fn smelt_cc_has_edges(&self) -> bool { matches!(self, Self::Object(_) | Self::Array(_) | Self::Function(_)) }
}

impl<K: SmeltCcTrace + 'static, V: SmeltCcTrace + 'static> SmeltCcTrace for SmeltFieldStore<K, V> {
    fn smelt_cc_edges(&self, edges: &mut SmeltCcEdges) { for entry in self.entries.iter() { entry.key.smelt_cc_edges(edges); entry.value.smelt_cc_edges(edges); } }
    fn smelt_cc_clear(&mut self, sink: &mut SmeltCcSink) { sink.keep(::std::mem::take(&mut self.entries).into_vec()); self.index = None; self.internal = 0; self.internal_prints = 0; }
    fn smelt_cc_has_edges(&self) -> bool { self.entries.len() > SMELT_CC_LEAF_SCAN || self.entries.iter().any(|entry| entry.key.smelt_cc_has_edges() || entry.value.smelt_cc_has_edges()) }
}

// @smelt:if reference_origins
//~ An erased object's store cell: its entries are the edges. A typed record
//~ it is a live view of, or a snapshot not yet built, is held by the cell but
//~ not reported, so whatever those reach stays live.
impl<K: SmeltCcTrace + 'static, V: SmeltCcTrace + 'static> SmeltCcCell for SmeltStoreCell<K, V> {
    fn smelt_cc_cell_edges(&self, edges: &mut SmeltCcEdges) -> bool { self.cell.smelt_cc_cell_edges(edges) }
    fn smelt_cc_cell_clear(&self, sink: &mut SmeltCcSink) { self.cell.smelt_cc_cell_clear(sink); }
    fn smelt_cc_cell_may_have_edges(&self) -> bool { self.cell.smelt_cc_cell_may_have_edges() }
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
    struct Node(Rc<RefCell<NodeInner>>);
    struct NodeInner { parent: Option<Node>, children: SmeltList<Node>, payload: Vec<f64> }
    impl Clone for Node { fn clone(&self) -> Self { Self(Rc::clone(&self.0)) } }
    impl Drop for Node { fn drop(&mut self) { smelt_cc_release(&self.0); } }
    impl SmeltCcTrace for Node { fn smelt_cc_edges(&self, edges: &mut SmeltCcEdges) { edges.cell(&self.0); } }
    impl SmeltCcTrace for NodeInner {
        fn smelt_cc_edges(&self, edges: &mut SmeltCcEdges) { self.parent.smelt_cc_edges(edges); self.children.smelt_cc_edges(edges); }
        fn smelt_cc_clear(&mut self, sink: &mut SmeltCcSink) { self.parent.smelt_cc_clear(sink); self.children.smelt_cc_clear(sink); }
    }
    fn node() -> Node { Node(Rc::new(RefCell::new(NodeInner { parent: None, children: SmeltList::new(Vec::new()), payload: vec![0.0; 8] }))) }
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
        let probe: Weak<RefCell<NodeInner>> = Rc::downgrade(&root.0);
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

    /// Releasing cells that are already candidates is not work: a loop that
    /// clones and drops handles on live values must not start collections,
    /// each of which re-scans every survivor. `last_released` alone only
    /// skipped a repeat of the SAME cell, so two alternating cells defeated it.
    #[test]
    fn releasing_queued_survivors_starts_no_collection() {
        let first = node();
        let second = node();
        let (first_alias, second_alias) = (first.clone(), second.clone());
        drop(first_alias);
        drop(second_alias);
        smelt_cc_collect();
        let (_, before) = smelt_cc_stats();
        for _ in 0..(4 * SMELT_CC_MIN_THRESHOLD) {
            drop(first.clone());
            drop(second.clone());
        }
        let (_, after) = smelt_cc_stats();
        assert_eq!(after, before, "re-releasing two queued survivors must not reach the threshold");
    }

    /// Garbage whose root is a queued survivor is still freed: its last
    /// release adds no work, but the next collection examines it.
    #[test]
    fn a_queued_survivor_that_becomes_garbage_is_freed_by_the_next_collection() {
        let root = node();
        adopt(&root, node());
        let probe = Rc::downgrade(&root.0);
        drop(root.clone());
        smelt_cc_collect();
        drop(root);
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
