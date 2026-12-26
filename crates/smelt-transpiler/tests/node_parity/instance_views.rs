//! An object seen at an interface is that object.

use crate::common::{TestResult, ensure};
use crate::{verified_program, verify_node_parity, verify_node_parity_with};

/// Behaviour, against Node: an instance whose class holds instances of itself is
/// seen at an interface that does too, with no end to the ring: by identity, by a
/// write through either side, in lists and maps, at a generic interface and beside
/// a list of children.
///
/// Type preservation, on the same source: the view holds the instance's own cell,
/// and nothing of it is erased.
#[test]
fn instance_view_rings() -> TestResult {
    let program = verified_program(
        "instance_view_rings",
        &["rings.ts", "generic.ts", "tree.ts", "identity.ts"],
    )?;
    ensure(
        program.contains("view = Link(a.clone().0.clone().smelt_as_Link());"),
        format!("the view is not the instance's own cell:\n{program}"),
    )
}

/// Behaviour, against Node: a property written through the view, `undefined`, a
/// `delete` and an object that is no instance of the field's class are what the
/// instance has, by its keys, JSON, printing and identity.
#[test]
fn instance_view_writes() -> TestResult {
    verify_node_parity_with(
        "instance_view_writes",
        &[
            "foreign.ts",
            "stand_ins.ts",
            "subclasses.ts",
            "accessors.ts",
            "in_place.ts",
        ],
    )
}

/// Behaviour, against Node: a getter runs at each read of the property and at no
/// other time, in the order the program reads, also when nothing takes the value;
/// what it or a setter throws reaches the `catch` around the read or the write.
#[test]
fn instance_view_getters() -> TestResult {
    verify_node_parity_with(
        "instance_view_getters",
        &[
            "computed.ts",
            "order.ts",
            "direct.ts",
            "literals.ts",
            "guarded.ts",
        ],
    )
}

/// Behaviour, against Node: `this` in a method called through the view is the
/// instance, and a subclass answers with its own getters and methods.
///
/// Type preservation, on the same source: such a call runs the method itself and
/// makes no function value.
#[test]
fn instance_view_methods() -> TestResult {
    let program = verified_program(
        "instance_view_methods",
        &["bases.ts", "optional.ts", "plain.ts"],
    )?;
    ensure(
        program.contains(".grow_call("),
        format!("a method called through a view is made a function first:\n{program}"),
    )
}

/// Behaviour, against Node: a record held by a record is seen in place too, at any
/// depth, and one written through the outer view is the one read. A property the
/// object lacks is kept beside it there too.
#[test]
fn nested_record_views() -> TestResult {
    verify_node_parity_with("nested_record_views", &["shared.ts", "lacking.ts"])
}

/// The last handle on an object may be of a class it extends or of a record it is
/// seen as: a closure of the object that was kept still runs.
#[test]
fn last_handle_of_another_type() -> TestResult {
    verify_node_parity("last_handle_of_another_type")
}

/// `delete` of an optional property a subclass inherits, asked for through both.
#[test]
fn inherited_optional_deleted() -> TestResult {
    verify_node_parity("inherited_optional_deleted")
}

/// A `try` catches what a getter of a record of untyped values throws.
#[test]
fn untyped_getter_caught() -> TestResult {
    verify_node_parity("untyped_getter_caught")
}

/// Behaviour, against Node: a record below a property reaches a type through another
/// one, though it has no property, or only a method, in common with it.
#[test]
fn nested_views_through_another() -> TestResult {
    verify_node_parity("nested_views_through_another")
}

/// Behaviour, against Node: two types, one of them generic, lie between a record and
/// the type it is read as, with writes from each; and the order in which the types are
/// declared changes nothing.
#[test]
fn nested_views_two_types_between() -> TestResult {
    verify_node_parity("nested_views_two_types_between")?;
    verify_node_parity("nested_views_declared_in_reverse")
}

/// A generic record built from an instance calls the function the instance has
/// at the call, with the instance as `this`.
///
/// Planted: the function the instance had when the record was built.
#[test]
fn instance_functions_in_generic_records() -> TestResult {
    verify_node_parity("instance_functions_in_generic_records")
}

/// A getter goes on with the object: a generic record built from another runs
/// it at each read, on the object it was written for.
///
/// Planted: the value the getter had when the record was built.
#[test]
fn getters_shared_by_generic_records() -> TestResult {
    verify_node_parity("getters_shared_by_generic_records")
}
