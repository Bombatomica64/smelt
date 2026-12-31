//! Classes held as values, and classes whose names or statics meet those of the
//! generated program.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour: a class may have the name of a parameter or a variable of the
/// generated program, or one that differs from another class's in its first
/// letter alone.
///
/// Type preservation: each stays a type of its own.
#[test]
fn a_class_is_named_in_small_letters() -> TestResult {
    let program = verified_program("classes_named_in_small_letters", &[])?;
    ensure(
        program.contains("struct F {") && !program.contains("struct f"),
        format!("the class `f` is not a type `F` in:\n{program}"),
    )
}

/// Behaviour: a static field that a block before it changes has its own value
/// once the class is made, and a static set by a constructor keeps what the
/// constructor sets.
///
/// Type preservation: the statics are typed cells.
#[test]
fn statics_are_set_in_source_order() -> TestResult {
    let program = verified_program("statics_in_source_order", &[])?;
    ensure(
        program.contains("static SMELT_GLOBAL_TALLY_COUNT_0: ::std::cell::Cell<f64>"),
        format!("`Tally.count` is not a cell of a number in:\n{program}"),
    )
}

/// Behaviour: a member named by a number or a text is read and written through
/// it, however the number is spelled.
///
/// Type preservation: `a[7]` is a field, not a search by its name.
#[test]
fn members_are_read_by_number() -> TestResult {
    let program = verified_program("members_read_by_number", &[])?;
    ensure(
        program.contains("a.0.borrow_mut().name = "),
        format!("`a[\"name\"]` is not written in place in:\n{program}"),
    )?;
    ensure(
        !program.contains("(a, \"7\")") && !program.contains("smelt_get_unknown_field(&a"),
        format!("a member of `a` is searched for by its name in:\n{program}"),
    )
}

/// Behaviour: `Object.keys`, `for...in`, `console.log` and `JSON.stringify` of an
/// object with members named by an index give those first, in number order.
#[test]
fn index_named_members_come_first() -> TestResult {
    verified_program("index_named_members_come_first", &[]).map(drop)
}
