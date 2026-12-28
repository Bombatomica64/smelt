//! The fallback is evaluated before resuming, including on a hit.

#[test]
fn next_with_a_different_default_type() -> crate::common::TestResult {
    crate::verify_python_parity("next_default")
}
