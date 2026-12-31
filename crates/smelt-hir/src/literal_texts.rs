//! Which texts a declared type admits, where it is a union of string literals.
//!
//! HIR lowers `"fast" | "slow"` to [`crate::Type::String`]: every operation on
//! such a value is one on a string. Storage can do better, an enum of the two,
//! where the program never puts another text there. Only the declaration says
//! which texts those are, so a frontend notes them beside the types, by the
//! span of what declares the value ([`crate::Crate::literal_texts`]).
//!
//! A note is what the source states, not what holds at run time: a cast or an
//! untyped write can leave another text in the slot.

use serde::{Deserialize, Serialize};

use crate::Span;

/// The notes of a program: by the span of a binding's name, of a field's
/// declaration, or of a whole function for what it returns.
pub type LiteralTextNotes = Vec<(Span, LiteralTexts)>;

/// The literal unions in one declared type, by where in it they stand.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiteralTexts {
    /// The type itself, or what it holds beside an absent value.
    pub own: Option<TextUnion>,
    /// Those inside, by position in [`crate::Type::children`]: a list's element
    /// is 0, a map's key 0 and its value 1.
    pub inside: Vec<(usize, Self)>,
}

impl LiteralTexts {
    /// Whether the type names no literal union.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.own.is_none() && self.inside.is_empty()
    }

    /// The type whose parts have the unions `parts`, in the order of
    /// [`crate::Type::children`].
    #[must_use]
    pub fn around(parts: impl IntoIterator<Item = Self>) -> Self {
        Self {
            own: None,
            inside: parts
                .into_iter()
                .enumerate()
                .filter(|(_, part)| !part.is_empty())
                .collect(),
        }
    }
}

/// On one line: the alias and its texts, then what is inside by position,
/// `Mode(fast|slow)` or `1: 0: (x)`.
impl std::fmt::Display for LiteralTexts {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(union) = &self.own {
            let name = union.name.as_deref().unwrap_or_default();
            write!(formatter, "{name}({})", union.texts.join("|"))?;
        }
        for (count, (position, part)) in self.inside.iter().enumerate() {
            let separator = if count == 0 { "" } else { ", " };
            write!(formatter, "{separator}{position}: {part}")?;
        }
        Ok(())
    }
}

/// A union of string literals.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TextUnion {
    /// The alias it was written through, if it was.
    pub name: Option<String>,
    /// Its texts, sorted, each once: the order the source has them in is no
    /// part of a union.
    texts: Vec<String>,
}

impl TextUnion {
    /// The union of `texts`, or `None` for no text.
    #[must_use]
    pub fn new(name: Option<String>, mut texts: Vec<String>) -> Option<Self> {
        texts.sort_unstable();
        texts.dedup();
        (!texts.is_empty()).then_some(Self { name, texts })
    }

    /// Its texts, sorted.
    #[must_use]
    pub fn texts(&self) -> &[String] {
        &self.texts
    }
}
