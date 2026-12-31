//! Optional calls (`f?.(..)`).

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: an optional call through a value typed
/// `(...args: any[]) => any` calls the function when it is present, and
/// otherwise answers `undefined` without evaluating an argument. Inside a
/// `try`, what the callee throws reaches the `catch`, for an erased callee, a
/// typed one, one that answers nothing and one whose answer may be absent.
///
/// Type preservation, on the same source: a callee with a typed signature is
/// called at its own type.
#[test]
fn optional_erased_callable() -> TestResult {
    let program = verified_program("optional_erased_callable", &[])?;
    ensure(
        program.contains(".map(|smelt_function| (smelt_function)("),
        format!("the typed optional callee is called at its own type:\n{program}"),
    )
}

/// Behaviour, against Node: an optional call of a callee that is a value (a
/// call result, an element, an asserted, conditional or logical expression)
/// evaluates the callee once and answers `undefined` when it is absent.
///
/// Type preservation, on the same source: the callee keeps its function type.
#[test]
fn optional_value_callees() -> TestResult {
    let program = verified_program("optional_value_callees", &[])?;
    ensure(
        program.contains("smelt_optional_callee: Option<::std::rc::Rc<dyn Fn(f64) -> f64>>"),
        format!("the tested callee is stored at its own type:\n{program}"),
    )
}

/// Behaviour, against Node: what follows an optional call in its chain
/// (`f?.(x).length`) runs only where the call did. An erased call that answers
/// `undefined` from a present callee still throws at the next link.
///
/// Type preservation, on the same source: the call's value keeps its type.
#[test]
fn optional_call_ends_chain() -> TestResult {
    let program = verified_program("optional_call_ends_chain", &[])?;
    ensure(
        program.contains("smelt_optional_link: Option<JsString>"),
        format!("the tested link is stored at its own type:\n{program}"),
    )
}

/// Behaviour, against Node: a method called through `?.` on an optional host
/// object (`AbortSignal`), an `any` value and a typed record. An absent one
/// ends the call before its arguments run.
///
/// Type preservation, on the same source: no made-up callback stands in for the
/// method of an absent receiver.
#[test]
fn optional_calls_on_host_objects() -> TestResult {
    let program = verified_program("optional_calls_on_host_objects", &[])?;
    let listen = generated_fn(&program, "listen")?;
    ensure(
        matches!(
            (listen.find("signal.as_ref().map_or(true"), listen.find("next__module_main()")),
            (Some(tested), Some(argument)) if tested < argument
        ),
        format!("the receiver is not tested before the call:\n{listen}"),
    )
}

/// Behaviour, against Node: a method called through `?.` throws to the `catch`
/// around it, also where its arguments run code and the chain tests its
/// receiver first.
#[test]
fn optional_calls_throw_to_the_catch() -> TestResult {
    verified_program("optional_calls_throw_to_the_catch", &[]).map(drop)
}

/// Rule: a chain that calls a function read by key or index off an optional
/// object (`fns?.[0](x)`) is skipped, arguments included, where the object is
/// absent; where it is present the function is called, and one the object does not
/// have throws JavaScript's `TypeError`.
///
/// Behaviour, against Node: a tuple, a list, a list of lists, a dictionary read by
/// a literal and by a computed key, a class field, a second `?.`, a fallback, a
/// function that throws, and a missing function. Type preservation: the functions
/// are called at their own types.
#[test]
fn a_function_read_by_key_off_an_optional_object_is_called() -> TestResult {
    let program = verified_program("optional_computed_calls", &[])?;
    for typed in [
        "fn pairs(pair: Option<(JsString, ::std::rc::Rc<dyn Fn(f64) -> f64>)>) -> Option<f64>",
        "fn listed(fns: Option<SmeltList<::std::rc::Rc<dyn Fn(f64) -> f64>>>) -> Result<Option<f64>",
    ] {
        ensure(program.contains(typed), format!("no `{typed}`"))?;
    }
    Ok(())
}
