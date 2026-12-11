//! Runtime execution tests for containment against a narrowed union receiver.
//!
//! `chars?: string | string[]` interns as `Optional(Union([String, List(String)]))`.
//! Source narrows it with `switch (typeof chars) { case 'object': … }`, and the
//! frontend only emits `Rvalue::ListContains` once that narrowing holds — but MIR
//! reads the value through its DECLARING local, so the operand type at emission is
//! still the wide one. `list_contains_text` matched `Type::List` alone and returned
//! a constant `false` for everything else, so every `chars.includes(...)` loop over
//! an array of characters exited immediately.
//!
//! es-toolkit's `trim`, `trimStart` and `trimEnd` are exactly that loop: ten specs
//! answered the untrimmed string instead of failing. A silent wrong answer is why
//! this needs an executing tier and not only a string golden
//! (`array_containment_projects_an_optional_union_receiver`), which can prove the
//! projection is emitted but not that it selects the right arm.
//!
//! The second case in this tier is the same shape one step further out: an
//! ELEMENT read through an optional chain on a union receiver, where the value
//! the read answers — not the spelling that carries it — is the whole assertion.
//!
//! The tier is `#[ignore]`d because it compiles and executes real crates:
//!
//! ```sh
//! cargo test -p smelt-codegen-rust --test runtime_tiers -- --ignored union_receiver_runtime::
//! ```

#![expect(
    clippy::expect_used,
    reason = "runtime tests fail fast on invalid fixture setup"
)]

use crate::harness;

use harness::{emit_program, run_generated_tests};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

/// Returns a unique scratch directory root for this test run.
fn scratch_root() -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "smelt-union-receiver-runtime-{}-{seq}",
        std::process::id()
    ))
}

/// Emit `source` as a crate and run its generated Vitest tests.
fn run_fixture(source: &str, crate_name: &str) {
    let root = scratch_root();
    let crate_dir = root.join("crate");
    std::fs::create_dir_all(&crate_dir).expect("create crate dir");
    let outcome = std::panic::catch_unwind(|| {
        emit_program(source, crate_name, &crate_dir);
        run_generated_tests(source, &crate_dir);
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
fn containment_against_a_narrowed_optional_union_receiver_holds() {
    // Both arms of the `typeof` switch must work: the string arm was already right,
    // and the array arm is the one that used to fold to `false`. The third case pins
    // the non-match path so a projection that always answered `true` would fail too.
    let source = r"
import { test, expect } from 'vitest';

function trimIt(str: string, chars?: string | string[]): string {
  if (chars === undefined) {
    return str;
  }
  let startIndex = 0;
  switch (typeof chars) {
    case 'string': {
      while (startIndex < str.length && str[startIndex] === chars) {
        startIndex++;
      }
      break;
    }
    case 'object': {
      while (startIndex < str.length && chars.includes(str[startIndex])) {
        startIndex++;
      }
    }
  }
  return str.substring(startIndex);
}

test('an array of chars trims every leading match', () => {
  expect(trimIt('---hello', ['-', 'h'])).toBe('ello');
  expect(trimIt('000123', ['0', '1'])).toBe('23');
  expect(trimIt('abcabcabc', ['a', 'b'])).toBe('cabcabc');
});
test('a single-character string still trims', () => {
  expect(trimIt('---hello', '-')).toBe('hello');
});
test('a non-matching array leaves the string alone', () => {
  expect(trimIt('hello', ['x', 'y', 'z'])).toBe('hello');
});
";
    run_fixture(source, "smelt_narrowed_union_containment");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn union_optional_element_read_narrows_at_runtime() {
    // An ELEMENT read through an optional chain whose receiver is a generated
    // union (`number | [string, number][]`). Three rules, all three of them
    // families the Hono router slice hit, and all three only observable in the
    // VALUE the read answers:
    //
    // 1. the receiver reaches the runtime narrowing through its
    //    `IntoSmeltUnknown` boundary adapter, not by matching `SmeltUnknown`
    //    arms against the union's own enum — matching the enum against the
    //    tagged value never selects an arm, so the read answered the result
    //    type's default;
    // 2. the erased element that narrowing produces is converted to the read's
    //    declared RESULT type (`[string, number] | undefined`), so the tuple
    //    arrives as a tuple and not as a defaulted one;
    // 3. the arm that is NOT indexable (`number`) answers `undefined` rather
    //    than a fabricated element.
    //
    // The path is erased by construction — a union whose arms are not all
    // indexable has no concrete Rust element type to carry — which is why this
    // lives here and not in the examples corpus, whose invariant is zero
    // avoidable erasure. The concrete half of the same source fixture (a
    // throwing method inside an optional chain) stays in
    // `examples/typescript/end-to-end/80_optional_chain_union_and_throw`.
    let source = r"
import { test, expect } from 'vitest';

type Slot = number | [string, number][];

function firstPair(slot: Slot): [string, number] | undefined {
  const pairs = slot?.[0];
  if (typeof pairs === 'number' || pairs === undefined) {
    return undefined;
  }
  return pairs;
}

test('the non-indexable arm answers undefined', () => {
  expect(firstPair(7)).toBe(undefined);
});

test('the list arm answers its own first element', () => {
  const pairs: [string, number][] = [['a', 1], ['b', 2]];
  const first = firstPair(pairs);
  expect(first === undefined).toBe(false);
  expect((first as [string, number])[0]).toBe('a');
  expect((first as [string, number])[1]).toBe(1);
});

test('an empty list arm answers undefined', () => {
  const empty: [string, number][] = [];
  expect(firstPair(empty)).toBe(undefined);
});
";
    run_fixture(source, "smelt_union_optional_element_read");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn a_generated_union_dispatches_a_property_through_its_own_arms() {
    // A property read and a property write on a value whose static type is a
    // GENERATED union. Every arm declares `tag` at one type, so both sides are
    // dispatched on the tag and each arm touches its own struct field: nothing
    // is erased, and no `SmeltUnknown` runtime-shape `match` is involved (one
    // would not even type-check against a `SmeltUnion…` scrutinee).
    //
    // The VALUE is the assertion, not the spelling: a write that landed on a
    // copy of the receiver — the failure mode of an erase/mutate path with no
    // write-back — still compiles and still reads back the OLD tag.
    let source = r"
import { test, expect } from 'vitest';

interface Keyed {
  tag: string;
  kind: string;
}

interface Noted {
  tag: string;
  note: string;
}

type Tagged = Keyed | Noted;

function retag(value: Tagged, next: string): string {
  value.tag = next;
  return value.tag;
}

test('each arm writes and reads its own field', () => {
  const keyed: Keyed = { tag: 'first', kind: 'k' };
  const noted: Noted = { tag: 'third', note: 'n' };
  expect(retag(keyed, 'second')).toBe('second');
  expect(retag(noted, 'fourth')).toBe('fourth');
});
";
    run_fixture(source, "smelt_generated_union_property_dispatch");
}

#[test]
#[ignore = "compiles and runs a generated crate"]
fn union_instanceof_selects_the_arm_that_is_that_class() {
    // `x instanceof C` on a generated union is the discriminant test for the
    // arms that ARE that class. Several JavaScript classes lower to their own
    // representation rather than to a nominal class — a `Promise<T>` is a
    // future, an array is a list, a `Map` is a keyed map — and asking only for
    // a `Type::Class` named `Promise` answered "no arm" for all of them, which
    // is emitted as a constant `false`.
    //
    // The VALUE is the assertion: nothing failed to compile. The guarded branch
    // simply became dead code, so `label` formatted its promise instead of
    // awaiting it and `size` reported a string length for an array.
    let source = r"
import { test, expect } from 'vitest';

async function label(value: string | Promise<string>): Promise<string> {
  if (value instanceof Promise) {
    return 'deferred:' + (await value);
  }
  return 'direct:' + value;
}

function size(value: string | string[]): string {
  if (value instanceof Array) {
    return 'list:' + value.length;
  }
  return 'text:' + value.length;
}

function lookup(value: Map<string, number> | number): string {
  if (value instanceof Map) {
    return 'map:' + value.size;
  }
  return 'num:' + value;
}

test('an instanceof guard selects the union arm that is that class', async () => {
  expect(await label('now')).toBe('direct:now');
  expect(await label(Promise.resolve('later'))).toBe('deferred:later');
  expect(size('abc')).toBe('text:3');
  expect(size(['a', 'b'])).toBe('list:2');
  expect(lookup(7)).toBe('num:7');
  expect(lookup(new Map([['a', 3]]))).toBe('map:1');
});
";
    run_fixture(source, "smelt_union_instanceof_arm_tags");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn a_field_of_differing_arm_types_reads_each_arms_own_entry() {
    // `result.next` on a union of interface records whose `next` has a
    // different type per arm is an erased read, answered from the matched
    // arm's own entry without erasing the whole record. The values are the
    // assertion: an absent optional `next` reads `undefined`, an explicit
    // `undefined` too, a list arm hands back its very list, and an erased arm
    // its value.
    let source = r"
import { test, expect } from 'vitest';

interface Skip { done: boolean; hasNext: false; hasMany?: false; next?: undefined }
interface Many { done: boolean; hasNext: true; hasMany: true; next: readonly unknown[] }
interface Next { done: boolean; hasNext: true; hasMany?: false; next: unknown }
type LazyResult = Skip | Many | Next;

function step(item: unknown, mode: number): LazyResult {
  if (mode === 0) { return { done: false, hasNext: false }; }
  if (mode === 1) { return { done: false, hasNext: false, next: undefined }; }
  if (Array.isArray(item)) { return { done: false, hasNext: true, hasMany: true, next: item }; }
  return { done: true, hasNext: true, next: item };
}

function advance(item: unknown, mode: number): unknown {
  const result = step(item, mode);
  return result.next;
}

test('each arm answers its own next', () => {
  expect(advance(1, 0)).toBeUndefined();
  expect(advance(1, 1)).toBeUndefined();
  const items = [1, 'two'];
  const many = advance(items, 2);
  expect(many).toBe(items);
  expect(many).toEqual([1, 'two']);
  expect(advance({ x: 3 }, 2)).toEqual({ x: 3 });
  expect(advance('text', 2)).toBe('text');
  expect(advance(null, 2)).toBeNull();
});
";
    run_fixture(source, "smelt_union_differing_field_read");
}

#[test]
#[ignore = "slow: emits and runs a generated test crate; run in CI via --ignored"]
fn a_generic_unions_differing_field_reads_each_arms_own_entry() {
    // The per-arm read above on a union with a type parameter: the generated
    // crate must compile (an arm rebuilt as the accessor receiver left the
    // parameter uninferable) and each arm answer its own `value`.
    let source = r"
import { test, expect } from 'vitest';

interface Hit<T> { matched: true; value: T }
interface Miss { matched: false; value: string[] }
type Outcome<T> = Hit<T> | Miss;

function outcome<T>(input: T, hit: boolean): Outcome<T> {
  return hit ? { matched: true, value: input } : { matched: false, value: ['none'] };
}

function valueOf<T>(input: T, hit: boolean): unknown {
  const result = outcome(input, hit);
  return result.value;
}

test('each generic arm answers its own value', () => {
  expect(valueOf(7, true)).toBe(7);
  expect(valueOf('seven', true)).toBe('seven');
  expect(valueOf(7, false)).toEqual(['none']);
});
";
    run_fixture(source, "smelt_generic_union_differing_field_read");
}
