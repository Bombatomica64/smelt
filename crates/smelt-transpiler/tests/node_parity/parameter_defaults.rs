//! Default values of parameters.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against Node: the default of an `any`, `unknown` or generic
/// parameter, empty or not, for a missing argument, `undefined` and `null`, in
/// functions, arrows, methods and functions held in a list.
#[test]
fn erased_parameter_defaults() -> TestResult {
    verified_program("erased_parameter_defaults", &[]).map(drop)
}

/// Behaviour, against Node: an empty string, list, object, `Map` or `Set` as the
/// default of a union or nullable parameter, and an empty `Map` stored at one.
#[test]
fn union_parameter_defaults() -> TestResult {
    verified_program("union_parameter_defaults", &[]).map(drop)
}
