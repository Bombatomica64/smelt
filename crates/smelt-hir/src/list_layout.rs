//! How the program asks for lists of a record type to be stored.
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

use serde::{Deserialize, Serialize};

use crate::{Crate, FileId, Item, Span, Symbol};

/// The layout that a mark names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ListLayout {
    /// `@columns`: one array for each field.
    Columns,
    /// `@rows`: whole records, never columns.
    Rows,
}

/// The marked record types of a program, each with its declaration.
pub type ListLayouts = BTreeMap<Symbol, (ListLayout, Span)>;

/// The words that may stand between the comment and where a declaration begins.
const MODIFIERS: [&str; 5] = ["export", "default", "declare", "abstract", "type"];

/// The marks of the record types of `krate`, whose files have the texts `text_of` gives.
pub fn read<'text>(krate: &Crate, text_of: impl Fn(FileId) -> Option<&'text str>) -> ListLayouts {
    let declared = krate.items.iter().filter_map(|item| match item {
        Item::Class(own) => Some((own.name, own.span)),
        Item::Interface(own) => Some((own.name, own.span)),
        Item::Function(_) | Item::TypeAlias(_) | Item::Const(_) | Item::MutableGlobal(_) => None,
    });
    declared
        .filter_map(|(name, span)| {
            let before = text_of(span.file)?.get(..usize::try_from(span.start).ok()?)?;
            Some((name, (mark_at_end(before)?, span)))
        })
        .collect()
}

/// The mark in the comments that `text` ends with, the nearest one first.
fn mark_at_end(text: &str) -> Option<ListLayout> {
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
        if let Some(mark) = comment.lines().rev().find_map(mark_of_line) {
            return Some(mark);
        }
        rest = before.trim_end();
    }
}

/// The mark that a line of a comment begins with.
fn mark_of_line(line: &str) -> Option<ListLayout> {
    let words =
        line.trim_start_matches(|start: char| start.is_whitespace() || "/*#".contains(start));
    match words.split_whitespace().next()? {
        "@columns" => Some(ListLayout::Columns),
        "@rows" => Some(ListLayout::Rows),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{ListLayout, mark_at_end};

    #[test]
    fn a_mark_stands_in_the_comment_above_the_declaration() {
        for (text, mark) in [
            ("/** @columns */\n", Some(ListLayout::Columns)),
            ("/** @rows */ export ", Some(ListLayout::Rows)),
            (
                "/**\n * What a station saw.\n * @columns read by one field\n */\nexport type ",
                Some(ListLayout::Columns),
            ),
            ("// @columns\n// A reading.\n", Some(ListLayout::Columns)),
            (
                "# @columns\n@dataclass(frozen=True)\n",
                Some(ListLayout::Columns),
            ),
            ("", None),
            ("/** A list of @columns. */\n", None),
            ("/** @columnsWide */\n", None),
            ("/** @columns */\nconst first = 1;\n", None),
            ("x = 1  # @columns\n", None),
        ] {
            assert_eq!(mark_at_end(text), mark, "{text:?}");
        }
    }
}
