//! An instance of a subclass in a slot of a class above its own.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: a subclass instance keeps the fields its base lacks
/// in a variable, an array (literal, `push`, `unshift`, an index store, a
/// spread, `concat`), a `Map`, a record, a `Set`, a field, an object literal, a
/// result, a closure's result, a callback's argument, a `??`, a union, a type
/// argument, and in what a base method makes of `this`; printed, in
/// `JSON.stringify` and `Object.keys`; and as one object behind every name.
///
/// Type preservation: every slot stays typed at the base class.
///
/// Planted defects (2026-12-23, each restored after): array items ignored;
/// returned values ignored.
#[test]
fn a_subclass_keeps_its_fields_in_a_base_slot() -> TestResult {
    let program = verified_program("subclass_in_a_base_slot", &[])?;
    for expected in [
        "SmeltList<ItemBase>",
        "SmeltJsMap<JsString, EntryBase>",
        "-> MadeBase {",
    ] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: `this` handed on by a base method (returned, put in
/// an array it makes or is given, passed to a function) is the subclass's
/// instance, also where the subclass adds no field; and a subclass of `Error`
/// keeps its own fields in an `Error` slot.
#[test]
fn a_base_method_hands_on_the_subclass_instance() -> TestResult {
    verified_program("subclass_receiver_in_a_base_slot", &[])?;
    Ok(())
}

/// Behaviour, against Node: a conditional that makes one class or another,
/// pushed, returned, assigned and passed where a class above them is expected,
/// is the instance it made; the slot may also be optional or a union.
///
/// Type preservation: the union converts arm by arm, never through the erased
/// carrier.
///
/// Planted defect (2026-12-23, restored after): the subclass arms throw the
/// excluded arm's `TypeError`, as they did before.
#[test]
fn a_union_of_classes_enters_a_base_slot() -> TestResult {
    let program = verified_program("union_of_classes_in_a_base_slot", &[])?;
    ensure(
        !program.contains("smelt_throw_union_arm(\"A\""),
        format!("no arm of the union is excluded at `A`:\n{program}"),
    )
}
