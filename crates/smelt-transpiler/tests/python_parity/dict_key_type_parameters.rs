//! A type parameter that keys a dict.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// The functions of the fixture that key a dict by a type parameter.
const KEYED: &[&str] = &[
    "group",
    "put_if_less",
    "orders",
    "prints_as_any",
    "best",
    "swapped",
    "adds_given",
    "ordered",
    "listed",
    "total",
];

/// Behaviour, against `CPython`: a function that keys a dict by its type
/// parameter writes to the caller's dict, and keys the one it makes by the
/// caller's values. A `KeyError` names the key as its type writes it.
///
/// Types: the key is a Rust generic with the bounds of a key. It has no erased
/// form: a dict of erased keys is no dict of the caller's.
#[test]
fn dict_key_type_parameters() -> TestResult {
    let program = verified_program("dict_key_type_parameters")?;
    for name in KEYED {
        let body = generated_fn(&program, name)?;
        ensure(
            body.starts_with("<K: Eq + ::std::hash::Hash"),
            format!("`{name}` does not key its dict by its own parameter:\n{body}"),
        )?;
    }
    Ok(())
}
