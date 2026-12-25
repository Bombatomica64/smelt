//! Values of an interface that declares a call signature.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: a function is a value of `interface Call { (x:
/// number): number; readonly name: string }` as it stands. It keeps its name,
/// length and identity (`c === f`), is called, mapped over, held in a field and
/// taken back as a function, and an interface with a member of its own stays an
/// object. `const c: Call = f` used to be an object with neither.
///
/// Type preservation, on the same source: a `Call` parameter is the function
/// type itself, and so is a member of that type.
#[test]
fn callable_interface_values() -> TestResult {
    let program = verified_program("callable_interface_values", &[])?;
    let used = generated_fn(&program, "use_")?;
    ensure(
        used.contains("dyn Fn(f64) -> f64") && !used.contains("SmeltUnknown"),
        format!("`use` does not take a function:\n{used}"),
    )?;
    ensure(
        program.contains("held = SmeltRecord") && !program.contains("= Call {"),
        "a function is held in a record of `Call`",
    )
}

/// Behaviour, against Node: a callable object that aliases share is called,
/// bound, applied, mapped over, handed on as a function and kept as a `Map` key,
/// and every alias sees its members change. Each of these read the call slot of
/// the handle instead of the object, and did not compile.
///
/// Type preservation, on the same source: the function handed on is typed.
#[test]
fn callable_object_identity() -> TestResult {
    let program = verified_program("callable_object_identity", &[])?;
    let run = generated_fn(&program, "run")?;
    ensure(
        run.contains("dyn Fn(f64) -> f64") && !run.contains("SmeltUnknown"),
        format!("`run` does not take a function:\n{run}"),
    )
}

/// Behaviour, against Node: a function, a member and a class field declared at a
/// callable interface that stands below them take the same function.
///
/// Type preservation, on the same source: the parameter is the function type.
#[test]
fn callable_interface_forward() -> TestResult {
    let program = verified_program("callable_interface_forward", &[])?;
    let used = generated_fn(&program, "use_")?;
    ensure(
        used.contains("dyn Fn(f64) -> f64") && !used.contains("SmeltUnknown"),
        format!("`use` does not take a function:\n{used}"),
    )
}

/// Behaviour, against Node: a list of functions read from an untyped value, in a
/// program whose methods adopt the containers of an untyped argument. Making the
/// untyped array a view of it needs a conversion a function did not have, and did
/// not compile.
///
/// Type preservation, on the same source: the list holds typed functions.
#[test]
fn adopted_function_lists() -> TestResult {
    let program = verified_program("adopted_function_lists", &[])?;
    ensure(
        program.contains("SmeltList<::std::rc::Rc<dyn Fn(Opts) -> Option<JsString>>>"),
        "the list of functions is not typed",
    )
}

/// A function asserted to a callable interface with members it requires, set on
/// the object afterwards: the call slot was lost, and every call answered 0.
#[test]
fn callable_interface_asserted() -> TestResult {
    verified_program("callable_interface_asserted", &[]).map(drop)
}

/// A callable object with members of its own where a function is wanted: an
/// optional parameter, an optional or plain property, a list, a `Map`, a return.
/// Main refuses the program or does not compile it.
///
/// Type preservation, on the same source: the parameter takes the function.
#[test]
fn callable_object_as_function() -> TestResult {
    let program = verified_program("callable_object_as_function", &[])?;
    ensure(
        program.contains("fn maybe(g: Option<::std::rc::Rc<dyn Fn(f64) -> f64>>) -> f64"),
        "the optional callback is not typed",
    )
}
