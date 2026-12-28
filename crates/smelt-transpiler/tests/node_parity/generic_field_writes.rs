//! A generic function that writes a field of the generic object it is given.

use crate::common::TestResult;
use crate::verify_node_parity;

/// `put<T>(box: Box<T>, value: T)` with a class and with an interface: the
/// caller reads the written value back at its own type.
#[test]
fn a_generic_function_writes_a_field_of_its_argument() -> TestResult {
    verify_node_parity("generic_field_writes")
}

/// `box.value = v!` with a `v: T | null`: the caller's own record, list and map
/// are written, whatever the class calls its parameter.
#[test]
fn an_asserted_value_is_stored_in_the_object_of_the_caller() -> TestResult {
    verify_node_parity("asserted_record_fields")
}

/// A `T | null` parameter at `T = string | undefined`: `null` is of the
/// parameter and `undefined` of the value, whichever way the argument spells them.
#[test]
fn a_nullable_parameter_takes_a_type_that_is_optional_itself() -> TestResult {
    verify_node_parity("nullable_parameter_of_optional")
}
