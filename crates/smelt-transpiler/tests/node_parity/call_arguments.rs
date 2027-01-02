//! How a call's arguments bind to its callee's parameters.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// A list spread into fixed parameters binds them by position, erased or not,
/// on the named-function, method, and closure paths alike. An argument after
/// the spread lands where the list's run-time length puts it.
#[test]
fn list_spread_into_fixed_params() -> TestResult {
    let program = verified_program("list_spread_into_fixed_params", &[])?;
    ensure(
        !program.contains(
            "into_live_smelt_unknown(), SmeltUnknown::Undefined, SmeltUnknown::Undefined)",
        ),
        format!("a spread list was passed whole as the first argument:\n{program}"),
    )
}

/// Arguments a callee without a rest parameter ignores are still evaluated,
/// in order, on the closure, lifted-item, and value call paths.
#[test]
fn surplus_arguments_evaluated() -> TestResult {
    verified_program("surplus_arguments_evaluated", &[]).map(drop)
}

/// A spread beside other arguments gives a rest parameter its elements, never
/// itself: to a method, a static method, a constructor, a function value and
/// a function, for a list, a `Set`, a `Map` and a string.
#[test]
fn spread_beside_arguments() -> TestResult {
    verified_program("spread_beside_arguments", &[]).map(drop)
}

/// Behaviour, against Node: a call that answers `undefined` or `null` runs, and
/// is waited for, where an optional is wanted: through an interface, as an
/// argument, returned from an `async` function.
#[test]
fn calls_that_answer_nothing_run() -> TestResult {
    let program = verified_program("calls_that_answer_nothing", &[])?;
    ensure(
        program.contains("async fn through() -> Result<Option<f64>,"),
        "the answer should keep its type",
    )
}

/// Behaviour, against Node: `f.call(receiver, ...args)` passes what follows the
/// receiver, a tuple as its elements and a list as many as the parameters
/// take; the receiver never fills a parameter where an argument is left out.
///
/// Type preservation, on the same source: a function given a receiver keeps its
/// own type.
#[test]
fn receiver_call_arguments() -> TestResult {
    let program = verified_program("receiver_call_arguments", &[])?;
    ensure(
        program
            .contains("let smelt_bound: ::std::rc::Rc<dyn Fn(f64, Option<JsString>) -> JsString>"),
        format!("a function with a receiver is erased in:\n{program}"),
    )
}

/// Behaviour, against Node: a function read from a field, a list or a record is the one
/// that is there when it is read, whatever a later operand puts in its place. Passed on,
/// stored and called; an absent one; before an `await`.
#[test]
fn functions_read_in_turn() -> TestResult {
    verified_program("functions_read_in_turn", &[]).map(drop)
}

/// The same where the function that was read throws: the enclosing `catch` and `finally`
/// of the call and of its caller see the error.
#[test]
fn functions_read_in_turn_that_throw() -> TestResult {
    verified_program("functions_read_in_turn_that_throw", &[]).map(drop)
}

/// A method read ahead of the arguments runs on the object it was read from, whether
/// or not an argument replaces either of them.
#[test]
fn methods_read_before_their_arguments() -> TestResult {
    verified_program("methods_read_before_their_arguments", &[]).map(drop)
}

/// Behaviour, against Node: a field read before a generator of the program is stepped,
/// drained or taken from, or before an `abort` runs its listeners, keeps its value.
#[test]
fn operand_before_generators_and_abort() -> TestResult {
    verified_program("operand_before_generators_and_abort", &[]).map(drop)
}
