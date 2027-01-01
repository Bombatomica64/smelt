//! What a closure captures is the variable, and what a spread copies is a value.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: a closure made in a loop reads what the last
/// iteration assigned to a variable declared outside it (`for`, `while`, `do`,
/// a parameter, a nested loop, a closure's own loop, module level), and its own
/// iteration's value of one declared inside it. `let v = start` changes without
/// `start`.
///
/// Type preservation, on the same source: only the variable that is
/// reassigned takes a shared cell.
#[test]
fn a_closure_reads_the_variable_it_captured() -> TestResult {
    let program = verified_program("captured_variables", &[])?;
    let outer = generated_fn(&program, "outer")?;
    ensure(
        outer.contains("smelt_capture_v: ::std::rc::Rc<::std::cell::RefCell<f64>>")
            && !outer.contains("smelt_capture_n"),
        format!("`v` and not `n` is shared with the closures:\n{outer}"),
    )?;
    let called = generated_fn(&program, "own")?;
    ensure(
        !called.contains("smelt_capture_start"),
        format!("`start` is shared with a closure that never names it:\n{called}"),
    )
}

/// Behaviour, against Node: every kind of declaration a loop repeats is one
/// variable per iteration: a caught error, an item of a string, a set, a
/// generator or an entry list, a function, a destructured property, an awaited
/// value.
///
/// Type preservation: an item that nothing reassigns is captured by value.
#[test]
fn an_iteration_has_its_own_variables() -> TestResult {
    let program = verified_program("captured_sources", &[])?;
    let sources = generated_fn(&program, "sources")?;
    ensure(
        !sources.contains("RefCell"),
        format!("an item of the loop takes a shared cell:\n{sources}"),
    )
}

/// Behaviour, against Node: `{ ...base }`, `Object.assign` and `...rest` copy
/// what a getter answers, once, and `Object.assign` runs the target's setters;
/// an accessor written beside a spread stays one; a setter runs when a function
/// writes the property of a module's object.
#[test]
fn a_spread_copies_what_a_getter_answers() -> TestResult {
    verified_program("copied_accessors", &[]).map(drop)
}

/// Behaviour: a function declared beside a class that is made at each evaluation
/// reads and writes the variables both use, whether it is declared in a function, an
/// async one or a generator.
#[test]
fn a_function_shares_variables_with_a_repeated_class() -> TestResult {
    verified_program("functions_beside_repeated_classes", &[]).map(drop)
}
