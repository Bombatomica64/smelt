//! Calls of a class method through an erased value (`service.keep(row)` with a
//! `service: any`), whose arguments are the objects the caller holds.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Records, class instances, records with a function property and typed
/// containers enter a method called through `any` as themselves: what it stores
/// is `===` to the caller's value, and a write on either side is read on the
/// other. `null`, a left-out argument and a union pass as they are.
#[test]
fn erased_method_records() -> TestResult {
    let program = verified_program("erased_method_records", &[])?;
    // `Service.read cannot be called through an erased value` is gone.
    ensure(
        !program.contains("smelt_unbridged_member(\""),
        "a method of the program has no erased adapter",
    )
}

/// The same on a generic class, an inherited method, a static one, an override
/// of an abstract one, a bound method and a receiver only known as `unknown`.
#[test]
fn erased_method_receivers() -> TestResult {
    verified_program("erased_method_receivers", &[]).map(drop)
}

/// Arrays, dictionaries and records holding them, typed by the caller, written as
/// a literal in the call or parsed from JSON: the method writes the one the
/// caller sees.
#[test]
fn erased_method_containers() -> TestResult {
    verified_program("erased_method_containers", &[]).map(drop)
}

/// An untyped container the method was the first to give a type goes on as one
/// object: through every handle on it, nested in another, kept by the method,
/// written by the caller with a value of another kind.
#[test]
fn erased_method_views() -> TestResult {
    verified_program("erased_method_views", &[]).map(drop)
}

/// Calls whose callee is a property read of the erased value itself, on an
/// instance and on a class: they hand their containers to the method as calls in
/// a closure do.
#[test]
fn erased_method_direct_calls() -> TestResult {
    let program = verified_program("erased_method_direct_calls", &[])?;
    ensure(
        !program.contains("smelt_unbridged_member(\""),
        "a method of the program has no erased adapter",
    )
}

/// Lists, sets, maps, dictionaries and nested lists of functions, typed by the
/// caller or not: the method keeps the caller's container, and each function read
/// back from it is the same one.
#[test]
fn erased_method_functions() -> TestResult {
    let program = verified_program("erased_method_functions", &[])?;
    ensure(
        !program.contains("smelt_unbridged_member(\""),
        "a method of the program has no erased adapter",
    )
}

/// The same program may keep functions beside an object and link a list of them
/// to an `unknown[]`, although no method called through `any` takes one.
#[test]
fn erased_calls_beside_functions() -> TestResult {
    verified_program("erased_calls_beside_functions", &[]).map(drop)
}

/// date-fns' parser: an object of a generic class goes out erased in the answer of
/// a method called through a view of its class, and comes back at another type
/// argument inside a record. It is still the same object, whose methods run; it was
/// rebuilt from its fields, and a method no erased call can run threw.
#[test]
fn erased_generic_subclass_methods() -> TestResult {
    verified_program("erased_generic_subclass_methods", &[]).map(drop)
}

/// hono's escaped strings: a list and a dictionary of callbacks that no method
/// takes, read off an erased value beside a method called through one. They were
/// read as if they could be such a method's argument, which did not compile.
#[test]
fn erased_callback_list() -> TestResult {
    verified_program("erased_callback_list", &[]).map(drop)
}

/// An untyped argument whose interface holds lists and dictionaries of functions
/// in its fields: the method and the caller write to the same ones.
#[test]
fn adopted_interface_containers() -> TestResult {
    verified_program("adopted_interface_containers", &[]).map(drop)
}
