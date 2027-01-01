//! `Object.keys`, `values` and `entries` of an object whose type says what it owns.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Rule (#716): where every object of a record owns just the declared properties, the
/// list is written out from them.
///
/// Behaviour, against Node: integer-like keys come first, an optional property is listed
/// where it is present, a getter runs, and a call among the arguments runs once.
///
/// Type preservation: the values are numbers, and no copy of the object is made.
#[test]
fn a_record_lists_the_properties_it_declares() -> TestResult {
    let source = verified_program("listed_records", &[])?;
    ensure(
        source.contains("vec![t.food, t.rent]"),
        format!("the values are not read from the fields:\n{source}"),
    )
}

/// Rule (#716): an object that may own more, or hold it otherwise, is asked itself.
///
/// Behaviour, against Node: an object of a wider type, a class instance, a property added
/// through `any`, one `JSON.parse` brought, a value of another type, another order of the
/// properties, and a class seen as an object.
///
/// Type preservation: a record that is never wider lists its fields in the same program.
#[test]
fn an_open_record_is_asked_what_it_owns() -> TestResult {
    let source = verified_program("listed_open_records", &[])?;
    ensure(
        source.contains("vec![own.x, own.w]"),
        format!("a record that is never wider lost its types:\n{source}"),
    )
}

/// Rule (#716): an object that lost, hid or gained a property, or came from elsewhere,
/// is asked itself.
///
/// Behaviour, against Node: `delete`, `defineProperty` and `assign` through `any`, a spread
/// or a clone of a wider object, `fromEntries`, an empty object filled later, a missing
/// argument, a union and an intersection.
#[test]
fn an_object_that_was_changed_is_asked_what_it_owns() -> TestResult {
    verified_program("listed_changed_records", &[]).map(drop)
}
