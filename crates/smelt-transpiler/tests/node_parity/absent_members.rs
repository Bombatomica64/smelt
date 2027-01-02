//! Values the source asserts to be present (`x!`, `x as T`) and that are not.

use crate::common::{TestResult, ensure};
use crate::{verified_program, verify_decided_difference};

/// Behaviour, against Node: an absent value behind an assertion throws a
/// `TypeError` where it is used as an object, naming `null` or `undefined` and
/// the member: fields, methods, calls, indexes, spreads, iteration, nested
/// assertions, and a local, a parameter or a pattern the assertion is bound to.
#[test]
fn asserted_absent_member() -> TestResult {
    verified_program("asserted_absent_member", &[]).map(drop)
}

/// Behaviour, against Node: an assertion throws nothing by itself. Tests of the
/// asserted value (`if`, `&&`, `??`, `===`, `typeof`) see the absence, and a use
/// as an object throws, through fields, lists, maps, generics and `async` code.
///
/// Type preservation, on the same source: where a test already proved the value
/// present, the assertion adds no check.
#[test]
fn asserted_absent_uses() -> TestResult {
    let program = verified_program("asserted_absent_uses", &[])?;
    let proven = program
        .split_once("fn proven(")
        .and_then(|(_, rest)| rest.split_once("\n}"))
        .map_or("", |(body, _)| body);
    ensure(
        proven.contains("name") && !proven.contains("smelt_throw_absent"),
        format!("a proven value is checked again:\n{proven}"),
    )
}

/// Behaviour, against Node: `x!.a = f()` and `x![k()] = f()` run `k` and `f`
/// before they find `x` absent, write to the object `x` was before `f` replaced
/// it, and do not undo that replacement.
#[test]
fn asserted_absent_write() -> TestResult {
    verified_program("asserted_absent_write", &[]).map(drop)
}

/// Behaviour, against Node: an assertion changes the static type and never the
/// value. An element, a `Map` entry, a record's key and the answers of `find`
/// and `pop` are `undefined` where they are missing, so a test, a comparison and
/// a function that tests its parameter see that, `let p!: P` is absent until it
/// is assigned, and the first use as an object throws Node's `TypeError`. The
/// calls and getters in a condition whose outcome is known still run.
///
/// Type preservation, on the same source: an element used at once is one read
/// that throws, with no `Option`; a tested one is an `Option<P>`. Neither erases
/// anything.
#[test]
fn asserted_reads_keep_absence() -> TestResult {
    let program = verified_program("asserted_reads_keep_absence", &[])?;
    let body = |name: &str| {
        program
            .split_once(&format!("fn {name}("))
            .and_then(|(_, rest)| rest.split_once("\n}"))
            .map_or("", |(body, _)| body)
    };
    let at_once = body("initials");
    ensure(
        at_once.matches("smelt_throw_absent").count() == 1
            && !at_once.contains("Option<")
            && !at_once.contains("SmeltUnknown"),
        format!("an element used at once is not one checked read:\n{at_once}"),
    )?;
    let tested = body("described");
    ensure(
        tested.contains("Option<P>") && !tested.contains("SmeltUnknown"),
        format!("a tested element is not an `Option<P>`:\n{tested}"),
    )?;
    let either = body("either");
    ensure(
        either.matches("smelt_throw_absent").count() == 1 && either.contains(".or("),
        format!("the second key is not read as the default of the first:\n{either}"),
    )?;
    let defaulted = body("defaulted");
    ensure(
        !defaulted.contains("Option<"),
        format!("an element with a default is held as an `Option`:\n{defaulted}"),
    )?;
    let several = body("several");
    ensure(
        several.contains("len()") && !several.contains("Option<"),
        format!("a test of a place reads the element:\n{several}"),
    )
}

/// Behaviour, against Node: `const view = x as T` is `x`, so a member it lacks is
/// missing also in an arrow, a nested arrow, a function expression and a
/// function declaration that capture the view, and for a view that is a
/// parameter. A member read of an asserted `null` throws Node's `TypeError`.
#[test]
fn captured_assertion_views() -> TestResult {
    verified_program("captured_assertion_views", &[]).map(drop)
}

/// Behaviour, against Node: reading a property that has a getter runs it, also as
/// a statement, in a test whose outcome the type fixes and under `typeof`.
#[test]
fn getter_values_not_needed() -> TestResult {
    verified_program("getter_values_not_needed", &[]).map(drop)
}

/// Behaviour, against Node: two reads that may find nothing are `===` when they
/// give the same object or are both absent. Two equal records are not the same.
#[test]
fn same_object_of_two_reads() -> TestResult {
    verified_program("same_object_of_two_reads", &[]).map(drop)
}

/// Behaviour, against Node: a function that asks whether its parameter is there
/// (`typeof x === "undefined"`, `!x`, `x ? a : b`, `x && y`, `x ||= y`, a default)
/// is given the missing element it asks about.
#[test]
fn absence_asked_of_parameters() -> TestResult {
    verified_program("absence_asked_of_parameters", &[]).map(drop)
}

/// Behaviour, against Node: a value of a type parameter asked whether it is
/// `null` or `undefined`. Shape: it answers where it is, with no erased copy.
#[test]
fn absence_asked_of_a_type_argument() -> TestResult {
    let program = verified_program("absence_asked_of_a_type_argument", &[])?;
    ensure(
        program.contains("value.smelt_is_nullish()")
            && program.contains("::is_null(&value)")
            && !program.contains("::erase(value"),
        format!("an absence test copies the value it asks:\n{program}"),
    )
}

/// Behaviour, against Node: a record built from a function is that function also
/// where a read of it, or of the function, may find nothing.
#[test]
fn function_records_that_may_be_absent() -> TestResult {
    verified_program("function_records_that_may_be_absent", &[]).map(drop)
}

/// `m.get(k)!`, `xs.find(..)!` and `xs[i]!` used where an absent value has an
/// answer (`typeof`, `===`, a condition, printing, text, arithmetic) give
/// Node's, and throw nothing. Type preservation: the asserted value stays the
/// `Option` it is there.
#[test]
fn asserted_values_where_read() -> TestResult {
    let program = verified_program("asserted_values_where_read", &[])?;
    ensure(
        // The two `||` rows unwrap the arm their test chose; nothing else does.
        program.matches("absent after narrowing").count() == 2,
        format!("an asserted value is unwrapped where it is only read:\n{program}"),
    )
}

/// A list that gets shorter after a test found the item has none at the next
/// read: `typeof d[1]`, `d[1] === undefined` and `d[1] ? a : b` ask again. Type
/// preservation: the elements stay the union the source declares.
#[test]
fn list_shorter_after_a_test() -> TestResult {
    let program = verified_program("list_shorter_after_a_test", &[])?;
    ensure(
        program.contains("fn type_of(d: &SmeltList<SmeltUnion"),
        format!("the list lost its element type:\n{program}"),
    )
}

/// An absent value handed on where a present one is required throws a
/// `TypeError` there, for every source of one and every place that takes it.
/// Node goes on with `undefined`; the lines that differ are those throws.
#[test]
fn absent_hand_over() -> TestResult {
    verify_decided_difference("absent_hand_over")
}

/// A field of an object literal takes a value as an argument does: one that is there
/// goes in, in the order it is written, and an absent one throws before the next field.
/// Node stores `undefined` there and goes on.
#[test]
fn literal_fields_take_present_values() -> TestResult {
    verified_program("literal_fields_present", &[])?;
    verify_decided_difference("literal_fields_absent")
}

/// `typeof` of an optional class instance, shape, function, enum or date is
/// answered from its presence, without an erased copy.
#[test]
fn typeof_optional_values() -> TestResult {
    let program = verified_program("typeof_optional_values", &[])?;
    let (_, written) = program
        .split_once("@smelt:prelude-end")
        .ok_or_else(|| std::io::Error::other("the program has no prelude mark"))?;
    ensure(
        !written.contains("smelt_typeof("),
        format!("a `typeof` of a typed optional is taken of an erased copy:\n{written}"),
    )
}
