//! `[]`, `{}` and tuples of them beside a value that says what they hold.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// `[] if done else items` is a list of `items`' type, and `items or []` too.
///
/// Rule: an empty display has no item type of its own, so beside a value of the
/// same shape it has that value's, as `ty` joins the two. It used to be a list
/// of `None`: the conditional had two types, and printed `[object Object]`.
///
/// Requirements: `CPython`'s output; type preservation: the function below
/// holds one `SmeltList<SmeltPyInt>`.
#[test]
fn an_empty_display_takes_its_type_from_the_value_beside_it() -> TestResult {
    let program = verified_program("empty_display_alternatives")?;
    ensure(
        !program.contains("()>"),
        "a display inside a tuple or a dict keeps items of no type",
    )?;
    let body = generated_fn(&program, "pick")?;
    ensure(
        !body.contains("SmeltUnion") && !body.contains("SmeltUnknown") && !body.contains("()>"),
        format!("`found` is a list of `int`:\n{body}"),
    )
}

/// Behaviour, against `CPython`: an empty container in a display, a
/// comprehension or a `dict.fromkeys` is filled under a key, through a name or a
/// loop variable, in a method and in another function; the one value of
/// `fromkeys` stays one.
///
/// On the same source: each is of what is stored in it, none of any value.
#[test]
fn empty_containers_in_displays() -> TestResult {
    let program = verified_program("empty_containers_in_displays")?;
    let own = program.split_once(smelt_stdlib::PRELUDE_END_MARKER);
    ensure(
        own.is_some_and(|(_, code)| !code.contains("SmeltPyValue")),
        "a container filled later holds any value",
    )
}
