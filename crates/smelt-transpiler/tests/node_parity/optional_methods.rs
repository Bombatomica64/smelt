//! Method calls through an optional receiver, a bound and an interface.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Interface, union, bounded type parameter and generic class receivers, with
/// plain arguments and arguments that run code; a throw reaches the `catch`.
#[test]
fn optional_method_receivers() -> TestResult {
    verified_program("optional_method_receivers", &[]).map(drop)
}

/// Methods that answer an optional, nothing, a type parameter, `unknown`, a
/// union or a promise. The arguments of an absent receiver never run.
#[test]
fn optional_method_answers() -> TestResult {
    verified_program("optional_method_answers", &[]).map(drop)
}

/// `box.get()` on a `Box<T>` inside a function generic over `T`.
///
/// Type preservation, on the same source: the answer is a `T`, which does not
/// pass through the erased carrier.
#[test]
fn generic_receiver_answers() -> TestResult {
    let program = verified_program("generic_receiver_answers", &[])?;
    ensure(
        !program.contains("smelt_from_unknown((g.get()"),
        "the answer of a generic method is erased and read back",
    )
}

/// A class method, an override and a stored function that throw, called through
/// an interface or a base class: the error was dropped and the call answered the
/// default of its type.
#[test]
fn interface_method_throws() -> TestResult {
    let program = verified_program("interface_method_throws", &[])?;
    ensure(
        !program.contains("unwrap_or_else(|_| Default::default())"),
        "an error of a method is dropped",
    )
}
