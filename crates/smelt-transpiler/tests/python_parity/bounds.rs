//! Type parameters with a bound: a function or a class that has one is one Rust
//! generic with a trait, in the module that writes it.

use super::class_methods_across_modules::verified_modules_sources;
use crate::common::{TestResult, ensure};
use crate::verified_program;

/// The signature of each generated function called `name`.
fn signatures<'text>(sources: &'text str, name: &str) -> Vec<&'text str> {
    let (generic, plain) = (format!("fn {name}<"), format!("fn {name}("));
    sources
        .lines()
        .filter(|line| line.contains(&generic) || line.contains(&plain))
        .collect()
}

/// Check that `name` is one function of the program, over a parameter that
/// `bounds` starts.
fn is_one_generic(sources: &str, name: &str, bounds: &str) -> TestResult {
    let found = signatures(sources, name);
    ensure(
        matches!(found.as_slice(), [only] if only.contains(&format!("fn {name}<{bounds}"))),
        format!("`{name}` is not one generic with `{bounds}`: {found:#?}"),
    )
}

/// Behaviour, against `CPython`: functions bounded by a protocol and by `int`,
/// called from two modules, from one, and from none.
///
/// Types: one definition of each, with the trait of its bound, in the module
/// that writes it; one that nothing calls has it as well.
#[test]
fn bounded_functions() -> TestResult {
    let sources = verified_modules_sources("bounded_functions")?;
    is_one_generic(&sources, "label", "A: NamedLike + ")?;
    is_one_generic(&sources, "never", "A: NamedLike + ")?;
    is_one_generic(&sources, "rename_twice", "A: NamedLike + ")?;
    is_one_generic(&sources, "smallest", "N: ")
}

/// Behaviour, against `CPython`: `<`, `+`, `+=`, `len()`, `abs()` and hashing
/// of values of a type parameter whose bound has them: the methods of the class
/// given, a subclass that writes `__lt__` again, the reflected method of the right
/// operand, `NaN`, a method that raises, and the `TypeError` for two values
/// that have no order.
///
/// Types: each function is one generic.
#[test]
fn operators_of_type_parameters() -> TestResult {
    let sources = verified_program("operators_of_type_parameters")?;
    for name in [
        "small", "below", "least", "unused", "size", "longer", "reach", "twice", "grow",
    ] {
        let found = signatures(&sources, name);
        ensure(
            matches!(found.as_slice(), [only] if only.contains("SmeltPyTyped")),
            format!("`{name}` is not one generic: {found:#?}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against `CPython`: `sorted`, `list.sort`, `min` and `max` of values
/// of an ordered type parameter: numbers with a `NaN`, strings, tuples, and
/// instances of a class with `__lt__` and of one below it that writes its own.
///
/// Types: each function is one generic.
#[test]
fn ordering_builtins_of_type_parameters() -> TestResult {
    let sources = verified_program("ordering_builtins_of_type_parameters")?;
    for name in [
        "top",
        "small",
        "pick",
        "ranked",
        "unused",
        "places",
        "place_of_least",
    ] {
        is_one_generic(&sources, name, "T: ")?;
    }
    Ok(())
}

/// Behaviour, against `CPython`: the same builtins on instances of a class with
/// `__lt__`, on tuples and lists, and by a key that is such an instance; a
/// comparison that raises leaves every item in the list.
#[test]
fn values_that_order_themselves() -> TestResult {
    verified_program("values_that_order_themselves").map(|_| ())
}

/// Behaviour, against `CPython`: bounds of a builtin type (`N: int`, `X: float`,
/// `S: str`), whose value keeps the type the caller gave; an `Any` given for
/// one is read at it.
///
/// Types: a value is of its bound, so a function that reads it there raises
/// nothing. A `float` alone may be an `int` past its range.
#[test]
fn builtin_bounds() -> TestResult {
    let sources = verified_program("builtin_bounds")?;
    for (name, answer) in [("add1", "SmeltPyInt"), ("keep", "N"), ("shout", "S")] {
        is_one_generic(&sources, name, "")?;
        let found = signatures(&sources, name);
        ensure(
            found
                .iter()
                .all(|line| line.ends_with(&format!("-> {answer} {{"))),
            format!("`{name}` does not answer `{answer}`: {found:#?}"),
        )?;
    }
    is_one_generic(&sources, "shifted", "N: ")?;
    let found = signatures(&sources, "shifted");
    ensure(
        found.iter().all(|line| line.contains("-> Result<f64")),
        format!("an `int` past the range of a `float` cannot be raised: {found:#?}"),
    )?;
    Ok(())
}

/// Behaviour, against `CPython`: three classes that each write `A` with a bound
/// of its own, and functions given values of type `Any`.
///
/// Types: each class carries the trait of the bound it writes.
#[test]
fn bounds_of_one_name() -> TestResult {
    let sources = verified_program("bounds_of_one_name")?;
    for (class, bound) in [
        ("Shelf", "NamedLike"),
        ("Wood", "TreeLike"),
        ("Rack", "Clone"),
    ] {
        let has_bound = sources.lines().any(|line| {
            line.starts_with(&format!("impl<A: {bound} + "))
                && line.ends_with(&format!("> {class}<A> {{"))
        });
        ensure(has_bound, format!("`{class}` has no `A: {bound}`"))?;
    }
    Ok(())
}

/// Behaviour, against `CPython`: functions and a method with constraints, ones
/// over collections and one that takes a class, which are copied for a type.
///
/// Types: a copy says the type in its name, and a function with constraints has
/// one for each, called or not.
#[test]
fn copies_and_their_names() -> TestResult {
    let sources = verified_program("copies_and_their_names")?;
    for name in [
        "dup_str",
        "never_int",
        "never_str",
        "pair_int_str",
        "scale_int",
        "scale_float",
        "last_tuple",
        "total_tuple",
        "make_http_client",
        "acc_add_int",
        "acc_add_str",
    ] {
        let found = signatures(&sources, name);
        ensure(
            found.len() == 1,
            format!("no one copy `{name}`: {found:#?}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against `CPython`: fields, class variables, properties, `len()`,
/// `<` and methods of a bound's class, a method a subclass answers itself from, and
/// a subclass given to classes with that bound.
#[test]
fn members_through_bounds() -> TestResult {
    let sources = verified_program("members_through_bounds")?;
    is_one_generic(&sources, "describe", "A: BaseLike + ")?;
    is_one_generic(&sources, "base_of", "A: BaseLike + ")
}

/// Behaviour, against `CPython`: fields and properties written through a bound,
/// in functions, methods and closures, on the instance the caller holds; a
/// setter that a subclass writes again, and one that raises.
#[test]
fn writes_through_bounds() -> TestResult {
    let sources = verified_program("writes_through_bounds")?;
    for name in ["touch", "raise_level", "guarded", "never", "later"] {
        is_one_generic(&sources, name, "A: BaseLike + ")?;
    }
    Ok(())
}

/// Behaviour, against `CPython`: a protocol's property that one class fills by
/// a property that can raise and another by a field, read and written in
/// generic functions, one of which keeps its values in a set; a protocol's method
/// that one class raises in.
#[test]
fn protocol_properties_through_bounds() -> TestResult {
    let sources = verified_program("protocol_properties_through_bounds")?;
    is_one_generic(&sources, "hit", "A: NamedLike + ")?;
    is_one_generic(&sources, "safe_name", "A: NamedLike + ")?;
    is_one_generic(&sources, "best", "S: ScorerLike + ")
}

/// Behaviour, against `CPython`: an attribute that a subclass gives as a
/// property, read and written through a bound that is the class above it.
#[test]
fn overridden_attributes_through_bounds() -> TestResult {
    let sources = verified_program("overridden_attributes_through_bounds")?;
    is_one_generic(&sources, "grow", "S: ShapeLike + ")?;
    is_one_generic(&sources, "total", "S: ShapeLike + ")
}

/// Behaviour, against `CPython`: a value of a type parameter where its bound class
/// is wanted, as an argument, a stored item, a field, a return value and a
/// capture, is the caller's object: what is written to it is seen, `is` and
/// `isinstance` answer for it, and its own overrides run.
///
/// Types: each function is one generic, whose trait answers the value as the
/// class.
#[test]
fn values_held_as_their_class_bound() -> TestResult {
    let sources = verified_program("values_held_as_their_class_bound")?;
    for name in [
        "passes",
        "registers",
        "lists",
        "keyed",
        "picks",
        "in_closure",
    ] {
        is_one_generic(&sources, name, "A: BaseLike + ")?;
    }
    is_one_generic(&sources, "passes_sub", "A: SubLike + ")?;
    is_one_generic(&sources, "passes_named", "A: NamedLike + ")
}

/// Behaviour, against `CPython`: the same in every kind of slot: both arms of a
/// conditional, dataclass fields, list and dict methods, a tuple, an optional,
/// a comprehension, a generator, `==` and `is`.
///
/// Types: each function is one generic.
#[test]
fn slots_that_take_a_bound() -> TestResult {
    let sources = verified_program("slots_that_take_a_bound")?;
    for name in [
        "either", "picked", "held", "keyed", "paired", "yields", "comp", "sequence", "equal",
    ] {
        is_one_generic(&sources, name, "A: BaseLike + ")?;
    }
    Ok(())
}

/// Behaviour, against `CPython`: the same for a protocol bound, given classes with
/// more members than the protocol: a function that takes the protocol writes to
/// the caller's object, keeps it, and runs its methods.
///
/// Types: each function is one generic, and a class without the protocol's
/// members has none of its trait.
#[test]
fn values_held_as_their_protocol() -> TestResult {
    let sources = verified_program("values_held_as_their_protocol")?;
    is_one_generic(&sources, "owns", "A: NamedLike + ")?;
    is_one_generic(&sources, "spread", "A: NamedLike + ")?;
    is_one_generic(&sources, "through", "A: CountedLike + ")?;
    ensure(
        !sources.contains("impl NamedLike for Owner"),
        "`Owner` has no `name`, and is no `Named`",
    )
}

/// Behaviour, against `CPython`: functions constrained to `int` and `str` that
/// compare, sort and forward their values, and ones that call a function which
/// adds them.
///
/// Types: ordering is asked of the type argument, so such a function is one
/// generic. `+` answers a type of its own, so one that adds, or calls one that
/// does, has a copy for each constraint.
#[test]
fn constraints_that_order() -> TestResult {
    let sources = verified_program("constraints_that_order")?;
    for (name, param) in [
        ("low", "K: "),
        ("forwards", "K: "),
        ("clamp", "N: "),
        ("biggest", "K: "),
        ("ordered", "K: "),
        ("never", "K: "),
        ("wrapped", "K: "),
        ("kept", "K: "),
        ("least", "N: "),
        ("joined", "N: "),
        ("smallest", "N: "),
    ] {
        is_one_generic(&sources, name, param)?;
    }
    for name in ["dup_int", "dup_str", "hands_int", "twice_str", "lists_int"] {
        let found = signatures(&sources, name);
        ensure(
            found.len() == 1,
            format!("no one copy `{name}`: {found:#?}"),
        )?;
    }
    Ok(())
}
