//! Class accessors and methods that answer the members of an interface.

use crate::common::{TestResult, ensure};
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

/// Behaviour, against Node: the getter and the setter of an object literal run
/// with the literal's own record as `this`, through an interface, a union of
/// records, an alias, `+=`, a spread (which copies the value) and `JSON.stringify`;
/// a getter may write its record. A setter used to be replaced by the value written.
///
/// Type preservation: `this` in both is the record, and the literal builds the
/// record struct.
#[test]
fn literal_accessors_run_on_their_record() -> TestResult {
    let program = verified_program("literal_accessor_pairs", &[])?;
    ensure(
        program.contains(".define_setter(") && program.contains(".define_getter("),
        format!("the literal's accessors are not stored in its record:\n{program}"),
    )?;
    verified_program("literal_accessor_this", &[])?;
    Ok(())
}

/// Behaviour, against Node: `Object.keys`, `in` and `JSON.stringify` tell a
/// property a literal computes from one that is missing and from one holding
/// `undefined`; an optional method, which may write its object, is called with
/// no borrow of the object held.
#[test]
fn computed_and_optional_members_keep_their_keys() -> TestResult {
    verified_program("literal_accessor_keys", &[])?;
    verified_program("optional_methods", &[])?;
    Ok(())
}

/// Behaviour, against Node: an abstract property or accessor is answered by a
/// field, a getter or a pair of a subclass, at several levels and for a generic
/// base; methods of the base read what the subclass computes, also when its
/// answer is narrower.
#[test]
fn a_subclass_answers_abstract_accessors() -> TestResult {
    verified_program("abstract_accessors", &[])?;
    verified_program("abstract_accessors_below", &[])?;
    verified_program("narrower_accessors", &[])?;
    Ok(())
}

/// Behaviour, against Node: a function assigned to a property, or given in a
/// literal, is a value of the property, also beside a getter of the same
/// signature.
///
/// Type preservation: a getter is stored as one, a function value as a value.
#[test]
fn a_function_value_is_no_getter() -> TestResult {
    let program = verified_program("function_values_beside_getters", &[])?;
    ensure(
        program.contains("SmeltAccessor::new(") && program.contains("SmeltAccessor::constant("),
        format!("a getter and a function value are stored alike:\n{program}"),
    )
}

/// Behaviour, against Node: writing a property with only a getter throws a
/// catchable `TypeError` whatever the property's type, and leaves the object as
/// it was. A value changed in place is no such write: no setter runs, and what
/// the getter answers keeps the change only if it is the same object.
#[test]
fn a_getter_refuses_a_write_and_not_a_change() -> TestResult {
    verified_program("refused_accessor_writes", &[])?;
    verified_program("values_changed_behind_getters", &[])?;
    Ok(())
}

/// Behaviour, against Node: accessors that throw are caught by the `try` around
/// the read or the write, or around the call that makes it; the error of a
/// refused write names the object's class.
#[test]
fn a_try_catches_what_an_accessor_throws() -> TestResult {
    verified_program("accessors_in_a_try", &[])?;
    Ok(())
}

/// Behaviour, against Node: a getter or a setter written in an object literal may
/// throw, with and without `this`, alone and as a pair.
#[test]
fn a_literal_accessor_may_throw() -> TestResult {
    verified_program("throwing_literal_accessors", &[])?;
    Ok(())
}

/// Behaviour, against Node: the object, the value and the setter run in order,
/// also in `+=`, `++`, `||=` and `&&=`; a setter's error reaches the caller.
#[test]
fn a_setter_runs_after_its_value() -> TestResult {
    verified_program("accessor_write_order", &[])?;
    Ok(())
}

/// Behaviour, against Node: a getter runs once for each time the source reads
/// the property, in a compound or logical assignment, in a condition and as the
/// receiver of a call, on the class and behind an interface.
#[test]
fn a_getter_runs_once_a_read() -> TestResult {
    verified_program("getter_runs", &[])?;
    Ok(())
}

/// Behaviour, against Node: the getter of a generic class, of an interface and
/// of an object literal runs once for each read, whatever a truth test, a
/// fallback or `typeof` makes of the value.
#[test]
fn generic_getter_runs() -> TestResult {
    verified_program("generic_getter_runs", &[]).map(drop)
}
