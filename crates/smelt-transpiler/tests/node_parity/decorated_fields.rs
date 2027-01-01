//! Decorators of fields, getters and setters, and `accessor` fields.
//!
//! Node runs the `<name>.mjs` beside each fixture, as for the decorated methods.

use super::decorated_methods::verified_decorators;
use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Every kind of member, each decorator logging: when its expression is
/// evaluated, when it is called, when the functions it answers and adds run.
#[test]
fn members_are_decorated_in_the_order_of_the_specification() -> TestResult {
    verified_decorators("decorated_member_order", &[]).map(drop)
}

/// Behaviour: a field's first value goes through what its decorators answer.
///
/// Type preservation: what a `number` field goes through takes and answers a
/// number, and the field is one.
#[test]
fn the_first_value_of_a_field_goes_through_its_decorators() -> TestResult {
    let program = verified_decorators("decorated_fields", &[])?;
    ensure(
        program.contains("RefCell<::std::rc::Rc<dyn Fn(f64) -> f64>>"),
        format!("no slot has the field's type in:\n{program}"),
    )
}

/// A decorated getter or setter is still one: `d.level += 1` runs both.
#[test]
fn a_decorated_getter_is_read_as_a_property() -> TestResult {
    verified_decorators("decorated_accessors", &[]).map(drop)
}

/// Behaviour: `accessor x` is a private value with a getter and a setter; its
/// decorator may replace either, and what the value begins as.
///
/// Type preservation: one without a decorator is a plain field behind the two.
#[test]
fn an_accessor_field_reads_and_writes_its_own_value() -> TestResult {
    let program = verified_decorators("accessor_fields", &[])?;
    ensure(
        program.contains("_accessor_plain_815: ::std::cell::Cell<f64>,"),
        format!("the value of `plain` is not a field in:\n{program}"),
    )
}

/// `addInitializer`, `access` and `name` of a field, also with a computed key
/// and in a generic class.
#[test]
fn a_field_decorator_uses_its_context() -> TestResult {
    verified_decorators("decorated_field_contexts", &[]).map(drop)
}

/// Decorated fields of a class made in a function, of a subclass that overrides
/// one, and under names that are no identifiers.
#[test]
fn fields_of_local_and_derived_classes_are_decorated() -> TestResult {
    verified_decorators("decorated_fields_in_classes", &[]).map(drop)
}

/// Fields that begin unset, hold lists and records, and `this` in what a
/// decorator answers.
#[test]
fn a_field_decorator_answers_a_value_of_the_field_type() -> TestResult {
    verified_decorators("decorated_field_types", &[]).map(drop)
}

/// What a decorator answers stands in for a static method, a getter and a
/// setter.
#[test]
fn a_static_method_and_accessors_are_replaced() -> TestResult {
    verified_decorators("decorated_replacements", &[]).map(drop)
}

/// Behaviour: a member may be named what no function can be written with
/// (`delete`, `eval`, `#run`, `x y`), and the function its decorator gets has
/// that name (`get class` for a getter).
#[test]
fn a_decorated_member_has_any_name() -> TestResult {
    verified_decorators("decorated_member_names", &[]).map(drop)
}

/// Decorators generic over the class and the member, with a bound on the class.
#[test]
fn a_decorator_has_type_parameters_of_its_own() -> TestResult {
    verified_decorators("decorators_with_type_parameters", &[]).map(drop)
}

/// Behaviour: a class that has the members of an interface is given for a
/// parameter the interface bounds.
///
/// Type preservation: it implements the trait of the bound, so the call is made
/// at the class and answers it.
#[test]
fn a_class_with_the_members_of_a_bound_implements_it() -> TestResult {
    let program = verified_program("classes_with_the_members_of_a_bound", &[])?;
    for class in ["Person", "Robot", "Declared"] {
        ensure(
            program.contains(&format!("impl NamedLike for {class} ")),
            format!("{class} does not implement the bound in:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour: a union of texts keeps its texts through a decorated method, field
/// and accessor, also where a decorator hands the function it got another text.
///
/// Every caller is typed, so the methods may count on the texts of the union.
#[test]
fn a_decorated_member_of_a_text_union() -> TestResult {
    verified_decorators("decorated_members_of_known_texts", &[]).map(drop)
}

/// Behaviour: code without types gives those members texts outside the union,
/// and they are kept, printed and answered as they came.
#[test]
fn a_decorated_member_given_another_text() -> TestResult {
    verified_decorators("decorated_members_given_other_texts", &[]).map(drop)
}
