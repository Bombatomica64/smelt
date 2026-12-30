//! A field of a record or an item of a tuple, read into a name as a reference.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: a name that is given a part of a value keeps it while the
/// value is handed on, replaced, written beside it or thrown away: in a loop, on one
/// of two ways, across a `yield` and an `await`, and out of a list that is written.
///
/// On the same source: a part that is only looked at is read by reference, also
/// through the parts around it or of what a call has made, and one of an element gives the list back before the
/// write. Where one copy has to be made, it is that of the part and not of the record
/// that holds it.
#[test]
fn parts_are_referred_to() -> TestResult {
    let program = verified_program("parts_referred_to", &[])?;
    for (name, expected) in [
        ("beside", "let name: &JsString = &u.name;"),
        ("through", "let home: &Address = &u.home;"),
        ("made", "home = &u.home;"),
        ("made", "again = &u;"),
        ("apart", "street = &home.street;"),
        ("inside", " = whole.two.0;"),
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
        deep.contains("left.clone()") && deep.matches(".clone()").count() == 1,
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

/// Behaviour, against Node: a part compared with what may be absent, by `===` and by
/// `Object.is`, from either side.
///
/// On the same source: the part is compared where it is.
#[test]
fn a_part_is_compared_with_an_optional_in_place() -> TestResult {
    let program = verified_program("parts_compared_with_optionals", &[])?;
    let same = generated_fn(&program, "same")?;
    ensure(
        same.contains(".as_ref() == Some(value)") && !same.contains("value.clone()"),
        format!("`same` must compare the part in place:\n{same}"),
    )
}

/// Behaviour, against Node: a part read into a name stays what it was when it is
/// written through another holder of the record: one of type `any`, a union, a class or
/// a list that has it, a closure, a function or `Reflect`.
#[test]
fn a_part_stays_what_it_was_when_it_is_written_through_any() -> TestResult {
    verified_program("parts_written_through_any", &[]).map(drop)
}

/// Behaviour, against Node: a variable gets a value made from a reference to it. The
/// record is a handle, so what is read of it is borrowed until the value is made, and
/// no longer: the store comes after.
#[test]
fn a_variable_is_assigned_from_a_reference_to_it() -> TestResult {
    verified_program("assigned_from_a_reference", &[]).map(drop)
}

/// Behaviour, against Node: a part of a record is given up after an element inside it
/// was looked at where it is. The look is over by then, on every way there.
#[test]
fn a_part_moves_after_an_element_in_it_was_viewed() -> TestResult {
    verified_program("moved_from_under_a_view", &[]).map(drop)
}
