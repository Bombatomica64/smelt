//! Which type parameters a function keeps, read from what its body does with
//! them (`smelt-codegen-rust`'s `type_param_uses`).

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Rule: a function whose body only hands its `value: T` to a callback stays
/// generic, and a call passes the value at its own type. The callback's result
/// is `unknown` in the slot, which says nothing about `T`: the call converts
/// that result and nothing else.
///
/// Behaviour, against Node: every kind of value, a callback that captures and
/// writes, one that throws, a generic function that hands its parameter on, a
/// class, a factory made at two types, a value stored as `unknown`, a bound,
/// and an API that is `unknown` in the source.
#[test]
fn a_value_and_its_callback_share_a_type_parameter() -> TestResult {
    let program = verified_program("type_parameter_values", &[])?;
    for name in ["check", "both", "nested", "key_count", "holder", "remember"] {
        ensure(
            program.contains(&format!("fn {name}<T: ")),
            format!("`{name}` is not generic:\n{program}"),
        )?;
    }
    ensure(
        program.contains("check::<_, _, SmeltOwnAbsence>(&2.0, "),
        format!("a call does not pass its number as it is:\n{program}"),
    )?;
    let erased = ["check", "both", "nested", "key_count", "holder", "remember"]
        .into_iter()
        .flat_map(|name| {
            [
                format!("{name}(SmeltUnknown::"),
                format!("{name}(&SmeltUnknown::"),
                format!("{name}::<_, _, SmeltOwnAbsence>(SmeltUnknown::"),
                format!("{name}::<_, _, SmeltOwnAbsence>(&SmeltUnknown::"),
            ]
        })
        .find(|call| program.contains(call));
    ensure(
        erased.is_none(),
        format!("a call erases its argument: {erased:?}\n{program}"),
    )
}

/// Rule: a list of a type parameter that is kept where any value goes is linked
/// to the caller's, so the function and all that pass it stay generic. A
/// function that is given lists of erased values as its arguments does not.
/// The groups of functions that call each other around are decided together.
///
/// Behaviour, against Node: a list both kept by an erased callee and written
/// afterwards is one list to all of them, however many generic functions it
/// went through. Before, the kept list was a copy that missed the writes, and
/// then its functions were erased. A function given any arguments gets all of
/// them, and a value that a callback answered for a `T` keeps what it holds.
#[test]
fn a_kept_list_is_the_callers_through_every_function_that_passes_it() -> TestResult {
    let program = verified_program("type_parameter_seams", &[])?;
    for name in [
        "counted",
        "even",
        "odd",
        "copied",
        "last",
        "middle",
        "start",
        "only",
        "even_kept",
        "odd_kept",
        "shelve",
        "first",
        "last_of",
        "file",
    ] {
        ensure(
            program.contains(&format!("fn {name}<T: ")),
            format!("`{name}` is not generic:\n{program}"),
        )?;
    }
    ensure(
        generated_fn(&program, "last")?.contains("into_linked_unknown_list"),
        format!("`last` hands a copy on:\n{program}"),
    )?;
    for name in ["relay", "replaced"] {
        ensure(
            program.contains(&format!("pub(crate) fn {name}(")),
            format!("`{name}` is generic:\n{program}"),
        )?;
    }
    Ok(())
}

/// Rule: a `yield` hands its value to the caller whole, so a generator of a
/// type parameter is generic.
///
/// Behaviour, against Node: values of every kind, a value sent back in, a
/// yielded object changed by the caller, lists of the parameter, `yield*`, a
/// `T` that goes out and comes back, and a `finally` run by an early stop.
#[test]
fn a_generator_of_a_type_parameter_is_generic() -> TestResult {
    let program = verified_program("generic_generators", &[])?;
    for name in ["each", "until", "chunks", "twice", "echo", "guarded"] {
        ensure(
            program.contains(&format!("fn {name}<T: ")),
            format!("`{name}` is not generic:\n{program}"),
        )?;
    }
    Ok(())
}
