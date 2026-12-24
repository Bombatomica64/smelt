//! One container passed to several parameters of a call that write it.

use crate::common::{TestResult, ensure};
use crate::{verified_program, verify_node_parity};

/// Each such argument was a `&mut` borrow of the one local, which rustc
/// refuses (E0499). The local is a shared handle, so each gets a handle.
///
/// A container named once is still borrowed: it needs no second handle.
#[test]
fn one_container_reaches_every_writing_parameter() -> TestResult {
    let program = verified_program("repeated_container_arguments", &[])?;
    ensure(
        program.contains("lists(&mut list.clone(), &mut list.clone())"),
        "a repeated list is not passed as two handles",
    )?;
    ensure(
        !program.contains("lists(&mut list, &mut list)"),
        "a repeated list is borrowed twice",
    )
}

/// `a = [9]; a.push(1)` on a parameter passed as `&mut` did not compile (E0308):
/// a parameter assigned as a whole holds a handle of its own.
#[test]
fn a_reassigned_container_parameter_leaves_the_callers_container() -> TestResult {
    verify_node_parity("reassigned_container_parameters")
}
