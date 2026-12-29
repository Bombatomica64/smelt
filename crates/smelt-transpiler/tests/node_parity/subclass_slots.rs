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

/// Behaviour, against Node: an instance of a subclass that adds no field prints
/// its own class's name through a slot of the class above: by itself, inside an
/// array, an object, a `Map` and a generic class, through a type parameter and
/// an `unknown`.
///
/// Type preservation: the slots stay typed at the base class, by value.
///
/// Planted defect (2026-12-23, restored after): what is printed ignored.
#[test]
fn a_subclass_prints_its_name_in_a_base_slot() -> TestResult {
    let program = verified_program("subclass_name_in_a_base_slot", &[])?;
    ensure(
        program.contains("SmeltList<Animal>"),
        format!("expected a list typed at the base class:\n{program}"),
    )
}

/// Behaviour, against Node: `constructor` of such an instance is its own class,
/// read for its name and compared. Nothing is printed here, so this is the only
/// operation that asks.
///
/// Planted defect (2026-12-23, restored after): `constructor` reads ignored.
#[test]
fn a_subclass_keeps_its_constructor_in_a_base_slot() -> TestResult {
    verified_program("subclass_constructor_in_a_base_slot", &[])?;
    Ok(())
}

/// Behaviour, against Node: the fields a stored subclass adds print with the
/// class of the instances they hold; also when the subclass reaches the slot in
/// two steps, and when the slot is an interface its class conforms to.
///
/// Planted defect (2026-12-23, restored after): the stored classes' fields
/// ignored.
#[test]
fn a_stored_subclass_prints_the_names_in_its_fields() -> TestResult {
    verified_program("subclass_field_in_a_base_slot", &[])?;
    Ok(())
}

/// Behaviour, against Node: what an overridden method throws reaches the
/// `catch` around the call, with its class and its identity. The call goes
/// through a slot whose type does not throw, which answered a default instead.
#[test]
fn overridden_methods_throw_to_the_catch() -> TestResult {
    verified_program("overridden_methods_throw_to_the_catch", &[]).map(drop)
}

/// A field or an abstract method that a subclass declares again at a narrower type is the
/// base's property: a write through either class is seen by both, at every depth, in a
/// generic base, and by an overridden method.
#[test]
fn redeclared_members() -> TestResult {
    verified_program("redeclared_members", &[]).map(drop)
}

/// Behaviour, against Node: a method only the subclass has is found on its
/// instance by code that reads the value without a type, whichever slot of the
/// base class the instance went through; and it runs on that instance.
///
/// Type preservation: the slots stay typed at the base class, and a hierarchy
/// no such code reads stays by value.
///
/// Planted defect (2026-12-27, restored after): the methods of the subclass
/// ignored.
#[test]
fn a_subclass_keeps_its_methods_in_a_base_slot() -> TestResult {
    let program = verified_program("subclass_method_in_a_base_slot", &[])?;
    for expected in ["SmeltList<Item>", "struct ItemInner", "struct Marked {"] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    Ok(())
}
