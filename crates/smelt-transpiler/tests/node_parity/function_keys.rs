//! Functions as `Map` keys and `Set` members.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// A function key is the JavaScript function it denotes: an adapter to the
/// collection's function type (a closure that can throw, stored at a key type
/// that cannot) is found by the closure it adapts.
///
/// Behaviour, against Node: `set`, `get`, `has`, `delete`, `size` and
/// iteration of a `Map` and a `Set`, a key of another spelling of the type, a
/// key read back from the collection, and keys made in a loop, of which each
/// is its own. Type preservation: the map keeps its function key type.
#[test]
fn function_key_lookup() -> TestResult {
    let program = verified_program("function_key_lookup", &[])?;
    ensure(
        program.contains("SmeltJsMap<::std::rc::Rc<dyn Fn(f64) -> f64>, "),
        format!("the map's key is a typed function:\n{program}"),
    )
}

/// The same in a program with nothing dynamic in it, whose crate carries no
/// erased runtime unless the keys need it.
#[test]
fn function_key_lookup_alone() -> TestResult {
    verified_program("function_key_lookup_alone", &[]).map(|_| ())
}

/// Behaviour, against Node: a function that throws, stored where the callable
/// type is another one and so through an adapter, is still found by `===`,
/// `includes` and `indexOf`, directly and through a parameter.
#[test]
fn function_identity_adapted() -> TestResult {
    verified_program("function_identity_adapted", &[]).map(drop)
}

/// Behaviour, against Node: a program with two callable types that only tests
/// functions for presence (`=== undefined`, `=== null`).
///
/// Layout, on the same source: presence is not identity, so the program does
/// not carry the erased runtime and a tested callback stays borrowed.
#[test]
fn function_presence() -> TestResult {
    let program = verified_program("function_presence", &[])?;
    ensure(
        !program.contains("SmeltUnknown"),
        format!("a presence test brought the erased runtime in:\n{program}"),
    )?;
    ensure(
        program.contains("fn run(step: &dyn Fn(f64) -> f64"),
        format!("a callback tested for presence is no longer borrowed:\n{program}"),
    )
}
