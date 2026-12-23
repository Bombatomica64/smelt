//! Object types written in place (`{ length: number }`) and the literals that
//! give them.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: a value passed or stored at an object type written
/// in place is the object itself, whatever class or interface made it, so a
/// write through either name shows through the other.
///
/// Type preservation, on the same source: such a type is a struct with its
/// fields, not a map from names to values.
#[test]
fn inline_object_types() -> TestResult {
    let program = verified_program("inline_object_types", &[])?;
    let both = generated_fn(&program, "both")?;
    ensure(
        both.contains(".a") && both.contains(".b") && !both.contains(".get("),
        format!("the members are read as fields:\n{both}"),
    )
}

/// Behaviour, against Node: `for..in`, `Object.keys`, spread, `in` and `delete`
/// see the properties an object of an inline type has.
#[test]
fn inline_object_enumeration() -> TestResult {
    verified_program("inline_object_enumeration", &[]).map(drop)
}

/// Behaviour, against Node: a literal given to a union of object types is the
/// arm that declares its properties.
#[test]
fn union_literal_arms() -> TestResult {
    verified_program("union_literal_arms", &[]).map(drop)
}

/// Behaviour, against Node: a literal asserted to a type it does not satisfy
/// yet (`{} as Options`) holds what it was given, and is filled in place.
#[test]
fn incomplete_literals() -> TestResult {
    verified_program("incomplete_literals", &[]).map(drop)
}

/// Behaviour, against Node: a class stored in a slot of an object type (a list
/// item, a field, a return value, a default) is the class, not a copy of its
/// statics.
///
/// Type preservation, on the same source: the slot holds the object type.
#[test]
fn class_value_slots() -> TestResult {
    let program = verified_program("class_value_slots", &[])?;
    let bump = generated_fn(&program, "bump")?;
    ensure(
        bump.starts_with("mut v: V)") && !bump.contains("SmeltUnknown"),
        format!("the class is read at the declared type:\n{bump}"),
    )
}
