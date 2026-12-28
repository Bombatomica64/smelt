//! A program name, a shared list of arguments and reads at EOF.

#[test]
fn arguments_and_standard_input() -> crate::common::TestResult {
    crate::verify_python_parity("standard_input")
}
