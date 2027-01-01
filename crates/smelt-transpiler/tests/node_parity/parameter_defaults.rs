//! Default values of parameters.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: the default of an `any`, `unknown` or generic
/// parameter, empty or not, for a missing argument, `undefined` and `null`, in
/// functions, arrows, methods and functions held in a list.
#[test]
fn erased_parameter_defaults() -> TestResult {
    verified_program("erased_parameter_defaults", &[]).map(drop)
}

/// Behaviour, against Node: an empty string, list, object, `Map` or `Set` as the
/// default of a union or nullable parameter, and an empty `Map` stored at one.
#[test]
fn union_parameter_defaults() -> TestResult {
    verified_program("union_parameter_defaults", &[]).map(drop)
}

/// Behaviour, against Node: the default of a parameter whose object type is held
/// erased, in every form of function, for a missing argument and `undefined`,
/// evaluated once per call that needs it.
///
/// Type preservation, on the same source: such a value already holds
/// `undefined`, so the parameter gains no `Option` and no second binding.
#[test]
fn erased_object_defaults() -> TestResult {
    let program = verified_program("erased_object_defaults", &[])?;
    let reassigned = generated_fn(&program, "reassigned")?;
    ensure(
        reassigned.contains("mut o: SmeltUnknown") && !reassigned.contains("Option<"),
        format!("an erased parameter is wrapped for its default:\n{reassigned}"),
    )
}

/// Behaviour, against Node: the default of a `T` is taken for a missing argument
/// and for `undefined`, also one a variable holds, and never for `null`.
#[test]
fn defaults_of_a_type_parameter() -> TestResult {
    verified_program("defaults_of_a_type_parameter", &[]).map(drop)
}

/// Behaviour: the default of a parameter, and those in its pattern, read the variables
/// of the function around when the call starts, in every form of a function.
#[test]
fn a_default_reads_the_variables_around() -> TestResult {
    verified_program("defaults_that_read_outer_variables", &[]).map(drop)
}

/// Behaviour: a default that reads a variable of the function around, beside names of
/// its own (`(late = (x: number) => n)`), and a function's defaults inside another function.
///
/// Type preservation, on the same source: such a parameter has the type TypeScript gives it.
#[test]
fn a_default_is_typed_by_the_variables_around() -> TestResult {
    let program = verified_program("defaults_typed_by_outer_variables", &[])?;
    let late = "Option<::std::rc::Rc<dyn Fn(f64) -> JsString>>";
    let direct = generated_fn(&program, "direct")?;
    ensure(
        direct.matches(late).count() == 3,
        format!("a default is not typed by the variable around:\n{direct}"),
    )?;
    let own = generated_fn(&program, "own")?;
    ensure(
        own.matches("k_1: SmeltList<JsString>").count() == 2,
        format!("a list made by a default is not one of text:\n{own}"),
    )
}
