//! `size` and `length` read off a value of a bounded type parameter.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: when the constraint is a union of objects, the
/// member is the object's own property, in a read, a write and a destructuring;
/// when it is a union of collections, it is the element count.
///
/// Type preservation: a parameter bounded by collections still counts without
/// a property read.
#[test]
fn a_union_of_objects_answers_its_property() -> TestResult {
    let generated = verified_program("bounded_member_read", &[])?;
    let counted = generated
        .split("pub(crate) fn entries(")
        .nth(1)
        .and_then(|rest| rest.split("\n}").next());
    ensure(
        counted.is_some_and(|body| !body.contains("smelt_get_unknown_field")),
        format!("the size of a collection became a property read:\n{generated}"),
    )
}

/// Behaviour, against Node: under a constraint that mixes collections and
/// objects, each value answers its own count or property.
#[test]
fn a_mixed_constraint_answers_by_value() -> TestResult {
    verified_program("bounded_member_read_mixed", &[]).map(drop)
}
