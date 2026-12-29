//! A field of a record or an item of a tuple, read into a name as a reference.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: a name that is given a part of a value keeps it while the
/// value is handed on, replaced, written beside it or thrown away: in a loop, on one
/// of two ways, across a `yield` and an `await`, and out of a list that is written.
///
/// On the same source: a part that is only looked at is read by reference, also
/// through the parts around it, and one of an element gives the list back before the
/// write. Where one copy has to be made, it is that of the part and not of the record
/// that holds it.
#[test]
fn parts_are_referred_to() -> TestResult {
    let program = verified_program("parts_referred_to", &[])?;
    for (name, expected) in [
        ("beside", "let name: &JsString = &u.name;"),
        ("through", "let home: &Address = &u.home;"),
        ("one_way", "let mut w: &User = b;"),
        ("given_back", "drop(u);"),
        ("depth", "let below: &SmeltList<Tree> = &t.below;"),
    ] {
        let body = generated_fn(&program, name)?;
        ensure(
            body.contains(expected),
            format!("`{name}` must refer to the part, `{expected}`:\n{body}"),
        )?;
    }
    let deep = generated_fn(&program, "deep")?;
    ensure(
        deep.contains(".left.clone()") && deep.matches(".clone()").count() == 1,
        format!("`deep` copies the one text it keeps:\n{deep}"),
    )
}

/// Behaviour, against Node: what the last turn of a loop read is there after it.
///
/// The generated loop borrows its list only for as long as it runs.
#[test]
fn what_a_loop_read_last_stays() -> TestResult {
    verified_program("last_of_a_walked_list", &[]).map(drop)
}
