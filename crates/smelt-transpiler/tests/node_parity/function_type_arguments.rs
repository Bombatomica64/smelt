//! Type parameters given a function type.

use crate::common::{TestResult, ensure};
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

/// Rule (#706): a container of functions that such an instance holds has one
/// stored type wherever the program names it, and a union with the type
/// parameter keeps its generic enum there.
///
/// Behaviour, against Node: a `Map`, a `Set`, a dictionary and a list given
/// another name, or passed to a function, are the member's own, for writes on
/// both sides; the same with `T | string` as the element.
///
/// Type preservation: the instance at `number` beside it holds the enum at
/// `number`, not the carrier.
#[test]
fn a_container_of_functions_is_one_object() -> TestResult {
    verified_program("function_type_argument_containers", &[])?;
    let generated = verified_program("function_type_argument_unions", &[])?;
    ensure(
        generated.contains("l: SmeltList<SmeltUnion") && generated.contains("Many<f64>"),
        format!("the union beside the function is erased:\n{generated}"),
    )
}

/// Rule (#706): an operation on such a container answers the stored element, and
/// where it may find none the absence is its own, beside any the element has.
/// That holds for an operation that ends its block, inside a `try`, as well.
///
/// Behaviour, against Node: `find`, `pop`, `at`, a key read and an index read
/// of a list, a `Map` and a dictionary of `F`, `F | null` and
/// `F | null | undefined`, in a `try` with callbacks that throw and without; a
/// function reached through a list and a `Map` is one function to `includes`.
#[test]
fn an_operation_answers_the_stored_element_or_nothing() -> TestResult {
    verified_program("function_type_argument_aliases", &[])?;
    verified_program("function_type_argument_nullable", &[])?;
    verified_program("function_type_argument_searches", &[])?;
    Ok(())
}

/// A container of erased values searched for a value that may be absent, and
/// sorted with a comparator.
///
/// Behaviour, against Node: `includes`, `has`, `delete` and `get` find the
/// value, or the `undefined` or `null` it is; a union's list finds its arm;
/// `sort` puts each `undefined` last and asks no comparator about it.
#[test]
fn a_value_that_may_be_absent_is_searched_for_as_it_is() -> TestResult {
    verified_program("search_for_an_optional_value", &[])?;
    Ok(())
}

/// Behaviour, against Node: a generic function takes a function and an object that
/// holds functions of the same parameters, with and without a receiver.
#[test]
fn a_function_and_an_object_of_functions_settle_one_call() -> TestResult {
    verified_program("functions_and_values_of_one_call", &[]).map(drop)
}

/// Behaviour, against Node: a wrapped function of one argument run by `call` and
/// `apply`, which writes the instance it runs on.
#[test]
fn a_generic_function_wraps_one_with_a_receiver() -> TestResult {
    verified_program("wrapped_receiver_functions", &[]).map(drop)
}
