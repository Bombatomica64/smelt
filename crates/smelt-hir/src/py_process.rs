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

/// An argument parser with a fixed set of destinations.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PyParser {
    /// Description printed by help.
    pub description: Option<usize>,
    /// Fields in declaration order.
    pub arguments: Vec<PyArgument>,
}

/// One argument accepted by an argument parser.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PyArgument {
    /// Positional name or option spelling including the dashes.
    pub spelling: String,
    /// Attribute in the resulting namespace.
    pub destination: String,
    /// Help for this input.
    pub help: Option<usize>,
    /// Operand holding the default value, evaluated at declaration time.
    pub default: Option<usize>,
    /// Display name in usage messages.
    pub metavar: Option<String>,
    /// Conversion and cardinality.
    pub kind: PyArgumentKind,
    /// Whether absence is a usage error.
    pub required: bool,
}

/// Value extracted from a parsed command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PyArgumentKind {
    /// A single string.
    Text,
    /// A pathlib path.
    Path,
    /// A `store_true` switch.
    Flag,
    /// Zero or more positional strings.
    Many,
}
