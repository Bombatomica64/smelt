//! A `Proxy` read at a typed record.

use crate::common::TestResult;
use crate::verify_node_parity;

/// A `Proxy` returned as a `Record<string, K>` was copied without its traps where
/// `K` was a stated type, and refused where the record was written out.
#[test]
fn a_typed_record_runs_the_traps_of_its_proxy() -> TestResult {
    verify_node_parity("typed_proxies")
}
