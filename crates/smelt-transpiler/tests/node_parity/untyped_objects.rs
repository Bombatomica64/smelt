//! Objects that code without a type made or changed, read as records.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Rule: a record read from such an object and seen as one with a property more is
/// one object, which keeps what it holds under that property.
///
/// Behaviour, against Node: the object is an `any` parameter, comes from
/// `JSON.parse`, is an element of an `any[]`, is frozen, or a record handed to code
/// without a type; writes from both sides, keys and JSON through both names, a
/// property added and deleted later, a declared property given a wrong type, and
/// a value of another type taken by uses that need any value and that need a
/// `string`. Type preservation: the record stores what it declares, and the wider
/// one holds that object.
#[test]
fn an_untyped_object_seen_with_a_property_more_is_one_object() -> TestResult {
    let program = verified_program("untyped_object_seen_with_more", &[])?;
    for use_ in 1_i32..=9_i32 {
        ensure(
            program.contains(&format!("struct Bare{use_}Inner {{\n    a: f64,\n}}")),
            format!("`Bare{use_}` stores what it declares"),
        )?;
        ensure(
            program.contains(&format!(
                "struct View{use_}(::std::rc::Rc<dyn View{use_}SmeltView>)"
            )),
            format!("`View{use_}` holds the object of `Bare{use_}`"),
        )?;
    }
    Ok(())
}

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

/// Rule: a class whose generic base takes a type made of the class's own type
/// parameter (`C<U> extends A<U[]>`) reads and writes what it inherits at that type,
/// also when its instance crosses `unknown`, and when both parameters have the same
/// name.
///
/// Type preservation: a function that comes back from an erased instance keeps the
/// class's type parameter.
#[test]
fn a_base_takes_a_type_made_of_the_class_parameter() -> TestResult {
    let program = verified_program("generic_base_arguments", &[])?;
    ensure(
        program.contains(
            "smelt_restore_function_origin::<::std::rc::Rc<dyn Fn(&SmeltList<U>) -> SmeltList<U>>>",
        ),
        "a restored callback is typed by the class's own parameter",
    )
}

/// Rule: a function kept beside an object that does not declare it is one
/// function for every type the object is seen as, and so is a value that holds
/// functions.
///
/// Behaviour, against Node: an optional function, one that may be `null`, one
/// assigned with `??=`, a union with a function arm, a function property seen as a
/// wider type and as `unknown`, an async function, one that throws, and a list,
/// tuple, `Set`, `Map`, dictionary, dictionary of lists and record of functions;
/// each written through one type and read, called, compared or changed through the
/// other. Type preservation: every one keeps its type in the view.
#[test]
fn a_function_kept_beside_an_object_is_one_function() -> TestResult {
    let program = verified_program("stray_functions", &[])?;
    for bare in ["Plain", "List", "Set", "Map", "Dict", "Record", "Later"] {
        ensure(
            program.contains(&format!("struct {bare}BareInner {{\n    a: f64,\n}}")),
            format!("`{bare}Bare` stores what it declares"),
        )?;
    }
    for held in [
        "Option<::std::rc::Rc<dyn Fn(f64) -> f64>>",
        "Option<SmeltList<::std::rc::Rc<dyn Fn(f64) -> f64>>>",
        "Option<SmeltJsSet<::std::rc::Rc<dyn Fn(f64) -> f64>>>",
        "Option<SmeltJsMap<JsString, ::std::rc::Rc<dyn Fn(f64) -> f64>>>",
        "Option<SmeltRecord<JsString, ::std::rc::Rc<dyn Fn(f64) -> f64>>>",
    ] {
        ensure(program.contains(held), format!("no `{held}`"))?;
    }
    Ok(())
}

/// Rule: a dictionary kept beside an object that does not declare it is the
/// object it was, not a copy.
///
/// Behaviour, against Node: a key added through one type of the object and one
/// deleted through the other, `===`, keys and JSON. Type preservation: the
/// dictionary keeps its value type.
#[test]
fn a_dictionary_kept_beside_an_object_is_one_dictionary() -> TestResult {
    let program = verified_program("stray_dictionary", &[])?;
    ensure(
        program.contains("by: Option<SmeltRecord<JsString, f64>>,"),
        "`Counted` keeps the type of its dictionary",
    )
}
