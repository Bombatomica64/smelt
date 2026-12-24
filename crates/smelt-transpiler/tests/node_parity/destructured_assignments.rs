//! Destructuring assignments and loops write whatever an assignment can write.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Nothing of `program` outside the runtime takes a destructured value through
/// an erased copy.
fn ensure_typed(program: &str) -> TestResult {
    let erased = program
        .lines()
        .filter(|line| line.contains("let mut _smelt_tmp") || line.contains("let _smelt_tmp"))
        .filter(|line| line.contains("SmeltUnknown") || line.contains("from_erased("))
        .collect::<Vec<_>>();
    ensure(
        erased.is_empty(),
        format!("a destructured value is erased:\n{}", erased.join("\n")),
    )
}

/// Behaviour, against Node: an object pattern writes names that already exist,
/// with defaults and a rest, in a function, at module level and in a loop head.
///
/// Type preservation, on the same source: every property keeps its type.
#[test]
fn destructured_names() -> TestResult {
    ensure_typed(&verified_program("destructured_names", &[])?)
}

/// Behaviour, against Node: a pattern writes fields, private and static ones,
/// elements, record keys and through setters.
///
/// Type preservation, on the same source: every element keeps its type.
#[test]
fn destructured_places() -> TestResult {
    ensure_typed(&verified_program("destructured_places", &[])?)
}

/// Behaviour, against Node: the assignment is an expression, whose value is its
/// whole right side.
#[test]
fn destructured_values() -> TestResult {
    verified_program("destructured_values", &[]).map(drop)
}

/// Behaviour, against Node: `[...[a]]`, `[...{ length }]` and `[...o.list]`
/// write what is inside the rest, in an assignment, a loop, a parameter and a
/// declaration.
#[test]
fn destructured_rests() -> TestResult {
    ensure_typed(&verified_program("destructured_rests", &[])?)
}

/// Behaviour, against Node: each target is evaluated, its value read, its
/// default run and then the write done, one target after the other.
#[test]
fn destructured_order() -> TestResult {
    verified_program("destructured_order", &[]).map(drop)
}

/// Behaviour, against Node: after the assignment a name has the type of what
/// was written to it, not the one it was narrowed to before.
#[test]
fn destructured_narrowing() -> TestResult {
    ensure_typed(&verified_program("destructured_narrowing", &[])?)
}

/// Behaviour, against Node: `for (target of ..)` and `for (target in ..)` write
/// an existing variable, a field, an element or a pattern; the variable keeps
/// the last item after the loop, and closures share it.
#[test]
fn loop_targets() -> TestResult {
    verified_program("loop_targets", &[]).map(drop)
}

/// Behaviour, against Node: `grid[1]![0]! += 5` updates the element itself.
#[test]
fn nested_element_updates() -> TestResult {
    ensure_typed(&verified_program("nested_element_updates", &[])?)
}

/// Behaviour, against Node: a pattern assigned to by the first part of a
/// `for (;;)`, and by a `while` that compares it with `null`.
#[test]
fn patterns_that_start_and_test_loops() -> TestResult {
    verified_program("pattern_loop_conditions", &[])?;
    Ok(())
}
