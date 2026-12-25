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
/// type itself.
#[test]
fn callable_interface_values() -> TestResult {
    let program = verified_program("callable_interface_values", &[])?;
    let used = generated_fn(&program, "use_")?;
    ensure(
        used.contains("dyn Fn(f64) -> f64") && !used.contains("SmeltUnknown"),
        format!("`use` does not take a function:\n{used}"),
    )?;
    ensure(
        !program.contains("struct Call "),
        "`Call` has a record of its own",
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
