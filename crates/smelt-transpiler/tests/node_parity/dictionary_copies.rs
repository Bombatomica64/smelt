//! A dictionary copied, printed or handed on.

use crate::common::{TestResult, ensure};
use crate::{verified_program, verify_node_parity};

/// `{ ...counts }` copies every entry whatever wider type the result holds the
/// values at; before, a source of another value type was copied as empty.
///
/// Type preservation, on the same source: the copy converts each value and is
/// not erased.
#[test]
fn a_dictionary_spreads_into_a_wider_one() -> TestResult {
    let program = verified_program("dictionary_wider_spread", &[])?;
    ensure(
        program.contains(
            "fn returned(d: SmeltRecord<JsString, f64>) -> SmeltRecord<JsString, SmeltUnion",
        ),
        "the spread is a dictionary of the union".to_owned(),
    )
}

/// What passes a dictionary on or prints it whole reads none of its values at
/// their type: JSON, inspection, `structuredClone`, and a spread, `Object.assign`
/// or parameter of a type that admits the value carry what the object holds.
#[test]
fn a_dictionary_view_carries_another_types_value() -> TestResult {
    verify_node_parity("dictionary_view_carries")?;
    verify_node_parity("dictionary_view_records")
}
