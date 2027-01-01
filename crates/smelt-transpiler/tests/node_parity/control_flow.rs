//! How each path leaves a body whose continuation is written once.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: a `try` body that ends by starting the enclosing
/// loop's next iteration does not run the `catch` written after it. The body
/// ends with a `for`, a `while`, a `for..of` or a `do..while`, leaves by a
/// labelled `continue` or `break`, has a `finally`, is nested in another `try`,
/// or belongs to a closure or an async function, and every shape is also run
/// with a call that does throw.
///
/// Layout, on the same source: the `catch` is the shared labelled one, so the
/// program does reach the text this is about.
#[test]
fn try_body_ends_with_loop() -> TestResult {
    let program = verified_program("try_body_ends_with_loop", &[])?;
    ensure(
        program.contains("'smelt_try_"),
        format!("the `catch` blocks several calls share are written once:\n{program}"),
    )
}

/// Behaviour, against Node: after a `catch` that binds nothing, an error the
/// runtime raises itself (a list holding a value its type excludes, a member of
/// a missing entry) is caught as itself, not as the error caught before.
#[test]
fn catch_without_binding() -> TestResult {
    verified_program("catch_without_binding", &[]).map(drop)
}

/// Behaviour, against Node: the index of a loop whose `catch` rejoins it, read
/// in the handler, in a `finally` and after a step the throw cut short.
///
/// Type preservation, on the same source: the index is an integer, as in a loop
/// without a `try`.
#[test]
fn loop_counter_with_catch() -> TestResult {
    let program = verified_program("loop_counter_with_catch", &[])?;
    ensure(
        program.contains("let mut i: usize = 0;") && !program.contains("let mut i: f64"),
        format!("a loop index is a float:\n{program}"),
    )
}

/// Behaviour, against Node: a loop in each arm of a branch, conditions with
/// `&&`, `||` and `!` whose operands call, `break`, `continue`, `return` and
/// `throw` out of several levels, `switch` and `try` in loops and loops in
/// them, in a function, a closure, a method and an async function.
///
/// Layout, on the same source: a loop is a Rust loop, never a dispatch on a
/// state variable. Planted defect: without `heads_natural_loop` the program is
/// refused ("could not be structured").
#[test]
fn loops_in_every_position() -> TestResult {
    let program = verified_program("loops_in_every_position", &[])?;
    let tokens = generated_fn(&program, "tokens")?;
    let loops = tokens.matches("loop {").count() + tokens.matches("while ").count();
    ensure(
        loops == 3,
        format!("`tokens` has three loops in the source, {loops} here:\n{tokens}"),
    )
}

/// Behaviour, against Node: a branch whose test has one answer goes, and the
/// live one that looks like it stays: a number read past the end of a list, a
/// NaN, a missing row, `null` behind an assertion or an `any`, one test for
/// both absences, a getter and a call in a test, and the exit test of an
/// infinite loop.
///
/// Layout, on the same source: the settled guards leave no trace, and one that
/// only threw no longer makes its function fallible.
#[test]
fn decided_branches() -> TestResult {
    let program = verified_program("decided_branches", &[])?;
    for gone in [
        "callback refused",
        "no length",
        "undefined length",
        "skipped body",
    ] {
        ensure(
            !program.contains(gone),
            format!("the branch with `{gone}` never runs:\n{program}"),
        )?;
    }
    for kept in ["falsy head", "\"hole\"", "\"no row\"", "\"nullish\""] {
        ensure(
            program.contains(kept),
            format!("the branch with `{kept}` can run:\n{program}"),
        )?;
    }
    Ok(())
}

/// A `switch` whose arms write the value it switches on: a field of a shared
/// object, through another name or a method, a captured variable, and an item of a
/// shared list or an entry of a shared dictionary, whose arms also grow it.
#[test]
fn switch_writes_scrutinee() -> TestResult {
    verified_program("switch_writes_scrutinee", &[]).map(drop)
}

/// Rule: a `switch` whose `default` is not last tests every label first, in source
/// order, then runs the bodies from the first one on until one leaves it.
///
/// Behaviour, against Node: a `default` that runs into a later case, one that shares
/// its body with later labels, labels at the end without a body, labels that are
/// calls, `break` and a labelled `continue`, a variable of the switch, unions,
/// `typeof` and untyped values. Such a `switch` that never falls through stays a
/// `match`.
#[test]
fn default_not_last() -> TestResult {
    let program = verified_program("default_not_last", &[])?;
    let empty = generated_fn(&program, "empty")?;
    ensure(
        empty.contains("match n {") && !empty.contains("__switch_entry"),
        format!("a `switch` without fall-through is a `match`:\n{empty}"),
    )
}

/// Rule: `case` labels that share a body are one arm.
///
/// Behaviour, against Node: shared bodies that return, `break`, `continue` a loop with
/// a label and without, throw, loop, run into the next body, declare variables that a
/// closure keeps, and share with `default`; over texts, numbers, unions, optional and
/// untyped values.
#[test]
fn shared_switch_bodies() -> TestResult {
    let program = verified_program("shared_switch_bodies", &[])?;
    let kind = generated_fn(&program, "kind")?;
    ensure(
        kind.contains(r#""a" | "b" | "c" =>"#) && kind.matches("early ").count() == 1,
        format!("a shared body is written once for each label:\n{kind}"),
    )
}

/// Behaviour, against Node: what is learnt about a name ends where the name changes. A
/// list gets shorter, a value is taken away, the source of a copy is written, a number
/// stops being an integer and a test gets another answer: by an assignment, through
/// another name, in a callee, in a closure, in a conversion, at an `await` and at a
/// `yield`.
#[test]
fn facts_end_at_a_change() -> TestResult {
    verified_program("facts_end_at_a_change", &[]).map(drop)
}
