//! Closures and calls typed by an overloaded callable interface.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// A closure written against an overloaded callable interface (`(..) =>
/// .. as Mk`, `const mk: Mk = ..`) is typed by its own annotations and body:
/// as in TypeScript, an overload set gives no contextual signature unless its
/// overloads are one signature (`contextual_function_member_type`). Main
/// typed it by the FIRST overload, so a closure building `Box<unknown>`
/// returned a copy converted to `Box<number>` whatever the call (`mk("s",
/// "hi").get()` read `NaN`), and a closure returning `Pair`, `Triple` or
/// `Routes` from its branches did not compile.
///
/// Behaviour, against Node: each call answers the value the closure built,
/// through every overload. Type preservation: no `Box<number>` is built from
/// the closure's `Box<unknown>`, and the routing closure returns the union of
/// its three classes. Planted defect (2026-12-22, restored after): reading
/// the first overload again (`contextual_function_member_type` answering
/// `function_member_type`) fails the build of the routing closure.
#[test]
fn overloaded_closure_context() -> TestResult {
    let program = verified_program("overloaded_closure_context", &[])?;
    for converted in ["Box_::<f64>::smelt_retarget(", "Box_ { v: match"] {
        ensure(
            !program.contains(converted),
            format!("the closure's `Box<unknown>` is not converted to `Box<number>`:\n{program}"),
        )?;
    }
    let routing = "closure_arg_1: SmeltList<::std::rc::Rc<dyn Fn(JsString) -> JsString>>| -> Result<SmeltUnion";
    ensure(
        program.contains(routing),
        format!("the routing closure returns the union of its classes:\n{program}"),
    )?;
    Ok(())
}
