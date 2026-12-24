//! Keys of element reads and writes.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// The key of an element read or write moves at its last use. A key read again
/// by a later turn, a handler, a `finally`, a closure or its own statement
/// stays; so does a list whose element is still looked at. A wrong move is a
/// use-after-move compile error.
///
/// Layout, on the same source: `put` writes `k` without a copy of it.
#[test]
fn index_keys() -> TestResult {
    let program = verified_program("index_keys", &[])?;
    let put = program
        .split_once("fn put(")
        .and_then(|(_, rest)| rest.split_once("\n}"))
        .map_or("", |(body, _)| body);
    ensure(
        put.contains('k') && !put.contains("k.clone()"),
        format!("the key's last use copies it:\n{put}"),
    )
}
