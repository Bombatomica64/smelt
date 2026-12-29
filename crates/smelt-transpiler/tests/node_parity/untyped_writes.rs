//! Values that a program writes through a name without a type (`any`).

use crate::common::TestResult;
use crate::verify_node_parity;

/// Rule (#706): an object that was stored as a dictionary, and is then read as a
/// record, is one object for both, whatever either is given.
///
/// Behaviour, against Node: a property the record does not declare, one written, one
/// deleted, and one of another type, through the untyped name and through the record.
/// An object with a getter stays the one that runs it.
#[test]
fn a_dictionary_that_becomes_a_record_is_one_object() -> TestResult {
    verify_node_parity("dictionary_becomes_record")
}
