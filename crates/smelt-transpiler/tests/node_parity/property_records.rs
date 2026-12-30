//! A property that holds a record is seen as the property of another record type
//! that holds another one: every object reached is the one that is stored.

use crate::common::{TestResult, ensure};
use crate::{verified_program, verify_node_parity};

/// Rule: a record type that holds itself is seen in place as another of its shape,
/// at every depth (`smelt_codegen_rust::structural_views::nested`).
///
/// Behaviour, against Node: a write on either side, to the property and inside it, is
/// read on the other, and `===` holds; before, the conversion copied the whole chain.
/// Type preservation: no value of the program is erased by it.
#[test]
fn a_recursive_record_is_seen_as_another_of_its_shape() -> TestResult {
    let program = verified_program("property_record_recursive", &[])?;
    for struct_text in [
        "struct AInner {\n    v: f64,\n    next: Option<A>,",
        "struct BInner {\n    v: f64,\n    next: Option<B>,",
    ] {
        ensure(
            program.contains(struct_text),
            format!("each type keeps its own property: {struct_text}"),
        )?;
    }
    Ok(())
}

/// Records that hold each other are judged together, a cycle of objects included.
#[test]
fn records_that_hold_each_other_are_seen_as_two_others() -> TestResult {
    verify_node_parity("property_record_mutual")
}

/// An object that is no instance of the property's class is stored through the view
/// all the same: every reader of any value sees it, and a call that needs the class
/// throws a `TypeError`.
#[test]
fn a_class_instance_is_seen_as_an_interface_through_a_property() -> TestResult {
    let program = verified_program("property_record_class", &[])?;
    ensure(
        program.contains("struct HolderInner {\n    held: Animal,"),
        "the class keeps its property's type",
    )
}

/// The property of a subclass seen as one of its base: an instance of another
/// subclass may be stored through it.
#[test]
fn a_subclass_is_seen_as_its_base_through_a_property() -> TestResult {
    verify_node_parity("property_record_subclass")
}

/// Printing the view prints the object.
#[test]
fn a_view_of_a_class_property_prints_the_class() -> TestResult {
    verify_node_parity("property_record_printed")
}

/// Each arm of a union enters the arm of the other union it fits, as the object it
/// is, also where the other union has more arms.
#[test]
fn a_union_of_records_is_seen_as_another_union() -> TestResult {
    verify_node_parity("property_record_union")
}

/// The same where the property may also hold a string, a list or `null`, and where one
/// of the records is a class: its method is not one of a plain object put there.
#[test]
fn a_property_of_records_and_other_values_keeps_an_object_of_another_type() -> TestResult {
    let program = verified_program("property_record_mixed", &[])?;
    ensure(
        !program.contains("struct MarkInner {\n    at: SmeltUnknown"),
        "the property keeps its union",
    )
}

/// A record seen as a second type and from there as a third is one object under all
/// three.
#[test]
fn an_optional_record_is_seen_through_three_types() -> TestResult {
    verify_node_parity("property_record_optional")
}

/// A property of a generic record at the same type argument.
#[test]
fn a_generic_record_is_seen_as_another_through_a_property() -> TestResult {
    verify_node_parity("property_record_generic")
}

/// A generic record moved through a view that shows less of it is the same object,
/// and an object of the view alone is kept as it is.
#[test]
fn a_generic_record_written_through_a_view_is_the_same() -> TestResult {
    verify_node_parity("property_record_generic_back")
}

/// The same for a recursive generic record.
#[test]
fn a_recursive_generic_record_is_relinked_through_a_view() -> TestResult {
    verify_node_parity("property_record_generic_chain")
}

/// The object behind the view is of a third type, with a type argument that
/// neither the view nor the property states.
#[test]
fn an_object_of_a_third_generic_type_is_stored_as_it_is() -> TestResult {
    verify_node_parity("property_record_generic_through")
}

/// An assertion from the view back to the generic record is the same object.
#[test]
fn a_view_asserted_to_its_generic_record_is_the_same() -> TestResult {
    verify_node_parity("property_record_generic_asserted")
}

/// The object crosses calls of callbacks and an `await` as it is.
#[test]
fn a_property_seen_in_a_callback_is_the_stored_one() -> TestResult {
    verify_node_parity("property_record_callbacks")
}

/// A spread and `Object.assign` share what the object holds, `structuredClone` does
/// not.
#[test]
fn a_copy_of_a_view_shares_what_the_object_holds() -> TestResult {
    verify_node_parity("property_record_copies")
}

/// A generic closure `add(items, item)` puts the caller's own object among the items.
#[test]
fn a_generic_closure_keeps_the_record_it_is_given() -> TestResult {
    verify_node_parity("property_record_generic_closure")
}

/// Rule: A method called on a property that holds an object of another type is that
/// object's own of the same name, with its arguments, its result and what it throws. An
/// object that has none throws a `TypeError`, and an instance runs the class's.
#[test]
fn a_method_of_a_kept_object_is_its_own() -> TestResult {
    for use_ in ["method", "async_method", "accessor", "arguments", "results"] {
        let program = verified_program(&format!("kept_object_{use_}"), &[])?;
        ensure(
            program.contains("struct HolderInner {\n    shape: Shape,"),
            format!("`{use_}`: the property stores a `Shape`"),
        )?;
        ensure(
            program.contains("= smelt_stood_for(&self.0) { return "),
            format!("`{use_}`: the method asks for the object kept"),
        )?;
    }
    Ok(())
}
