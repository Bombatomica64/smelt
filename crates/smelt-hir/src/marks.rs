//! What a program asks for in the comment directly above a declaration or a statement.
//!
//! ```text
//! /** @columns */
//! interface Reading { station: number; rain: number }
//!
//! // @parallel
//! for (const one of readings) if (one.rain > limit) wet++;
//! ```
//!
//! ```text
//! # @columns
//! @dataclass
//! class Reading: ...
//! ```
//!
//! `@columns` stores the lists of a record type with one array for each field, and
//! `@parallel` runs the turns of a loop on several cores. A mark is a word in a comment, so the
//! program means the same without Smelt: a TypeScript interface or a statement takes no
//! decorator, and one on a Python class would be a function that the program has to import. It
//! is read from the text in front of what it marks, which is the same rule for both languages.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{Crate, FileId, Item, Span, Symbol};

/// The marked record types of a program, each with its declaration.
pub type ColumnMarks = BTreeMap<Symbol, Span>;

/// A loop that a mark `@parallel` speaks of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkedLoop {
    /// Where its word is: the `for`, or the name of the method of a list.
    pub at: Span,
    /// What is done in each turn: the body, or the arguments of the method.
    pub body: Span,
    /// Whether it puts a list in order.
    pub is_sort: bool,
}

/// A mark `@parallel`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParallelMark {
    /// The word itself.
    pub at: Span,
    /// The loops of what it stands above that are in no other loop, in the order of the source.
    pub loops: Vec<MarkedLoop>,
}

/// The marks `@parallel` of one file, while a front end goes through its syntax.
#[derive(Debug)]
pub struct ParallelMarks<'text> {
    /// The file and its text.
    file: FileId,
    /// Its text.
    text: &'text str,
    /// The marks that stand above something, each once.
    found: BTreeMap<usize, Vec<MarkedLoop>>,
}

impl<'text> ParallelMarks<'text> {
    /// Those of `text`, the source of `file`; `None` where the word is not in it.
    #[must_use]
    pub fn of(file: FileId, text: &'text str) -> Option<Self> {
        text.contains(PARALLEL).then_some(Self {
            file,
            text,
            found: BTreeMap::new(),
        })
    }

    /// Whether a mark stands above what begins at `start`, the outermost statement or
    /// function that does. Then `loops` are the ones it speaks of.
    pub fn visit(&mut self, start: u32, loops: impl FnOnce() -> Vec<MarkedLoop>) {
        let before = usize::try_from(start)
            .ok()
            .and_then(|end| self.text.get(..end));
        if let Some(mark) = before.and_then(|text| mark_above(text, PARALLEL)) {
            self.found.entry(mark).or_insert_with(loops);
        }
    }

    /// Every mark of the file, whose comments are `comments`: one that stands above nothing
    /// speaks of no loop.
    #[must_use]
    pub fn finish(mut self, comments: impl IntoIterator<Item = (u32, u32)>) -> Vec<ParallelMark> {
        for (start, end) in comments {
            let Some((first, text)) = usize::try_from(start)
                .ok()
                .zip(usize::try_from(end).ok())
                .and_then(|(from, to)| Some((from, self.text.get(from..to)?)))
            else {
                continue;
            };
            if let Some(at) = mark_in(text, PARALLEL) {
                self.found.entry(first.saturating_add(at)).or_default();
            }
        }
        let file = self.file;
        let marks = self.found.into_iter().filter_map(|(at, loops)| {
            let start = u32::try_from(at).ok()?;
            let end = u32::try_from(at.checked_add(PARALLEL.len())?).ok()?;
            Some(ParallelMark {
                at: Span::new(file, start, end),
                loops,
            })
        });
        marks.collect()
    }
}

/// The mark of a record type whose lists are stored by field.
const COLUMNS: &str = "@columns";

/// The mark of a loop that runs on several cores.
const PARALLEL: &str = "@parallel";

/// The words that may stand between the comment and where a declaration begins.
const MODIFIERS: [&str; 5] = ["export", "default", "declare", "abstract", "type"];

/// The marks of the record types of `krate`, whose files have the texts `text_of` gives.
pub fn read_columns<'text>(
    krate: &Crate,
    text_of: impl Fn(FileId) -> Option<&'text str>,
) -> ColumnMarks {
    let declared = krate.items.iter().filter_map(|item| match item {
        Item::Class(own) => Some((own.name, own.span)),
        Item::Interface(own) => Some((own.name, own.span)),
        Item::Function(_) | Item::TypeAlias(_) | Item::Const(_) | Item::MutableGlobal(_) => None,
    });
    declared
        .filter_map(|(name, span)| {
            let before = text_of(span.file)?.get(..usize::try_from(span.start).ok()?)?;
            mark_above(before, COLUMNS).map(|_| (name, span))
        })
        .collect()
}

/// Where `mark` is in the comments that `text` ends with. The first line that is no comment
/// ends the search.
fn mark_above(text: &str, mark: &str) -> Option<usize> {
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
        if let Some(at) = mark_in(comment, mark) {
            // A comment ends where the text does, or two characters before.
            let start = rest.rfind(comment).filter(|_| !comment.is_empty())?;
            return Some(start.saturating_add(at));
        }
        rest = before.trim_end();
    }
}

/// Where `mark` is in `comment`, as the first word of one of its lines.
fn mark_in(comment: &str, mark: &str) -> Option<usize> {
    let mut start = 0_usize;
    for line in comment.split_inclusive('\n') {
        let words =
            line.trim_start_matches(|first: char| first.is_whitespace() || "/*#".contains(first));
        // What ends a comment of one line may touch the word.
        let word = words.split_whitespace().next().unwrap_or_default();
        if word.trim_end_matches("*/") == mark {
            return Some(start.saturating_add(line.len().saturating_sub(words.len())));
        }
        start = start.saturating_add(line.len());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{COLUMNS, MarkedLoop, PARALLEL, ParallelMarks, mark_above};
    use crate::{FileId, Span};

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
            let found = mark_above(text, COLUMNS);
            assert_eq!(found.is_some(), mark, "{text:?}");
            assert_eq!(
                found,
                mark.then(|| text.find(COLUMNS)).flatten(),
                "{text:?}"
            );
        }
    }

    /// A mark belongs to the outermost thing that begins below it, and one above nothing is
    /// still a mark.
    #[test]
    fn every_mark_of_a_file_is_found_once() {
        let text = "// @parallel\nfor (;;) {}\n/* @parallel */\nconst x = '// @parallel';\n";
        let file = FileId(0);
        let marked = MarkedLoop {
            at: Span::new(file, 13, 16),
            body: Span::new(file, 22, 24),
            is_sort: false,
        };
        let marks = ParallelMarks::of(file, text).map(|mut marks| {
            marks.visit(13, || vec![marked]);
            marks.visit(13, Vec::new);
            marks.finish([(0, 12), (25, 40)])
        });
        let found = marks.unwrap_or_default();
        let places: Vec<_> = found
            .iter()
            .map(|mark| (mark.at.start, mark.loops.len()))
            .collect();
        assert_eq!(places, [(3, 1), (28, 0)]);
        assert!(
            ParallelMarks::of(file, "// parallel").is_none(),
            "{PARALLEL} is not there"
        );
    }
}
