//! Every error of a function that does not lower, in one run.
use super::*;

/// The lines of the errors that lowering `source` reports.
fn error_messages(source: &str) -> Result<Vec<String>, String> {
    let mut ctx = HirCtx::new();
    let errors = lower_errors(source, &mut ctx)?;
    Ok(errors.into_iter().map(|error| error.message).collect())
}

#[test]
fn each_failed_statement_is_reported_once() -> TestResult {
    let found = error_messages(py!(r#"
def main(flag: bool) -> int:
    first = missing_one + 1
    if flag:
        second = missing_two + 2
    else:
        print(missing_three)
    for item in missing_four:
        print(item)
    return 1
"#))?;
    for name in [
        "missing_one",
        "missing_two",
        "missing_three",
        "missing_four",
    ] {
        ensure(
            found
                .iter()
                .filter(|message| message.contains(name))
                .count()
                == 1,
            format!("expected one error for `{name}`, got {found:?}"),
        )?;
    }
    ensure(
        found.len() == 4,
        format!("expected no other error, got {found:?}"),
    )
}

#[test]
fn what_follows_from_an_error_is_not_another() -> TestResult {
    let found = error_messages(py!(r#"
def main() -> int:
    first = missing + 1
    second = first + 1
    print(second.name)
    return second
"#))?;
    ensure(
        found.len() == 1,
        format!("expected the first error alone, got {found:?}"),
    )
}

/// A function is copied for the types of each call. An argument of no known type asks
/// for the function itself, and rewriting that call to a "copy" of the same name went on
/// until the stack ended.
#[test]
fn a_call_with_an_argument_that_did_not_lower_ends() -> TestResult {
    let found = error_messages(py!(r#"
from collections.abc import Sequence
def widest(rows: list[Sequence[int]]) -> Sequence[int]:
    return best
def main() -> None:
    table = missing()
    print(widest(table.rows))
"#))?;
    ensure(
        found.iter().any(|message| message.contains("best")),
        format!("the unresolved name is reported: {found:?}"),
    )
}
