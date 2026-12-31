//! Array callbacks given as a value: a narrowed name, a member, a choice.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: a callback that is optional or nullable in its
/// declaration and proved present where it is passed (`o.map ? xs.map(o.map)
/// : ..`, `xs.map(o.map!)`, `if (!f) return; xs.some(f)`) is evaluated once
/// and called with the arguments it declares; an absent one throws the
/// `TypeError` Node throws. Such a member used to be called as `null`, and
/// such a name refused.
///
/// Type preservation, on the same source: the callback is called at its own
/// signature, and the mapped list has its result's type.
#[test]
fn selected_callbacks() -> TestResult {
    let program = verified_program("selected_callbacks", &[])?;
    for name in ["kept", "field", "bang", "sorted"] {
        let text = generated_fn(&program, name)?;
        ensure(
            !text.contains("SmeltUnknown"),
            format!("`{name}` calls its callback through an erased value:\n{text}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: one callback, selected by a condition or proved
/// present by a test, runs several list operations, a sort and a fold.
///
/// Type preservation, on the same source: it stays a typed function value.
#[test]
fn callbacks_used_again() -> TestResult {
    let program = verified_program("callbacks_used_again", &[])?;
    for name in ["chosen", "given", "sorted", "folded"] {
        let text = generated_fn(&program, name)?;
        ensure(
            !text.contains("SmeltUnknown"),
            format!("`{name}` calls its callback through an erased value:\n{text}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a callback that answers a pair builds a `Map` or an
/// object, where only the type checker can tell the pair from an array.
#[test]
fn pairs_from_callbacks() -> TestResult {
    verified_program("pairs_from_callbacks", &[]).map(drop)
}

/// Behaviour, against Node: a function with parameters of its own, declared or not,
/// where `(...args: number[]) => number` goes. The first took the whole list.
#[test]
fn a_rest_list_gives_each_parameter_an_item() -> TestResult {
    verified_program("fixed_parameters_for_a_rest_list", &[]).map(drop)
}

/// Behaviour, against Node: a function that gives its callback, itself or in a
/// closure, to a function value (`context.add(() => callback())`) hands over one
/// that lives as long as what the other keeps. It was lent for the call alone,
/// and the program did not compile.
///
/// Type preservation, on the same source: the callback keeps its own signature.
#[test]
fn callbacks_kept_by_function_values() -> TestResult {
    let program = verified_program("callbacks_kept_by_function_values", &[])?;
    let text = generated_fn(&program, "nested")?;
    ensure(
        text.contains("value: ::std::rc::Rc<dyn Fn() -> JsString>"),
        format!("`nested` does not own its callback:\n{text}"),
    )
}
