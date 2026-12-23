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

/// Behaviour, against Node: a call on an erased value runs a function, a
/// function with members and a callable interface alike, and hands the caller
/// what the callee throws, a class instance or a plain value.
#[test]
fn erased_call_dispatch() -> TestResult {
    verified_program("erased_call_dispatch", &[]).map(drop)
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

/// A write past the end of a typed list, and a `length` that grows one, fill
/// the new slots with the element type's default
/// (`docs/null-and-undefined.md`), where Node leaves them empty. Each slot is
/// its own value, every holder of the list sees them, and the written slots and
/// the length agree with Node.
#[test]
fn typed_list_gaps() -> TestResult {
    verify_decided_difference("typed_list_gaps")
}

/// Behaviour, against Node: the slots a larger `length`, a store past the end
/// or a new list leaves empty hold `undefined` where the element type can hold
/// it: an erased type parameter, a union with one, an indexed access, `unknown`
/// and `number`, in a function and in a class.
#[test]
fn erased_list_gaps() -> TestResult {
    verified_program("erased_list_gaps", &[]).map(drop)
}

/// A generic list grown past its end holds the default of the type `T` stands
/// for, when that type has no absence, as a list declared with it does.
#[test]
fn generic_list_gaps() -> TestResult {
    verify_decided_difference("generic_list_gaps")
}
