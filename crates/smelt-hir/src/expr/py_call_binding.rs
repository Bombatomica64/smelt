//! What a Python call whose argument count only the run tells checks before it
//! binds its parameters.
//!
//! `f(*xs, **extra)` passes as many values as `xs` has items and as many names
//! as `extra` has keys. The frontend writes which argument each parameter
//! takes as ordinary expressions over the two; what is left is `CPython`'s
//! `TypeError` for a call that does not fit, and that is one runtime function
//! over the callee's parameter list.

use serde::{Deserialize, Serialize};

/// One check of such a call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PyCallStep {
    /// The names a `**extra` or a group of written keywords adds to the call's:
    /// `[names so far: list[str], added: list[str]]`. The first list grows, and
    /// a name in both raises.
    Keywords {
        /// The callee as the error names it, with its module.
        callee: String,
    },
    /// Whether the parameters take what is passed: `[positional count: int,
    /// names: list[str]]`.
    Arguments(PyCallShape),
}

/// The parameter list of a Python function, as a call binds it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PyCallShape {
    /// The function as an error names it: `f`, `Greeter.greet`.
    pub callee: String,
    /// Each parameter but `*args` and `**kwargs`: its name, and whether it has
    /// a default. A method's receiver is the first.
    pub parameters: Vec<(String, bool)>,
    /// How many of them a call passes by position only.
    pub positional_only: usize,
    /// How many of them a call may pass by position.
    pub positional: usize,
    /// Whether it has a `*args`.
    pub takes_items: bool,
    /// Whether it has a `**kwargs`.
    pub takes_names: bool,
}

impl PyCallStep {
    /// The step's `dump` spelling.
    #[must_use]
    pub const fn text(&self) -> &'static str {
        match self {
            Self::Keywords { .. } => "keywords",
            Self::Arguments(_) => "arguments",
        }
    }
}
