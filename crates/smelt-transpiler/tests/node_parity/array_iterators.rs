//! Iterators over arrays: `values()`, `keys()`, `entries()`, `[Symbol.iterator]()`.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: an array iterator is a position on the array it was
/// made from. `next()` takes nothing out of the array, sees what is pushed or
/// removed meanwhile, and stays finished once it answered `done`; spread,
/// destructuring, `Array.from` and `for...of` go on from where it stands.
///
/// On the same source: a loop over `xs.entries()` reads the array item by item,
/// with no iterator object and no copy of the pairs.
#[test]
fn array_iterators() -> TestResult {
    let program = verified_program("array_iterators", &[])?;
    let walk = generated_fn(&program, "grow_while_walking");
    ensure(
        !walk.is_empty() && !walk.contains("collect") && !walk.contains("smelt_live_iterator"),
        format!("the loop must read the array as it goes on:\n{walk}"),
    )
}

/// Behaviour, against Node: the iterators of arrays, maps, sets and strings
/// have no `return()`, so a loop left early, a throw or a destructuring leaves
/// them where they are, while a generator is closed. An array made from an
/// iterator is a new one.
#[test]
fn iterators_left_open() -> TestResult {
    verified_program("iterators_left_open", &[]).map(drop)
}
