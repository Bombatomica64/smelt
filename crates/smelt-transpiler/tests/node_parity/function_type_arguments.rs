//! Type parameters given a function type.

use crate::common::TestResult;
use crate::verified_program;

/// Rule (#706): a type parameter given a function, or a function that can be
/// absent, holds the erased value for that instance.
///
/// Behaviour, against Node: a function and an absent one passed through generic
/// functions and a class compare, print and answer `typeof` as they are. In the
/// second program no call passes a function: only the type arguments say it.
#[test]
fn a_function_that_can_be_absent_is_a_type_argument() -> TestResult {
    verified_program("absent_function_arguments", &[])?;
    verified_program("absent_functions_alone", &[])?;
    Ok(())
}

/// Rule (#706): a class instantiated at a function type is one instance wherever
/// the program names it: its constructor, methods, callbacks and subclasses.
///
/// Behaviour, against Node: functions put in come back as the same functions, and
/// a class or an interface of `unknown` takes and answers its values the same way.
#[test]
fn a_class_holds_functions() -> TestResult {
    verified_program("function_type_arguments", &[])?;
    Ok(())
}

/// Rule (#706): what an operation does to a member of such an instance it does to
/// the value the object was given.
///
/// Behaviour, against Node: a list, a record, a `Map` and a `Set` of functions
/// held by a class are the caller's; an object seen as a generic interface is
/// that object.
#[test]
fn what_holds_functions_is_shared() -> TestResult {
    verified_program("function_type_argument_lists", &[])?;
    verified_program("function_type_argument_objects", &[])?;
    Ok(())
}
