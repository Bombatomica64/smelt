//! What a compiler can tell of a Python regular expression written in the
//! program, by the reader the program itself runs (`runtime/py_re_syntax.rs`).

/// The reader, as a generated crate has it.
mod reader {
    include!("runtime/py_re_syntax.rs");

    /// See [`super::read`].
    pub(super) fn read(pattern: &str, flags: u32) -> Result<Option<super::PatternGroups>, String> {
        match SmeltPyPatternReader::read(pattern, flags, SmeltPyTextNeeds::default()) {
            Ok(text) => Ok(Some(super::PatternGroups {
                names: text.names,
                always: text.always,
            })),
            Err(SmeltPyPatternError::Engine(reason)) => Err(reason),
            Err(_) => Ok(None),
        }
    }
}

/// The groups of a pattern, the first being group 1.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PatternGroups {
    /// The name of each.
    pub names: Vec<Option<String>>,
    /// Whether each takes part in every match.
    pub always: Vec<bool>,
}

/// The groups of `pattern`, or `None` when Python refuses it, which the
/// program finds out where it runs.
///
/// # Errors
///
/// What Python does with this pattern and the engine cannot.
pub fn read(pattern: &str, flags: u32) -> Result<Option<PatternGroups>, String> {
    reader::read(pattern, flags)
}
