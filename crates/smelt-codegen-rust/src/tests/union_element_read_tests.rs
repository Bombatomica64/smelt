//! Element reads on a generated union stay on the union's arms.
//!
//! A value typed as a union of tuples, lists or records is a generated
//! `SmeltUnion…` enum. Reading `value[i]` or `value.length` used to erase it
//! (`into_smelt_unknown`), read the erased array dynamically and narrow the
//! answer back; these tests pin the typed per-arm reads that replaced that, and
//! the `Optional` read type of a tuple element some arm does not have.

use super::{emitted_function_body, source_for};

/// The router-result shape: two tuple arms of different arity.
const OUTCOME: &str = r"
type Indexed = Record<string, number>;
type Named = Record<string, string>;
type Outcome = [[string, Indexed][], string[]] | [[string, Named][]];
export function describe(outcome: Outcome): string {
  const handlers = outcome[0];
  const head = handlers[0];
  const raw = head[1]['id'];
  const direct = outcome[1] ? outcome[1][raw as number] : (raw as string);
  return `${handlers.length} ${head[0]} ${direct}`;
}
";

#[test]
fn tuple_and_list_element_reads_project_each_arm() {
    let source = source_for(OUTCOME);
    let body = emitted_function_body(&source, "fn describe(");
    // `outcome[0]`: both tuple arms hold element 0, each at its own list type.
    assert!(
        body.contains("::M0(smelt_union_arm.0.clone()), ")
            && body.contains("::M1(smelt_union_arm.0.clone()) }"),
        "outcome[0] should read element 0 of each tuple arm: {body}"
    );
    // `handlers[0]` and `handlers.length` read each list arm directly.
    assert!(body.contains("(smelt_union_arm).borrow().get("), "{body}");
    assert!(body.contains("(smelt_union_arm.len() as f64)"), "{body}");
    // `head[1]['id']`: each record arm is read by key.
    assert!(body.contains("smelt_union_arm.get(smelt_text!("), "{body}");
    // None of these reads goes through the erased carrier.
    assert!(
        !body.contains("into_smelt_unknown()"),
        "an element read erased the union: {body}"
    );
}

#[test]
fn tuple_element_missing_from_an_arm_reads_optional() {
    let source = source_for(OUTCOME);
    let body = emitted_function_body(&source, "fn describe(");
    // `outcome[1]` exists on the first arm only: the second arm answers
    // `None`, so the read is `Option<..>` and the truthiness test is a real
    // branch. Typed as the first arm's `string[]`, the test folded to `true`
    // and the one-element arm read the stash it does not have.
    assert!(
        body.contains("::M1(smelt_union_arm) => None"),
        "the arm without element 1 should answer None: {body}"
    );
    assert!(!body.contains("if true"), "the stash test folded: {body}");
}

/// A lazy-pipeline result: three interface arms whose `next` has a different
/// type on each (absent-or-`undefined`, a list, an erased value).
const LAZY_RESULT: &str = r"
interface Skip { done: boolean; hasNext: false; hasMany?: false; next?: undefined }
interface Many { done: boolean; hasNext: true; hasMany: true; next: readonly unknown[] }
interface Next { done: boolean; hasNext: true; hasMany?: false; next: unknown }
type LazyResult = Skip | Many | Next;
export function step(item: unknown, keep: boolean): LazyResult {
  if (!keep) { return { done: false, hasNext: false }; }
  if (Array.isArray(item)) { return { done: false, hasNext: true, hasMany: true, next: item }; }
  return { done: true, hasNext: true, next: item };
}
export function advance(item: unknown, keep: boolean): unknown {
  const result = step(item, keep);
  return result.next;
}
";

#[test]
fn a_field_of_differing_arm_types_is_read_from_each_arm() {
    let source = source_for(LAZY_RESULT);
    let body = emitted_function_body(&source, "fn advance(");
    // No one Rust type spans `undefined | unknown[] | unknown`, so the read is
    // erased; each arm erases its own `next` entry rather than the whole
    // record being erased to look one key up.
    assert_eq!(
        body.matches("smelt_plain_object_field(").count(),
        3,
        "each arm should answer its own `next` entry: {body}"
    );
    assert!(
        !body.contains("smelt_get_unknown_field("),
        "the read erased the whole union: {body}"
    );
}

/// The same read on a union with a type parameter: one arm holds the
/// caller's `T`, the other a list.
const GENERIC_OUTCOME: &str = r"
interface Hit<T> { matched: true; value: T }
interface Miss { matched: false; value: string[] }
type Outcome<T> = Hit<T> | Miss;
function outcome<T>(input: T, hit: boolean): Outcome<T> {
  return hit ? { matched: true, value: input } : { matched: false, value: ['none'] };
}
export function valueOf<T>(input: T, hit: boolean): unknown {
  const result = outcome(input, hit);
  return result.value;
}
";

#[test]
fn a_generic_unions_arm_field_read_names_no_arm_constructor() {
    let source = source_for(GENERIC_OUTCOME);
    let body = emitted_function_body(&source, "fn value_of");
    assert_eq!(
        body.matches("smelt_plain_object_field(").count(),
        2,
        "each arm should answer its own `value` entry: {body}"
    );
    // The accessor receiver is the union value erased. Rebuilding it from the
    // arm (`SmeltUnionN::M0(arm)`) leaves the union's type parameter to
    // inference, which a closure returning `SmeltUnknown` cannot pin
    // (E0282 in the ts-pattern build).
    assert!(
        !body.contains("(smelt_union_arm.clone()).into_smelt_unknown()"),
        "the receiver rebuilt the arm: {body}"
    );
}
