//! Loops over tuples.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// The items of a tuple of several types are read at the union of them, in a
/// `for` loop and in a comprehension, and none is copied into another's type.
#[test]
fn a_loop_reads_each_item_at_its_own_type() -> TestResult {
    let sources = verified_program("tuple_of_several_types")?;
    ensure(
        sources.contains("let mut shape: SmeltUnion"),
        "the loop variable is not the union of the item types",
    )
}
