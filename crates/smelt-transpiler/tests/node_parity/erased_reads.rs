//! Member reads of erased values that may be absent.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: reads of named, indexed and computed members of an
/// `undefined`, `null`, primitive, object and list value, with and without `?.`
/// at each link, and the message of each `TypeError`.
#[test]
fn absent_erased_member_reads() -> TestResult {
    verified_program("absent_erased_member_reads", &[]).map(drop)
}

/// Behaviour, against Node: calls of such members, `?.` before the member, the
/// call, both or neither, and how often the arguments run.
#[test]
fn absent_erased_method_calls() -> TestResult {
    verified_program("absent_erased_method_calls", &[]).map(drop)
}

/// Behaviour, against Node: a read that throws in an operand, a condition, a
/// default, a loop, a literal and a `try`, and an index that counts only when
/// its link is present.
///
/// Type preservation, on the same source: a `try` guards the operation that
/// holds the reads, so a read adds no erased temporary to it.
#[test]
fn erased_read_order() -> TestResult {
    let program = verified_program("erased_read_order", &[])?;
    let guarded = generated_fn(&program, "inner_try")?;
    ensure(
        !guarded.contains(": SmeltUnknown;"),
        format!("a guarded read has a temporary of its own:\n{guarded}"),
    )
}

/// Behaviour, against Node: what the caller of a function whose read threw sees
/// done, for a read held in a local, a field, an argument, a literal, a template
/// and a loop.
#[test]
fn erased_read_effects() -> TestResult {
    verified_program("erased_read_effects", &[]).map(drop)
}

/// Behaviour, against Node: a read that can throw stored in a constant, a
/// captured or reassigned variable, a list, a record, a field, an element, a
/// tuple or a conditional inside a `try`, and awaited, returned or yielded there.
#[test]
fn guarded_read_bindings() -> TestResult {
    verified_program("guarded_read_bindings", &[]).map(drop)
}

/// Behaviour, against Node: the right side of a boolean `&&` or `||` that calls,
/// or that reads off an absent value, runs only when the left does not decide.
///
/// Type preservation, on the same source: the operands stay booleans.
#[test]
fn short_circuit_operands() -> TestResult {
    let program = verified_program("short_circuit_operands", &[])?;
    let both = generated_fn(&program, "both")?;
    ensure(
        !both.contains("SmeltUnknown"),
        format!("a boolean operand is erased:\n{both}"),
    )
}

/// Behaviour, against Node: a read off an absent object whose type is held
/// erased reaches its `catch`, and `typeof` of a missing member is
/// `"undefined"`.
#[test]
fn erased_object_members() -> TestResult {
    verified_program("erased_object_members", &[]).map(drop)
}

/// Behaviour, against Node: `?.[key]` of an absent generic element and of an
/// absent erased value is `undefined`.
#[test]
fn optional_computed_reads() -> TestResult {
    verified_program("optional_computed_reads", &[]).map(drop)
}

/// Behaviour, against Node: a chain whose `?.` starts at a typed value and goes
/// on through erased members, ending in a read, a call or a builtin method.
#[test]
fn erased_chain_links() -> TestResult {
    verified_program("erased_chain_links", &[]).map(drop)
}

/// Behaviour, against Node: `typeof` of a `null` is `"object"` and of an
/// `undefined` is `"undefined"`, for a typed parameter and field that hold both.
///
/// Type preservation, on the same source: the parameter stays an `Option`.
#[test]
fn typeof_two_absences() -> TestResult {
    let program = verified_program("typeof_two_absences", &[])?;
    let both = generated_fn(&program, "both")?;
    ensure(
        !both.contains("SmeltUnknown"),
        format!("a typed operand of `typeof` is erased:\n{both}"),
    )
}

/// Behaviour, against Node: a member call on an erased value inside a `try`
/// keeps its receiver, and one without such a method names the callee.
#[test]
fn erased_calls_in_try() -> TestResult {
    verified_program("erased_calls_in_try", &[]).map(drop)
}

/// A list parameter of an untyped call takes the elements of an iterator, a
/// string, a `Set`, a `Map`, a typed array and an array, whether its element
/// type has a Rust name at the call or not.
#[test]
fn iterables_through_untyped_calls() -> TestResult {
    verified_program("iterables_through_untyped_calls", &[]).map(drop)
}
