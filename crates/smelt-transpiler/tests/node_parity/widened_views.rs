//! An object of a generic class seen at other type arguments than it was built with.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: ts-pattern's matcher protocol. The object goes out erased
/// and comes back at concrete arguments; its symbol-keyed method, getter, rest, async,
/// generator and throwing methods, and an override, run on the object itself. Such a
/// handle had no view, and the conversion panicked.
///
/// Type preservation, on the same source: the handle keeps the arguments it is seen at.
#[test]
fn members_answer_on_the_object_itself() -> TestResult {
    let program = verified_program("widened_views_members", &[])?;
    ensure(
        program.contains("Some_::<f64>::smelt_retarget("),
        format!("`seen` is a `Some<number>`:\n{program}"),
    )
}

/// Behaviour, against Node: a list of such an object is one list at both element types,
/// however long it is held, and a function field, one that may be absent too, is the
/// object's. A push through a held list was lost, and an optional function panicked.
///
/// Type preservation, on the same source: the list keeps its typed elements.
#[test]
fn lists_and_functions_are_the_objects_own() -> TestResult {
    let program = verified_program("widened_views_lists_and_functions", &[])?;
    ensure(
        program.contains("held: SmeltList<f64>"),
        format!("`held` is a `number[]`:\n{program}"),
    )
}

/// Behaviour, against Node: a conversion in generic code, in a promise, in a branch
/// and in a closure of a closure all hand out the object itself. A handle a nested
/// closure had replaced was read as if it were still the one built here.
///
/// Type preservation, on the same source: a local that holds only an object built in
/// its function reads the record, though other handles of its type may be views.
#[test]
fn only_a_converted_handle_goes_through_accessors() -> TestResult {
    let program = verified_program("widened_views_conversions", &[])?;
    ensure(
        program.contains("smelt_typed_read(&p.0, \"value\",")
            && !program.contains("p.smelt_read_value()")
            && program.contains("q.smelt_read_value()"),
        format!("`p` is read directly and `q` through its accessor:\n{program}"),
    )
}
