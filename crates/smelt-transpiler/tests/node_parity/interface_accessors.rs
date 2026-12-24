//! Class accessors and methods that answer the members of an interface.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against Node: a class with a getter is read through an interface
/// by an arrow held in a constant, a nested arrow, a field, an array, a rest
/// parameter and a type parameter's bound; and an abstract getter through the
/// class that declares it. Each read runs the getter.
#[test]
fn a_getter_is_read_behind_an_interface() -> TestResult {
    verified_program("getters_behind_interfaces", &[])?;
    Ok(())
}

/// Behaviour, against Node: a getter, own or inherited, satisfies the property
/// of an implemented interface, a static member of the name does not count, and
/// a write, `+=` and `++` through the interface run the setter.
#[test]
fn an_accessor_satisfies_an_interface_property() -> TestResult {
    verified_program("interfaces_answered_by_accessors", &[])?;
    Ok(())
}

/// Behaviour, against Node: an interface member of function type, declared as a
/// method or as a property, is answered by a method, a getter, a field or a
/// literal; called, kept as a value and passed as a callback.
#[test]
fn a_function_member_is_answered_by_any_member() -> TestResult {
    verified_program("function_members_behind_interfaces", &[])?;
    Ok(())
}
