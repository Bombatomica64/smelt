//! Decorators that say what stands in the place of their class.
//!
//! Node runs the `<name>.mjs` beside each fixture, as for the decorated methods.

use super::decorated_methods::verified_decorators;
use crate::common::{TestResult, ensure};

/// Behaviour: the name of the class is what the decorator makes of it, in the class
/// itself, in functions, in the classes that extend it and for `instanceof`.
///
/// Type preservation: an instance is one of the class written, whose fields have their
/// types, generic or not.
#[test]
fn a_decorator_replaces_its_class() -> TestResult {
    let program = verified_decorators("classes_replaced_by_decorators", &[])?;
    ensure(
        program.contains("side: f64") && program.contains("fn show(shape: &Shape_own)"),
        format!("the decorated class lost its types in:\n{program}"),
    )
}

/// Behaviour: the static fields and blocks run after the decorators, on the class
/// itself, with `this` what the decorators made; each decorator gets the answer of the
/// one before.
#[test]
fn replacing_decorators_run_in_the_order_of_the_specification() -> TestResult {
    verified_decorators("replacing_decorators_in_order", &[]).map(drop)
}

/// Behaviour: the members are decorated first, what `addInitializer` adds runs with the
/// class that stands there, and a decorator that answers nothing leaves its class.
#[test]
fn a_replaced_class_has_its_members_decorated() -> TestResult {
    verified_decorators("replaced_classes_with_decorated_members", &[]).map(drop)
}

/// Behaviour: a decorator of another module replaces a class and then one that extends
/// it.
#[test]
fn a_decorator_of_another_module_replaces_a_class() -> TestResult {
    verified_decorators("replacing_decorators_of_a_module", &["kit.ts"]).map(drop)
}

/// Behaviour: what a call answers decorates the class as a function by name does, and
/// the call runs once, where the decorator stands.
#[test]
fn a_call_answers_the_decorator() -> TestResult {
    verified_decorators("factories_of_class_decorators", &[]).map(drop)
}

/// Behaviour: where the decorator answers the class it got, the decorators of the
/// members still replace a getter, a method by an arrow and an `accessor`.
#[test]
fn a_decorator_may_answer_its_class() -> TestResult {
    verified_decorators("decorators_that_answer_their_class", &[]).map(drop)
}

/// Behaviour: a mixin may be abstract, call `super.toString()`, give every argument on,
/// answer one instance for all, or be written with `any`.
#[test]
fn a_mixin_decorates_a_class() -> TestResult {
    verified_decorators("mixins_as_decorators", &[]).map(drop)
}
