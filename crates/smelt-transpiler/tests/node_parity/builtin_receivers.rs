//! Builtin methods and element writes on values held in a field.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: a string repeated a negative, infinite, fractional,
/// `NaN` or too large number of times, in a function, a callback and a `try`
/// with a `finally`.
///
/// Type preservation, on the same source: the count stays a number and the
/// result a string.
#[test]
fn string_repeat_counts() -> TestResult {
    let program = verified_program("string_repeat_counts", &[])?;
    let pad = generated_fn(&program, "pad")?;
    ensure(
        pad.starts_with("(text: &JsString, count: f64) -> JsString"),
        format!("`pad` lost its types:\n{pad}"),
    )
}

/// Behaviour, against Node: `p.pair[0] = v` reaches the tuple the field, list,
/// record, outer tuple or optional field holds, compound writes included.
#[test]
fn tuple_element_writes() -> TestResult {
    verified_program("tuple_element_writes", &[]).map(drop)
}

/// Behaviour, against Node: `join`, `slice`, `indexOf`, `lastIndexOf` and
/// `includes` on a field declared optional that a test or a write proved
/// present, and the `TypeError` where that proof no longer holds.
///
/// Type preservation, on the same source: the receiver keeps its declared type.
#[test]
fn present_field_methods() -> TestResult {
    let program = verified_program("present_field_methods", &[])?;
    let tested = generated_fn(&program, "tested")?;
    ensure(
        !tested.contains("SmeltUnknown"),
        format!("a present field is read as an erased value:\n{tested}"),
    )
}

/// Behaviour, against Node: `test` on a regexp read out of a dictionary runs
/// that regexp, whether the dictionary is a module constant or a parameter and
/// the key a name or a run-time string; a `/g` regexp keeps its `lastIndex`.
/// The call used to go to `undefined`.
///
/// Type preservation, on the same source: the regexp stays typed.
#[test]
fn dictionary_regexps() -> TestResult {
    let program = verified_program("dictionary_regexps", &[])?;
    for name in ["zoned", "via_param", "via_key"] {
        let text = generated_fn(&program, name)?;
        ensure(
            !text.contains("SmeltUnknown"),
            format!("`{name}` tests through an erased value:\n{text}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a method of the program's own object or class under
/// the name of a string, array, regexp, map or promise method is that method,
/// for every such name. On an object literal `replace(1)` was refused ("regex
/// replacement requires pattern and replacement arguments"), and `map(1)` was
/// taken for the list's.
#[test]
fn members_named_like_builtins() -> TestResult {
    verified_program("members_named_like_builtins", &[]).map(drop)
}

/// Behaviour, against Node: the same through a nested object, a function's
/// result, a dictionary parameter, an optional, a chain, a spread and a copy,
/// beside the built-in methods themselves.
///
/// Type preservation, on the same source: the dictionary of functions a call
/// goes through stays typed.
#[test]
fn members_named_like_builtins_by_receiver() -> TestResult {
    let program = verified_program("members_named_like_builtins_by_receiver", &[])?;
    let table = generated_fn(&program, "table")?;
    ensure(
        !table.contains("SmeltUnknown"),
        format!("`table` calls through an erased value:\n{table}"),
    )
}

/// Behaviour, against Node: a method every object inherits runs on the value it is called
/// on, which a union or an untyped value lost: `value.toString()` printed
/// `[object Undefined]`. On a dictionary behind `?.` the name was read as one of its keys.
#[test]
fn a_method_of_every_object_runs_on_the_value_it_is_called_on() -> TestResult {
    let program = verified_program("object_method_receivers", &[])?;
    ensure(
        !program.contains(r#".get(smelt_text!("toString"))"#),
        format!("a dictionary is asked for a key `toString`:\n{program}"),
    )
}
