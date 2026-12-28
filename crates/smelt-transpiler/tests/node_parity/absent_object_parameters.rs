//! `null` and `undefined` that an unchecked value brings to a parameter typed as
//! an object.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: the body runs until its first use of the parameter
/// as an object, which throws what Node throws. The value arrives directly,
/// through a chain of functions, through a class hierarchy and from a module
/// that imports only the type; it is tested, defaulted, destructured, operated
/// on, stored, captured and caught.
///
/// Type preservation, on the same source: the parameter keeps its struct, in an
/// option per absence that arrives, and past its first use the body reads the struct. A
/// parameter no unchecked value reaches keeps the bare struct.
#[test]
fn absent_object_parameters() -> TestResult {
    let program = verified_program("absent_object_parameters", &["caller.ts", "types.ts"])?;
    let twice = generated_fn(&program, "twice")?;
    ensure(
        twice.contains("p: Option<Option<Part>>") && !twice.contains("SmeltUnknown"),
        format!("the parameter does not keep its struct:\n{twice}"),
    )?;
    ensure(
        twice.matches("smelt_throw_absent").count() == 2,
        format!("the parameter is checked at more than its first use:\n{twice}"),
    )?;
    for name in ["only_null", "only_undefined"] {
        let one = generated_fn(&program, name)?;
        ensure(
            one.contains("p: Option<Part>"),
            format!("a parameter given one absence holds more than one:\n{one}"),
        )?;
    }
    let checked = generated_fn(&program, "only_checked")?;
    ensure(
        checked.contains("p: &Part"),
        format!("a parameter only checked values reach is optional:\n{checked}"),
    )
}

/// Behaviour, against Node: a write into an absent parameter throws after its
/// key and its value have run, `+=` before, and the object written is the one
/// the parameter held first, also when the value replaces the parameter.
#[test]
fn absent_object_writes() -> TestResult {
    verified_program("absent_object_writes", &[])?;
    Ok(())
}

/// Behaviour, against Node: the same for a parameter typed as a union with an
/// object among its arms. `typeof`, `instanceof`, `Array.isArray`, truthiness
/// and `===` answer for the absent value; a read of the member that tells the
/// arms apart, and `in`, throw.
///
/// Type preservation, on the same source: the parameter keeps its union, in an
/// option per absence that arrives, and stays bare where none does.
#[test]
fn absent_union_parameters() -> TestResult {
    let program = verified_program("absent_union_parameters", &["surface.ts", "shapes.ts"])?;
    for (name, layers) in [
        ("part", "p: Option<Option<SmeltUnion"),
        ("measure", "p: Option<Option<SmeltUnion"),
        ("only_null", "p: Option<SmeltUnion"),
        ("only_checked", "p: &SmeltUnion"),
    ] {
        let function = generated_fn(&program, name)?;
        ensure(
            function.contains(layers) && !function.contains("SmeltUnknown"),
            format!("`{name}` does not take `{layers}`:\n{function}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: an asserted value reaches an instance, overridden,
/// static, private and `super` method, and a function held in a field, as it
/// reaches a function: a `null` in it throws at its first use there.
#[test]
fn absent_asserted_method_arguments() -> TestResult {
    verified_program("absent_asserted_method_arguments", &[])?;
    Ok(())
}
