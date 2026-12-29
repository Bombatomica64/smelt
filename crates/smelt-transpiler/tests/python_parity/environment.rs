//! Aliases of the environment agree on missing, empty and present values.

#[test]
fn shared_environment_mapping() -> crate::common::TestResult {
    crate::verify_python_parity("environment_mapping")
}
