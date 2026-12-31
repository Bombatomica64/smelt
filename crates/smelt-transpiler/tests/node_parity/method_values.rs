//! A class method read as a value.

use crate::common::{TestResult, ensure};
use crate::{verified_program, verify_node_parity};

/// The read is returned, passed, or answered by a subclass, in a program with no
/// other erased value: it was refused wherever it was not assigned first.
#[test]
fn returned_method_value() -> TestResult {
    verify_node_parity("returned_method_value")
}

/// Behaviour, against Node: a bound method changes the list, map, set and
/// dictionary its caller passes, calls the callback it is given, takes a rest
/// list, and answers, throws and settles as the method does; two reads of one
/// method are one function.
///
/// Type preservation: at a slot with a function type the method is a closure of
/// that type, never an erased function.
///
/// Planted defects (2026-12-27, each restored after): the method erased and
/// narrowed again, which copied the dictionary; the callback not lent.
#[test]
fn a_bound_method_takes_its_arguments_as_the_method_does() -> TestResult {
    let program = verified_program("bound_method_arguments", &[])?;
    ensure(
        program.contains(
            "let smelt_receiver = shelf.clone(); let smelt_method = ::std::rc::Rc::new(move |smelt_arg0: &",
        ),
        format!("a method value is erased in:\n{program}"),
    )
}

/// Behaviour, against Node: a bound generic method pushes to, reverses and
/// splices the caller's list of callbacks, whose type is not the method's, and
/// each element stays the function the caller put in, however often the list is
/// changed from both sides.
///
/// Planted defects (2026-12-27, each restored after): the list copied; a
/// function converted back wrapped again instead of put back, which overflows
/// the stack in the 60,001 rounds.
#[test]
fn a_bound_generic_method_shares_the_list_of_callbacks() -> TestResult {
    let program = verified_program("bound_method_function_lists", &[])?;
    ensure(
        program.contains(".into_linked_function_list("),
        format!("no list of functions is linked in:\n{program}"),
    )
}

/// Behaviour, against Node: a method taken as a value runs on the receiver its
/// call names (`call`, `apply`, `bind`, a function it is passed to, `any`), a
/// method a subclass overrides, one of a generic class and one of a class
/// without shared state included; and on the instance it was read from where
/// the call names none.
///
/// Type preservation, on the same source: the value keeps its own type.
#[test]
fn a_method_value_runs_on_the_receiver_of_its_call() -> TestResult {
    let program = verified_program("method_values_on_receivers", &[])?;
    ensure(
        program.contains("let add: ::std::rc::Rc<dyn Fn(f64, JsString) -> JsString>"),
        format!("a method value is erased in:\n{program}"),
    )
}

/// Behaviour, against Node: an arrow keeps the `this` of where it is written,
/// in a class field and in an object literal, sync and async, when it is read
/// as a value and stored in another object, called with `call`, `apply` or
/// `bind`, handed on, or erased. Near misses on the same source: a method takes
/// the receiver of its call, and `bind` fixes it for good.
#[test]
fn an_arrow_read_as_a_value_keeps_its_this() -> TestResult {
    verify_node_parity("arrows_keep_their_this")
}

/// Behaviour, against Node: a method or an arrow field handed straight to a
/// list operation (`map`, `filter`, `reduce`, `sort`, `some`, `find`,
/// `forEach`) is called for each element, and what it throws reaches the `try`
/// around the operation. It was refused unless a variable held it first.
///
/// Type preservation: the method is stored at its own function type.
#[test]
fn a_method_is_a_list_callback() -> TestResult {
    let program = verified_program("methods_as_list_callbacks", &[])?;
    ensure(
        program.contains("smelt_receiver.even(smelt_arg0)) as ::std::rc::Rc<dyn Fn(f64) -> bool>"),
        format!("a method handed to a list operation is erased in:\n{program}"),
    )
}

/// Behaviour, against Node: a method called on a table, a list, a dictionary or
/// another class that holds it answers there. A holder that is no instance of
/// the method's class stopped the program with a `TypeError`.
#[test]
fn a_method_answers_in_a_handler_table() -> TestResult {
    verify_node_parity("method_values_in_handler_tables")
}

/// Behaviour, against Node, and structure: a method that uses no instance asks
/// no call for one.
#[test]
fn a_method_that_uses_no_instance_asks_for_none() -> TestResult {
    let program = verified_program("method_values_unused_instance", &[])?;
    ensure(
        !program.contains("smelt_called_on"),
        format!("an instance is asked for in:\n{program}"),
    )
}

/// Behaviour, against Node: a method some subclass overrides, read off the base
/// class, runs on the receiver of its call, in a program with no other method
/// value.
#[test]
fn an_overridden_method_value_runs_on_its_receiver() -> TestResult {
    verify_node_parity("overridden_method_values")
}

/// Behaviour, against Node: so does the method that overrides it, read off the
/// subclass, in a program of its own.
#[test]
fn an_overriding_method_value_runs_on_its_receiver() -> TestResult {
    verify_node_parity("overriding_method_values")
}

/// Behaviour, against Node: a call inside a closure names the receiver as well
/// as one of the module, in a program where every such call is in a closure.
#[test]
fn a_closure_names_the_receiver_of_a_method_value() -> TestResult {
    verify_node_parity("method_values_called_in_closures")
}

/// Behaviour, against Node: an async method called in a `map` answers its
/// promises, a rejection included. The generated crate did not compile.
#[test]
fn an_async_method_is_called_in_a_list_callback() -> TestResult {
    verify_node_parity("async_methods_in_list_callbacks")
}

/// Behaviour, against Node: a call that names an object with a getter for a
/// field of the class does not run the getter to ask whether it is an instance.
#[test]
fn a_method_value_runs_no_getter_it_does_not_read() -> TestResult {
    verify_node_parity("method_values_beside_accessors")
}

/// Behaviour, against Node: a method a subclass overrides, read off an instance
/// of the class itself, runs its own body on the subclass instance a `call`,
/// an `apply` or a `bind` names; read off a subclass, the override. So does
/// `super.m` read as a value. The override ran in each case.
#[test]
fn a_method_value_is_the_one_its_instance_had() -> TestResult {
    verify_node_parity("method_values_of_overridden_methods")
}

/// Behaviour, against Node: `super.m` read as a value runs the ancestor's own
/// body on the instance a call names, an instance of the ancestor itself
/// included, also for a generic ancestor and a method that throws. It ran on
/// the instance it was read in.
#[test]
fn a_super_method_value_runs_on_the_instance_named() -> TestResult {
    verify_node_parity("super_methods_as_values")
}
