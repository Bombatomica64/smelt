//! Class attributes stored through a class (`Square.side = 8.0`), also where a
//! subclass or an instance has a value of its own.

use crate::common::{TestResult, ensure, generated_fn, some_record_stores};
use crate::verified_program;

/// A read looks in the instance, then in its class and those above it, for the
/// value each of them has at that moment.
#[test]
fn a_class_attribute_is_looked_up_when_it_is_read() -> TestResult {
    let sources = verified_program("stored_class_attributes")?;
    ensure(
        some_record_stores(&sources, "side: Option<f64>,"),
        "an attribute only some instances store is not kept as an optional",
    )?;
    ensure(
        !sources.contains("made: "),
        "an attribute no instance stores has a field",
    )
}

/// The same reads from a base's constructor and methods, which do not know the
/// instance's own class.
#[test]
fn a_base_method_reads_the_class_attribute_of_the_instance() -> TestResult {
    verified_program("stored_class_attributes_in_methods").map(drop)
}

/// `v.limit = 0` with `v: C | D` stores on the instance `v` holds.
#[test]
fn an_attribute_is_stored_through_a_union_of_classes() -> TestResult {
    let program = verified_program("store_through_a_union")?;
    let body = generated_fn(&program, "raise_limit")?;
    ensure(
        body.matches("Small(10)").count() == 1,
        format!("the stored value is written once, not for each class:\n{body}"),
    )
}

/// The class variables of dataclasses and exceptions, and one that holds an
/// instance of its own class or None.
#[test]
fn class_attributes_of_dataclasses_and_exceptions_are_live() -> TestResult {
    verified_program("stored_class_attributes_of_dataclasses").map(drop)
}
