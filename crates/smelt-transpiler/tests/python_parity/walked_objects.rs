//! Objects that say what is in them by an `__iter__`, and methods that are generators.
//!
//! `yield` in a method was refused on main, and so was a loop over an object of a class that
//! writes `__iter__`.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: loops, comprehensions, unpacking, `in`, folds and the
/// built-in functions over classes whose `__iter__` is a generator, answers one, or answers
/// an object with a `__next__`.
#[test]
fn an_object_is_walked_by_its_iter() -> TestResult {
    verified_program("objects_walked_by_their_iter")?;
    verified_program("iter_of_each_iterable").map(drop)
}

/// Behaviour, against `CPython`: a generator method called on its class, a base, a bounded
/// type parameter, a protocol, a union, an `Any` and as a value; what its body raises comes
/// at a resume, not at the call.
#[test]
fn a_method_may_be_a_generator() -> TestResult {
    verified_program("generator_methods_through_receivers")?;
    let program = verified_program("generator_methods_of_a_bound")?;
    ensure(
        program.contains("fn longest<T: WalksLike"),
        "a bound with a generator method is no trait of its type parameter",
    )?;
    verified_program("recursive_generator_method_of_a_generic_class").map(drop)
}

/// Behaviour, against `CPython`: tuples, dictionaries, sets, objects, ranges, texts and
/// generators of a narrower type, whose return value is that of the expression.
#[test]
fn yield_from_takes_any_iterable() -> TestResult {
    verified_program("yield_from_any_iterable").map(drop)
}

/// Behaviour, against `CPython`: `next(items, None)` of generators, objects and an `Any`,
/// with the default evaluated before the resume.
#[test]
fn next_answers_a_default_of_any_type() -> TestResult {
    verified_program("next_with_a_default_of_another_type")?;
    verified_program("next_of_floats_with_an_int_default").map(drop)
}

/// Behaviour, against `CPython`: `any` over an endless generator asks for no item after the
/// one that decides. On main the program did not compile.
#[test]
fn a_fold_stops_a_generator_where_it_is_decided() -> TestResult {
    verified_program("fold_of_an_endless_generator").map(drop)
}
