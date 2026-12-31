//! The receiver of one call is never the `this` of another.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: a function that reads `this`, called without a
/// receiver somewhere below a call that had one, finds `undefined`. The calls go
/// by name, through a record, a list, a union and `any`, by operations on lists,
/// by `call`, `apply` and `bind`, from arrows, methods, getters, `toString`,
/// `toJSON` and constructors, after a throw, in generators and async functions
/// that run later, by every operation that steps an iterator, and from what the
/// runtime keeps: listeners, a timer and promise callbacks. An iterator without
/// a type is the `this` of its own `next()` and `return()`. The functions stand in
/// slots of classes, literals and interfaces too, are methods taken as values, and
/// throw out of a call that named a receiver.
///
/// The generated code: a function that is only called by name leaves the channel
/// to its caller, one that is also a value clears it (`smelt_mir::this_channel`).
///
/// Planted defects (2026-12-30, each restored after): no frame clears; the
/// untyped `next()` of a generator does not. Both fail on the output.
#[test]
fn a_call_without_a_receiver_finds_none() -> TestResult {
    let program = verified_program("receiver_left_over", &[])?;
    for (function, clears) in [("sorted", false), ("nested", false), ("plain", true)] {
        let body = generated_fn(&program, function)?;
        ensure(
            body.contains("smelt_reset_this();") == clears,
            format!("whether `{function}` clears the channel must be {clears}:\n{body}"),
        )?;
    }
    Ok(())
}
