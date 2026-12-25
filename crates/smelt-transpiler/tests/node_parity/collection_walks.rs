//! Loops over a `Map` or `Set` that the loop itself changes.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: `for...of`, `forEach` and half-used iterators over
/// a map or set visit every entry not deleted before its turn, once: deleting
/// the visited entry skips nothing, one deleted and added again is visited
/// again, `clear()` ends the loop unless entries follow, two loops on one map
/// keep their own places, and the storage may compact under all of them.
///
/// Type preservation, on the same source: the loops step over positions of the
/// typed collection, with no iterator object and no copy of the entries.
#[test]
fn collections_changed_in_loops() -> TestResult {
    let program = verified_program("collections_changed_in_loops", &[])?;
    let filled = program.split_once("fn main(").map_or("", |(_, body)| body);
    ensure(
        filled.contains(".smelt_next_position(0)") && filled.contains("!= usize::MAX {"),
        format!("the loops must step over positions:\n{program}"),
    )
}

/// Behaviour, against Node: loops that change nothing, over small and large
/// maps and sets with entries deleted before, and loops whose change comes from
/// another name of the collection, a function, a method, a callback or a getter.
///
/// On the same source: a loop that writes nothing steps over the storage, and
/// one whose callback may delete goes by position.
#[test]
fn collections_left_alone_in_loops() -> TestResult {
    let program = verified_program("collections_left_alone_in_loops", &[])?;
    let shown = generated_fn(&program, "shown")?;
    let visit = generated_fn(&program, "visit")?;
    ensure(
        !shown.contains("smelt_next_position") && !visit.contains("smelt_next_slot"),
        format!("only a loop that writes nothing may walk the storage:\n{shown}\n{visit}"),
    )
}
