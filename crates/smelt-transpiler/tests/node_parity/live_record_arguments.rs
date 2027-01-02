//! A record handed to a parameter of another record type is the same object.

use crate::common::{TestResult, ensure, ensure_stores_among};
use crate::{build_fixture, run_in_zone, verified_program, verify_node_parity};

/// Rule: a record parameter `o: { v?: T }` or `Slot<T>` takes the caller's own
/// object, whatever record type the caller declares it at.
///
/// Behaviour, against Node: a write on either side is read on the other, for a
/// literal type, a named interface, a nested property and a class instance;
/// before, the callee wrote a copy. Type preservation: a call that can see its
/// argument as `Slot<f64>` keeps the function's `T`.
#[test]
fn a_record_argument_is_the_callers_object() -> TestResult {
    let program = verified_program("live_record_arguments", &[])?;
    for name in ["write", "named", "set"] {
        ensure(
            program.contains(&format!("fn {name}<T: ")),
            format!("`{name}` keeps its type parameter"),
        )?;
    }
    Ok(())
}

/// `===`, `indexOf`, `Set` and `Map` find one object through every view of it,
/// and JSON, inspection and spread read the object rather than the view.
#[test]
fn a_viewed_record_keeps_its_identity() -> TestResult {
    verify_node_parity("live_record_identity")
}

/// Missing, `undefined` and `null` stay apart on both sides of a view.
#[test]
fn a_viewed_property_keeps_its_presence() -> TestResult {
    verify_node_parity("live_record_presence")
}

/// A value stored through a wider view is read back through it and by every
/// whole-object read, although the record's own field cannot hold it; an
/// assignment at the record's own type replaces it.
#[test]
fn a_wider_view_may_store_a_value_of_another_type() -> TestResult {
    let program = verified_program("values_beside_a_property", &[])?;
    ensure_stores_among(&program, "Num", &["v: f64,"])?;
    ensure(
        program.contains("put(&Slot::<SmeltUnion"),
        "a call stating `number | string` keeps it for a record seen in place",
    )
}

/// A record of a generic type is the same object too, where its property is a
/// bare `T` and the view's an optional or `unknown` one, and keeps a value its
/// own type argument does not have.
#[test]
fn a_generic_record_is_seen_in_place() -> TestResult {
    verify_node_parity("live_record_generic_sources")
}

/// Rule: a generic record and a dictionary of its properties are one object in
/// either direction, alone and as the elements of a list.
///
/// Behaviour, against Node: a key added through the dictionary is the record's,
/// and joined lists hold the callers' objects. Type preservation: each function
/// keeps its `T` and takes the record as its struct, and the calls see `f64`.
#[test]
fn a_generic_record_and_its_dictionary_are_one_object() -> TestResult {
    let program = verified_program("generic_records_as_dictionaries", &[])?;
    for name in ["put", "hold", "join", "after", "grow"] {
        ensure(
            program.contains(&format!("fn {name}<T: ")),
            format!("`{name}` keeps its type parameter"),
        )?;
    }
    let join = program.lines().find(|line| line.contains("fn join<T: "));
    ensure(
        join.is_some_and(|line| {
            line.contains("(left: SmeltList<SmeltRecord")
                && !line.contains("(left: SmeltList<SmeltRecord<")
        }),
        "`join` takes its records as structs",
    )?;
    ensure(
        !program.contains("Vec<SmeltRecord<JsString, SmeltUnknown>>"),
        "the joined lists keep their value type",
    )
}

/// Rule: object literals written directly as the arguments of one call are held
/// at one type for its one `T`, the elements of an array argument included.
///
/// Behaviour, against Node: the lists hold what the calls put in them. Type
/// preservation: no call of `put` erases its arguments.
#[test]
fn the_literals_of_one_call_share_its_type_parameter() -> TestResult {
    let program = verified_program("literals_at_one_type_parameter", &[])?;
    ensure(
        !program.contains("put(&mut smelt_mut_arg_0"),
        "`put` takes each list as it is",
    )
}

/// Rule: a list of dictionaries at a slot of records is a copy unless the
/// program links the two lists, so a call that appends to it keeps the list's
/// own item type.
///
/// Behaviour, against Node: the list holds what the callee appended, also in a
/// program that holds an `unknown`. Type preservation: `put` takes the list as
/// it is.
#[test]
fn a_list_of_literals_is_not_copied_for_a_call_beside_an_unknown() -> TestResult {
    let program = verified_program("literals_beside_an_unknown", &[])?;
    ensure(
        program.contains("put(&mut rows, "),
        "`put` appends to `rows` itself",
    )
}

/// Rule: a variable's object literal of one value type is a typed dictionary
/// when a callee takes it as a bare `T` and answers a `T`, which may lack keys.
///
/// Behaviour, against Node: the empty object prints, serializes and is written
/// to. Type preservation: the variable and the answer are typed dictionaries.
#[test]
fn a_literal_may_be_answered_by_an_empty_object() -> TestResult {
    let program = verified_program("literals_answered_empty", &[])?;
    for name in ["s", "m", "e"] {
        ensure(
            program.contains(&format!("let {name}: SmeltRecord<JsString, f64>")),
            format!("`{name}` is a typed dictionary"),
        )?;
    }
    Ok(())
}

/// Rule: a generic record at other type arguments than it was made at is the same
/// object there, also when one of its properties is a function over a type
/// parameter: the wrapper of its handle is given the function's conversions.
///
/// Behaviour, against Node: a write through either handle, a replaced function
/// included, is seen through the other. Type preservation: the lists hold
/// records, not erased values, and `string | number` stays a union.
#[test]
fn a_record_is_the_same_object_at_other_type_arguments() -> TestResult {
    let program = verified_program("record_at_other_arguments", &[])?;
    for part in [
        "SmeltList<Matcher<SmeltUnknown, SmeltUnknown>>",
        "SmeltList<Slot<SmeltUnion",
        "smelt_retarget_as(",
    ] {
        ensure(
            program.contains(part),
            format!("the kept records stay typed: {part}"),
        )?;
    }
    Ok(())
}

/// Rule: a generic record that can hold itself, directly or through another record, is
/// seen at other type arguments by one function of the module, which its own properties
/// call again.
///
/// Behaviour, against Node: a write through the wider name reaches each object behind it,
/// one that holds itself included, and every object keeps its identity.
#[test]
fn a_record_that_holds_itself_is_the_same_at_other_type_arguments() -> TestResult {
    let program = verified_program("recursive_records_at_wider_types", &[])?;
    ensure(
        program.contains("fn __smelt_view_record_"),
        "the view is one function",
    )
}

/// Rule: the records in a list of a generic record are, at other type arguments of that
/// record, the same objects, and the list is the same list.
#[test]
fn the_records_of_a_list_are_the_same_at_other_type_arguments() -> TestResult {
    verify_node_parity("recursive_lists_at_wider_types")
}

/// The same where the record holds one of the list's objects directly as well.
#[test]
fn a_record_in_a_list_and_a_property_is_one_object() -> TestResult {
    verify_node_parity("records_in_lists_and_properties")
}

/// Rule: a record with a property that is no view at other type arguments is converted as
/// a whole, and a type parameter its function does not have is erased in the types of its
/// properties too.
///
/// Behaviour, against Node: what such a record holds is one object, and a record that
/// holds its own kind is made, seen and answered by a generic function.
#[test]
fn a_record_with_a_union_or_a_tuple_keeps_what_it_holds() -> TestResult {
    verify_node_parity("records_converted_whole_at_wider_types")
}

/// Rule: the functions of a record that a generic class holds are converted between the
/// class's type arguments, where the class is seen at others, and a record or a list one
/// gives is the same object there; a record with a list of records is converted as a
/// whole.
///
/// Behaviour, against Node: the write through the wider class reaches the record and what
/// its functions give, those get and give what the class's own type says, and every read
/// is right.
#[test]
fn a_record_that_a_generic_class_holds_is_seen_through_the_class() -> TestResult {
    verify_node_parity("records_held_by_generic_classes")
}

/// Rule: a record with a function over `I | V` has no type for it at other type
/// arguments. A record that holds or gives one is converted as a whole where the one
/// inside cannot be written there and nobody could tell; a class, which spells the
/// function by how the union is stored, sees the record in place.
///
/// Behaviour, against Node: what is read through the wider type is right, and a write
/// through a class reaches the record.
#[test]
fn a_record_with_a_function_over_an_open_union_is_reached_at_other_arguments() -> TestResult {
    verify_node_parity("records_with_open_unions")
}

/// Rule: an optional function whose key the program looks for is converted
/// inside the option that key is kept in.
///
/// Behaviour, against Node: through either handle an absent key, a key holding
/// `undefined` and a function stay what they are. Type preservation: the
/// record keeps its function typed.
#[test]
fn an_optional_function_keeps_its_key_at_other_type_arguments() -> TestResult {
    let program = verified_program("optional_function_at_other_arguments", &[])?;
    for part in [
        "smelt_retarget_as(",
        "hit: SmeltPresence<::std::rc::Rc<dyn Fn(",
    ] {
        ensure(
            program.contains(part),
            format!("the kept record stays typed: {part}"),
        )?;
    }
    Ok(())
}

/// Rule: a function put into a property of a generic record has the form the record's
/// declaration gives the slot, also where the record knows whether the key is there: in
/// a literal, a spread, and a copy of another record or of a dictionary.
#[test]
fn a_function_fits_a_slot_that_keeps_its_key() -> TestResult {
    verify_node_parity("function_in_a_slot_with_its_key")
}

/// The one place this differs from Node: a property handed to a place for its own type
/// throws a catchable `TypeError`, where JavaScript hands the string on as the
/// `number` the type says it is. Arithmetic on it converts the string as JavaScript does.
#[test]
fn a_typed_read_of_another_value_throws() -> TestResult {
    let name = "typed_read_of_another_value";
    let (_, project) = build_fixture(name, &[])?;
    let message = "true property 'v' holds a string, which its declared type does not allow";
    let of_slot = message.replace("'v'", "'held'");
    run_in_zone(
        &project,
        name,
        smelt_stdlib::NODE_PROFILE_TIMEZONE,
        &format!("s\n{message}\n3 2\nNaN\n{message}\n4\ns1\n{of_slot}\n7 n3\n"),
    )
}

/// An `int32` record used under types that say `number` and only read there is
/// seen in place: no write in the program asks for the conversions the view's
/// write needs, which have to be there all the same.
#[test]
fn an_int32_record_is_read_as_numbers() -> TestResult {
    verify_node_parity("whole_numbers_read_as_numbers")
}

/// The rule of [`a_typed_read_of_another_value_throws`] for an `int32` property
/// seen as a `number`, for each way a record
/// reaches the wider type: an argument, a variable, a property, a result and a
/// list's item. `1.5` is kept as it is and never cut to the `i32`.
#[test]
fn a_number_an_int32_does_not_have_is_not_cut() -> TestResult {
    let name = "whole_numbers_seen_as_numbers";
    let (_, project) = build_fixture(name, &[])?;
    let refused = |held: &str| {
        format!("true property 'x' holds {held}, which its declared type does not allow")
    };
    let lines = [
        "7 {\"x\":7}".to_owned(),
        format!("{} {{\"x\":1.5}}", refused("1.5")),
        "3 {\"x\":3}".to_owned(),
        format!("{} {{\"x\":1.5}}", refused("1.5")),
        format!("{} {{\"x\":2.5}}", refused("2.5")),
        format!("{} {{\"x\":3.5}}", refused("3.5")),
        "9".to_owned(),
        format!("{} 4.5", refused("4.5")),
        format!("{} true", refused("-0")),
        format!("{} 5.5", refused("5.5")),
        refused("6.5"),
        format!("{} 8.5", refused("8.5")),
        refused("2147483648"),
    ];
    run_in_zone(
        &project,
        name,
        smelt_stdlib::NODE_PROFILE_TIMEZONE,
        &format!("{}\n", lines.join("\n")),
    )
}

/// Behaviour, against Node: `structuredClone` of a record, at its own type or a
/// wider one, copies a value its field cannot hold, and the two objects are then
/// written apart.
#[test]
fn a_cloned_record_holds_what_a_view_left() -> TestResult {
    verify_node_parity("live_record_clones")
}
