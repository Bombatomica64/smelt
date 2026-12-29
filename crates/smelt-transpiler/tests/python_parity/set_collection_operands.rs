//! Concrete iterables as operands of Python set methods.

#[test]
fn set_methods_accept_collection_operands() -> crate::common::TestResult {
    crate::verify_python_parity("set_collection_operands")
}
