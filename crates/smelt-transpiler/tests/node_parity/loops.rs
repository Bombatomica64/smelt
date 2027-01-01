//! What a loop evaluates once, and the counters it steps.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: `for...of`, `for...in` and `forEach` walk the value
/// their operand had when the loop began. A body that assigns the variable
/// something else (at any depth, in a condition, through destructuring, in a
/// `catch`) does not change what is walked, over arrays, tuples, strings, maps,
/// sets, their iterators and typed arrays; an element pushed to that same array
/// is still visited. The loop used to index the variable, so
/// `for (const x of xs) { xs = [100]; .. }` stopped after one turn.
///
/// Type preservation, on the same source: the held value is the list itself,
/// at its own type, and a loop that leaves its variable alone (`levels`, whose
/// `level` is assigned after the inner loop) indexes it with no temporary.
#[test]
fn loop_holds_its_iterable() -> TestResult {
    let program = verified_program("loop_holds_its_iterable", &[])?;
    let body = |name: &str| {
        program
            .split_once(&format!("fn {name}("))
            .and_then(|(_, rest)| rest.split_once("\n}\n"))
            .map_or("", |(body, _)| body)
    };
    ensure(
        body("list").contains(": Vec<f64> = xs;"),
        format!("the held list is not the variable's own:\n{program}"),
    )?;
    ensure(
        body("levels").contains("= level.len();") && !body("levels").contains("= level;"),
        format!("a loop that never writes its variable holds a copy:\n{program}"),
    )
}

/// A counter that only the loops around it bound is an integer, and reads as Node's
/// number does: divided, printed, past zero, and where the list grows or a step is
/// left out. One that nothing bounds stops at 2^53, as there.
#[test]
fn counted_steps() -> TestResult {
    let program = verified_program("counted_steps", &[])?;
    for (function, local) in [
        ("paid_share", "let mut count: usize"),
        ("left", "let mut rest: i64"),
        ("grows", "let mut count: usize"),
        ("stands", "let mut steps: f64"),
        ("past", "let mut count: f64"),
        ("near", "let mut count: f64"),
    ] {
        let body = program
            .split(&format!("fn {function}("))
            .nth(1)
            .and_then(|rest| rest.split("\nfn ").next())
            .ok_or_else(|| format!("no `{function}` in the generated program"))?;
        ensure(
            body.contains(local),
            format!("`{function}` must have `{local}`:\n{body}"),
        )?;
    }
    Ok(())
}

/// A counter whose guard reads the value the same block just stepped keeps the
/// values below zero, and a guard on a `NaN` takes both its false edges.
/// Type preservation: those counters are `i64`, not `usize`.
#[test]
fn integer_counters_past_zero() -> TestResult {
    let program = verified_program("integer_counters_past_zero", &[])?;
    let step_two = program
        .split("fn step_two(")
        .nth(1)
        .ok_or("no `step_two` in the generated program")?;
    ensure(
        step_two
            .lines()
            .take(12)
            .any(|line| line.contains("let mut n: i64")),
        format!("`n` must be an `i64`:\n{program}"),
    )
}

/// Behaviour, against Node: comparing a function's `length`, in a condition and
/// as a loop bound. A function keeps it as an `f64`; taking it for the `usize`
/// of a list's length gave Rust that does not compile.
#[test]
fn function_length_compared() -> TestResult {
    verified_program("function_length_compared", &[]).map(drop)
}

/// Behaviour, against Node: `for...in` does not visit a key deleted before its
/// turn, whoever deletes it, over records, arrays, objects with optional
/// fields and erased objects. One added again is visited, one added is not.
///
/// On the same source: only a loop that can delete asks whether the key is
/// still there.
#[test]
fn for_in_skips_deleted_keys() -> TestResult {
    let program = verified_program("for_in_skips_deleted_keys", &[])?;
    let deletes = generated_fn(&program, "other")?;
    ensure(
        deletes.contains("contains_key("),
        format!("the loop that deletes must ask for the key:\n{deletes}"),
    )?;
    for (name, asks) in [
        ("plain", "contains_key("),
        ("indexes", "smelt_has_own_property("),
        ("names", "contains_key("),
    ] {
        let kept = generated_fn(&program, name)?;
        let (_, body) = kept.split_once("loop {").unwrap_or_default();
        ensure(
            !body.contains(asks) && !body.contains("into_smelt_unknown()"),
            format!("a loop that keeps every key must not look at its object:\n{kept}"),
        )?;
    }
    Ok(())
}

/// A `for...of` over an untyped iterable steps its own iterator: an endless
/// generator ends with the `break`, and items are made one at a time.
#[test]
fn untyped_iterables_step_by_step() -> TestResult {
    verified_program("untyped_iterables_step_by_step", &[]).map(drop)
}

/// Leaving such a loop by `break`, `return`, `throw` or an outer `continue` calls
/// the iterator's `return()` once; running out of items does not.
#[test]
fn early_exits_close_untyped_iterators() -> TestResult {
    verified_program("early_exits_close_untyped_iterators", &[]).map(drop)
}

/// `for...of`, a spread and an array pattern over an untyped value throw a
/// `TypeError` for one that is not iterable, `undefined` and `null` included.
#[test]
fn untyped_values_that_do_not_iterate() -> TestResult {
    verified_program("untyped_values_that_do_not_iterate", &[]).map(drop)
}

/// When the body of a loop and the iterator's `return()` both throw, the body's
/// error is the one reported; after `break` or `return` it is `return()`'s.
#[test]
fn errors_while_a_loop_closes() -> TestResult {
    verified_program("errors_while_a_loop_closes", &[]).map(drop)
}

/// `yield*` over an untyped value steps its iterator, passes it what the
/// generator is sent, closes it on `return()` and gives the value it completes with.
#[test]
fn delegates_to_an_untyped_iterator() -> TestResult {
    verified_program("delegates_to_an_untyped_iterator", &[]).map(drop)
}

/// The same in an asynchronous generator, over synchronous and asynchronous iterators.
#[test]
fn delegates_in_an_async_generator() -> TestResult {
    verified_program("delegates_in_an_async_generator", &[]).map(drop)
}

/// A loop over an untyped `Map` or `Set` walks it as it is at each step.
#[test]
fn untyped_collections_that_change_while_walked() -> TestResult {
    verified_program("untyped_collections_that_change_while_walked", &[]).map(drop)
}

/// The names an untyped value is taken apart into are untyped operands: `+`, `<`
/// and `**` decide by what they hold.
#[test]
fn operators_on_parts_of_untyped_values() -> TestResult {
    verified_program("operators_on_parts_of_untyped_values", &[]).map(drop)
}

/// An untyped list taken apart: an item it lacks is `undefined`, takes the default
/// and counts as an untyped value for every operator after.
#[test]
fn patterns_over_untyped_values() -> TestResult {
    verified_program("patterns_over_untyped_values", &[]).map(drop)
}
