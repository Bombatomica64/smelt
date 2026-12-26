//! `value ?? fallback` over two kinds of value.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: the fallback arrives as what it is, `null` and
/// `undefined` included; what it throws can be caught; and it is evaluated only
/// where the value is absent.
///
/// Types: the result is the union of the two, with the absences of the
/// fallback, and nothing is erased to build it.
#[test]
fn coalesce_other_kind() -> TestResult {
    let program = verified_program("coalesce_other_kind", &[])?;
    for name in ["record", "fresh", "wider"] {
        let read = generated_fn(&program, name)?;
        ensure(
            read.contains("r: SmeltUnion") || read.contains("r: Option<SmeltUnion"),
            format!("the result does not keep both kinds of value:\n{read}"),
        )?;
    }
    let record = generated_fn(&program, "record")?;
    ensure(
        !record.contains("SmeltUnknown"),
        format!("the fallback is erased on its way:\n{record}"),
    )
}

/// Behaviour, against Node: such a result narrowed, compared, printed, returned,
/// passed on, stored in a property, chained with another `??` and awaited; the
/// object that arrives is the one the fallback names.
#[test]
fn coalesce_joined_uses() -> TestResult {
    verified_program("coalesce_joined_uses", &[])?;
    Ok(())
}

/// Behaviour, against Node: a fallback of another type parameter arrives as
/// what it is, whichever absence the value holds.
///
/// Types: the result is the union of the two parameters, and neither is
/// erased.
#[test]
fn fallback_of_another_type_parameter() -> TestResult {
    let program = verified_program("fallback_of_another_type_parameter", &[])?;
    for name in ["or_else", "or_when_missing", "or_when_null", "either"] {
        let function = generated_fn(&program, name)?;
        let body = function.split_once('{').map_or("", |(_, body)| body);
        ensure(
            !body.is_empty() && !body.to_lowercase().contains("unknown"),
            format!("the fallback is erased on its way:\n{function}"),
        )?;
    }
    // `String(found)` asks a copy of the arm for its text.
    ensure(
        program.contains("fn kept<T: "),
        format!("the function with the text of a `T | D` is erased:\n{program}"),
    )
}
