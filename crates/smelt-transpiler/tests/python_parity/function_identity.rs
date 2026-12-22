//! Module functions compared by identity.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: `is` and `==` between a function and a value
/// holding it (a local, a parameter, a field, a call result, an optional), and
/// searches for one in a list, a tuple, a set and a dict's keys. One of the
/// two functions can raise and `Callable` does not say so, so each is held at
/// two callable types and stored through an adapter, which is still the same
/// function.
///
/// Type preservation, on the same source: a container keeps its callable type
/// and a searched parameter is that callable.
///
/// Planted defect (2026-12-22, restored after): the demand scan not asking for
/// the identity registry (`checked in steps` answers `False`).
#[test]
fn function_identity() -> TestResult {
    let program = verified_program("function_identity")?;
    for typed in [
        "steps: SmeltList<::std::rc::Rc<dyn Fn(SmeltPyInt) -> SmeltPyInt>>, step: ::std::rc::Rc<dyn Fn(SmeltPyInt) -> SmeltPyInt>",
        "names: SmeltJsMap<::std::rc::Rc<dyn Fn(SmeltPyInt) -> SmeltPyInt>, String>",
    ] {
        ensure(
            program.contains(typed),
            format!("missing `{typed}`:\n{program}"),
        )?;
    }
    Ok(())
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
