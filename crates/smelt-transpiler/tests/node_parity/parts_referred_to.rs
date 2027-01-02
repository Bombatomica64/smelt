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
        ("depth", "below = &t.below;"),
        ("depth", "child) in below.borrow().iter()"),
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
/// The generated loop borrows its list only for as long as it runs. A loop that may
/// not run leaves nothing to give back, where the list is written after it.
#[test]
fn what_a_loop_read_last_stays() -> TestResult {
    verified_program("last_of_a_walked_list", &[]).map(drop)
}

/// Behaviour, against Node: a list is written after a loop, an arm or a branch that may
/// not have run, whose element a name outside it was given.
///
/// Rust would refuse `drop(one)` there. Where the element is certainly read, by a
/// loop's own turn, it is still given back.
#[test]
fn an_element_that_may_not_have_been_read_is_not_given_back() -> TestResult {
    let program = verified_program("views_that_may_not_be_there", &[])?;
    let owned = generated_fn(&program, "by_while")?;
    ensure(
        !owned.contains("drop("),
        format!("`by_while` has nothing to give back after its loop:\n{owned}"),
    )?;
    let viewed = generated_fn(&program, "by_part_of_part")?;
    ensure(
        viewed.contains("drop(one);"),
        format!("`by_part_of_part` must give each element back in its turn:\n{viewed}"),
    )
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

/// Behaviour, against Node: one side of a branch changes the list an element is in and
/// needs the element after that, the other only looks at it: through another name, by
/// what the list holds, before a throw, in loops, in a closure that captured the list.
///
/// On the same source: the element is referred to where it is, and only the side that
/// changes the list copies it.
#[test]
fn an_element_is_copied_on_the_side_that_needs_it() -> TestResult {
    let program = verified_program("element_owned_on_one_side", &[])?;
    for (name, view) in [
        ("twice", "let mut key: ::std::cell::Ref<'_, SmeltUnknown>;"),
        ("changed", "let mut word: ::std::cell::Ref<'_, JsString>;"),
        ("guarded", "let word: SmeltElementRef<'_, JsString>"),
        (
            "comparator",
            "let mut key: ::std::cell::Ref<'_, SmeltUnknown>;",
        ),
    ] {
        let body = generated_fn(&program, name)?;
        for expected in [view, "_1 = (*"] {
            ensure(
                body.contains(expected),
                format!("`{name}` has no `{expected}`:\n{body}"),
            )?;
        }
    }
    Ok(())
}

/// Behaviour, against Node: a getter changes the list that the name it is read by is in.
#[test]
fn an_element_outlasts_a_getter_that_removes_it() -> TestResult {
    verified_program("element_read_by_a_getter", &[]).map(drop)
}

/// Behaviour, against Node: a flag tested again after the same test, with a change, a
/// throw, a turn of a loop or a way in that never asked between the two.
#[test]
fn a_flag_is_tested_again() -> TestResult {
    verified_program("tests_answered_before", &[]).map(drop)
}

/// Behaviour, against Node: a field of a union narrowed to some of its arms: a text, a
/// number, a list and a record that stay the same ones, a field with another type in each
/// arm, out of a variable that is given another value, by `switch`, and thrown.
///
/// On the same source: the field is read where it is, and the union is not copied.
#[test]
fn a_field_of_a_union_is_read_in_place() -> TestResult {
    let program = verified_program("union_fields_in_place", &[])?;
    for name in ["first", "take", "kept"] {
        let body = generated_fn(&program, name)?;
        for whole in ["event.clone()", "result.clone()"] {
            ensure(
                !body.contains(whole),
                format!("`{name}` copies the union:\n{body}"),
            )?;
        }
    }
    Ok(())
}
