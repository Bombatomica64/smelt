//! Module functions compared by identity.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: `is` and `==` between a function and a value
/// holding it (a local, a parameter, a field, a call result, an optional), and
/// searches for one in a list and a tuple. One of the
/// two functions can raise and `Callable` does not say so, so each is held at
/// two callable types and stored through an adapter, which is still the same
/// function.
///
/// Type preservation, on the same source: a container keeps its callable type
/// and a searched parameter is that callable. The program carries the identity
/// links and no erased value.
///
/// Planted defects (2026-12-22, restored after): the demand scan not asking for
/// the identity registry (`checked in steps` answers `False`), and a searched
/// parameter left borrowed (the program does not compile).
#[test]
fn function_identity() -> TestResult {
    let program = verified_program("function_identity")?;
    ensure(
        program.contains(
            "steps: &SmeltList<::std::rc::Rc<dyn Fn(SmeltPyInt) -> SmeltPyInt>>, step: ::std::rc::Rc<dyn Fn(SmeltPyInt) -> SmeltPyInt>",
        ),
        format!("a list or a parameter lost its callable type:\n{program}"),
    )?;
    ensure(
        !program.contains("SmeltUnknown"),
        format!("the identity links brought the erased runtime in:\n{program}"),
    )
}

/// Behaviour, against `CPython`: the same two functions in `object` slots,
/// where the one that can raise went through a `Callable` that does not say so.
///
/// Planted defect (2026-12-26, restored after): a comparison of `object`
/// values that does not ask for the identity links (`steps[0] is steps[2]`
/// answers `False`).
#[test]
fn functions_in_object_slots() -> TestResult {
    verified_program("functions_in_object_slots")?;
    Ok(())
}

/// Behaviour, against `CPython`: the same two functions as the keys of a dict
/// and the items of a set, looked up directly and through a parameter.
///
/// Type preservation, on the same source: the dict is keyed by the callable,
/// and neither container brings the erased runtime in.
#[test]
fn function_identity_keys() -> TestResult {
    let program = verified_program("function_identity_keys")?;
    ensure(
        program
            .contains("names: SmeltJsMap<::std::rc::Rc<dyn Fn(SmeltPyInt) -> SmeltPyInt>, String>"),
        format!("the dict's key type is gone:\n{program}"),
    )?;
    ensure(
        !program.contains("SmeltUnknown"),
        format!("a function key brought the erased runtime in:\n{program}"),
    )
}

/// Behaviour, against `CPython`: a dict keyed by `float`, read, written,
/// searched, iterated and emptied; `0.0` and `-0.0` are one key.
///
/// Type preservation, on the same source: the keys stay `f64` and the program
/// does not carry the erased runtime.
#[test]
fn float_keys() -> TestResult {
    let program = verified_program("float_keys")?;
    ensure(
        program.contains("SmeltJsMap<f64, String>") && !program.contains("SmeltUnknown"),
        format!("a float key brought the erased runtime in:\n{program}"),
    )
}

/// Behaviour, against `CPython`: the same questions in a program whose
/// functions all have one callable type.
///
/// Layout, on the same source: no adapter can exist, so the pointer is the
/// identity and the program does not carry the erased runtime.
#[test]
fn function_identity_one_type() -> TestResult {
    let program = verified_program("function_identity_one_type")?;
    ensure(
        !program.contains("SmeltUnknown"),
        format!("a comparison brought the erased runtime in:\n{program}"),
    )
}

/// Behaviour, against `CPython`: a program with two callable types, one held
/// through an adapter, that only asks whether there is a function (`is None`,
/// `== None`) in a local, a parameter, a call result and a field.
///
/// Layout, on the same source: presence is not identity, so the program does
/// not carry the erased runtime.
///
/// Planted defect (2026-12-22, restored after): the demand scan asking for the
/// registry when *any* operand holds a function.
#[test]
fn function_presence() -> TestResult {
    let program = verified_program("function_presence")?;
    ensure(
        !program.contains("SmeltUnknown"),
        format!("a presence test brought the erased runtime in:\n{program}"),
    )
}
