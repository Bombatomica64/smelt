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
        pad.starts_with("(text: JsString, count: f64) -> JsString"),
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
