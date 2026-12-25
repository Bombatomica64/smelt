//! Which operand `||`, `??`, `&&` and `?:` answer, and that it comes out as it is.

use crate::common::TestResult;
use crate::verified_program;

/// Behaviour, against Node: an operand read off an `any`, of a type parameter,
/// a class or a union keeps its value and its `typeof` beside an operand of
/// another type. Eleven values (numbers, booleans, `null`, `undefined`,
/// strings, an object, an array) go through every form, in argument position
/// and through a `const`.
#[test]
fn selected_operands() -> TestResult {
    verified_program("selected_operands", &[]).map(drop)
}

/// Behaviour, against Node: `??`, `||`, `&&` and `?:` over two declared types,
/// or one and an object literal, answer the operand's own object. It keeps its
/// members (none added, dropped or converted), it is `===` to the operand, and
/// a write through the result reaches it. In a slot of one declared type (a
/// return, an argument, a list element, a field, a `const`) each operand
/// TypeScript assigns to it runs: straight, through a name, from a union.
#[test]
fn selected_records() -> TestResult {
    verified_program("selected_records", &[]).map(drop)
}

/// Behaviour, against Node: what `||` and `??` answer runs the instance's own
/// code where a class stores what the interface beside it declares in another way: behind a
/// getter, in a method, or in a field a subclass redeclares.
#[test]
fn selected_copied_records() -> TestResult {
    verified_program("selected_copied_records", &[]).map(drop)
}

/// Behaviour, against Node: a getter runs once for each read in the source,
/// where the expression uses the value twice (a number's truth test, a truthy
/// `||` that answers its left side), where it uses only the type (`typeof`),
/// in a loop's test, down a chain, and before what stands to its right.
#[test]
fn getter_runs_by_use() -> TestResult {
    verified_program("getter_runs_by_use", &[]).map(drop)
}

/// Behaviour, against Node: the same behind an interface, a union and a bound, for
/// an instance and an object literal, and in the order of the source whichever type
/// each read goes through.
#[test]
fn getter_runs_in_order() -> TestResult {
    verified_program("getter_runs_in_order", &[]).map(drop)
}

/// Behaviour, against Node: a getter runs on no path that does not read it (`&&`,
/// `||`, `??`, `?:`, their assignments, a default, an early return, a `switch`), and
/// in a loop's test once for each turn.
#[test]
fn getter_runs_lazily() -> TestResult {
    verified_program("getter_runs_lazily", &[]).map(drop)
}

/// Behaviour, against Node: a getter held by a record of erased values, which no type
/// tells of, runs once for each read written, and not for a `??` or a default whose
/// value is there. The read reaches the fallback through a cast, an optional chain, a
/// list and an object literal.
#[test]
fn record_getter_runs_by_use() -> TestResult {
    verified_program("record_getter_runs_once", &[])?;
    verified_program("record_getter_runs_lazily", &[]).map(drop)
}

/// Behaviour, against Node: a call whose answer is tested and then used runs once inside
/// a `try`, where each use of `run() || 100` called again.
#[test]
fn call_runs_once_in_a_try() -> TestResult {
    verified_program("call_runs_once_in_a_try", &[]).map(drop)
}

/// Behaviour, against Node: a getter in a literal typed as a record of numbers or texts,
/// or in an untyped object read as one, runs at each read of its property; listing the
/// keys, testing one, writing or deleting another runs none.
#[test]
fn typed_record_getters_run_by_read() -> TestResult {
    verified_program("typed_record_getters", &[]).map(drop)
}

/// Behaviour, against Node: a getter an untyped record holds runs where its property is
/// read by a computed key, by a property key, behind `?.` or before `||`, where the read
/// handed back the stored getter itself.
#[test]
fn keyed_record_getters_run() -> TestResult {
    verified_program("keyed_record_getters", &[]).map(drop)
}

/// Behaviour, against Node: a getter or a setter of a value typed as an interface still
/// runs at each read or write after the value became `unknown`, `any` or a type
/// parameter, and after it was typed again; becoming untyped runs none.
#[test]
fn erased_record_getters_run_by_read() -> TestResult {
    verified_program("erased_record_getters", &[]).map(drop)
}

/// Behaviour, against Node: a getter runs where a read of its name is written,
/// whether a literal, a descriptor or an interface stores it, also beside reads of
/// names no getter has.
#[test]
fn getters_run_by_the_name_read() -> TestResult {
    verified_program("named_getters", &[]).map(drop)
}

/// Behaviour, against Node: the fallback of `??` and of a default runs only where
/// the element is missing, for elements whose type has no absence: a missing one
/// is not the `0` or the `""` of its type.
#[test]
fn a_fallback_waits_for_the_element() -> TestResult {
    verified_program("fallback_waits_for_element", &[]).map(drop)
}

/// Behaviour, against Node: the same of a record that stores a getter, which runs
/// once where the key is there.
#[test]
fn a_fallback_waits_for_the_getter() -> TestResult {
    verified_program("fallback_waits_for_getter", &[]).map(drop)
}

/// Behaviour, against Node: the getter of a class runs where the read is written
/// when the instance is held untyped, in a program that stores no other getter.
#[test]
fn an_untyped_instance_runs_its_getter_in_order() -> TestResult {
    verified_program("untyped_instance_getter", &[]).map(drop)
}

/// Behaviour, against Node: a getter under a name the program computes runs where
/// any read that can name it is written.
#[test]
fn getters_of_computed_names_run_in_order() -> TestResult {
    verified_program("computed_getter_names", &[]).map(drop)
}
