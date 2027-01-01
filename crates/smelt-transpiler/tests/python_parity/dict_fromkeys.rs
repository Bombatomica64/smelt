//! `dict.fromkeys`, and containers of `None` that are given values later.

use crate::common::{TestResult, ensure};
use crate::python_parity::class_methods_across_modules::verified_modules_sources;
use crate::verified_program;

/// Behaviour, against `CPython`: the keys are read once, before the value, and
/// every key holds the same value, so a list given for all is shared. A name or
/// an attribute first given only `None`s holds what the program stores in it
/// later too, whether a display, a comprehension or `fromkeys` made it.
///
/// On the same source: those types come from what is stored, not from `Any`.
#[test]
fn dict_fromkeys() -> TestResult {
    let program = verified_program("dict_fromkeys")?;
    for field in [
        "last: SmeltRecord<String, Option<SmeltPyInt>>",
        "seen: SmeltRecord<String, Option<String>>",
    ] {
        ensure(
            program.contains(field),
            format!("the class has no field `{field}`"),
        )?;
    }
    Ok(())
}

/// Behaviour, against `CPython`: a container of `None`s takes a value of no
/// known type and one of a known type in either order, by every statement that
/// stores in it.
#[test]
fn later_stores_in_any_order() -> TestResult {
    verified_program("later_stores_in_any_order").map(drop)
}

/// Behaviour, against `CPython`: an attribute given only `None`s holds what a
/// class below its own stores in it, a function that is given the instance, a
/// name for the container, and another module.
///
/// On the same source: an attribute of the same name in another class keeps the
/// type of its own stores.
#[test]
fn attributes_filled_anywhere() -> TestResult {
    let program = verified_modules_sources("attributes_filled_anywhere")?;
    ensure(
        program.contains("last: SmeltRecord<String, Option<f64>>"),
        "the stores of one class are counted for another",
    )
}

/// Behaviour, against `CPython`: what fits a container of several types, or of
/// one and `None`, is stored under a key, an instance told apart by a test too.
#[test]
fn stores_beside_none() -> TestResult {
    verified_program("stores_beside_none").map(drop)
}
