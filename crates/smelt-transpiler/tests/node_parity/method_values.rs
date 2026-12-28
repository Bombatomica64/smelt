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
