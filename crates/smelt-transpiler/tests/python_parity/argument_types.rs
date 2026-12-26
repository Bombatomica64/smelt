//! Functions and methods lowered for the types of the arguments a call gives
//! them: parameters of an abstract collection type, and type parameters with a
//! bound or constraints.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: parameters annotated with the types of
/// `collections.abc` and `typing` (`Sequence`, `Iterable`, `Mapping`, `Sized`
/// and the others), given lists, tuples, sets, dicts, text, ranges and
/// generators; what the function reads and stores is the value passed.
#[test]
fn abstract_collection_parameters() -> TestResult {
    verified_program("abstract_collection_parameters").map(|_| ())
}

/// Behaviour, against `CPython`: the builtins and list methods that take any
/// iterable, over tuples, text, dicts, sets and generators.
#[test]
fn builtins_over_any_iterable() -> TestResult {
    verified_program("builtins_over_any_iterable").map(|_| ())
}

/// Behaviour, against `CPython`: functions generic over a type parameter with
/// a bound (classes, protocols, builtins) or constraints, `type[T]`
/// parameters, and variance.
///
/// Types: a copy takes the class passed, so its result has that class's
/// members.
#[test]
fn bounded_and_constrained_functions() -> TestResult {
    verified_program("bounded_and_constrained_functions").map(|_| ())
}

/// Behaviour, against `CPython`: methods of classes generic over a parameter
/// with a bound or constraints, called through subclasses, from each other and
/// from generic functions; methods with parameters of an abstract collection
/// type; overrides that call `super()`; bound methods.
///
/// Types: a method runs as a function of the instance at the class passed, and
/// no value of the program is of no static type.
#[test]
fn bounded_and_constrained_classes() -> TestResult {
    let program = verified_program("bounded_and_constrained_classes")?;
    ensure(
        program.contains("(self_: CageBc2<DogBc2>) -> String") && !program.contains("SmeltUnknown"),
        format!("a method of `Cage[Dog]` is not one of `Cage<Dog>`:\n{program}"),
    )
}

/// Behaviour, against `CPython`: the keys of a `dict[int, V]` walked in a
/// program that also has a generator, whose generated Rust did not compile.
#[test]
fn dict_keys_beside_a_generator() -> TestResult {
    verified_program("dict_keys_beside_a_generator").map(|_| ())
}

/// Behaviour, against `CPython`: `<` and the other orders of instances, by the
/// methods their classes write: the left operand's, the reflected one of the
/// right operand, and first that of a subclass on the right.
#[test]
fn orders_of_instances() -> TestResult {
    verified_program("orders_of_instances").map(|_| ())
}

/// Behaviour, against `CPython`: protocols whose one member is `__call__`,
/// given functions, lambdas and instances, called with the names, defaults and
/// `*args` the protocol says; protocols generic over what a method or a field
/// answers.
///
/// Types: a protocol of functions is a function, so no value of the program is
/// of no static type.
#[test]
fn generic_and_callable_protocols() -> TestResult {
    let program = verified_program("generic_and_callable_protocols")?;
    ensure(
        !program.contains("SmeltUnknown"),
        format!("a protocol erases a value:\n{program}"),
    )
}

/// Behaviour, against `CPython`: functions and methods with `@overload`
/// signatures, chosen by the number, the names, the types and the literal
/// values of the arguments, and parameters that take a value or a function.
///
/// Types: a form is a function of its own types.
#[test]
fn overloaded_functions() -> TestResult {
    let program = verified_program("overloaded_functions")?;
    ensure(
        program.contains("row: SmeltPyInt, col: ()) -> Result<SmeltList<T>"),
        format!("`cell(row)` is not a function that answers a list:\n{program}"),
    )
}
