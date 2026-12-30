//! The text of a value of a type parameter.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Rule: `String(value)`, `` `${value}` `` and `"" + value` ask one question of
/// a `value: T`, like `typeof value`, so the function keeps its `T`.
///
/// Behaviour, against Node: the text of every kind of value, and a `Box<T>` the
/// function returns is the caller's own type: it takes the other arm of a
/// wider box, and holds the object it was given. Before, a call that needed
/// that type did not compile (`E0308`). Type preservation: no function here
/// takes its `T` erased.
///
/// A function that may hold an element read past the end stays as it was: that
/// element is `undefined`, however many calls, records and closures it went
/// through before its text was asked for.
#[test]
fn the_text_of_a_type_parameter_keeps_it_generic() -> TestResult {
    let program = verified_program("generic_value_text", &[])?;
    for name in [
        "text",
        "template",
        "added",
        "given",
        "noted",
        "passed",
        "keyed",
        "opt",
        "sides",
        "distinct",
        "holds",
        "each",
        "counted",
        "described",
        "called",
        "honest",
    ] {
        ensure(
            program.contains(&format!("fn {name}<T: ")),
            format!("`{name}` is not generic:\n{program}"),
        )?;
    }
    Ok(())
}

/// Rule: the text of a value with two absences is one `match`: a word for each
/// absence, and the text its value has alone.
///
/// Behaviour, against Node: primitives, a list, records and instances, one with
/// a `toString`, given, `null` and left out. Before, a program with no other
/// use of the erased runtime did not compile ("a use of the `Unknown` runtime
/// family, which the runtime demand scan did not predict").
#[test]
fn the_text_of_a_value_with_two_absences_matches_them() -> TestResult {
    let program = verified_program("text_of_two_absences", &[])?;
    ensure(
        program.contains(
            "{ None => smelt_text!(\"undefined\").clone(), Some(None) => smelt_text!(\"null\").clone(), ",
        ),
        format!("the text is not one match:\n{program}"),
    )
}
