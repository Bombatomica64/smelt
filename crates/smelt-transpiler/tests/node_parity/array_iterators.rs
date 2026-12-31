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
    let walk = generated_fn(&program, "grow_while_walking")?;
    ensure(
        !walk.contains("collect") && !walk.contains("smelt_live_iterator"),
        format!("the loop must read the array as it goes on:\n{walk}"),
    )
}

/// Behaviour, against Node: `URLSearchParams`, `Headers`, `FormData` and
/// `matchAll` answer iterators with a position, and a variable that holds an
/// array's iterator and later a generator closes only the generator.
///
/// On the same source: the loop over a constant that holds a built-in iterator
/// has nothing to close and nothing to catch, so the function cannot throw.
#[test]
fn builtin_iterator_steps() -> TestResult {
    let program = verified_program("builtin_iterator_steps", &[])?;
    let walk = generated_fn(&program, "sum_after_first")?;
    ensure(
        walk.contains("(items: SmeltList<f64>) -> f64 {") && !walk.contains("smelt_catch_panic("),
        format!("stepping an array's iterator cannot throw:\n{walk}"),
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

/// Behaviour, against Node: a constant that holds a built-in iterator and is
/// iterated in one place, with changes between the two, loops and functions
/// around the use, a second constant of the same name and an exported one.
///
/// On the same source: where the use runs once, the loop reads the array item
/// by item and no iterator object is made.
#[test]
fn iterators_held_by_constants() -> TestResult {
    let program = verified_program("iterators_held_by_constants", &[])?;
    let walk = generated_fn(&program, "walk")?;
    ensure(
        !walk.contains("smelt_live_iterator"),
        format!("the constant must hold the array:\n{walk}"),
    )
}

/// A field of a class or an interface holds an iterator, a generator or an
/// async generator, of a generic class too, and it is one object in a copy.
#[test]
fn iterators_in_fields() -> TestResult {
    verified_program("iterators_in_fields", &[]).map(drop)
}

/// Behaviour, against Node: a position from `keys()` or `entries()` is a number
/// like any other once it is stored: a map key, a set member, an element to
/// look for. They used to be integers the lookups could not match.
///
/// On the same source: a loop that only indexes with them keeps integers.
#[test]
fn array_positions_are_numbers() -> TestResult {
    let program = verified_program("array_positions_are_numbers", &[])?;
    let walked = generated_fn(&program, "walked")?;
    ensure(
        !walked.contains("Vec<f64>") && !walked.contains(" as usize"),
        format!("the loop must index with integers:\n{walked}"),
    )
}
