//! The record types that the program asks to store with one array for each field.
//!
//! ```text
//! /** @columns */
//! interface Reading { station: number; rain: number }
//! ```
//!
//! ```text
//! # @columns
//! @dataclass
//! class Reading: ...
//! ```
//!
//! The mark is a word in the comment directly above the declaration, so the program means
//! the same without Smelt: a TypeScript interface takes no decorator, and one on a Python
//! class would be a function that the program has to import. It is read from the text in
//! front of the declaration, which is the same rule for both languages.

use std::collections::BTreeMap;

use crate::{Crate, FileId, Item, Span, Symbol};

/// The marked record types of a program, each with its declaration.
pub type ColumnMarks = BTreeMap<Symbol, Span>;

/// The words that may stand between the comment and where a declaration begins.
const MODIFIERS: [&str; 5] = ["export", "default", "declare", "abstract", "type"];

/// The marks of the record types of `krate`, whose files have the texts `text_of` gives.
pub fn read<'text>(krate: &Crate, text_of: impl Fn(FileId) -> Option<&'text str>) -> ColumnMarks {
    let declared = krate.items.iter().filter_map(|item| match item {
        Item::Class(own) => Some((own.name, own.span)),
        Item::Interface(own) => Some((own.name, own.span)),
        Item::Function(_) | Item::TypeAlias(_) | Item::Const(_) | Item::MutableGlobal(_) => None,
    });
    declared
        .filter_map(|(name, span)| {
            let before = text_of(span.file)?.get(..usize::try_from(span.start).ok()?)?;
            ends_with_mark(before)?.then_some((name, span))
        })
        .collect()
}

/// Whether the mark is in the comments that `text` ends with. It ends the search with
/// `None` at the first line that is no comment.
fn ends_with_mark(text: &str) -> Option<bool> {
    let mut rest = text.trim_end();
    loop {
        let modifier = MODIFIERS.iter().find_map(|word| {
            let before = rest.strip_suffix(word)?;
            let is_word = !before.ends_with(|end: char| end.is_alphanumeric() || end == '_');
            is_word.then_some(before)
        });
        let (before, comment) = if let Some(before) = modifier {
            (before, "")
        } else if let Some(inside) = rest.strip_suffix("*/") {
            inside.rsplit_once("/*")?
        } else {
            let start = rest.rfind('\n').map_or(0, |end| end.saturating_add(1));
            let (before, line) = rest.split_at_checked(start)?;
            let line = line.trim_start();
            if line.starts_with('@') {
                // A decorator of the class.
                (before, "")
            } else if line.starts_with("//") || line.starts_with('#') {
                (before, line)
            } else {
                return None;
            }
        };
        if comment.lines().any(begins_with_mark) {
            return Some(true);
        }
        rest = before.trim_end();
    }
}

/// Whether a line of a comment begins with the mark.
fn begins_with_mark(line: &str) -> bool {
    let words =
        line.trim_start_matches(|start: char| start.is_whitespace() || "/*#".contains(start));
    words.split_whitespace().next() == Some("@columns")
}

#[cfg(test)]
mod tests {
    use super::ends_with_mark;

    #[test]
    fn a_mark_stands_in_the_comment_above_the_declaration() {
        for (text, mark) in [
            ("/** @columns */\n", true),
            ("/** @columns */ export ", true),
            (
                "/**\n * What a station saw.\n * @columns read by one field\n */\nexport type ",
                true,
            ),
            ("// @columns\n// A reading.\n", true),
            ("# @columns\n@dataclass(frozen=True)\n", true),
            ("", false),
            ("/** A list of @columns. */\n", false),
            ("/** @columnsWide */\n", false),
            ("/** @columns */\nconst first = 1;\n", false),
            ("x = 1  # @columns\n", false),
        ] {
            assert_eq!(ends_with_mark(text) == Some(true), mark, "{text:?}");
        }
    }
}
