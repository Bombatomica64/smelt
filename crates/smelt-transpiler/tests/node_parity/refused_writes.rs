//! Writes, calls and numeric arguments that JavaScript refuses, and writes that
//! land somewhere a typed value has no room for.

use crate::common::{TestResult, ensure, generated_fn};
use crate::{verified_program, verify_decided_difference};

/// Behaviour, against Node: named, computed and asserted writes and deletes on
/// `undefined`, `null`, every primitive, an object and a list, with the right
/// side run first, inside a `try`, outside it, and through a global.
#[test]
fn erased_member_writes() -> TestResult {
    verified_program("erased_member_writes", &[]).map(drop)
}

/// Behaviour, against Node: `Object.assign` onto a function writes the members
/// onto the function itself, whether its type declares them or not, and a later
/// read and `Object.keys` see them.
#[test]
fn assigned_function_members() -> TestResult {
    verified_program("assigned_function_members", &[]).map(drop)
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
    let open = generated_fn(&program, "opt")?;
    ensure(
        !open.contains("SmeltUnknown"),
        format!("a checked argument erased its result:\n{open}"),
    )
}

/// A write past the end of a typed list fills the slots between with the
/// element type's default (`docs/null-and-undefined.md`), where Node leaves
/// them empty: a list of numbers, of strings and of lists. The written slots
/// and the length agree with Node.
#[test]
fn typed_list_gaps() -> TestResult {
    verify_decided_difference("typed_list_gaps")
}
