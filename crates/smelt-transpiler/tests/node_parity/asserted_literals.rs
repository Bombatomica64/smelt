//! Object literals asserted to a type they do not fill, and the keys a class
//! instance owns.

use crate::common::{TestResult, ensure, ensure_stores, ensure_stores_among};
use crate::verified_program;

/// `{ name: "p" } as Late` has no `tags`, whatever `Late` requires: reading it
/// answers `undefined`, using it as an object throws Node's `TypeError`, and
/// `Object.keys`, `JSON.stringify`, `in`, a spread and a log show what is
/// there, returned directly or through a local. Type preservation, on the same
/// source: exactly the members a literal leaves out can be absent, in the
/// nested types and in the type the value is handed to, each at its own type.
#[test]
fn asserted_literal_members() -> TestResult {
    let program = verified_program("asserted_literal_members", &[])?;
    for (name, fields) in [
        (
            "Late",
            "name: JsString, tags: SmeltPresence<SmeltList<JsString>>, count: SmeltPresence<f64>, \
             on: SmeltPresence<bool>, inner: SmeltPresence<Inner>, items: SmeltPresence<SmeltList<Item>>, \
             run: SmeltPresence<::std::rc::Rc<dyn Fn() -> JsString>>,",
        ),
        ("Inner", "a: f64, b: SmeltPresence<f64>,"),
        ("Item", "id: f64, label: SmeltPresence<JsString>,"),
        (
            "Tagged",
            "name: JsString, tags: SmeltPresence<SmeltList<JsString>>,",
        ),
    ] {
        ensure_stores(&program, name, fields)?;
    }
    Ok(())
}

/// The same for a literal in a list, a class field, a union arm, a module
/// constant, a reassigned binding and a generic type, copied, picked, cloned
/// and written afterwards. Type preservation: the inherited `id` and the
/// nullable `parent` can be absent on top of what they hold, and the square's
/// `side`, which every literal writes, cannot.
#[test]
fn asserted_literal_forms() -> TestResult {
    let program = verified_program("asserted_literal_forms", &[])?;
    ensure_stores(
        &program,
        "Child",
        "id: Option<f64>, title: JsString, parent: Option<Option<Child>>,",
    )?;
    ensure(
        program.contains("    side: f64,\n    unit: Option<JsString>,\n"),
        "only the square's `unit` is left out",
    )
}

/// What a value lacks goes with it: through a second type of the same shape, a
/// promise, a type parameter, a map, destructuring with and without a default.
/// A member that is `null` stays apart from one left out. Type preservation:
/// `Link.next` holds both absences, and `Pair.left`, which every arm of the
/// choice writes, is always there.
#[test]
fn asserted_literal_flow() -> TestResult {
    let program = verified_program("asserted_literal_flow", &[])?;
    for (name, fields) in [
        (
            "Link",
            "title: JsString, next: Option<Option<Link>>, note: Option<Option<JsString>>, \
             tag: Option<JsNull>,",
        ),
        ("Pair", "left: Named, right: Option<Named>,"),
    ] {
        ensure_stores(&program, name, fields)?;
    }
    Ok(())
}

/// The literals of a list at an optional member are built as the list's
/// element type, as those at a required one, and an element keeps the type it
/// is asserted to. Type preservation: no literal goes through a dictionary.
#[test]
fn optional_list_literals() -> TestResult {
    let program = verified_program("optional_list_literals", &[])?;
    ensure(
        ["1.0", "2.0"].iter().all(|id| {
            !program.contains(&format!(
                "SmeltRecord::from([(smelt_text!(\"id\").clone(), SmeltUnknown::Number({id}"
            ))
        }),
        "an item asserted to be an `Item` is built as one",
    )
}

/// A class instance owns the fields its class declares, one without a value
/// too: `Object.keys`, `Object.entries`, a spread, `for..in`, `Object.assign`
/// and a rest pattern list it, holding `undefined`, in the order they are
/// declared. A `delete` takes it away, a `#private` field is no property, and
/// `JSON.stringify` leaves out what is `undefined`. Type preservation, on the
/// same source: only the class whose field is deleted stores which keys it
/// has, the others keep a plain `Option`.
#[test]
fn class_own_keys() -> TestResult {
    let program = verified_program("class_own_keys", &[])?;
    ensure_stores(
        &program,
        "Plain",
        "a: f64, b: SmeltPresence<f64>, c: Option<JsString>, d: Option<f64>,",
    )?;
    ensure_stores(&program, "Later", "v: Option<f64>,")?;
    // The program declares neither `stack` nor `cause` of an exception.
    ensure(
        !program.contains("push((\"stack\".to_owned(), smelt_object_value.stack.clone().map"),
        "an erased exception without a stack has no `stack` entry",
    )
}

/// Rule: an object literal asserted to a type owns the properties the type does not
/// declare too, a getter as a getter.
///
/// Behaviour, against Node: JSON, keys, `in`, printing, a spread, `structuredClone`, a
/// read at another type, and the literal in a list, a map, a record and an optional.
/// Type preservation: the record keeps its declared field at its type.
#[test]
fn a_literal_keeps_what_its_type_does_not_declare() -> TestResult {
    for fixture in [
        "literal_undeclared_property",
        "literal_undeclared_accessor",
        "literal_undeclared_places",
    ] {
        let program = verified_program(fixture, &[])?;
        ensure_stores_among(&program, "Sized_", &["size: f64,"])?;
    }
    Ok(())
}

/// Rule: an instance of a generic record keeps the properties its type does not declare
/// as a record without type parameters does.
///
/// Behaviour, against Node: a literal, `JSON.parse` and an instance made or copied by a
/// generic function, inside another record and in a list; an instance without such a
/// property has none. Type preservation: the property of type `T` is stored as a `T`.
#[test]
fn an_instance_of_a_generic_record_keeps_what_its_type_does_not_declare() -> TestResult {
    let program = verified_program("undeclared_properties_of_a_generic_record", &[])?;
    ensure_stores_among(&program, "Box_", &["value: T,"])
}
