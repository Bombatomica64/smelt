//! Runtime tier for the cycle collector (`docs/design/memory.md` §6): every
//! cycle shape of §5 that reference counting alone leaks is freed.
//!
//! The fixture holds one exported function per shape, each building a fresh
//! cycle per iteration and dropping it. The probe appended to the emitted crate
//! counts this thread's live heap bytes with a counting global allocator and
//! runs each function at `N` and `4N` iterations: a collected shape's peak stays
//! flat (the collector's amortized threshold bounds the garbage waiting for a
//! collection), a leaked one grows with `N`. The vitest cases run on Node too,
//! so the values the shapes compute are checked against JavaScript.
//!
//! Planted defect (recorded in `docs/design/memory.md` §6): making
//! `smelt_cc_collect` return before tracing fails every row of the probe.
//!
//! The tier is `#[ignore]`d because it compiles and executes a real crate:
//!
//! ```sh
//! cargo test -p smelt-codegen-rust --test runtime_tiers -- --ignored cycle_collection_runtime::
//! ```

#![expect(
    clippy::expect_used,
    reason = "runtime tests fail fast on invalid fixture setup"
)]

use crate::harness;

use harness::{emit_program, run_generated_tests_plus};
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

/// Appends the hand-written Rust probe module to the emitted crate's `main.rs`.
fn append_probe(crate_dir: &Path, probe: &str) {
    let main = crate_dir.join("src").join("main.rs");
    let mut source = std::fs::read_to_string(&main).expect("read generated main.rs");
    source.push('\n');
    source.push_str(probe);
    std::fs::write(&main, source).expect("write generated main.rs");
}

/// A fresh scratch directory for one emitted crate.
fn scratch_root() -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "smelt-cycle-collection-{}-{seq}",
        std::process::id()
    ))
}

/// Emit `source` as a crate, append `probe`, and run the crate's tests.
fn run_fixture(source: &str, crate_name: &str, probe: &str) {
    let root = scratch_root();
    let crate_dir = root.join("crate");
    std::fs::create_dir_all(&crate_dir).expect("create crate dir");
    let outcome = std::panic::catch_unwind(|| {
        emit_program(source, crate_name, &crate_dir);
        append_probe(&crate_dir, probe);
        run_generated_tests_plus(source, probe.matches("#[test]").count(), &crate_dir);
    });
    if std::env::var_os("SMELT_KEEP_RUNTIME_SCRATCH").is_none() {
        drop(std::fs::remove_dir_all(&root));
    }
    if let Err(payload) = outcome {
        std::panic::resume_unwind(payload);
    }
}

/// One function per §5 cycle shape, and the values they compute (checked on
/// Node too).
const FIXTURE: &str = r#"
import { test, expect } from "vitest";

class TreeNode {
  parent: TreeNode | null = null;
  children: TreeNode[] = [];
  value: number;
  constructor(value: number) { this.value = value; }
  add(child: TreeNode): void { child.parent = this; this.children.push(child); }
}

export function parentChild(n: number): number {
  let total = 0;
  for (let i = 0; i < n; i++) {
    const root = new TreeNode(i);
    for (let j = 0; j < 4; j++) root.add(new TreeNode(j));
    total += root.children.length + (root.children[2].parent?.value ?? 0);
  }
  return total;
}

interface Box { data: number[]; get: () => number }

export function recordFunctionField(n: number): number {
  let total = 0;
  for (let i = 0; i < n; i++) {
    const b: Box = { data: [i, i, i], get: () => 0 };
    b.get = () => b.data.length;
    total += b.get();
  }
  return total;
}

class Bus {
  handlers: (() => number)[] = [];
  count = 1;
  register(): void { this.handlers.push(() => this.count); }
  fire(): number { let s = 0; for (const h of this.handlers) s += h(); return s; }
}

export function thisHandlers(n: number): number {
  let total = 0;
  for (let i = 0; i < n; i++) {
    const b = new Bus();
    b.register(); b.register();
    total += b.fire();
  }
  return total;
}

export function mapClosure(n: number): number {
  let total = 0;
  for (let i = 0; i < n; i++) {
    const m = new Map<string, () => number>();
    m.set("size", () => m.size + i);
    total += m.get("size")!();
  }
  return total;
}

function countdown(k: number): (x: number) => number {
  const f = (x: number): number => (x <= 0 ? k : f(x - 1));
  return f;
}

export function selfRecursive(n: number): number {
  let total = 0;
  for (let i = 0; i < n; i++) total += countdown(i)(3);
  return total;
}

export function erasedPair(n: number): number {
  let total = 0;
  for (let i = 0; i < n; i++) {
    const a: any = { id: i };
    const b: any = { id: i + 1 };
    a.b = b;
    b.a = a;
    total += a.b.a.id;
  }
  return total;
}

const placeholder = Symbol("placeholder");

// es-toolkit's compat `curry`: `instanceof` gives the constructor function a
// `prototype` whose `constructor` points back at it, a cycle through the
// function's own property bag.
function curry(func: (...args: any[]) => any, arity: number = func.length): ((...args: any[]) => any) & { placeholder: symbol } {
  const wrapper = function (this: any, ...partialArgs: any[]) {
    if (partialArgs.length < arity) return -1;
    if (this instanceof wrapper) return -2;
    return func.apply(this, partialArgs);
  };
  wrapper.placeholder = placeholder;
  return wrapper;
}

export function curriedConstructor(n: number): number {
  let total = 0;
  for (let i = 0; i < n; i++) {
    const pad: number[] = new Array(20).fill(i);
    const add = curry((a: number, b: number) => a + b + pad.length);
    total += add(i, 1);
  }
  return total;
}

test("a child reaches its parent", () => {
  expect(parentChild(10)).toBe(85);
});

test("a record's function field reads the record", () => {
  expect(recordFunctionField(10)).toBe(30);
});

test("handlers pushed by a method read their instance", () => {
  expect(thisHandlers(10)).toBe(20);
});

test("a closure stored in a map reads the map", () => {
  expect(mapClosure(10)).toBe(55);
});

test("a returned self-recursive closure recurses", () => {
  expect(selfRecursive(10)).toBe(45);
});

test("erased objects reach each other", () => {
  expect(erasedPair(10)).toBe(45);
});

test("a curried constructor function adds", () => {
  expect(curriedConstructor(10)).toBe(255);
});
"#;

/// Rust appended to the emitted crate: each shape's peak live heap at `N` and
/// `4N` iterations, measured by a per-thread counting allocator.
const PROBE: &str = r#"
#[cfg(test)]
mod smelt_cycle_collection_probe {
    use super::*;
    use ::std::alloc::{GlobalAlloc, Layout, System};
    use ::std::cell::Cell;

    /// Counts this thread's live and peak heap bytes; every other test
    /// thread's allocations land in its own counters.
    struct Counting;

    ::std::thread_local! {
        static LIVE: Cell<isize> = const { Cell::new(0) };
        static PEAK: Cell<isize> = const { Cell::new(0) };
    }

    fn account(delta: isize) {
        let _ = LIVE.try_with(|live| {
            let now = live.get() + delta;
            live.set(now);
            let _ = PEAK.try_with(|peak| if now > peak.get() { peak.set(now) });
        });
    }

    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            account(layout.size() as isize);
            unsafe { System.alloc(layout) }
        }
        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            account(-(layout.size() as isize));
            unsafe { System.dealloc(ptr, layout) }
        }
        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            account(new_size as isize - layout.size() as isize);
            unsafe { System.realloc(ptr, layout, new_size) }
        }
    }

    #[global_allocator]
    static COUNTING: Counting = Counting;

    /// The peak live bytes above the starting point while `run(n)` runs.
    ///
    /// Each measurement starts with a collection, so both runs begin at the
    /// same phase of the collector's period. Garbage waits for up to one
    /// threshold of candidate events; without the reset, the peak of a run
    /// depended on how much work earlier code had left pending, and a change
    /// that only drops one release (a parameter moved instead of cloned and
    /// dropped) flipped a collected shape between "flat" and "grows" (erased
    /// pair: 213 KB at 5,000 vs 645 KB at 20,000 when run alone, 697 KB at
    /// both with the reset). A leak still grows with N: removing the erased
    /// object's release makes it 5.8 MB at 5,000 and 23 MB at 20,000.
    fn peak_growth(run: &dyn Fn(f64) -> f64, n: f64) -> isize {
        let _ = smelt_cc_collect();
        let start = LIVE.with(Cell::get);
        PEAK.with(|peak| peak.set(start));
        let _ = run(n);
        PEAK.with(Cell::get) - start
    }

    /// `run` at 4N iterations peaks no higher than at N plus a fixed slack
    /// (a leak of 4N cycles grows by at least 3N of them). N is large enough for
    /// every shape to reach the collector's threshold: pairs tied by
    /// `Object.assign` peak at 1.1 MB at 5,000 and at 2.3 MB from 20,000 on.
    fn stays_flat(name: &str, run: &dyn Fn(f64) -> f64) {
        let _ = run(2_000.0);
        let small = peak_growth(run, 20_000.0);
        let large = peak_growth(run, 80_000.0);
        assert!(
            large <= small + small / 2 + 256 * 1024,
            "{name} grows with its iteration count: peak {small} bytes at 20,000, {large} at 80,000"
        );
    }

    /// A shape's result, whether its export returns `f64` or `Result<f64, _>`.
    trait Total { fn total(self) -> f64; }
    impl Total for f64 { fn total(self) -> f64 { self } }
    impl<E: ::std::fmt::Debug> Total for Result<f64, E> {
        fn total(self) -> f64 { self.expect("the shape threw") }
    }
    fn total(value: impl Total) -> f64 { value.total() }

    #[test]
    fn every_leaking_cycle_shape_is_collected() {
        every_shape();
        let (freed, collections) = smelt_cc_stats();
        assert!(freed > 0 && collections > 0, "the collector never ran ({freed} freed in {collections} collections)");
    }

    fn every_shape() {
        stays_flat("parent <-> child links", &|n| total(parent_child(n)));
        stays_flat("a record's function field capturing the record", &|n| total(record_function_field(n)));
        stays_flat("a this-capturing closure pushed into this.handlers", &|n| total(this_handlers(n)));
        stays_flat("a closure stored in the map it captures", &|n| total(map_closure(n)));
        stays_flat("a returned self-recursive closure", &|n| total(self_recursive(n)));
        stays_flat("erased objects referencing each other", &|n| total(erased_pair(n)));
        stays_flat("a constructor function's prototype pointing back at it", &|n| total(curried_constructor(n)));
    }
}
"#;

/// Cycles closed by a reference stored after the record was shared, one per way
/// of storing it that the plan has to notice (`cycle_collection::late_writes`).
/// Each shape has a field name of its own: a late write counts for its name in
/// every record, so one shape would cover for another.
const LATE_WRITES: &str = r#"
import { test, expect } from "vitest";

class Link {
  before: Link | null; after: Link | null = null; size = 0;
  constructor(before: Link | null) { this.before = before; if (before) before.after = this; }
  bump(): void { this.size += 1; }
}
export function linkedByConstructor(n: number): number {
  let total = 0;
  for (let i = 0; i < n; i++) { const a = new Link(null); const b = new Link(a); b.bump(); total += b.size + (a.after === b ? 1 : 0); }
  return total;
}

class Shelf { last: Twin | null = null; }
class Twin {
  twin: Twin | null; size = 0;
  constructor(shelf: Shelf) { shelf.last = this; this.twin = shelf.last; }
  bump(): void { this.size += 1; }
}
export function sharedInConstructor(n: number): number {
  let total = 0;
  for (let i = 0; i < n; i++) { const a = new Twin(new Shelf()); a.bump(); total += a.size + (a.twin === a ? 1 : 0); }
  return total;
}

class Peer { peer: Peer | null = null; size = 0; bump(): void { this.size += 1; } }
interface HasPeer { peer: Peer | null }
function join(a: HasPeer, b: HasPeer, first: Peer, second: Peer): void { a.peer = second; b.peer = first; }
export function throughInterface(n: number): number {
  let total = 0;
  for (let i = 0; i < n; i++) { const a = new Peer(); const b = new Peer(); join(a, b, a, b); a.bump(); total += a.size + (b.peer === a ? 1 : 0); }
  return total;
}

class Ally { ally: Ally | null = null; size = 0; bump(): void { this.size += 1; } }
export function assigned(n: number): number {
  let total = 0;
  for (let i = 0; i < n; i++) { const a = new Ally(); const b = new Ally(); Object.assign(a, { ally: b }); Object.assign(b, { ally: a }); a.bump(); total += a.size + (b.ally === a ? 1 : 0); }
  return total;
}

class Pal { pal: Pal | null = null; size = 0; bump(): void { this.size += 1; } }
export function destructured(n: number): number {
  let total = 0;
  for (let i = 0; i < n; i++) { const a = new Pal(); const b = new Pal(); [a.pal, b.pal] = [b, a]; a.bump(); total += a.size + (b.pal === a ? 1 : 0); }
  return total;
}

test("every shape links back", () => {
  expect(linkedByConstructor(5)).toBe(10);
  expect(sharedInConstructor(5)).toBe(10);
  expect(throughInterface(5)).toBe(10);
  expect(assigned(5)).toBe(10);
  expect(destructured(5)).toBe(10);
});
"#;

/// The rows [`PROBE`] runs for [`LATE_WRITES`].
const LATE_ROWS: &str = r#"
        stays_flat("a constructor linking the record it is given", &|n| total(linked_by_constructor(n)));
        stays_flat("a constructor that shares its instance first", &|n| total(shared_in_constructor(n)));
        stays_flat("a field written through an interface", &|n| total(through_interface(n)));
        stays_flat("a field written by a destructuring assignment", &|n| total(destructured(n)));
        stays_flat("a field written by Object.assign", &|n| total(assigned(n)));
"#;

/// A cycle closed under a computed key. In a program of its own: such a write
/// counts for every field.
const COMPUTED_WRITE: &str = r#"
import { test, expect } from "vitest";

class Sides {
  left: Sides | null = null; right: Sides | null = null; size = 0;
  put(side: "left" | "right", value: Sides): void { this[side] = value; this.size += 1; }
}
export function computedKey(n: number): number {
  let total = 0;
  for (let i = 0; i < n; i++) { const a = new Sides(); const b = new Sides(); a.put("left", b); b.put("right", a); total += a.size + (b.right === a ? 1 : 0); }
  return total;
}

test("the sides link back", () => {
  expect(computedKey(5)).toBe(10);
});
"#;

/// The rows [`PROBE`] runs for [`COMPUTED_WRITE`].
const COMPUTED_ROWS: &str = r#"
        stays_flat("a field written under a computed key", &|n| total(computed_key(n)));
"#;

/// Records that the collector registers when they are made: a generic one, objects made while
/// a collection runs, and many short-lived ones beside a large live set.
const REGISTERED: &str = r#"
import { test, expect } from "vitest";

class Ring<T> {
  next: Ring<T> | null = null; value: T;
  constructor(value: T) { this.value = value; }
  link(other: Ring<T>): void { this.next = other; }
}
export function genericRing(n: number): number {
  let total = 0;
  for (let i = 0; i < n; i++) {
    const a = new Ring<string>("a"); const b = new Ring<string>("bc");
    a.link(b); b.link(a);
    const c = new Ring<number>(i); c.link(c);
    total += (a.next?.next === a ? 1 : 0) + (c.next?.value === i ? 1 : 0) + b.value.length;
  }
  return total;
}

class Part { owner: Assembly | null = null; size: number; constructor(size: number) { this.size = size; } }
class Assembly {
  parts: Part[] = []; main: Part;
  constructor(size: number) {
    this.main = new Part(size);
    for (let i = 0; i < 3; i++) { const part = new Part(i); part.owner = this; this.parts.push(part); }
    this.main.owner = this;
  }
  weight(): number { let sum = this.main.size; for (const part of this.parts) { if (part.owner === this) sum += part.size; } return sum; }
}
export function madeWhileCollecting(n: number): number {
  const recent: Assembly[] = [];
  let total = 0;
  for (let i = 0; i < n; i++) {
    recent[i % 50] = new Assembly(i % 7);
    total += recent[(i * 13) % recent.length].weight() > 2 ? 1 : 0;
  }
  return total;
}

class Station { next: Station | null = null; stops: Station[] = []; id: number; constructor(id: number) { this.id = id; } }
function line(length: number): Station[] {
  const all: Station[] = [];
  for (let i = 0; i < length; i++) { const made = new Station(i); if (i > 0) { all[i - 1].next = made; made.stops.push(all[i - 1]); } all.push(made); }
  all[length - 1].next = all[0];
  return all;
}
export function walk(n: number): number {
  const all = line(100);
  let at: Station = all[0]; let total = 0;
  for (let i = 0; i < n; i++) { const next = at.next; if (next === null) break; for (const stop of next.stops) total += stop.id; at = next; }
  return total;
}
export function shortLived(n: number): number {
  const all = line(10000);
  let total = 0;
  for (let i = 0; i < n; i++) { const visit = new Station(i); visit.next = all[i % 10000]; total += visit.next.id; }
  return total;
}

test("every shape computes its value", () => {
  expect(genericRing(10)).toBe(40);
  expect(madeWhileCollecting(100)).toBe(100);
  expect(walk(250)).toBe(10927);
  expect(shortLived(10001)).toBe(49995000);
});
"#;

/// The rows [`PROBE`] runs for [`REGISTERED`], and what its programs may ask of the collector.
const REGISTERED_ROWS: &str = r#"
        stays_flat("a generic record", &|n| total(generic_ring(n)));
        stays_flat("objects made while a collection runs", &|n| total(made_while_collecting(n)));
        // Following and copying handles is no work, whatever the number of steps.
        let collections = |run: &dyn Fn(f64) -> f64, n: f64| { let (_, before) = smelt_cc_stats(); let _ = run(n); smelt_cc_stats().1 - before };
        assert_eq!(collections(&|n| total(walk(n)), 400_000.0), 0, "a walk over live objects starts no collection");
        // Only the live set, which is made first, is work; what comes and goes by counting is not.
        let _ = smelt_cc_collect();
        let few = collections(&|n| total(short_lived(n)), 1_000.0);
        let _ = smelt_cc_collect();
        let many = collections(&|n| total(short_lived(n)), 400_000.0);
        assert_eq!(few, many, "short-lived objects start no collection");
        let slots = SMELT_CC.with(|state| state.borrow().slots.len());
        assert!(slots <= 10_100, "{slots} slots for 10,000 live objects: one given back is used again");
"#;

/// Closures and objects stored in the container they lead back to, one shape for each kind of
/// container.
const CONTAINERS: &str = r#"
import { test, expect } from "vitest";

export function inSet(n: number): number {
  let total = 0;
  for (let i = 0; i < n; i++) {
    const handlers = new Set<() => number>(); const data = [i, i + 1, i + 2];
    handlers.add(() => handlers.size + data.length);
    for (const run of handlers) total += run();
  }
  return total;
}
export function inMapKey(n: number): number {
  let total = 0;
  for (let i = 0; i < n; i++) {
    const handlers = new Map<() => number, number>(); const data = [i, i + 1, i + 2];
    handlers.set(() => handlers.size + data.length, i);
    for (const [run] of handlers) total += run();
  }
  return total;
}
export function inMapValue(n: number): number {
  let total = 0;
  for (let i = 0; i < n; i++) {
    const handlers = new Map<number, () => number>(); const data = [i, i + 1, i + 2];
    handlers.set(i, () => handlers.size + data.length);
    for (const run of handlers.values()) total += run();
  }
  return total;
}
export function inList(n: number): number {
  let total = 0;
  for (let i = 0; i < n; i++) {
    const handlers: (() => number)[] = []; const data = [i, i + 1, i + 2];
    handlers.push(() => handlers.length + data.length);
    for (const run of handlers) total += run();
  }
  return total;
}
class Member { id: number; peers = new Set<Member>(); constructor(id: number) { this.id = id; } }
export function peerSets(n: number): number {
  let total = 0;
  for (let i = 0; i < n; i++) {
    const a = new Member(i); const b = new Member(i + 1);
    a.peers.add(b); b.peers.add(a); a.peers.add(a);
    for (const peer of a.peers) total += peer.peers.size;
  }
  return total;
}

test("every shape computes its value", () => {
  expect([inSet(10), inMapKey(10), inMapValue(10), inList(10), peerSets(10)]).toEqual([40, 40, 40, 40, 30]);
});
"#;

/// The rows [`PROBE`] runs for [`CONTAINERS`].
const CONTAINERS_ROWS: &str = r#"
        stays_flat("a closure in the set it captures", &|n| total(in_set(n)));
        stays_flat("a closure that is a key of the map it captures", &|n| total(in_map_key(n)));
        stays_flat("a closure in the map it captures", &|n| total(in_map_value(n)));
        stays_flat("a closure in the list it captures", &|n| total(in_list(n)));
        stays_flat("objects in the sets of each other", &|n| total(peer_sets(n)));
"#;

/// Records made from erased objects that lead back to themselves: the record already lent and the
/// finished one exchange their content (`swap`), and each keeps its own slot.
const SWAPPED: &str = r#"
import { test, expect } from "vitest";

interface Ring { id: number; label: string; next: Ring | null }
function both(ring: Ring): number {
  const next = ring.next;
  if (next === null) return ring.id;
  ring.next = next;
  return ring.id + next.id + (next.next === ring ? 1 : 0);
}
export function fromUntyped(n: number): number {
  let total = 0;
  for (let i = 0; i < n; i++) {
    const first: any = { id: i, label: "first", next: null };
    const second: any = { id: i + 1, label: "second", next: first };
    first.next = second;
    const ring: Ring = first;
    total += both(ring);
  }
  return total;
}

test("every shape computes its value", () => { expect(fromUntyped(10)).toBe(110); });
"#;

/// The rows [`PROBE`] runs for [`SWAPPED`].
const SWAPPED_ROWS: &str = r#"
        stays_flat("records that exchanged their content", &|n| total(from_untyped(n)));
"#;

/// [`PROBE`] with `rows` in place of its own shapes.
fn probe_of(rows: &str) -> String {
    let (head, _) = PROBE
        .split_once("    fn every_shape() {")
        .expect("the probe lists its shapes");
    format!("{head}    fn every_shape() {{{rows}    }}\n}}\n")
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn generated_programs_collect_the_cycles_of_late_writes() {
    run_fixture(
        LATE_WRITES,
        "cycle_late_writes_runtime",
        &probe_of(LATE_ROWS),
    );
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn generated_programs_collect_the_cycles_of_a_computed_write() {
    run_fixture(
        COMPUTED_WRITE,
        "cycle_computed_write_runtime",
        &probe_of(COMPUTED_ROWS),
    );
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn generated_programs_register_their_objects_once() {
    run_fixture(
        REGISTERED,
        "cycle_registered_runtime",
        &probe_of(REGISTERED_ROWS),
    );
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn generated_programs_collect_what_leads_back_to_its_container() {
    run_fixture(
        CONTAINERS,
        "cycle_containers_runtime",
        &probe_of(CONTAINERS_ROWS),
    );
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn generated_programs_collect_objects_that_exchanged_their_content() {
    run_fixture(
        SWAPPED,
        "cycle_swapped_runtime",
        &probe_of(SWAPPED_ROWS),
    );
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn generated_programs_collect_the_cycles_reference_counting_leaks() {
    run_fixture(FIXTURE, "cycle_collection_runtime", PROBE);
}
