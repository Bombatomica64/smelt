//! Which keys an object has when a property holds `undefined`, and which class
//! an instance in an untyped place is of.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: a required property holding `undefined` is a key of
/// its object for `Object.keys`, `in`, `for...in`, a spread, `hasOwnProperty`,
/// a structured clone and `console.log`, through an interface, an alias, an
/// inherited member, a list, a generic parameter and `unknown`. An optional one
/// nothing wrote is not.
///
/// Type preservation, on the same source: the required property stays an
/// `Option`, though the program looks at the keys of its records.
#[test]
fn required_undefined_keys() -> TestResult {
    let program = verified_program("required_undefined_keys", &[])?;
    ensure(
        program.contains("a: Option<f64>") && !program.contains("a: SmeltPresence<"),
        "a required property stores whether it is there",
    )
}

/// Behaviour, against Node: an object that lacks a required key all the same
/// says so: one asserted from a literal or from another record, decoded from
/// JSON (nested, in a list, through a generic function), guarded by a type
/// predicate, or with the property deleted. A record beside them whose
/// property is always written keeps its key.
#[test]
fn required_keys_lacked() -> TestResult {
    verified_program("required_keys_lacked", &[]).map(drop)
}

/// Behaviour, against Node: an instance in an untyped list, map, set or record
/// prints as its class and answers `instanceof`, whether it was put there on
/// its own or with the typed list that holds it.
#[test]
fn class_in_untyped_list() -> TestResult {
    verified_program("class_in_untyped_list", &[]).map(drop)
}
