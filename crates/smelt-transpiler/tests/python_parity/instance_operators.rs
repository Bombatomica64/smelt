//! `a + b`, `a -= b`, `a < b` and the other operators of two instances.
//!
//! Each is the calls Python makes, in its order. On main only `__add__` between two
//! values of one class did: `a - b` was no valid Rust, and a reflected or an in-place
//! method, a class below, and `NotImplemented` were not seen.

use super::class_methods_across_modules::verified_modules;
use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: every operator, reflected and not, in its own type;
/// `sum`, generic functions, dataclasses, enums, `dict` items and attributes.
///
/// Type preservation: a method keeps the types it declares, and an operator is a call
/// of it.
#[test]
fn each_operator_is_answered_by_a_method() -> TestResult {
    let program = verified_program("operators_of_instances")?;
    ensure(
        program.contains("fn __floordiv__(&self, k: SmeltPyInt) ->")
            && program.contains("fn __matmul__(&self, o: Vec_) -> SmeltPyInt"),
        "a method lost its types",
    )
}

/// Behaviour, against `CPython`: the operand asked first for each pair of classes in
/// a hierarchy, and an in-place method that changes, replaces or declines.
#[test]
fn the_operand_asked_first() -> TestResult {
    verified_program("operators_asked_in_order").map(drop)
}

/// Behaviour, against `CPython`: a method that answers `NotImplemented` hands over to
/// the other operand, or a `TypeError` with Python's message; the same in `sorted`,
/// for operands of no static type, and where the program asks for the answer itself.
///
/// Type preservation: such a method answers an `Option` of its type.
#[test]
fn a_method_that_declines() -> TestResult {
    let program = verified_program("operators_that_decline")?;
    ensure(
        program.contains("-> Option<Meters>") || program.contains("-> Result<Option<Meters>"),
        "the answer that may be `NotImplemented` lost its type",
    )
}

/// Behaviour, against `CPython`: an operator has the type of the overload its operand
/// fits, and a builtin container beside an instance asks that.
#[test]
fn operators_with_overloads() -> TestResult {
    verified_program("overloaded_operators").map(drop)
}

/// Behaviour, against `CPython`: a method under a second name, and the orders that
/// `@total_ordering` makes, which pass `NotImplemented` on.
#[test]
fn methods_the_class_does_not_write() -> TestResult {
    verified_program("methods_under_second_names").map(drop)
}

/// Behaviour, against `CPython`: the same between classes of two modules.
#[test]
fn operators_of_classes_of_two_modules() -> TestResult {
    verified_modules("operators_across_modules")
}

/// Behaviour, against `CPython`: `+` and `*` of a named tuple are those of its tuple,
/// unless a class writes its own.
#[test]
fn named_tuples_added() -> TestResult {
    verified_program("named_tuples_added").map(drop)
}

/// Behaviour, against `CPython`: a method that may answer `None` and `NotImplemented` tells
/// them apart, as `Money | None` and as `Any`.
#[test]
fn none_is_no_refusal() -> TestResult {
    verified_program("declined_beside_none").map(drop)
}
