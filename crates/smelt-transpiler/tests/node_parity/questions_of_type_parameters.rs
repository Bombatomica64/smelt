//! What a function asks of the values of its type parameters.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// The functions that ask only for a truth, a number or a text of its own.
const TYPED: &[&str] = &[
    "less",
    "compare",
    "same",
    "differs",
    "loosely_same",
    "same_value",
    "is_that_one",
    "kind_of_number",
    "tag_of",
    "as_number",
    "classes_of",
    "slot_of",
    "cutoff",
    "sorted_slot",
    "or_else",
    "past_the_end",
    "copy_of",
];

/// Behaviour, against Node: orderings, equalities, number tests, tags and class
/// tests of two values or one answer as they do for the values themselves. An
/// object is the same as itself and as no other, the `valueOf` an ordering
/// calls writes to the caller's object, and an element past the end is ordered
/// as `undefined` is.
///
/// Types: the answer comes from an erased copy of each value, so the parameter
/// stays a Rust generic. An element compared is held as an option, so two missing ones
/// are equal and the function is generic too. A function value has none of the
/// bounds of a type parameter, so the call that gives one, and no other, is
/// made at the erased value.
#[test]
fn questions_of_type_parameters() -> TestResult {
    let program = verified_program("questions_of_type_parameters", &[])?;
    for name in TYPED {
        let body = generated_fn(&program, name)?;
        ensure(
            body.starts_with("<T: "),
            format!("`{name}` lost its type parameter:\n{body}"),
        )?;
    }
    for name in ["same_function", "function_tag"] {
        let body = generated_fn(&program, name)?;
        ensure(
            body.starts_with("<T: "),
            format!("`{name}` lost its type parameter to one call:\n{body}"),
        )?;
        ensure(
            program.lines().any(|line| {
                line.contains(&format!("= {name}({{ let smelt_source_fn"))
                    && line.contains("smelt_erase_function(")
            }),
            format!("`{name}` is called at a function value"),
        )?;
    }
    let missing = generated_fn(&program, "missing_is")?;
    ensure(
        missing.starts_with("<T: ") && missing.matches(": Option<T> =").count() == 2,
        format!("two missing elements are told apart:\n{missing}"),
    )
}
