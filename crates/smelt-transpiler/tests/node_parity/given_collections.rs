//! Callbacks that are given the collection they are called for.

use crate::common::{TestResult, ensure};
use crate::verified_program;

/// Rule: a `Map` argument binds the type parameters of its keys and values, as a list, a set
/// and a dictionary do.
///
/// Behaviour, against Node: a callback looks its own key up in the map it is given, with
/// `get` and `has`, and writes there with `set`, for values that are objects, numbers and
/// lists; the same with a set and an array.
///
/// Types: the callee keeps both parameters. Before, `K` stayed open in the callback's map and
/// the lookup was refused.
#[test]
fn a_callback_looks_its_key_up_in_the_map_it_is_given() -> TestResult {
    let program = verified_program("callbacks_given_their_collection", &[])?;
    for function in ["find_value", "find_key", "find_in", "each_entry"] {
        let signature = program
            .lines()
            .find(|line| line.contains(&format!("fn {function}<K: ")))
            .ok_or_else(|| format!("`{function}` does not keep its key type in:\n{program}"))?;
        ensure(
            signature.matches("SmeltJsMap<K, V>").count() == 2,
            format!("`{function}` and its callback do not take the typed map: {signature}"),
        )?;
    }
    Ok(())
}
