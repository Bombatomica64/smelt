//! What a value typed `Any` answers when it holds an instance or a function of the
//! program: its attributes, by name or by a text, and its calls, whatever they pass.

use crate::common::{TestResult, ensure};
use crate::{verified_difference, verified_program};

/// Behaviour, against `CPython`: fields, properties, class attributes and those of a
/// subclass, read, stored and updated.
#[test]
fn untyped_instance_attributes() -> TestResult {
    verified_program("untyped_instance_attributes").map(drop)
}

/// Behaviour, against `CPython`: chains, methods read as values, values without the
/// attribute, `getattr`, `hasattr` and `setattr`.
#[test]
fn untyped_attributes_asked_by_name() -> TestResult {
    verified_program("untyped_attributes_asked_by_name").map(drop)
}

/// Behaviour, against `CPython`: a generic class, a property that raises, a named tuple
/// and an exception.
#[test]
fn untyped_attributes_of_other_classes() -> TestResult {
    verified_program("untyped_attributes_of_other_classes").map(drop)
}

/// A store that the class has no typed place for raises, where `CPython` keeps the value
/// (`docs/python-differences.md`).
#[test]
fn untyped_attributes_of_another_type() -> TestResult {
    verified_difference("untyped_attributes_of_another_type").map(drop)
}

/// Behaviour, against `CPython`: an `object` that `isinstance` finds to be one of two
/// classes has what both have.
#[test]
fn isinstance_of_two_classes() -> TestResult {
    verified_program("isinstance_of_two_classes").map(drop)
}

/// Behaviour, against `CPython`: defaults, names, `*items` and `**names` of functions,
/// lambdas, instances with a `__call__` and methods, and the errors of a call that does
/// not fit.
#[test]
fn untyped_calls_bound_by_the_function() -> TestResult {
    verified_program("untyped_calls_bound_by_the_function").map(drop)
}

/// Behaviour, against `CPython`: `Callable[..., R]` as a parameter, in a container and
/// in a variable, and `Callable` alone.
#[test]
fn callables_that_take_anything() -> TestResult {
    verified_program("callables_that_take_anything").map(drop)
}

/// Behaviour, against `CPython`: a wrapper sees what the call passes, no default of the
/// function included, on a function and on a method.
#[test]
fn decorators_that_take_anything() -> TestResult {
    verified_program("decorators_that_take_anything").map(drop)
}

/// Behaviour, against `CPython`, and the generated types: a generic function that makes
/// a lambda or a wrapper stays generic in a program that notes its functions.
#[test]
fn described_functions_stay_generic() -> TestResult {
    let source = verified_program("described_functions_stay_generic")?;
    for generic in ["fn lifted<T: ", "fn loud_int_optional_int<R: "] {
        ensure(
            source.contains(generic),
            "a function that is described keeps its type parameters",
        )?;
    }
    Ok(())
}

/// Behaviour, against `CPython`: a function and a method with a constrained type
/// parameter, passed on, answer a call with as many arguments as the run tells.
#[test]
fn generic_functions_as_values() -> TestResult {
    verified_program("generic_functions_as_values").map(drop)
}

/// Behaviour, against `CPython`: a generic function stored in a variable, a container, a
/// field or a parameter of type `Any` hands an `int` on as an `int`.
#[test]
fn generic_functions_held_at_any() -> TestResult {
    verified_program("generic_functions_held_at_any").map(drop)
}

/// Behaviour, against `CPython`: a call of an `Any` that unpacks what it passes reads how
/// the function binds it, also where no other call of the program does.
#[test]
fn untyped_call_with_unpacked_arguments() -> TestResult {
    verified_program("untyped_call_with_unpacked_arguments").map(drop)
}

/// Behaviour, against `CPython`: after `isinstance(x, Box)` of an `object`, `x.n` is an
/// attribute of the generic class, whatever its type argument is. It was refused.
#[test]
fn generic_classes_read_in_objects() -> TestResult {
    verified_program("generic_classes_read_in_objects").map(drop)
}

/// Behaviour, against `CPython`: a class pattern takes an instance of a generic class from
/// an `object` at any type argument. It used to raise `expected Pair, got Pair`.
#[test]
fn generic_classes_matched_in_objects() -> TestResult {
    verified_program("generic_classes_matched_in_objects").map(drop)
}

/// Behaviour, against `CPython`: `Box[int]` and `Box[str]` compare by the `__eq__` their
/// class writes, the one of the lower class first, and by the fields of a dataclass.
#[test]
fn equality_at_other_type_arguments() -> TestResult {
    verified_program("equality_at_other_type_arguments").map(drop)
}

/// The same of two that are each in a union.
#[test]
fn generic_classes_in_two_unions() -> TestResult {
    verified_program("generic_classes_in_two_unions").map(drop)
}
