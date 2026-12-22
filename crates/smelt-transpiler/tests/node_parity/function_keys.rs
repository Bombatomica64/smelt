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
