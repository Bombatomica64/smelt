//! Runtime execution tests for mutable module globals beyond primitives.
//!
//! A module-level `let` mutated from a hoisted item body lifts to a
//! "mutable global" backed by a per-thread cell, including the ordinary shape of a
//! module cache:
//!
//! ```ts
//! let cache: Record<string, RegExp> = createNullObject()
//! ```
//!
//! The initializer may be any expression: it becomes a
//! synthesized nullary function the cell's `thread_local!` initializer calls,
//! which runs once per thread on first access — the same "module state is
//! initialized before any consumer runs" guarantee JavaScript gives. A test
//! file's tests all run on one worker thread of its generated test runner, so
//! they share that state as vitest's tests share one module instance. And the type may be anything: a `Copy` primitive keeps its
//! `Cell`, everything else gets a `RefCell` and is read by cloning the borrow.
//!
//! What these fixtures are really checking is the *pairing* of three decisions:
//! the cell type, the read spelling, and the write spelling. A `Cell::get` on a non-`Copy` value does not
//! compile, and a `RefCell` read that forgot to clone does not either, so the
//! interesting failures are compile failures; the value assertions then confirm
//! the initializer actually ran and the writes actually landed.
//!
//! A **one-deep write through** a non-`Copy` global (`cache[key] = value`) is
//! lowered via `Place::Global`: the assignment names the cell rather
//! than a copy read out of it, so the mutation happens inside the cell. The
//! fixture for it asserts the property a copy would break — a write from one
//! function is visible to another — because a type-level test cannot see the
//! difference. A **nested** write (`cache[a][b] = value`) is still a named
//! blocker. See `hono-h6-place-global.md` (in git history).
//!
//! The tier is `#[ignore]`d because it compiles and executes real crates:
//!
//! ```sh
//! cargo test -p smelt-codegen-rust --test module_global_shapes_runtime -- --ignored
//! ```

#![expect(
    clippy::expect_used,
    reason = "runtime tests fail fast on invalid fixture setup"
)]

#[path = "harness/mod.rs"]
mod harness;

use harness::{Judge, emit_program, run_generated_tests, run_generated_tests_failing_exactly};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

/// Returns a unique scratch directory root for this test run.
fn scratch_root() -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "smelt-module-global-shapes-runtime-{}-{seq}",
        std::process::id()
    ))
}

/// Emit `source` as a crate and run its generated Vitest tests.
fn run_fixture(source: &str, crate_name: &str) {
    run_fixture_judged(source, crate_name, run_generated_tests);
}

/// Emit `source` as a crate and hold its generated tests to `judge`.
fn run_fixture_judged(source: &str, crate_name: &str, judge: Judge) {
    let root = scratch_root();
    let crate_dir = root.join("crate");
    std::fs::create_dir_all(&crate_dir).expect("create crate dir");
    let outcome = std::panic::catch_unwind(|| {
        emit_program(source, crate_name, &crate_dir);
        judge(source, &crate_dir);
    });
    // The scratch root holds the emitted crate (its build lives in the
    // harness shared target directories); it is removed on the FAILURE path
    // too, rather than left behind in `/tmp` once per failing case.
    // `SMELT_KEEP_RUNTIME_SCRATCH=1` keeps it for a debugging session.
    if std::env::var_os("SMELT_KEEP_RUNTIME_SCRATCH").is_none() {
        drop(std::fs::remove_dir_all(&root));
    }
    if let Err(payload) = outcome {
        std::panic::resume_unwind(payload);
    }
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn a_call_initializes_a_record_typed_global() {
    // The Hono `router/reg-exp-router/router.ts` shape, minus the write-through
    // it also does: `let cache: Record<string, X> = createNullObject()`, read
    // from one hoisted function and wholly reassigned from another.
    let source = r"
import { test, expect } from 'vitest';

const seedCache = (): Record<string, string> => ({ seeded: 'yes' });

let cache: Record<string, string> = seedCache();

export function read(key: string): string {
  return cache[key];
}

export function reset(): void {
  cache = seedCache();
}

export function replaceWith(value: string): void {
  cache = { other: value };
}

test('the initializer expression actually ran', () => {
  expect(read('seeded')).toBe('yes');
});
test('a whole-value reassignment is observed by later reads', () => {
  replaceWith('here');
  expect(read('other')).toBe('here');
});
test('reassigning back to the initializer restores it', () => {
  replaceWith('here');
  reset();
  expect(read('seeded')).toBe('yes');
});
";
    run_fixture(source, "module_global_record");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn a_call_initializes_a_list_typed_global() {
    let source = r"
import { test, expect } from 'vitest';

const seedNames = (): string[] => ['a', 'b'];

let names: string[] = seedNames();

export function first(): string {
  return names[0];
}

export function count(): number {
  return names.length;
}

export function replaceNames(next: string[]): void {
  names = next;
}

test('the list initializer ran', () => {
  expect(first()).toBe('a');
  expect(count()).toBe(2);
});
test('a whole-value reassignment replaces the list', () => {
  replaceNames(['z']);
  expect(first()).toBe('z');
  expect(count()).toBe(1);
});
";
    run_fixture(source, "module_global_list");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn primitive_globals_keep_working_alongside_the_new_shapes() {
    // A guard: the `Cell` path for `Copy` primitives and the `RefCell` path for
    // `String` are decided by the same predicate as the read and write
    // spellings, so a change to one must not desync the others. All four kinds
    // live in ONE program here so a mismatch is a compile failure.
    let source = r"
import { test, expect } from 'vitest';

const seed = (): string => 'seeded';

let counter: number = 0;
let flag: boolean = false;
let label: string = 'x';
let computed: string = seed();

export function bump(): number {
  return ++counter;
}
export function toggle(): boolean {
  flag = !flag;
  return flag;
}
export function relabel(next: string): string {
  label = next;
  return label;
}
export function computedLabel(): string {
  return computed;
}
export function recompute(): string {
  computed = seed();
  return computed;
}

test('a numeric cell still increments', () => {
  expect(bump()).toBe(1);
  expect(bump()).toBe(2);
});
test('a boolean cell still toggles', () => {
  expect(toggle()).toBe(true);
  expect(toggle()).toBe(false);
});
test('a literal-initialized string still stores', () => {
  expect(relabel('y')).toBe('y');
});
test('an expression-initialized string ran its initializer', () => {
  expect(computedLabel()).toBe('seeded');
  expect(recompute()).toBe('seeded');
});
";
    run_fixture(source, "module_global_primitives");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn a_write_through_a_record_global_is_shared_across_functions() {
    // The exact Hono `wildcardRegExpCache[key] = value` shape. The property
    // under test is SHARING: `store` writes into the cell from one function and
    // `load` reads it from another. A write applied to a materialized copy
    // would be lost for a value-semantics container, so the assertion is on an
    // observed value rather than on emitted text -- a type-level test cannot
    // see the difference.
    //
    // Every read is of a key that was written first. `cache[missing]` on a
    // `Record<string, number>` is typed `number` by TypeScript, not
    // `number | undefined`, so a `=== undefined` guard on it is a comparison
    // the type system has already ruled out; leaning on it would be testing
    // Smelt's handling of unsound source rather than this feature.
    let source = r"
import { test, expect } from 'vitest';

let cache: Record<string, number> = {};

function store(key: string, value: number): void {
  cache[key] = value;
}

function load(key: string): number {
  return cache[key];
}

function size(): number {
  return Object.keys(cache).length;
}

test('a write from one function is visible from another', () => {
  expect(size()).toBe(0);
  store('a', 1);
  expect(load('a')).toBe(1);
  expect(size()).toBe(1);
  store('b', 2);
  expect(load('a')).toBe(1);
  expect(load('b')).toBe(2);
  expect(size()).toBe(2);
});
";
    run_fixture(source, "global_write_through_shared");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn a_repeated_write_through_a_global_replaces_the_earlier_value() {
    // Accumulation across many writes, which is what a cache actually does: if
    // each write landed on a fresh copy, `size()` would stay at 1 and the
    // earlier keys would vanish.
    //
    // Corrected expectation. Old requirement: the second test saw 3 keys,
    // because each generated test started from fresh module state. New
    // requirement: 4 — vitest runs a file's tests in ONE module instance, in
    // source order, so the first test's `k` is still in the cache (Node
    // agrees). The old count encoded the per-test-thread isolation the
    // generated test runner replaced.
    let source = r"
import { test, expect } from 'vitest';

let cache: Record<string, number> = {};

function store(key: string, value: number): void {
  cache[key] = value;
}

function load(key: string): number {
  return cache[key];
}

function size(): number {
  return Object.keys(cache).length;
}

test('a later write to the same key replaces the earlier value', () => {
  store('k', 1);
  expect(load('k')).toBe(1);
  store('k', 9);
  expect(load('k')).toBe(9);
  expect(size()).toBe(1);
});

test('writes accumulate rather than replacing the container', () => {
  store('x', 1);
  store('y', 2);
  store('z', 3);
  expect(size()).toBe(4);
  expect(load('k')).toBe(9);
  expect(load('x')).toBe(1);
  expect(load('z')).toBe(3);
});
";
    run_fixture(source, "global_write_through_repeated");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn a_write_through_a_global_evaluates_its_key_before_borrowing_the_cell() {
    // `cache[keyFromCache()] = valueFromCache()` reads the SAME global while
    // computing both operands. If the emitter evaluated them inside
    // `borrow_mut()`, this would be a `RefCell` double-borrow panic at runtime
    // -- not a compile error, which is why it needs an executing fixture. The
    // emitter hoists both operands above the borrow; this is what proves it.
    let source = r"
import { test, expect } from 'vitest';

let cache: Record<string, number> = {};

function keyFromCache(): string {
  return 'k' + Object.keys(cache).length;
}

function valueFromCache(): number {
  return Object.keys(cache).length + 100;
}

function grow(): void {
  cache[keyFromCache()] = valueFromCache();
}

function load(key: string): number {
  return cache[key];
}

test('the key and value may read the global being written', () => {
  grow();
  expect(load('k0')).toBe(100);
  grow();
  expect(load('k1')).toBe(101);
  expect(load('k0')).toBe(100);
});
";
    run_fixture(source, "global_write_through_self_reading_key");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn a_field_write_through_a_record_global_is_shared_across_functions() {
    // The `.field =` spelling of the same shape, so the two projections do not
    // drift apart: `GlobalProjection::Field` and `::Index` are separate arms in
    // both the frontend and the emitter, and only a fixture per arm catches one
    // of them regressing alone.
    let source = r"
import { test, expect } from 'vitest';

let flags: Record<string, boolean> = {};

function enable(): void {
  flags.ready = true;
}

function disable(): void {
  flags.ready = false;
}

function isReady(): boolean {
  return flags.ready;
}

test('a field write from one function is visible from another', () => {
  enable();
  expect(isReady()).toBe(true);
  disable();
  expect(isReady()).toBe(false);
});
";
    run_fixture(source, "global_field_write_through_shared");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn a_test_file_runs_once_in_one_module_instance() {
    // Vitest's file model: the file's top-level statements run once, its
    // tests run in source order in that one module instance (a binding one
    // test writes is what the next reads, a `describe` too), a `beforeAll`
    // runs once before the first test of its scope and an `afterAll` once
    // after the last, and `beforeEach`/`afterEach` run around every test
    // (`afterEach` innermost and last registered first). Async tests share the
    // same state. Every value below is what Node computes for this file under
    // vitest's semantics.
    let source = r"
import { test, expect, describe, beforeAll, afterAll, beforeEach, afterEach } from 'vitest';

const events: string[] = [];
let counter = 0;
events.push('module');

function record(event: string): void {
  events.push(event);
}

beforeAll(() => {
  record('file beforeAll');
});

test('the module body ran once before the first test', () => {
  expect(events).toEqual(['module', 'file beforeAll']);
  counter += 1;
});

describe('suite', () => {
  beforeAll(() => {
    counter += 10;
    record('suite beforeAll');
  });
  afterAll(() => {
    record('suite afterAll');
  });
  beforeEach(() => {
    record('suite beforeEach');
  });
  afterEach(() => {
    record('suite afterEach 1');
  });
  afterEach(() => {
    record('suite afterEach 2');
  });

  test('a describe sees the earlier tests and its own beforeAll', () => {
    expect(counter).toBe(11);
    counter += 1;
  });

  test('an async test shares the same module state', async () => {
    await Promise.resolve();
    expect(counter).toBe(12);
    expect(events.filter((event) => event === 'suite beforeAll').length).toBe(1);
  });
});

test('afterAll ran once the suite was done', () => {
  expect(events).toEqual([
    'module',
    'file beforeAll',
    'suite beforeAll',
    'suite beforeEach',
    'suite afterEach 2',
    'suite afterEach 1',
    'suite beforeEach',
    'suite afterEach 2',
    'suite afterEach 1',
    'suite afterAll',
  ]);
});
";
    run_fixture(source, "test_file_one_module_instance");
}

/// The file `a_describe_body_runs_once_and_its_tests_share_its_bindings` runs.
const DESCRIBE_BODY_SHARED_BINDINGS: &str = r"
import { test, expect, describe, beforeAll, afterAll, beforeEach, afterEach } from 'vitest';

const log: string[] = [];
log.push('module');

describe('counter', () => {
  let count = 0;
  const seen: string[] = [];
  let base = 100;
  log.push('collect counter');
  beforeAll(() => {
    base += 1;
    log.push('beforeAll ' + base);
  });
  beforeEach(() => {
    count += 1;
  });
  afterEach(() => {
    seen.push('after ' + count);
  });
  afterAll(() => {
    log.push('afterAll ' + count);
  });

  test('the first test sees one beforeEach', () => {
    expect(count).toBe(1);
    expect(base).toBe(101);
    seen.push('first');
  });

  test('the second test sees the first and its hooks', () => {
    expect(count).toBe(2);
    expect(seen).toEqual(['first', 'after 1']);
  });

  describe('nested', () => {
    let inner = count * 10 + 5;
    log.push('collect nested');

    test('a nested scope shares the outer bindings', () => {
      inner += count;
      expect(count).toBe(3);
      expect(inner).toBe(8);
    });
  });
});

describe('sibling', () => {
  let count = 50;
  log.push('collect sibling');

  test('a same-named sibling binding is its own', () => {
    count += 1;
    expect(count).toBe(51);
  });

  test('and the sibling tests share it', () => {
    count += 1;
    expect(count).toBe(52);
  });
});

test('describe bodies ran once, at collection, in order', () => {
  expect(log).toEqual([
    'module',
    'collect counter',
    'collect nested',
    'collect sibling',
    'beforeAll 101',
    'afterAll 3',
  ]);
});
";

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn a_describe_body_runs_once_and_its_tests_share_its_bindings() {
    // Vitest calls a `describe` callback once, while collecting the file
    // (after the top level, depth first, each body before the bodies it
    // nests), and the scope's tests and hooks close over that one call's
    // bindings: a write one test or hook makes is what the next test reads.
    // A body binding the tests share observably is a scope slot evaluated by
    // the scope's collection step; a sibling `describe`'s same-named binding
    // is its own; a body side effect runs once, at collection. Every value
    // below is what Node computes for this file under vitest's semantics.
    run_fixture(
        DESCRIBE_BODY_SHARED_BINDINGS,
        "describe_body_shared_bindings",
    );
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn an_after_each_reading_describe_bindings_runs_after_a_failing_test() {
    // The `afterEach` reads and writes only its `describe` body's binding,
    // which is a scope slot, so the runner calls it after each test, the
    // failing one too, as vitest does. The first test fails on purpose; the
    // second observes that the cleanup ran.
    let source = r"
import { test, expect, describe, afterEach } from 'vitest';

describe('cleanup', () => {
  let open = 0;
  const closed: string[] = [];
  afterEach(() => {
    closed.push('closed ' + open);
    open = 0;
  });

  test('a failing test leaves a resource open', () => {
    open += 1;
    expect(open).toBe(2);
  });

  test('its afterEach still ran', () => {
    expect(open).toBe(0);
    expect(closed).toEqual(['closed 1']);
  });
});
";
    run_fixture_judged(
        source,
        "describe_after_each_after_failure",
        |file, crate_dir| {
            run_generated_tests_failing_exactly(
                file,
                &["cleanup > a failing test leaves a resource open"],
                crate_dir,
            );
        },
    );
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn a_describe_binding_a_replayed_statement_reaches_stays_per_test() {
    // `registry.use(plugin())` calls a function that is not the test
    // framework's, so it stays in each test's replay (it could register
    // hooks). Under vitest it ran once, at collection, so each test sees one
    // registration. `registry` is read by an `afterEach`, which would make it
    // a slot, but the replayed call would then register into it once per
    // test; so `registry` keeps its per-test replay, and the hook its inline
    // run. `sizes` is still a slot: the `afterEach` writes it. Every value
    // below is what Node computes under vitest's semantics.
    let source = r"
import { test, expect, describe, afterEach } from 'vitest';

class Registry {
  items: string[] = [];
  use(item: string): void {
    this.items.push(item);
  }
}

function plugin(): string {
  return 'plugin';
}

describe('registry', () => {
  const registry = new Registry();
  const sizes: number[] = [];
  registry.use(plugin());
  afterEach(() => {
    sizes.push(registry.items.length);
  });

  test('the first test sees one registration', () => {
    expect(registry.items).toEqual(['plugin']);
  });

  test('the second test sees one registration', () => {
    expect(registry.items).toEqual(['plugin']);
    expect(sizes).toEqual([1]);
  });
});
";
    run_fixture(source, "describe_replayed_reach");
}
