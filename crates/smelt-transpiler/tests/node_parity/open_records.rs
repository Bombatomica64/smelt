//! Object types with an index signature, alone or beside named properties.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Rule (#714): an object type with only an index signature is the dictionary of
/// that signature.
///
/// Behaviour, against Node: writes, deletes, `in`, `for..in` and an alias act on the
/// one object; a readonly signature is the same object seen without its writes.
#[test]
fn an_index_signature_is_a_dictionary() -> TestResult {
    let generated = verified_program("index_signatures", &[])?;
    ensure(
        generated.contains("SmeltRecord<JsString, f64>"),
        format!("the dictionary lost its value type:\n{generated}"),
    )?;
    verified_program("readonly_index_signatures", &[])?;
    Ok(())
}

/// Rule (#714): named properties beside an index signature are typed fields of the
/// one object that also has the other keys.
///
/// Behaviour, against Node: a computed key that is a named property reads and writes
/// it; keys are listed as Node lists them, integer keys first and a key that is
/// deleted and written again last; a value the named property cannot hold stays, and
/// the next typed use throws.
///
/// Type preservation: the named property keeps its own type.
#[test]
fn named_properties_stand_beside_the_keys() -> TestResult {
    let generated = verified_program("open_records", &[])?;
    ensure(
        generated.contains("count: f64"),
        format!("the named property is erased:\n{generated}"),
    )?;
    verified_program("open_record_key_order", &[])?;
    verified_program("open_record_missing_keys", &[])?;
    verified_program("open_record_added_keys", &[])?;
    Ok(())
}

/// Rule (#714): what an index signature can describe, a record can hold: generic and
/// inherited signatures, template and symbol keys, functions, nested records.
///
/// Behaviour, against Node: `open_record_template_keys` lost its written keys
/// before the rule, so it checks that they are there.
#[test]
fn every_signature_has_an_open_part() -> TestResult {
    verified_program("open_record_types", &[])?;
    verified_program("open_record_heritage", &[])?;
    verified_program("open_record_template_keys", &[])?;
    verified_program("open_record_symbol_keys", &[])?;
    verified_program("open_record_aliases", &[])?;
    Ok(())
}

/// Rule (#714): other values become such an object, and it becomes others.
///
/// Behaviour, against Node: `JSON.parse`, `structuredClone`, `Object.assign`, spreads,
/// generic functions and a `Map` keep every key, its order and the identity of the
/// object.
#[test]
fn values_enter_and_leave_open_records() -> TestResult {
    verified_program("open_record_values", &[])?;
    verified_program("open_classes", &[])?;
    Ok(())
}

/// Rule (#714): an access to one key takes the record itself, and looks among the
/// undeclared properties first.
///
/// Behaviour, against Node: a key that is a named property, a value of another type
/// kept under a key, a deleted key, a key written while the object is walked, and an
/// object that refuses writes.
///
/// Type preservation: no dictionary is made for the access.
#[test]
fn one_entry_needs_no_dictionary() -> TestResult {
    let generated = verified_program("open_record_entries", &[])?;
    ensure(
        generated.contains(": SmeltKeyed<Tally>"),
        format!("a keyed access makes a dictionary:\n{generated}"),
    )?;
    verified_program("open_record_integrity", &[])?;
    Ok(())
}

/// Rule (#714): an inherited signature is read at the arguments the subtype gives
/// its generic base, and a key written through the base is written to the object.
///
/// Behaviour, against Node: a chain of generic bases, an argument that is itself a
/// parameter, one at which `T | number` is `number`, and a name that only the
/// object's own type declares. A dictionary field of a generic base is the one
/// object at the type of the base and at that of the subclass.
///
/// Type preservation: the subclass reads its own union, not the erased one.
#[test]
fn a_signature_is_inherited_at_its_arguments() -> TestResult {
    let generated = verified_program("open_record_generic_bases", &[])?;
    ensure(
        generated.contains("SmeltKeyedRecord for Kid {"),
        format!("the subclass has no typed entries:\n{generated}"),
    )?;
    verified_program("open_record_generic_views", &[])?;
    verified_program("generic_dictionary_fields", &[])?;
    Ok(())
}

/// Rule (#714): a named property of exactly the signature's type is read in its field
/// without a question, unless the program deletes by a key that may be its name or writes
/// one through a value of no static type.
///
/// Behaviour, against Node: a computed key writes the field of its name, also through a
/// dictionary view and `Object.assign`; one deleted by a computed key, through `any` or
/// by `Reflect.deleteProperty` is gone, and one written again is the last key. What a
/// write through `any` stores is what a read of any value gives.
///
/// Type preservation: the read is that of a plain field.
#[test]
fn a_property_of_the_signature_type_is_a_plain_field() -> TestResult {
    let generated = verified_program("open_field_written", &[])?;
    ensure(
        generated.contains("bag.0.smelt_cells().size.get()"),
        format!("a read of the property asks what else the object keeps:\n{generated}"),
    )?;
    verified_program("open_field_removed", &[])?;
    verified_program("open_field_removed_untyped", &[])?;
    verified_program("open_field_untyped", &[])?;
    Ok(())
}
