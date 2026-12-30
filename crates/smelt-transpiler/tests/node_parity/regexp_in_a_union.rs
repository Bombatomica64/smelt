//! A `RegExp` that an arm of a union holds, searched with where it is.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: the pattern keeps the place where its next search goes on,
/// a text beside it is a pattern too, and a haystack whose `toString` replaces the
/// pattern is searched with the one that was read first.
///
/// On the same source: a search matches the arm, and does not turn the union into an
/// untyped value to make a `RegExp` of it.
#[test]
fn a_regexp_is_searched_with_in_its_arm() -> TestResult {
    let program = verified_program("regexp_in_a_union", &[])?;
    let walk = generated_fn(&program, "walk")?;
    for search in ["{ smelt_regexp.test(t) }", "{ smelt_regexp.exec(t) }"] {
        ensure(
            walk.contains(search),
            format!("`walk` must search in the arm, `{search}`:\n{walk}"),
        )?;
    }
    Ok(())
}
