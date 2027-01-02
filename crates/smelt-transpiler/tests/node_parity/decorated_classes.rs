//! Decorators of a class itself that return nothing: the program calls them,
//! with those of the members, where the class is evaluated.
//!
//! Node runs the `<name>.mjs` beside each fixture, as for the decorated methods.

use super::decorated_methods::verified_decorators;
use crate::common::{TestResult, ensure, some_record_stores};
use crate::verify_node_parity;

/// Behaviour: the decorators of a class are evaluated from the first to the
/// last, before those of its members, and called from the last to the first,
/// after them and before the static fields; what they add runs after these. It
/// holds for a class with type parameters, a derived one, one made on each call and
/// an expression, and each decorator is given the class itself.
///
/// Type preservation: the class is an ordinary one, whose fields have their types.
#[test]
fn a_class_calls_its_own_decorators() -> TestResult {
    let program = verified_decorators("decorated_classes", &[])?;
    ensure(
        some_record_stores(&program, "x: f64,") && program.contains("struct Box_<T>"),
        format!("a decorated class lost its types:\n{program}"),
    )
}

/// A decorated class keeps what the decorators of its members do: a getter, a
/// setter, an `accessor`, a static method and an arrow in the place of a method.
#[test]
fn the_members_of_a_decorated_class_are_replaced() -> TestResult {
    verified_decorators("decorated_members_of_decorated_classes", &[]).map(drop)
}

/// A class called as a value that takes anything, and a parameter that is constructed.
#[test]
fn classes_constructed_through_a_value() -> TestResult {
    verify_node_parity("classes_constructed_through_a_value")
}
