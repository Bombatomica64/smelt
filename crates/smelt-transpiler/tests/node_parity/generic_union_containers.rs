//! Generic functions returning a union with a type parameter inside a container.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// `(T | number)[]` returned at `T = Tag` holds the instance that was passed.
///
/// Rule: a generic union in a callee's return is the callee's enum at the
/// call's bindings wherever it sits, bare or inside a container, and converts
/// arm by arm there.
///
/// Requirements: Node's output for an array, `Map`, `Record`, `Set`, tuple and
/// promise, instance identity in each, and `T` bound to a union, `| null` and
/// `| undefined`. A `Set` result did not compile before. Type preservation:
/// an array enters `grown` as itself.
#[test]
fn generic_union_containers() -> TestResult {
    let program = verified_program("generic_union_containers", &[])?;
    ensure(
        program.contains("grown(mine.clone(), 5.0)"),
        "an array is passed to `grown` as itself",
    )
}
