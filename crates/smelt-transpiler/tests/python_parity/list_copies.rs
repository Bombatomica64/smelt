//! A list handed on is the same list; a list the source copies is another one.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against `CPython`: a list passed on, returned or chosen by a
/// conditional is the same list, by `is` and by an append through either
/// name. `xs[:]`, `list(xs)` and `xs.copy()` are lists of their own.
///
/// Emission, on the same source: a value that is a `SmeltList` already is not
/// converted to one.
#[test]
fn list_copies_stay_distinct() -> TestResult {
    let program = verified_program("list_copies_stay_distinct")?;
    ensure(
        !program.contains("Into::<SmeltList<_>>::into(SmeltList::"),
        format!("a list literal is converted to its own type:\n{program}"),
    )
}
