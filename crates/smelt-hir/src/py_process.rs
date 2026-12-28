//! How a Python command's streams reach the caller.

/// A command whose result is discarded or read directly as text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PyProcessOutput {
    /// Pass standard streams through.
    Inherit,
    /// Capture both streams and return standard output.
    Stdout,
    /// Capture both streams and return standard error.
    Stderr,
}
