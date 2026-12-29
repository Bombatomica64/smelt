//! What a function asks of a value of its type parameter that may be missing.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// The functions that ask only for a truth, a number or a text of its own.
const TYPED: &[&str] = &[
    "as_number",
    "plain_number",
    "is_falsy",
    "kind_of_number",
    "tag_of",
    "text_of",
    "type_of",
    "is_date",
    "same",
    "which_absence",
    "forwards",
    "forwards_each",
    "counted",
];

/// Behaviour, against Node: a `T | null | undefined` that is missing answers as
/// the absence it is, also where an `unknown`
/// was forwarded, one that is present as its value does, and the functions
/// a generic container holds stay the caller's own.
///
/// Types: the answer comes from an erased copy, so the parameter stays a Rust
/// generic. A function value has none of the bounds of one, wherever in the
/// argument it is: the call that gives one, and no other, is made at the erased
/// value.
#[test]
fn questions_of_absent_type_parameters() -> TestResult {
    let program = verified_program("questions_of_absent_type_parameters", &[])?;
    for name in TYPED {
        let body = generated_fn(&program, name)?;
        ensure(
            body.starts_with("<T: "),
            format!("`{name}` lost its type parameter:\n{body}"),
        )?;
    }
    let reversed = generated_fn(&program, "reversed")?;
    ensure(
        reversed.starts_with("<T: "),
        format!("`reversed` lost its type parameter to one call:\n{reversed}"),
    )?;
    ensure(
        program.contains("into_linked_unknown_list(\"function\""),
        "`reversed` is called at a list of function values",
    )
}
