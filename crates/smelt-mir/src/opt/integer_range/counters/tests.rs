//! The shared cases of `proofs/cases/counted.json`, which `AnTT` runs on its model,
//! and the loops whose counters the rule finds, or must not.

use serde_json::Value;

use super::{Range, runs_of, stretched, visits_of};
use crate::format_compact;
use crate::test_programs::mir_of;

/// The cases, as `AnTT` reads them.
const CASES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../proofs/cases/counted.json"
));

/// The range `value` spells as its two ends.
fn range(value: &Value) -> Option<Range> {
    let end = |at: usize| value.get(at).and_then(Value::as_i64).map(i128::from);
    Range::new(end(0)?, end(1)?)
}

/// The items at `key` of `value`.
fn items<'case>(value: &'case Value, key: &str) -> &'case [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// What a step adds, and how often it runs.
type Stretch = (Range, i128);

/// What the rule answers for `case`.
fn answer(case: &Value) -> Option<Range> {
    let steps: Option<Vec<Stretch>> = items(case, "steps")
        .iter()
        .map(|step| {
            let clocks = items(step, "clocks").iter();
            let visits: Option<Vec<i128>> = clocks.map(|clock| visits_of(range(clock)?)).collect();
            Some((range(step.get("adds")?)?, runs_of(&visits?)?))
        })
        .collect();
    stretched(range(case.get("starts")?)?, &steps?)
}

#[test]
fn counters_answer_the_shared_cases() {
    let file: Value = serde_json::from_str(CASES).unwrap_or_default();
    let cases = items(&file, "cases");
    assert!(!cases.is_empty(), "no case to run");
    for case in cases {
        let wanted = case.get("result").and_then(range);
        assert_eq!(answer(case), wanted, "{case}");
    }
}

/// The type of the local `c` of `f`, whose body is `statements`. `xs` is a list of
/// numbers, `rows` a list of them, and `risky` may throw.
fn counter(statements: &str) -> Result<String, String> {
    let source = format!(
        "function risky(n: number): number {{ if (n > 2) throw new Error('big'); return n; }}\n\
         export function f(xs: number[], rows: number[][], n: number): number {{ {statements} }}\n\
         console.log(risky(1), f([1], [[2]], 3));\n"
    );
    let text = format_compact(&mir_of(&source)?);
    let body = text
        .split("\n\n")
        .find(|chunk| chunk.trim_start().starts_with("fn f "))
        .ok_or("no function")?;
    body.lines()
        .find_map(|line| line.split_once(" user c: "))
        .map(|(_, ty)| ty.trim().to_owned())
        .ok_or_else(|| format!("no counter in:\n{body}"))
}

/// Fails unless [`counter`] finds `ty` for `statements`.
fn expect_counter(statements: &str, ty: &str) -> Result<(), String> {
    let found = counter(statements)?;
    if found == ty {
        Ok(())
    } else {
        Err(format!("`{statements}`: {found}, not {ty}"))
    }
}

#[test]
fn counters_that_their_loops_bound_are_integers() -> Result<(), String> {
    for (statements, ty) in [
        // One step a turn, on some turns.
        (
            "let c = 0; for (const x of xs) if (x > 1) c++; return c;",
            "usize",
        ),
        (
            "let c = 0; for (let i = 0; i < xs.length; i++) if (xs[i] > 1) c++; return c;",
            "usize",
        ),
        (
            "let c = 0; xs.forEach((x) => { if (x > 1) c++; }); return c;",
            "usize",
        ),
        // The list grows while it is walked. No list is longer than 2^32 - 1.
        (
            "let c = 0; for (const x of xs) { c++; if (x > 0) xs.push(x - 1); } return c;",
            "usize",
        ),
        // Several places, larger steps, and a `continue` past one of them.
        (
            "let c = 0; for (const x of xs) { c += 2; if (x > 1) continue; c += 3; } return c;",
            "usize",
        ),
        (
            "let c = 0; for (const x of xs) c += x > 1 ? 4 : 0; return c;",
            "usize",
        ),
        (
            "let c = 9; for (const x of xs) if (x > 1) c--; return c;",
            "i64",
        ),
        // One loop after the other.
        (
            "let c = 0; for (const x of xs) c++; for (const x of xs) c++; return c;",
            "usize",
        ),
        // A loop in a loop, with few turns, and one that starts again.
        (
            "let c = 0; for (const r of rows) for (let k = 0; k < 9; k++) if (r[k] > 1) c++; return c;",
            "usize",
        ),
        (
            "let t = 0; for (const r of rows) { let c = 0; for (const x of r) if (x > 1) c++; t += c / 2; } return t;",
            "usize",
        ),
        (
            "let t = 0.5; while (t < n) { let c = 0; for (const x of xs) if (x > t) c++; t += c + 1; } return t;",
            "usize",
        ),
        // A clock that goes down, or by more than one.
        (
            "let c = 0; for (let i = xs.length - 1; i >= 0; i -= 2) if (xs[i] > 1) c++; return c;",
            "usize",
        ),
        // A handler that comes back into the loop after the step of the clock.
        (
            "let c = 0; for (const x of xs) { try { risky(x); } catch { c++; } } return c;",
            "usize",
        ),
    ] {
        expect_counter(statements, ty)?;
    }
    Ok(())
}

#[test]
fn counters_that_no_loop_bounds_stay_numbers() -> Result<(), String> {
    for statements in [
        // The turns of a loop that only a test on a `number` ends have no bound.
        "let c = 0; while (Math.random() < 0.9) c++; return c;",
        "let c = 0; for (let i = 0; i < n; i++) c++; return c;",
        "let c = 0; while (true) { for (const x of xs) c++; if (c > n) return c; }",
        // Nor do 2^32 turns of 2^32 turns stay within 2^53.
        "let c = 0; for (const r of rows) for (const x of r) c++; return c;",
        // A step that is not whole, or may be anything.
        "let c = 0; for (const x of xs) c += 0.5; return c;",
        "let c = 0; for (const x of xs) c += x; return c;",
        // A start that is not whole.
        "let c = n; for (const x of xs) c++; return c;",
        "let c = 0; for (const x of xs) { if (x > 1) c = x; c++; } return c;",
        // It starts again on some turns only.
        "let c = 0; while (Math.random() < 0.9) { if (n > 1) c = 0; for (const x of xs) c++; } return c;",
        // The index goes back, or stands still on some turns.
        "let c = 0; for (let i = 0; i < 9; i++) { c++; if (Math.random() < 0.9) i--; } return c;",
        "let c = 0; let i = 0; while (i < 9) { c++; if (Math.random() < 0.1) i++; } return c;",
        "let c = 0; let i = 0; while (i < 9) { c++; if (Math.random() < 0.1) continue; i++; } return c;",
        // The handler skips the step of the clock.
        "let c = 0; let i = 0; while (i < 9) { c++; try { risky(c); i++; } catch { } } return c;",
    ] {
        expect_counter(statements, "Float")?;
    }
    Ok(())
}
