//! A list handed on is the same list; a list the source copies is another one.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Behaviour, against Node: a list passed on, returned, chosen by a
/// conditional, or read from a field or a module binding is the same list, by
/// `===` and by a push through either name. `[...xs]`, `xs.slice()`,
/// `Array.from(xs)`, `xs.concat()` and two `[]` literals are lists of their
/// own.
///
/// Emission, on the same source: a value that is a `SmeltList` already is not
/// converted to one.
#[test]
fn list_copies_stay_distinct() -> TestResult {
    let program = verified_program("list_copies_stay_distinct", &[])?;
    for conversion in [
        "Into::<SmeltList<_>>::into(SmeltList::from({ let smelt_list_items",
        "Into::<SmeltList<_>>::into(SmeltList::new(",
        "Into::<SmeltList<_>>::into(xs.clone())",
        "Into::<SmeltList<_>>::into(SMELT_GLOBAL_",
    ] {
        ensure(
            !program.contains(conversion),
            format!("`{conversion}` converts a list to its own type:\n{program}"),
        )?;
    }
    Ok(())
}
