//! An instance of a subclass in a slot of a class above its own.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: a subclass instance keeps the fields its base
/// lacks in a variable, a list, a dict, a tuple, a field, a result, an
/// optional, a union, a callback's argument, a yielded value and in what a base
/// method makes of `self`; at three levels; in its printed text; and as one
/// object behind every name bound to it.
///
/// Type preservation: every slot stays typed at the base class.
///
/// Planted defects (2026-12-23, each restored after): list items ignored;
/// returned values ignored.
#[test]
fn a_subclass_keeps_its_fields_in_a_base_slot() -> TestResult {
    let program = verified_program("subclass_in_a_base_slot")?;
    for expected in [
        "let mut items: SmeltList<ItemBase>",
        "let mut entries: SmeltRecord<String, EntryBase>",
    ] {
        ensure(
            program.contains(expected),
            format!("expected `{expected}` in the generated program:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against `CPython`: a conditional that makes one class or another
/// is the instance it made where a class above them is expected.
#[test]
fn a_union_of_classes_enters_a_base_slot() -> TestResult {
    verified_program("union_of_classes_in_a_base_slot")?;
    Ok(())
}

/// Behaviour, against `CPython`: an instance of a subclass that adds no field
/// names its own class through a slot of the class above, by
/// `type(x).__name__` in a function, in a list and in an inherited `__repr__`.
#[test]
fn a_subclass_keeps_its_name_in_a_base_slot() -> TestResult {
    verified_program("subclass_name_in_a_base_slot")?;
    Ok(())
}

/// Behaviour, against `CPython`: subclasses of a generic class, one at fixed
/// arguments (`Ints(Stack[int])`), one with a parameter more, and one with a
/// bound, print their own text in a slot of the class above and in an `object`
/// slot.
///
/// Rule: a method of the base asks for each subclass at the arguments the
/// base's own ones give it; a parameter that they leave open is not asked for
/// by type.
///
/// A method called at the base runs the override of such a subclass, too: of
/// one that bounds a parameter by more than the base (it did not compile), and
/// of one with a parameter that the base does not tell (`class
/// Held[T](Plain)`), which ran the method of the base.
#[test]
fn generic_subclasses_in_a_base_slot() -> TestResult {
    verified_program("generic_subclasses_in_a_base_slot")?;
    Ok(())
}

/// Behaviour, against `CPython`: what `super().method(..)` and `super().name`
/// return in a subclass that fixes the base's parameter is used at that type
/// (`super().top() * 10` in `Ints(Stack[int])` was refused).
///
/// Rule: a method reached through `super()` has the type it is written with at
/// the arguments the subclass gives its base.
#[test]
fn super_at_the_arguments_of_the_base() -> TestResult {
    verified_program("super_at_base_arguments").map(drop)
}
