//! `size` and `length` that are properties, not counts: read off a value of a
//! bounded type parameter, and by a class off itself.

use crate::common::{TestResult, ensure};
use crate::{verified_program, verify_node_parity};

/// Behaviour, against Node: when the constraint is a union of objects, the
/// member is the object's own property, in a read, a write and a destructuring;
/// when it is a union of collections, it is the element count.
///
/// Type preservation: a parameter bounded by collections still counts
/// elements.
#[test]
fn a_union_of_objects_answers_its_property() -> TestResult {
    let generated = verified_program("bounded_member_read", &[])?;
    let counted = generated
        .split("pub(crate) fn entries(")
        .nth(1)
        .and_then(|rest| rest.split("\n}").next());
    ensure(
        counted.is_some_and(|body| body.contains("smelt_length_receiver")),
        format!("the size of a collection became a property read:\n{generated}"),
    )
}

/// Behaviour, against Node: under a constraint that mixes collections and
/// objects, each value answers its own count or property.
#[test]
fn a_mixed_constraint_answers_by_value() -> TestResult {
    verified_program("bounded_member_read_mixed", &[]).map(drop)
}

/// Behaviour, against Node: a class body reads and writes its own `length`, in a
/// class at the top, one declared further down, a local one and a generic one.
///
/// Type preservation: the property is a field of the struct.
#[test]
fn a_class_reads_its_own_length() -> TestResult {
    let generated = verified_program("own_length_member", &[])?;
    ensure(
        generated.contains("length: f64,") && !generated.contains("length: SmeltUnknown"),
        format!("the property is not a typed field:\n{generated}"),
    )
}

/// A method that takes a callback, called through a bound: kept, replayed,
/// overridden, and throwing inside a `try` of the generic function.
#[test]
fn a_bounded_method_takes_a_callback() -> TestResult {
    verify_node_parity("bounded_callback_members")
}

/// Function expressions and object methods with type parameters of their own,
/// and a method of a bound that throws inside a `try` of a function that
/// cannot throw itself.
#[test]
fn functions_in_values_keep_their_type_parameters() -> TestResult {
    verify_node_parity("function_type_parameters")
}

/// `this.c.food` and `this.c.purr()` of a `T extends Cat` in a class over `T`, and an abstract
/// method inherited through two generic bases.
#[test]
fn bounded_members_in_classes() -> TestResult {
    verified_program("bounded_members_in_classes", &[]).map(drop)
}
