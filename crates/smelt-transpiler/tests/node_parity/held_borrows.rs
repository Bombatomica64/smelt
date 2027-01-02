//! Fields of shared objects used where they are.

use crate::common::{TestResult, ensure, generated_fn, generated_method};
use crate::verified_program;

/// Behaviour, against Node: an operation on a field finds the value the field
/// held when it was read. That includes an argument that gives the field
/// another array, a getter, a `toString` that writes the object while its list
/// is joined, an object pushed into its own list, and two names for one object.
///
/// On the same source: a push or a read makes no second handle on the list,
/// also through a field of a field. Where the argument may replace the field,
/// the handle stays.
#[test]
fn field_used_in_place() -> TestResult {
    let program = verified_program("field_used_in_place", &[])?;
    for (name, body) in [
        ("push_to", generated_fn(&program, "push_to")?),
        ("set_at", generated_method(&program, "set_at")?),
        ("bump", generated_method(&program, "bump")?),
        ("deep", generated_method(&program, "deep")?),
    ] {
        ensure(
            !body.contains("items.clone()"),
            format!("`{name}` must use the field in place:\n{body}"),
        )?;
    }
    let refill = generated_method(&program, "add_refill")?;
    ensure(
        refill.contains("items.clone()"),
        format!("the argument may replace the field, so its array is kept:\n{refill}"),
    )
}

/// Behaviour, against Node: an element read into a name keeps the value it was
/// read as when the list is written afterwards, by the function itself, by a
/// callback, by a `catch`, or by giving the name of the list another list.
///
/// On the same source: where every write comes after the last use, the element
/// is read in place and its borrow is given back before the write. Where a use
/// follows a write that can reach the list, the element is copied.
#[test]
fn elements_read_until_the_last_use() -> TestResult {
    let program = verified_program("elements_read_until_the_last_use", &[])?;
    for name in [
        "straight", "looped", "switched", "called", "rebound", "named",
    ] {
        let body = generated_fn(&program, name)?;
        ensure(
            body.contains("::std::cell::Ref<'_,") && body.contains("drop("),
            format!("`{name}` must read the element in place and give it back:\n{body}"),
        )?;
    }
    for name in [
        "before",
        "across_rounds",
        "both_use",
        "called_between",
        "used_by_the_handler",
        "rebound_before",
    ] {
        let body = generated_fn(&program, name)?;
        ensure(
            body.contains(".cloned()") && !body.contains("drop("),
            format!("`{name}` uses the element after a write, so it must copy it:\n{body}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a list is written by a store through a name that does
/// not say it is a list (`any`, a union, an interface, a rest parameter), and by the
/// code an operation runs (a generator's step, a getter, a listener), while one of
/// its elements is in use (`scripts/list_view_cases.py` writes the source).
#[test]
fn lists_written_by_any_name() -> TestResult {
    verified_program("lists_written_by_any_name", &[]).map(drop)
}

/// Behaviour, against Node: a field of an element is held while the element, or the
/// field, is written through an `any` name for the list.
#[test]
fn element_fields_written_by_any_name() -> TestResult {
    verified_program("element_fields_written_by_any_name", &[]).map(drop)
}

/// Behaviour, against Node: every way to write a list, in every place where one of
/// its elements is in use or no longer is, also on the way out of the loop and in
/// a handler (`scripts/list_view_cases.py` writes the source). A write that the
/// compiler does not see stops the program with "already borrowed".
///
/// On the same source: the element is read in place wherever the write comes after
/// its last use. A list that a closure holds too is copied from for now.
#[test]
fn lists_written_while_viewed() -> TestResult {
    let program = verified_program("lists_written_while_viewed", &[])?;
    for writer in [
        "store",
        "push",
        "splice",
        "sort",
        "alias",
        "called",
        "through",
        "shared",
        "callback",
        "untyped",
        "method",
        "getter",
        "setter",
        "to_string",
        "value_of",
        "to_json",
        "comparator",
        "iterator",
        "replaced",
    ] {
        for shape in ["before", "returned", "broken"] {
            let name = format!("{writer}_{shape}");
            let body = generated_fn(&program, &name)?;
            ensure(
                (body.contains("::std::cell::Ref<'_,") || body.contains("SmeltElementRef<'_,"))
                    && body.contains("drop("),
                format!("`{name}` must read the element in place and give it back:\n{body}"),
            )?;
        }
    }
    Ok(())
}

/// Behaviour, against Node: an element that is a handle (text, a function, a
/// map, a set, a list, an untyped value) has the value it was read with at its
/// last use, also where that use takes it by value.
///
/// On the same source: the walks that only look at their element copy none.
/// `nested` pushes to the element it holds, which the analysis of writes takes
/// for a write of the outer list too, so it keeps its copy.
#[test]
fn handles_read_in_place() -> TestResult {
    let program = verified_program("handles_read_in_place", &[])?;
    for name in ["maps", "sets"] {
        let body = generated_fn(&program, name)?;
        ensure(
            !body.contains("].clone();"),
            format!("`{name}` must read its elements in place:\n{body}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a closure over an element has the element as it was when
/// the closure was made, although the list is written before the closure runs.
///
/// On the same source: such a variable owns the element, which the closure takes
/// where nothing else reads it. A closure never holds a borrow of the list.
#[test]
fn closures_over_elements() -> TestResult {
    let program = verified_program("closures_over_elements", &[])?;
    for name in ["reduced", "named", "kept"] {
        let body = generated_fn(&program, name)?;
        ensure(
            body.matches("].clone();").count() == 1
                && !body.contains("let item = item.clone();")
                && !body.contains("Ref<'_,"),
            format!("`{name}` must copy the element once and give it to the closure:\n{body}"),
        )?;
    }
    Ok(())
}

/// A list read out of an object, another list, a record, a union or a variable that
/// closures share, walked by one method or several in a row while a callback writes what
/// it was read from: through another name of the object, a variable of the module, a
/// function it calls or the item. The write is in the first callback or in a later one.
/// The separator of `join` and the start value of `reduce` are read when Node reads them.
#[test]
fn lists_walked_while_their_object_changes() -> TestResult {
    let program = verified_program("lists_walked_while_their_object_changes", &[])?;
    // One loop each, over a handle on the list.
    for name in ["second_first", "call_first", "item_one"] {
        let body = generated_fn(&program, name)?;
        ensure(
            body.split_once("let smelt_step_1")
                .is_some_and(|(before, _)| before.trim_end().ends_with(".clone();")),
            format!("`{name}` must walk a handle on the list:\n{body}"),
        )?;
    }
    Ok(())
}
