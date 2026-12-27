//! Values that cross between typed and untyped code: containers of functions,
//! iterables, generators, copies, statics, and the slots methods are called by.

use crate::common::TestResult;
use crate::verified_program;

/// Untyped code hands a list, record, `Map` or `Set` of functions to a class
/// that keeps it: both hold the one container, and a function read back from it
/// can be called.
#[test]
fn containers_of_functions_from_untyped() -> TestResult {
    verified_program("containers_of_functions_from_untyped", &[]).map(drop)
}

/// Spreading, destructuring or walking an untyped value asks its
/// `[Symbol.iterator]`, own or of its class; a throw of the iteration reaches
/// the surrounding `catch`.
#[test]
fn erased_iterable_instances() -> TestResult {
    verified_program("erased_iterable_instances", &[]).map(drop)
}

/// A generator behind `any` answers `next(value)`, `return` and `throw`, and a
/// destructuring closes it. An iterator of a collection has no `return`.
#[test]
fn erased_generator_protocol() -> TestResult {
    verified_program("erased_generator_protocol", &[]).map(drop)
}

/// A value sent to a generator through `any` takes the type the body receives,
/// objects and lists included, and the last step holds the value handed to
/// `return(v)` unless a `finally` returned its own, even a 0 or nothing.
#[test]
fn erased_generator_values() -> TestResult {
    verified_program("erased_generator_values", &[]).map(drop)
}

/// A generator inherited from a generic base is driven at the types the
/// subclass gives the base, whose parameters its `impl` does not name.
#[test]
fn inherited_generators_as_any() -> TestResult {
    verified_program("inherited_generators_as_any", &[]).map(drop)
}

/// `{ ...x }`, `{ a, ...rest } = x` and `Object.assign` of an untyped value
/// copy the properties it owns: no method of its class, no inherited property,
/// no hidden state of a built-in.
#[test]
fn erased_copies_own_properties() -> TestResult {
    verified_program("erased_copies_own_properties", &[]).map(drop)
}

/// `instance.constructor` of an untyped instance is its class: the statics are
/// read and written there, inherited ones included.
#[test]
fn erased_constructor_statics() -> TestResult {
    verified_program("erased_constructor_statics", &[]).map(drop)
}

/// An error subclass lists `name` among its keys where the first class that
/// declares or assigns it puts it.
#[test]
fn error_name_key_order() -> TestResult {
    verified_program("error_name_key_order", &[]).map(drop)
}

/// `Math.max(...x)` takes any iterable, and `for..of` over a union with a
/// `Set` or `Map` walks the member it holds.
#[test]
fn iterables_spread_and_walked() -> TestResult {
    verified_program("iterables_spread_and_walked", &[]).map(drop)
}

/// Functions of the same name in sibling blocks, and one shadowing an outer.
#[test]
fn block_functions() -> TestResult {
    verified_program("block_functions", &[]).map(drop)
}

/// `for..of` over a union of an array, a `Set` or a `Map` reads the member it
/// holds at each step: the body may add to it, remove from it or leave.
#[test]
fn union_iterables_walked_live() -> TestResult {
    verified_program("union_iterables_walked_live", &[]).map(drop)
}

/// `{ z: 1, ...untyped }` keeps the spread's values as they are, whatever the
/// types of the literal's own.
#[test]
fn untyped_spread_keeps_values() -> TestResult {
    verified_program("untyped_spread_keeps_values", &[]).map(drop)
}

/// `forEach` on an untyped value calls the one the value has, with every
/// argument that one passes.
#[test]
fn erased_for_each() -> TestResult {
    verified_program("erased_for_each", &[]).map(drop)
}

/// A method reached through an abstract declaration or a structural type may
/// declare more optional parameters, a rest or single ones for a rest, and an
/// async one may settle with a narrower type than the slot's promise.
#[test]
fn method_slots_with_other_parameters() -> TestResult {
    verified_program("method_slots_with_other_parameters", &[]).map(drop)
}

/// An override that returns a subclass answers it through the base's method,
/// through its own and through `any`.
#[test]
fn covariant_method_overrides() -> TestResult {
    verified_program("covariant_method_overrides", &[]).map(drop)
}

/// `shape?.area()` where the class of `shape` leaves `area` abstract calls the
/// subclass's method, once, and its throw reaches the surrounding `catch`.
#[test]
fn optional_abstract_methods() -> TestResult {
    verified_program("optional_abstract_methods", &[]).map(drop)
}

/// `Object.values` and `Object.entries` list what `Object.keys` lists: not an
/// error's `message`, nor the hidden state of a built-in.
#[test]
fn enumerable_values_and_entries() -> TestResult {
    verified_program("enumerable_values_and_entries", &[]).map(drop)
}

/// An async function held at a wider result type settles its promise in the
/// same turn as the function itself.
#[test]
fn async_function_at_wider_promise() -> TestResult {
    verified_program("async_function_at_wider_promise", &[]).map(drop)
}
