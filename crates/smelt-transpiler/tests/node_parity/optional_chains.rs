//! Chains of `?.`: each link is evaluated once, at its place, and nothing right
//! of an absent one runs.

use crate::common::{TestResult, ensure};
use crate::{verified_program, verify_node_parity};

/// `link?.on("d")?.dial()` called `on` twice: once for the test, once for the
/// value.
#[test]
fn a_link_is_evaluated_once() -> TestResult {
    verify_node_parity("optional_chain_links_once")
}

/// Two and three links, an index with an effect, a getter that answers a
/// function, and a hole.
#[test]
fn a_chain_of_calls_and_indexes_runs_in_order() -> TestResult {
    verify_node_parity("optional_chain_calls")
}

/// The chain as the receiver of a call with arguments, and with `await`.
#[test]
fn a_chain_is_the_receiver_of_a_call() -> TestResult {
    verify_node_parity("optional_chain_receivers")
}

/// `delete a?.b?.c` was refused.
#[test]
fn delete_ends_with_its_chain() -> TestResult {
    verify_node_parity("optional_chain_delete")
}

/// Closures, optional methods, nested lists, texts and erased values.
#[test]
fn every_kind_of_link_ends_the_chain() -> TestResult {
    verify_node_parity("optional_chain_erased_links")
}

/// `!` between links, a chain as a condition and before `??`. The key of a
/// skipped `?.[key()]` ran, and a number's own method was refused after `?.`.
#[test]
fn a_chain_is_tested_and_defaulted() -> TestResult {
    verify_node_parity("optional_chain_conditions")
}

/// Rule: `?.` before `toFixed`, `toPrecision`, `toExponential` or
/// `toLocaleString` asks whether the number is there, as before any other
/// method.
///
/// Behaviour, against Node: an absent number answers `undefined`, the argument
/// is not evaluated for it, and the rest of the chain is skipped.
///
/// Type preservation, on the same source: the number stays an `Option<f64>`.
#[test]
fn formatted_numbers_that_may_be_absent() -> TestResult {
    let program = verified_program("formatted_numbers_that_may_be_absent", &[])?;
    ensure(
        program.contains("smelt_optional_receiver: Option<f64> = closure_arg_0.price"),
        "a number that may be absent is erased before it is formatted",
    )
}
