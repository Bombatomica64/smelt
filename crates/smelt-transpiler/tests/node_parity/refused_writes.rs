//! Writes, calls and numeric arguments that JavaScript or a typed list refuses.

use crate::common::{TestResult, ensure, generated_fn};
use crate::{verified_program, verify_decided_difference};

/// Behaviour, against Node: named, computed and asserted writes and deletes on
/// `undefined`, `null`, every primitive, an object and a list, with the right
/// side run first, inside a `try`, outside it, and through a global.
#[test]
fn erased_member_writes() -> TestResult {
    verified_program("erased_member_writes", &[]).map(drop)
}

/// Behaviour, against Node: every built-in method called on a value that has no
/// such method throws, naming the call, and one that has it does not.
#[test]
fn missing_erased_methods() -> TestResult {
    verified_program("missing_erased_methods", &[]).map(drop)
}

/// Behaviour, against Node: the callee each `is not a function` names, for a
/// local, a member, a chain, a computed key, an element and a private field.
#[test]
fn named_uncallable_callees() -> TestResult {
    verified_program("named_uncallable_callees", &[]).map(drop)
}

/// Behaviour, against Node: the `RangeError` of each number format, string
/// radix, array length and Unicode form, and the arguments just inside it.
///
/// Type preservation, on the same source: the check erases nothing.
#[test]
fn range_errors() -> TestResult {
    let program = verified_program("range_errors", &[])?;
    let guarded = generated_fn(&program, "form")?;
    ensure(
        !guarded.contains("JsString = smelt_unknown"),
        format!("a checked argument erased its result:\n{guarded}"),
    )
}

/// A write that would leave a gap in a typed list throws (`docs/list-gaps.md`),
/// where Node leaves an empty slot: by index and by length, for each element
/// type, inside a `try` and outside it. Appends, shortening and a list of `any`
/// agree with Node.
#[test]
fn typed_list_gaps() -> TestResult {
    verify_decided_difference("typed_list_gaps")
}
