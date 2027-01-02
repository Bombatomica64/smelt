//! An object converting itself to a primitive: `ToPrimitive` through its own
//! `[Symbol.toPrimitive]`, `toString` and `valueOf`.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: a template, `String(x)`, `+`, `+=`, `join`, an
/// array's string, a computed key, `Number(x)`, unary `+`, `-` and `~`, arithmetic and `<`
/// each ask an object for its primitive under their own hint. The objects are
/// class instances (own and inherited members), interface values with and
/// without the member they inherit, object literals, erased values, and
/// optionals and arrays of them. Both operands are evaluated before either
/// converts, and an object with no primitive throws.
///
/// Most of these printed `[object Object]`, and `"" + x` never called `valueOf`.
///
/// Type preservation, on the same source: a declared member is called on the
/// typed value.
#[test]
fn object_to_primitive() -> TestResult {
    let program = verified_program("object_to_primitive", &[])?;
    ensure(
        program.contains(".value_of()") && program.contains(".to_string("),
        format!("a declared member is no longer called on its typed value:\n{program}"),
    )
}

/// The runtime's own-member conversion is written only into a program that
/// declares such a member.
#[test]
fn a_program_without_converting_members_carries_no_conversion() -> TestResult {
    let program = verified_program("object_without_primitive", &[])?;
    ensure(
        !program.contains("smelt_object_to_primitive"),
        "a program whose objects never convert themselves carries the conversion",
    )
}

/// Behaviour, against Node: `${o.p!}`, `String(o.p!)` and `[o.p!].join()` call
/// the object's own `toString`, and give the word for an absent one. The
/// compiler did not end on such a program.
///
/// Type preservation, on the same source: the property keeps its class.
#[test]
fn asserted_objects_as_text() -> TestResult {
    let program = verified_program("asserted_objects_as_text", &[])?;
    ensure(
        program.contains("label: Option<Label>"),
        format!("the property lost its class:\n{program}"),
    )
}

/// Rule: a conversion whose method throws is caught by the `try` it is written in, in a
/// template, a concatenation, a `join`, `String` and `Number`, of an object without a
/// static type and of one that may be of several.
#[test]
fn a_conversion_that_throws_is_caught_where_it_is_written() -> TestResult {
    verified_program("conversions_that_throw", &[]).map(drop)
}
