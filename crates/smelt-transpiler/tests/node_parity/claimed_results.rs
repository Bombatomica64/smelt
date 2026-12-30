//! Calls of a generic function whose result the checker types as a primitive, over a
//! value the function did not check (`docs/null-and-undefined.md`).
//!
//! Planted defects (2026-12-29, each restored after): a use that takes any value reads
//! the claimed type (`Slot::Any` answers no in `wide_reads`), seen by all six programs;
//! a use that needs the value takes the default instead of throwing, seen by all but
//! `claimed_item_types`.
//!
//! And on 2026-12-30: a resolved promise taken for a use that makes a number, seen by
//! `claimed_values_kept`; an erased value converted to the type of the items before it is
//! looked for, seen by `claimed_lookups` and `lookups_of_an_erased_value`; a variable that
//! also holds an existing list taken for a literal, seen by `claims_in_literals`.

use crate::common::{TestResult, ensure};
use crate::{generated_fn, verified_program, verify_decided_difference};

/// Rule: a use that takes any value reads what the call answered.
///
/// Behaviour, against Node: `??`, `||`, a test, `typeof`, `===`, printing, a template,
/// JSON and a place typed `T | undefined` see the `undefined` of a missing key; a use
/// that needs the value throws a `TypeError`.
///
/// Type preservation, on the same source: the function answers a `number` as one.
#[test]
fn claimed_missing_values() -> TestResult {
    let program = verified_program("claimed_missing_values", &[])?;
    ensure(
        program.contains("SmeltUnknown::Number(smelt_value) => *smelt_value"),
        "a use that needs the number does not read one",
    )
}

/// The same through `T extends any[] ? T[number] : T`, a method of a generic class and
/// an assertion that is not true.
#[test]
fn claimed_item_types() -> TestResult {
    verified_program("claimed_item_types", &[]).map(drop)
}

/// The same through each link of a `?.` chain, and in a `let` written again.
#[test]
fn claimed_chains() -> TestResult {
    verified_program("claimed_chains", &[]).map(drop)
}

/// The same in a callback that answers a boolean, a value read twice of which only the
/// second read needs a number, a `let` without a type assigned in a branch, and a method.
#[test]
fn claimed_tests() -> TestResult {
    verified_program("claimed_tests", &[]).map(drop)
}

/// Rule: an operation that converts to a number converts a claimed one; a `+` between
/// numbers converts an absence and a boolean, and throws for a text.
///
/// Behaviour, against Node: operators, `Math`, `++` and the arguments of built-in
/// methods; a number method called on a missing number throws.
///
/// Type preservation, on the same source: the converted value is an `f64`.
#[test]
fn claimed_numbers() -> TestResult {
    let program = verified_program("claimed_numbers", &[])?;
    ensure(
        program.contains("SmeltUnknown::Undefined => f64::NAN"),
        "an operand of `+` is not converted where it is read",
    )
}

/// Rule: a missing value throws where it is handed on to a place that requires one, and
/// the error names it. A place with room for it takes it.
///
/// Node hands `undefined` on: `[get(user, "name")].length` is 1 there.
#[test]
fn claimed_values_handed_on() -> TestResult {
    verify_decided_difference("claimed_values_handed_on")
}

/// Rule: an operation that only compares takes a missing value as it is. It is found in
/// no list, set or map whose items or keys have no room for it: not as the `NaN` of
/// `[NaN]`, the `""` of `[""]` or the `false` of `[false]`.
///
/// The same for a value of type `any`, on one program each.
#[test]
fn claimed_lookups() -> TestResult {
    verified_program("claimed_lookups", &[]).map(drop)?;
    verified_program("lookups_of_an_erased_value", &[]).map(drop)
}

/// Rule: a position, a count or a size that is missing converts as JavaScript converts
/// it, an item stored in a typed array too, and the text of a missing key names no
/// property.
#[test]
fn claimed_operands() -> TestResult {
    verified_program("claimed_operands", &[]).map(drop)
}

/// Rule: an operation that keeps its operand (`Held`) needs it at its type, so a
/// missing one throws there instead of being kept as `NaN`.
///
/// Node keeps the `undefined`.
#[test]
fn claimed_values_kept() -> TestResult {
    verify_decided_difference("claimed_values_kept")
}

/// Rule: a list or an object written around such a value holds what the call answered,
/// where each use of the literal takes any value; a write into it is no use. Where an
/// entry is read as the type claimed, the claim is checked.
///
/// Type preservation: a variable that may hold a typed list instead keeps its type.
#[test]
fn claims_in_literals() -> TestResult {
    let program = verified_program("claims_in_literals", &[])?;
    ensure(
        program.contains("smelt_refuse_claim(\"number\""),
        "an entry read as a number is not checked",
    )?;
    let seen = generated_fn(&program, "seen")?;
    ensure(
        seen.contains("xs: SmeltList<f64>"),
        format!("a list of numbers is converted in:\n{seen}"),
    )
}

/// Rule: a module `const` without an annotation holds what the call answered, as a
/// local does.
///
/// Type preservation: where the call turns out to answer the type, so does the slot.
#[test]
fn claimed_module_constants() -> TestResult {
    let program = verified_program("claimed_module_constants", &[])?;
    ensure(
        program.contains("SMELT_GLOBAL_RIGHT_4: ::std::cell::RefCell<JsString>"),
        "a call that answers a string is held without a type",
    )
}

/// Rule: an answer read at its claimed type, and nowhere else, is read where the call is
/// written: no temporary holds it, and a text is taken, not copied.
///
/// Behaviour, against Node: one call each, in the order of the source; in a loop, a
/// branch, a callback and a `try`; a missing one throws before what follows runs.
#[test]
fn claimed_answers_in_place() -> TestResult {
    let program = verified_program("claimed_answers_in_place", &[])?;
    let upper = crate::generated_fn(&program, "upper")?;
    ensure(
        upper.contains("match get(") && !upper.contains(": SmeltUnknown ="),
        format!("the answer is held before it is read in:\n{upper}"),
    )
}

/// Rule: `get<T>(key: string): T` was given nothing of type `T`, so what its caller names
/// is a claim too: of a function, a method, a static method and an arrow, handed on by
/// another function, awaited, `T | undefined`, in a list or a property, and in a variable
/// or a module `const`, annotated or not.
///
/// Behaviour, against Node: a missing value is `undefined` and a text called a `number` is
/// that text, wherever any value will do.
///
/// Type preservation: a use that needs the text takes one out, and an object is still of
/// the type its caller names.
///
/// Planted defects (2026-12-30, each restored after): the call states the type its caller
/// names (`state_claims` does nothing), seen by all but `claimed_objects_by_the_caller`; a
/// promise of a claim taken for the claim (`answered` in `call_generics.rs`), seen by
/// `claimed_by_the_caller_and_awaited`.
#[test]
fn claimed_by_the_caller() -> TestResult {
    for name in [
        "claimed_by_the_caller_of_a_method",
        "claimed_by_the_caller_of_the_caller",
        "claimed_by_the_caller_and_awaited",
        "claimed_by_the_caller_or_absent",
        "claimed_by_the_caller_in_a_list",
        "claimed_by_the_caller_at_a_slot",
    ] {
        verified_program(name, &[])?;
    }
    let program = verified_program("claimed_by_the_caller", &[])?;
    ensure(
        program.contains("SmeltUnknown::String(smelt_value) => smelt_value"),
        "a use that needs the text does not take one",
    )?;
    let objects = verified_program("claimed_objects_by_the_caller", &[])?;
    ensure(
        objects.contains("p: Point"),
        format!("the object lost its type in:\n{objects}"),
    )
}
