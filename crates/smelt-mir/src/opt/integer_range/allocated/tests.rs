//! The equalities of [`super::Equal`] on the cases they share with the `AnTT`
//! model, and which loops count up to a checked length.

#![expect(
    clippy::panic,
    reason = "a case file that does not follow its format, or a program that does not lower, is a failed test"
)]

use std::collections::HashMap;

use serde_json::Value;
use smelt_frontend_ts::{HirCtx, to_hir};
use smelt_hir::FileId;

use super::Equal;
use crate::{format_compact, lower_hir, opt, validate};

/// The state after `path`, whose steps only copy and forget; `None` if one does
/// something else.
fn walk(path: &Value, names: &mut HashMap<String, usize>) -> Option<Equal> {
    let mut number = |name: &Value| {
        let next = names.len();
        let known = names.entry(name.as_str()?.to_owned()).or_insert(next);
        Some(*known)
    };
    let mut equal = Equal::unknown(8);
    if !path["facts"].as_array()?.is_empty() {
        return None;
    }
    for step in path["then"].as_array()? {
        if let Some(copied) = step.get("assign") {
            if copied[2] != Value::from(0_i64) || copied[1] == "zero" {
                return None;
            }
            let (to, from) = (number(&copied[0])?, number(&copied[1])?);
            equal.copy(to, from);
        } else {
            equal.forget(number(step.get("forget")?)?);
        }
    }
    Some(equal)
}

/// Copying keeps what `x - y <= 0` says of two numbers both ways, so the model of
/// the bounds answers for the equalities too.
#[test]
fn equalities_answer_the_shared_cases() {
    // Tests run in the package folder.
    let path = "../../proofs/cases/zones.json";
    let text = std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{path}: {error}"));
    let file: Value = serde_json::from_str(&text).unwrap_or_else(|error| panic!("{path}: {error}"));
    let mut ran = 0_usize;
    for case in file["cases"].as_array().into_iter().flatten() {
        let mut names = HashMap::new();
        let paths = case["join"]
            .as_array()
            .map_or_else(|| std::slice::from_ref(case), Vec::as_slice);
        let ends: Option<Vec<Equal>> = paths.iter().map(|each| walk(each, &mut names)).collect();
        let query = &case["query"];
        let asked = [&query[0], &query[1]]
            .map(|name| name.as_str().and_then(|known| names.get(known)).copied());
        let (Some(ends), [Some(left), Some(right)], true) =
            (ends, asked, query[2] == Value::from(0_i64))
        else {
            continue;
        };
        let Some(end) = ends.into_iter().reduce(|one, other| one.merge(&other)) else {
            continue;
        };
        let answer = if end.holds(left, right) {
            "proved"
        } else {
            "unproved"
        };
        assert_eq!(case["answer"], answer, "{case}");
        ran += 1;
    }
    assert!(ran >= 8, "only {ran} cases are about copies");
}

/// Merging two states knows what both know, whichever of the equal locals each
/// of them names first.
#[test]
fn a_merge_keeps_what_both_ways_know() {
    let mut one = Equal::unknown(4);
    one.copy(1, 0);
    one.copy(2, 0);
    let mut other = Equal::unknown(4);
    other.copy(2, 1);
    other.copy(3, 1);
    let both = one.merge(&other);
    assert!(both.holds(1, 2));
    assert!(!both.holds(0, 1));
    assert!(!both.holds(2, 3));
}

/// The MIR text of `source`, optimized.
fn optimized(source: &str) -> String {
    let mut ctx = HirCtx::new();
    to_hir(source, FileId(0), &mut ctx)
        .unwrap_or_else(|error| panic!("HIR lowering failed: {error:?}"));
    let mut mir =
        lower_hir(&ctx.krate).unwrap_or_else(|error| panic!("MIR lowering failed: {error:?}"));
    opt::optimize(&mut mir);
    let errors = validate(&mir);
    assert!(errors.is_empty(), "invalid MIR: {errors:?}");
    format_compact(&mir)
}

/// Asserts how many allocated lengths `source` counts with.
fn assert_split(source: &str, expected: usize) {
    let text = optimized(source);
    assert_eq!(text.matches("= array_length ").count(), expected, "{text}");
}

#[test]
fn a_loop_up_to_the_allocated_length_counts_integers() {
    let text = optimized(
        "export function fill(n: number, v: string): string[] { const out = new Array<string>(n); for (let i = 0; i < n; i++) { if (v) { out[i] = v; } } return out; }\nconsole.log(fill(2, 'a'));\n",
    );
    assert!(text.contains("= array_length "), "{text}");
    assert!(text.contains("user i: usize"), "{text}");
    assert!(text.contains("]!inb = "), "{text}");
}

#[test]
fn a_loop_down_from_the_allocated_length_counts_integers() {
    let text = optimized(
        "export function fill(n: number, v: string): string[] { const out = new Array<string>(n); for (let i = n - 1; i >= 0; i--) { out[i] = v; } return out; }\nconsole.log(fill(2, 'a'));\n",
    );
    assert!(text.contains("user i: i64"), "{text}");
    assert!(text.contains("]!inb = "), "{text}");
}

/// `n` has another value when it is compared.
#[test]
fn a_length_that_changed_is_not_the_allocated_one() {
    assert_split(
        "export function f(n: number, v: string): string[] { const out = new Array<string>(n); n = n * 1.5; for (let i = 0; i < n; i++) { if (v) { out[i] = v; } } return out; }\nconsole.log(f(2, 'a'));\n",
        0,
    );
}

/// `n` changes in the loop, so only the first turn compares the allocated length.
#[test]
fn a_length_that_changes_in_the_loop_is_not_the_allocated_one() {
    assert_split(
        "export function f(n: number, v: string): string[] { const out = new Array<string>(n); for (let i = 0; i < n; i++) { out[i] = v; n = n - 0.5; } return out; }\nconsole.log(f(2, 'a'));\n",
        0,
    );
}

/// The allocation is on one of the ways to the loop only.
#[test]
fn a_length_that_may_not_be_allocated_is_not_known() {
    assert_split(
        "export function f(n: number, v: string): string[] { let out: string[] = []; if (v) { out = new Array<string>(n); } for (let i = 0; i < n; i++) { out[i] = v; } return out; }\nconsole.log(f(2, 'a'));\n",
        0,
    );
}

/// `Array.from` rounds a length, so `n` may be a fraction afterwards.
#[test]
fn a_rounded_length_is_not_the_number() {
    assert_split(
        "export function f(n: number): (number | undefined)[] { const out = Array.from<number>({ length: n }); for (let i = 0; i < n; i++) { if (n) { out[i] = i; } } return out; }\nconsole.log(f(2));\n",
        0,
    );
}

/// A closure may write `n` at any call.
#[test]
fn a_length_that_a_closure_writes_is_not_followed() {
    assert_split(
        "export function f(n: number, v: string): string[] { const out = new Array<string>(n); const less = () => { n = n - 0.5; }; for (let i = 0; i < n; i++) { out[i] = v; less(); } return out; }\nconsole.log(f(2, 'a'));\n",
        0,
    );
}

/// Subtracting zero keeps the sign of `-0`.
#[test]
fn a_length_less_nothing_is_left_alone() {
    assert_split(
        "export function f(n: number, v: string): string[] { const out = new Array<string>(n); for (let i = n - 0; i >= 0; i--) { if (v) { out[i] = v; } } return out; }\nconsole.log(f(2, 'a'));\n",
        0,
    );
}

/// Whoever arrives in the handler may come from before the allocation.
#[test]
fn a_length_that_was_refused_is_not_known_in_the_handler() {
    assert_split(
        "export function f(n: number, v: string, g: () => void): string[] { let out: string[] = []; try { out = new Array<string>(n); g(); } catch { for (let i = 0; i < n; i++) { if (v) { out[i] = v; } } } return out; }\nconsole.log(f(2, 'a', () => {}));\n",
        0,
    );
}

/// A call gives `n` another value.
#[test]
fn a_length_that_a_call_gives_is_not_the_allocated_one() {
    assert_split(
        "function less(n: number): number { return n > 100 ? less(n - 1) : n / 2; }\nexport function f(n: number, v: string): string[] { const out = new Array<string>(n); n = less(n); for (let i = 0; i < n; i++) { if (v) { out[i] = v; } } return out; }\nconsole.log(f(2, 'a'));\n",
        0,
    );
}

/// A product may be a candidate for an integer itself, and is none for want of
/// a bound. The array still says what it is.
#[test]
fn a_product_is_a_length_once_allocated() {
    assert_split(
        "export function f(xs: string[][], v: string): string[] { let total = 1; for (const x of xs) { total *= x.length; } const out = new Array<string>(total); for (let i = 0; i < total; i++) { if (v) { out[i] = v; } } return out; }\nconsole.log(f([['a']], 'a'));\n",
        1,
    );
}

/// A length that is an integer anyway needs no check of its own.
#[test]
fn a_length_that_is_an_integer_is_not_split() {
    assert_split(
        "export function f(xs: string[], v: string): string[] { const n = xs.length; const out = new Array<string>(n); for (let i = 0; i < n; i++) { if (v) { out[i] = v; } } return out; }\nconsole.log(f(['a'], 'a'));\n",
        0,
    );
}
