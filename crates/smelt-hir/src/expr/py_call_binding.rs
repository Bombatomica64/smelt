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
    /// Remember how a call of a function value binds its arguments:
    /// `[function, whole]`, where `whole(function, items: list[Any], names:
    /// dict[str, Any])` calls it with them.
    Describe {
        /// The function as the error of a repeated keyword names it, with its
        /// module.
        callee: String,
    },
    /// Call a function value with arguments only the run tells: `[function,
    /// items: list[Any], names: list[dict[str, Any]], otherwise]`. It binds them
    /// as `Describe` said, or through `otherwise`, which takes what `whole`
    /// does and knows only the function's type. Answers what `otherwise` does.
    Held,
    /// Call a method of a value of no static type with arguments only the run
    /// tells: `[receiver, items: list[Any], names: list[dict[str, Any]]]`. A call
    /// of the value itself is its `__call__`.
    Method {
        /// The method.
        method: String,
    },
}

/// The parameter list of a Python function, as a call binds it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PyCallShape {
    /// The module of the function.
    pub module: String,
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
    /// Whether it is a class without an `__init__`, which takes nothing.
    pub is_plain_class: bool,
}

impl PyCallShape {
    /// The function as the error of a repeated keyword names it.
    #[must_use]
    pub fn named(&self) -> String {
        format!("{}.{}", self.module, self.callee)
    }
}

impl PyCallStep {
    /// The step's `dump` spelling.
    #[must_use]
    pub const fn text(&self) -> &'static str {
        match self {
            Self::Keywords { .. } => "keywords",
            Self::Arguments(_) => "arguments",
            Self::Describe { .. } => "describe",
            Self::Held => "held",
            Self::Method { .. } => "method",
        }
    }

    /// Whether it may raise.
    #[must_use]
    pub const fn is_fallible(&self) -> bool {
        !matches!(self, Self::Describe { .. })
    }
}
