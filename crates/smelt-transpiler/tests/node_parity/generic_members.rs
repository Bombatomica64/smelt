//! Members of a generic class, used at its type arguments, through a view of
//! another instantiation and in a subclass.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// One instance of `Some<number | string>` seen as `Some<unknown>` and as
/// `Some<number>`: a setter, an optional method with a parameter, a callback
/// field with an optional parameter, a generic method that takes a callback, a
/// method that answers a function over `T`, and a rest function field.
#[test]
fn members_through_erased_views() -> TestResult {
    verified_program("generic_members_through_erased_views", &[]).map(drop)
}

/// The same views of what the instance stores: a record with a function, a
/// list, a dictionary and a `Map` of functions over `T`, and containers of `T`.
/// A change through one view is seen through the others.
#[test]
fn containers_through_erased_views() -> TestResult {
    verified_program("generic_containers_through_erased_views", &[]).map(drop)
}

/// An event bus: functions over `T` stored in a list, a dictionary, a `Map` and
/// a `Set`, called, compared, replaced and handed over from outside the class.
///
/// Type preservation: the listeners stay typed functions.
#[test]
fn stored_listeners() -> TestResult {
    let program = verified_program("generic_stored_listeners", &[])?;
    ensure(
        program.contains("listeners: SmeltList<::std::rc::Rc<dyn Fn("),
        "the listeners of a bus are not a list of typed functions",
    )
}

/// A subclass overrides a method with a rest parameter, also one of lists
/// (`...lists: T[][]`), and is called through its base and as `any`.
#[test]
fn rest_methods_overridden() -> TestResult {
    verified_program("generic_rest_methods_overridden", &[]).map(drop)
}

/// An optional callback field of a generic base, called after narrowing by a
/// method three subclasses inherit, each binding the type parameters further.
#[test]
fn optional_callback_inherited() -> TestResult {
    verified_program("generic_optional_callback_inherited", &[]).map(drop)
}

/// An inherited method whose closure, or whose variable, holds `this`.
#[test]
fn inherited_methods_capture_this() -> TestResult {
    verified_program("inherited_methods_capture_this", &[]).map(drop)
}

/// `three(box.hit(), box.seen, lazy?.hit())`: the field is read before the
/// optional call changes it.
#[test]
fn a_field_is_read_before_a_later_optional_call() -> TestResult {
    verified_program("optional_call_after_field_read", &[]).map(drop)
}

/// Callbacks handed to a generic store: `(state: S) => R`, whose `R` is the
/// method's own, on a store of records and one of numbers.
#[test]
fn a_generic_store_takes_callbacks_of_its_state() -> TestResult {
    verified_program("generic_store", &[]).map(drop)
}

/// The same with an inherited selector, two parameters of the method's own, a
/// state that may be `null`, an optional answer and a store made by a generic
/// function at its own parameter.
#[test]
fn a_generic_store_takes_selectors_of_any_answer() -> TestResult {
    verified_program("generic_store_selectors", &[]).map(drop)
}

/// A `Set` and a `Map` of callbacks over the class's own `S` are one container
/// with their untyped view: what either handle adds, removes or replaces, the
/// other one sees.
#[test]
fn containers_of_callbacks_over_a_class_parameter() -> TestResult {
    verified_program("generic_callback_containers", &[]).map(drop)
}
