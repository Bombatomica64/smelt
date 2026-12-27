//! What a join of values of several types answers, and what a collection takes.

use crate::common::{TestResult, ensure, generated_fn};
use crate::{verified_program, verify_node_parity};

/// Behaviour, against Node: `w ?? (up ? record : 7)` answers every kind of value
/// its arms hold. The join kept the type of its left side, so the number did not
/// fit and the Rust did not compile.
#[test]
fn joined_kinds() -> TestResult {
    verify_node_parity("joined_kinds")
}

/// Behaviour, against Node: the parts of an entry given to `new Map` are taken as
/// `map.set` takes them. A class instance beside an interface key was refused.
#[test]
fn map_entry_parts() -> TestResult {
    verify_node_parity("map_entry_parts")
}

/// Behaviour, against Node: `c ? value : 0` over a type parameter gives the
/// value or the number.
///
/// Types: the result is the union of the two, and the parameter is not erased
/// to hold the number.
#[test]
fn conditional_of_a_type_parameter_and_a_number() -> TestResult {
    let program = verified_program("conditional_of_a_type_parameter_and_a_number", &[])?;
    for name in ["or_zero", "zero_or"] {
        let function = generated_fn(&program, name)?;
        ensure(
            function.contains("::M0(") && function.contains("::M1("),
            format!("the arms are not two kinds of value:\n{function}"),
        )?;
    }
    Ok(())
}
