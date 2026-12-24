//! Generic records and classes whose type argument admits `null` or `undefined`
//! itself.

use crate::common::{TestResult, ensure, generated_fn};
use crate::{verified_program, verify_node_parity};

/// `v?: T | null` at `T = number | null` has one `null`, as `h.v` has one in
/// its own type: reads, writes, `=== null`, `??`, and the generic functions the
/// record is passed to. It did not compile.
#[test]
fn a_property_has_one_null_at_a_nullable_argument() -> TestResult {
    verify_node_parity("nullable_property_arguments")?;
    verify_node_parity("nullable_holder_reads")
}

/// An instance keeps its type arguments when a constructor argument is left
/// out, a method answers `this`, and a method is read as a value.
#[test]
fn a_generic_class_keeps_its_type_arguments() -> TestResult {
    verify_node_parity("generic_class_instances")
}

/// A record of `T` passed to a function that compares two values of `T`, and a
/// comparison with an optional `T`. Neither compiled.
///
/// Type preservation, on the same source: the record keeps its typed storage
/// where it is made.
#[test]
fn a_record_enters_a_function_that_erases_its_type() -> TestResult {
    let program = verified_program("erased_record_arguments", &[])?;
    let function = generated_fn(&program, "twins")?;
    ensure(
        function.contains("Pair<"),
        format!("the record stays a record:\n{function}"),
    )
}
