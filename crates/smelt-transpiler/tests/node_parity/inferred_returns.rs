//! Methods and closures whose return type the source leaves to TypeScript.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: methods and getters of generic classes, class
/// expressions and their subclasses, written without a return annotation.
///
/// Type preservation, on the same source: each answers what TypeScript
/// inferred, in the class's own parameter or, in a copy a subclass inherits, at
/// the subclass's argument. They used to answer `SmeltUnknown`.
#[test]
fn generic_methods_inferred_returns() -> TestResult {
    let program = verified_program("generic_methods_inferred_returns", &[])?;
    for signature in [
        "fn first(&self) -> T {",
        "fn entries(&self) -> SmeltList<(f64, T)> {",
        "fn entries(&self) -> SmeltList<(f64, JsString)> {",
        "fn all(&self) -> SmeltRecord<JsString, Option<SmeltList<(T, f64)>>> {",
        "fn later(&self) -> SmeltFuture<SmeltList<T>> {",
    ] {
        ensure(
            program.contains(signature),
            format!("the program has no `{signature}`:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a dictionary of functions read back from a value
/// typed `unknown`, sync and async, and a generic function that answers a record
/// with a function of its own type parameters.
///
/// Type preservation, on the same source: the members are functions at their
/// declared types.
#[test]
fn function_records_read_back() -> TestResult {
    let program = verified_program("function_records_read_back", &[])?;
    for held in [
        "SmeltRecord<JsString, ::std::rc::Rc<dyn Fn(SmeltList<f64>) -> f64>>",
        "SmeltRecord<JsString, ::std::rc::Rc<dyn Fn(SmeltList<f64>) -> SmeltFuture<f64>>>",
    ] {
        ensure(
            program.contains(held),
            format!("no dictionary is held as `{held}`:\n{program}"),
        )?;
    }
    Ok(())
}
