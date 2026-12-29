//! A program name, a shared list of arguments and reads at EOF.

#[test]
fn arguments_and_standard_input() -> crate::common::TestResult {
    crate::verify_python_parity("standard_input")
}

/// A child inherits streams or captures both, and never invokes a shell.
#[test]
fn command_arguments_and_streams() -> crate::common::TestResult {
    crate::verify_python_parity("process_streams")
}

/// An exit can be caught and always runs the enclosing finally block.
#[test]
fn exit_unwinds_before_returning_a_status() -> crate::common::TestResult {
    crate::verify_python_parity("system_exit")
}

/// Parse positional input and optional text from explicit argument lists.
#[test]
fn command_line_fields() -> crate::common::TestResult {
    crate::verify_python_parity("argument_parser")
}
