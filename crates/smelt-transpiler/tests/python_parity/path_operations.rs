//! Native paths retain lexical parent components until resolved.

#[test]
fn paths_are_typed_across_calls() -> crate::common::TestResult {
    crate::verify_python_parity("path_operations")
}
