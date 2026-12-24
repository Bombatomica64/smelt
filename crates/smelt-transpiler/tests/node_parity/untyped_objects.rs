//! Objects that code without a type made or changed, read as records.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Rule: a function field of a record converted at a type parameter calls the
/// function the object holds, and throws where it holds none.
///
/// Behaviour, against Node: a field, a list, a map, an optional field, a class that
/// inherits it from a generic base, and a value that is no function. Type
/// preservation: the field keeps its signature.
#[test]
fn a_function_field_of_an_untyped_object_is_the_objects() -> TestResult {
    let program = verified_program("untyped_function_fields", &[])?;
    for field in [
        "run: ::std::rc::Rc<dyn Fn(f64) -> f64>,",
        "run: ::std::rc::Rc<dyn Fn(f64) -> JsString>,",
        "run: Option<::std::rc::Rc<dyn Fn(f64) -> f64>>,",
    ] {
        ensure(program.contains(field), format!("no `{field}`"))?;
    }
    Ok(())
}

/// Rule: a record read from a frozen or sealed object refuses the writes that the
/// object does.
#[test]
fn a_record_from_a_frozen_object_is_frozen() -> TestResult {
    let program = verified_program("frozen_object_as_another_record", &[])?;
    ensure(
        program.contains("struct BareInner {\n    a: f64,\n}"),
        "`Bare` stores its one property",
    )
}

/// Rule: a callback that a class inherits from a generic base is called with what
/// its type says, wherever it is read: erased with its object or alone, held by a
/// variable, called by the object, set in the base's constructor and methods.
///
/// Type preservation: the base stores it at its own type parameter.
#[test]
fn a_callback_inherited_from_a_generic_base_is_read_at_its_type() -> TestResult {
    let program = verified_program("inherited_callback_field", &[])?;
    ensure(
        program.contains("struct BaseInner<T> {\n    run: ::std::rc::Rc<dyn Fn(&T) -> JsString>,"),
        "`Base` stores a typed callback",
    )
}
