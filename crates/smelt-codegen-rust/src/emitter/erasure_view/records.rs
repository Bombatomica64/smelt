//! The recorded erasure decisions, found by where they were made.
//!
//! A record is anchored at the innermost annotation, expression or statement
//! its frontend was lowering. A declaration of the program is known by its
//! name's span, so a declaration is matched with the records of its annotation
//! by the source text between the name and the end of the declaration.

use std::collections::{HashMap, HashSet};

use smelt_hir::{ErasureReason, ErasureRecord, FileId, Function, Item, Span};

use super::Lowered;

/// The records of a program and the source they point into.
pub(super) struct Records<'run> {
    /// The program's HIR and texts.
    lowered: &'run Lowered<'run>,
    /// Positions in `lowered.erasures`, by file, in source order; of two that
    /// start together the longer one first.
    by_file: HashMap<FileId, Vec<usize>>,
}

impl<'run> Records<'run> {
    /// Index the records of `lowered`.
    pub(super) fn new(lowered: &'run Lowered<'run>) -> Self {
        let mut by_file: HashMap<FileId, Vec<usize>> = HashMap::new();
        for (position, record) in lowered.erasures.iter().enumerate() {
            by_file.entry(record.span.file).or_default().push(position);
        }
        for positions in by_file.values_mut() {
            positions.sort_by_key(|position| {
                lowered
                    .erasures
                    .get(*position)
                    .map(|record| (record.span.start, std::cmp::Reverse(record.span.end)))
            });
        }
        Self { lowered, by_file }
    }

    /// What the sources say of the type name `name`.
    pub(super) fn named(&self, name: &str) -> Named {
        let mut files: Vec<_> = self.lowered.texts.iter().collect();
        files.sort_by_key(|(file, _)| file.0);
        if let Some(declared) = files
            .iter()
            .find_map(|(file, text)| declaration_in(**file, text, name))
        {
            return Named::Declared(declared);
        }
        if files.iter().any(|(_, text)| imports(text, name)) {
            Named::Imported
        } else {
            Named::Ambient
        }
    }

    /// The text `file` was lowered from.
    fn text(&self, file: FileId) -> Option<&'run str> {
        self.lowered.texts.get(&file).map(String::as_str)
    }

    /// The records of `file` that `matches`, in source order.
    fn matching(
        &self,
        file: FileId,
        matches: impl Fn(Span) -> bool,
    ) -> impl Iterator<Item = &'run ErasureRecord> {
        let records = self.lowered.erasures;
        self.by_file
            .get(&file)
            .into_iter()
            .flatten()
            .filter_map(move |position| records.get(*position))
            .filter(move |record| matches(record.span))
    }

    /// The first, outermost decision made inside `range`.
    pub(super) fn inside(&self, range: Span) -> Option<&'run ErasureRecord> {
        self.matching(range.file, |span| {
            range.start <= span.start && span.end <= range.end
        })
        .next()
    }

    /// The decision made for the expression or declaration at `place`: at that
    /// very span, else the outermost one inside it.
    pub(super) fn at(&self, place: Span) -> Option<&'run ErasureRecord> {
        self.matching(place.file, |span| span == place)
            .next()
            .or_else(|| self.inside(place))
    }

    /// The innermost decision made around `place` that starts within `body`.
    pub(super) fn around(&self, place: Span, body: Span) -> Option<&'run ErasureRecord> {
        self.matching(place.file, |span| {
            span.start <= place.start
                && place.end <= span.end
                && body.start <= span.start
                && span.end <= body.end
                && span != body
        })
        .min_by_key(|record| record.span.end.saturating_sub(record.span.start))
    }

    /// The records that are none of `reached`, each once.
    pub(super) fn unreached(
        &self,
        reached: &HashSet<(Span, ErasureReason, &str)>,
    ) -> Vec<ErasureRecord> {
        let mut left: Vec<ErasureRecord> = self
            .lowered
            .erasures
            .iter()
            .filter(|record| {
                !reached.contains(&(record.span, record.reason, record.detail.as_str()))
            })
            .cloned()
            .collect();
        smelt_hir::normalize_erasures(&mut left);
        left
    }

    /// What the annotation `range` declares, for one whose lowering recorded no
    /// decision inside it: the decision recorded inside a type alias it names,
    /// else what its own text, or the alias's, says.
    pub(super) fn declared(&self, range: Span) -> Option<Declared<'run>> {
        /// Aliases of aliases followed.
        const DEPTH: usize = 4;
        let mut ranges = vec![range];
        for _ in 0..DEPTH {
            let mut named = Vec::new();
            for place in &ranges {
                if let Some(record) = self.inside(*place) {
                    return Some(Declared::Recorded(record));
                }
                named.extend(self.aliases_in(*place));
            }
            if let Some(says) = ranges.iter().find_map(|place| self.says(*place)) {
                return Some(says);
            }
            ranges = named;
        }
        None
    }

    /// The declarations of the type aliases `range` names.
    fn aliases_in(&self, range: Span) -> Vec<Span> {
        let krate = self.lowered.krate;
        let Some(text) = self.slice(range) else {
            return Vec::new();
        };
        let named: HashSet<&str> = words(text).collect();
        krate
            .items
            .iter()
            .filter_map(|item| match item {
                Item::TypeAlias(alias) => Some((alias.name, alias.span)),
                Item::Function(_)
                | Item::Class(_)
                | Item::Interface(_)
                | Item::Const(_)
                | Item::MutableGlobal(_) => None,
            })
            .filter(|(name, span)| {
                let around =
                    span.file == range.file && span.start <= range.start && range.end <= span.end;
                !around
                    && krate
                        .symbols
                        .source(*name)
                        .is_some_and(|spelled| named.contains(spelled))
            })
            .map(|(_, span)| span)
            .collect()
    }

    /// The dynamic type the text of an annotation spells.
    fn says(&self, range: Span) -> Option<Declared<'run>> {
        let text = self.slice(range)?;
        let (reason, rule) = words(text)
            .find_map(|word| match word {
                "any" | "Any" => Some((ErasureReason::ExplicitAny, "the declared type says any")),
                "unknown" => Some((
                    ErasureReason::SourceUnknown,
                    "the declared type says unknown",
                )),
                "object" | "Object" => {
                    Some((ErasureReason::OpenLayout, "the declared type says object"))
                }
                _ => None,
            })
            .or_else(|| {
                text.contains("...").then_some((
                    ErasureReason::TypeLevel,
                    "a rest parameter typed by a type parameter",
                ))
            })?;
        Some(Declared::Spelled {
            reason,
            rule,
            span: range,
        })
    }

    /// The type-level construct the text at `place` spells, through the type
    /// aliases it names.
    pub(super) fn construct(&self, place: Span) -> &'static str {
        /// Aliases of aliases followed.
        const DEPTH: usize = 4;
        let mut ranges = vec![place];
        for _ in 0..DEPTH {
            if let Some(found) = ranges
                .iter()
                .filter_map(|range| self.slice(*range))
                .find_map(spelled_construct)
            {
                return found;
            }
            ranges = ranges
                .iter()
                .flat_map(|range| self.aliases_in(*range))
                .collect();
        }
        "a type of a library declaration that is not evaluated"
    }

    /// The text of `range`.
    fn slice(&self, range: Span) -> Option<&'run str> {
        let start = usize::try_from(range.start).ok()?;
        let end = usize::try_from(range.end).ok()?;
        self.text(range.file)?.get(start..end)
    }

    /// The annotation inside a parameter whose span holds more than its name, as
    /// Python's do.
    pub(super) fn annotated_part(&self, parameter: Span) -> Option<Span> {
        let (name, _) = self.slice(parameter)?.split_once(':')?;
        let from = parameter
            .start
            .checked_add(u32::try_from(name.len()).ok()?)?;
        Some(Span::new(parameter.file, from, parameter.end))
    }

    /// The type the annotation `range` spells, on one line and shortened.
    pub(super) fn spelled(&self, range: Span) -> Option<String> {
        /// Characters kept of a long type.
        const KEPT: usize = 120;
        let text = self.slice(range)?;
        let named = text.trim_start_matches([')', '?', '!', ':', '-', '>', ' ', '\t', '\n']);
        let mut words = named.split_whitespace();
        let mut line = words.next()?.to_owned();
        for word in words {
            line.push(' ');
            line.push_str(word);
        }
        let shown = line.trim_end_matches(['{', ';', ':', '=', '>', ' ']);
        let whole = if line.ends_with('>') && !line.ends_with("=>") {
            line.as_str()
        } else {
            shown
        };
        let mut kept: String = whole.chars().take(KEPT).collect();
        if whole.chars().nth(KEPT).is_some() {
            kept.push('…');
        }
        (!kept.is_empty()).then_some(kept)
    }

    /// The annotation of the variable or field named at `name`: from the end of
    /// the name to the initializer or the end of the declaration.
    pub(super) fn annotation(&self, name: Span) -> Option<Span> {
        let text = self.text(name.file)?;
        let from = annotated_from(text, name.end)?;
        let end = statement_end(text, from, true)?;
        Some(Span::new(name.file, from, end))
    }

    /// The dynamic type a cast in the declaration of the variable at `name`
    /// gives it.
    pub(super) fn cast(&self, name: Span) -> Option<Declared<'run>> {
        let text = self.text(name.file)?;
        let end = statement_end(text, name.end, false)?;
        let span = Span::new(name.file, name.end, end);
        let spelled = self.slice(span)?;
        let mut before = "";
        let reason = words(spelled).find_map(|word| {
            let cast = std::mem::replace(&mut before, word) == "as";
            match word {
                "any" if cast => Some(ErasureReason::ExplicitAny),
                "unknown" if cast => Some(ErasureReason::SourceUnknown),
                _ => None,
            }
        })?;
        Some(Declared::Spelled {
            reason,
            rule: "a cast to a dynamic type",
            span,
        })
    }

    /// The rest of a parameter's declaration, from the end of its name to the
    /// comma or parenthesis that ends it.
    ///
    /// `None` for a parameter that has neither an annotation nor a default.
    pub(super) fn parameter_rest(&self, name: Span) -> Option<Span> {
        let text = self.text(name.file)?;
        if is_lambda_parameter(text, name.start) {
            return None;
        }
        annotated_from(text, name.end)?;
        let end = declaration_end(text, name.end)?;
        Some(Span::new(name.file, name.end, end))
    }

    /// Whether the parameter named at `name` has an annotation, not a default
    /// alone.
    pub(super) fn is_typed(&self, name: Span) -> bool {
        self.text(name.file)
            .and_then(|text| byte_at(text, annotated_from(text, name.end)?))
            == Some(b':')
    }

    /// Whether the parameter named at `name` takes the rest of the arguments.
    pub(super) fn is_rest(&self, name: Span) -> bool {
        self.text(name.file)
            .zip(usize::try_from(name.start).ok())
            .and_then(|(text, start)| text.get(..start))
            .is_some_and(|before| before.ends_with("...") || before.ends_with('*'))
    }

    /// Whether the text between a function's parameters and its body declares a
    /// result type.
    pub(super) fn is_annotated(&self, range: Span) -> bool {
        self.slice(range).is_some_and(|text| {
            let after = text.trim_start_matches([')', ' ', '\t', '\n']);
            after.starts_with("->") || after.trim_end().len() > 1 && after.starts_with(':')
        })
    }

    /// The return annotation of `function`: from the end of its parameters to
    /// its body.
    pub(super) fn return_annotation(&self, function: &Function, body: Span) -> Option<Span> {
        let text = self.text(function.span.file)?;
        let after = match function.params.iter().map(|param| param.span.end).max() {
            Some(last) => {
                let mut at = declaration_end(text, last)?;
                // A trailing comma, or a rest parameter HIR does not list.
                while byte_at(text, at) == Some(b',') {
                    at = declaration_end(text, at.saturating_add(1))?;
                }
                at
            }
            None => empty_parameters(text, function.span.start)?,
        };
        let end = if after <= body.start {
            body.start
        } else {
            // Python's body starts with its `def`: the annotation ends at the
            // colon.
            signature_colon(text, after)?
        };
        Some(Span::new(function.span.file, after, end))
    }
}

/// What the sources of the program say of a type name nothing resolved.
#[derive(Clone, Copy)]
pub(super) enum Named {
    /// A source declares it there.
    Declared(Span),
    /// A source imports it from a package.
    Imported,
    /// No source declares or imports it: it is the language's or the host's.
    Ambient,
}

/// What a declaration says about its type.
pub(super) enum Declared<'run> {
    /// A recorded decision.
    Recorded(&'run ErasureRecord),
    /// The source spells a type that is dynamic, or that no decision explains.
    Spelled {
        /// The reason it is dynamic.
        reason: ErasureReason,
        /// What it spells.
        rule: &'static str,
        /// Where.
        span: Span,
    },
}

/// Where `text` declares the type `name`.
fn declaration_in(file: FileId, text: &str, name: &str) -> Option<Span> {
    text.match_indices(name).find_map(|(at, _)| {
        let end = at.checked_add(name.len())?;
        let whole = !text
            .get(end..)?
            .starts_with(|next: char| next.is_alphanumeric() || next == '_' || next == '$');
        let introduced = ["type ", "interface ", "class ", "enum "]
            .iter()
            .any(|word| text.get(..at).is_some_and(|before| before.ends_with(word)));
        (whole && introduced).then_some(Span::new(
            file,
            u32::try_from(at).ok()?,
            u32::try_from(end).ok()?,
        ))
    })
}

/// Whether an import statement of `text` names `name`.
fn imports(text: &str, name: &str) -> bool {
    text.match_indices("import ").any(|(at, _)| {
        text.get(at..)
            .and_then(|rest| rest.split([';', '\'', '"']).next())
            .is_some_and(|names| words(names).any(|word| word == name))
    })
}

/// The type-level construct `text` spells first in this order.
fn spelled_construct(text: &str) -> Option<&'static str> {
    let conditional = text.contains(" extends ") && text.contains('?');
    let mapped = text.contains('[') && text.contains(" in ") && text.contains(']');
    let indexed = text.match_indices('[').any(|(at, _)| {
        text.get(..at)
            .is_some_and(|before| before.ends_with(char::is_alphanumeric))
    }) && !text.contains("[]");
    if conditional {
        Some("a conditional type")
    } else if mapped {
        Some("a mapped type")
    } else if indexed {
        Some("an indexed access type")
    } else if text.contains('&') {
        Some("an intersection type")
    } else if text.contains("keyof ") || text.contains("typeof ") {
        Some("a keyof or typeof type")
    } else if text.contains("=>") {
        Some("a function type")
    } else if text.contains('|') {
        Some("a union type")
    } else {
        None
    }
}

/// The identifiers of `text`, without quotes and comments.
fn words(text: &str) -> impl Iterator<Item = &str> {
    let bytes = text.as_bytes();
    let mut at = 0_usize;
    std::iter::from_fn(move || {
        while let Some(byte) = bytes.get(at).copied() {
            let start = at;
            match byte {
                b'"' | b'\'' | b'`' => at = after_quote(bytes, at),
                b'/' if matches!(bytes.get(at.saturating_add(1)), Some(b'/' | b'*')) => {
                    at = after_comment(bytes, at);
                }
                _ if is_word(byte) => {
                    while bytes.get(at).copied().is_some_and(is_word) {
                        at = at.saturating_add(1);
                    }
                    return text.get(start..at);
                }
                _ => {}
            }
            at = at.saturating_add(1);
        }
        None
    })
}

/// Whether `byte` is part of an identifier.
const fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$') || !byte.is_ascii()
}

/// Where the annotation or the default after a name that ends at `from`
/// starts; `None` when the name has neither.
fn annotated_from(text: &str, from: u32) -> Option<u32> {
    let mut at = from;
    loop {
        match byte_at(text, at)? {
            b' ' | b'\t' | b'?' | b'!' => at = at.checked_add(1)?,
            b':' => return Some(at),
            b'=' if byte_at(text, at.checked_add(1)?) != Some(b'>') => return Some(at),
            _ => return None,
        }
    }
}

/// Where the colon outside every bracket after `from` is.
fn signature_colon(text: &str, from: u32) -> Option<u32> {
    let start = usize::try_from(from).ok()?;
    let mut depth = 0_i32;
    // `from` is at the parenthesis that closes the parameters.
    let rest = text.get(start..)?.trim_start_matches(')');
    let skipped = text.len().checked_sub(rest.len())?;
    let at = rest.bytes().position(|byte| {
        match byte {
            b'[' | b'(' => depth = depth.saturating_add(1),
            b']' | b')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        byte == b':' && depth == 0_i32
    })?;
    u32::try_from(skipped.checked_add(at)?).ok()
}

/// Whether the parameter named at `start` is one of a Python `lambda`, whose
/// colon starts its body.
fn is_lambda_parameter(text: &str, start: u32) -> bool {
    let Some(before) = usize::try_from(start).ok().and_then(|end| text.get(..end)) else {
        return false;
    };
    // The parameters before it, back to what introduced them.
    before
        .rfind("lambda ")
        .and_then(|found| before.get(found..))
        .is_some_and(|parameters| !parameters.contains([':', '(', ')', '\n']))
}

/// Where the statement or field `from` is inside of ends: a semicolon, a comma,
/// a closing bracket or a line's end at its own depth, and for `annotation`
/// also the `=` of its initializer.
fn statement_end(text: &str, from: u32, annotation: bool) -> Option<u32> {
    let bytes = text.as_bytes();
    let mut at = usize::try_from(from).ok()?;
    let mut depth = 0_usize;
    while let Some(byte) = bytes.get(at).copied() {
        match byte {
            b'(' | b'[' | b'{' => depth = depth.saturating_add(1),
            b')' | b']' | b'}' | b',' | b';' | b'\n' if depth == 0 => break,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b'=' if annotation && depth == 0 && bytes.get(at.saturating_add(1)) != Some(&b'>') => {
                break;
            }
            b'"' | b'\'' | b'`' => at = after_quote(bytes, at),
            b'<' if generic_arguments(bytes, at).is_some() => {
                at = generic_arguments(bytes, at)?;
            }
            _ => {}
        }
        at = at.checked_add(1)?;
    }
    u32::try_from(at.min(bytes.len())).ok()
}

/// The byte of `text` at `offset`.
fn byte_at(text: &str, offset: u32) -> Option<u8> {
    text.as_bytes().get(usize::try_from(offset).ok()?).copied()
}

/// The position of `()` at or after `from`.
fn empty_parameters(text: &str, from: u32) -> Option<u32> {
    let start = usize::try_from(from).ok()?;
    let open = text.get(start..)?.find('(')?;
    u32::try_from(start.checked_add(open)?.checked_add(1)?).ok()
}

/// Where the declaration that `from` is inside of ends: the first comma or
/// closing bracket at its own depth. Text in quotes and comments does not count.
fn declaration_end(text: &str, from: u32) -> Option<u32> {
    let bytes = text.as_bytes();
    let mut at = usize::try_from(from).ok()?;
    let mut depth = 0_usize;
    while let Some(byte) = bytes.get(at).copied() {
        match byte {
            b'(' | b'[' | b'{' => depth = depth.saturating_add(1),
            b')' | b']' | b'}' | b',' if depth == 0 => return u32::try_from(at).ok(),
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b'"' | b'\'' | b'`' => at = after_quote(bytes, at),
            b'/' if matches!(bytes.get(at.saturating_add(1)), Some(b'/' | b'*')) => {
                at = after_comment(bytes, at);
            }
            b'#' => at = after_line(bytes, at),
            // A comma between type arguments is inside them.
            b'<' if generic_arguments(bytes, at).is_some() => {
                at = generic_arguments(bytes, at)?;
            }
            _ => {}
        }
        at = at.checked_add(1)?;
    }
    None
}

/// The position of the `>` that closes the type arguments opened at `open`;
/// `None` when it is a comparison.
fn generic_arguments(bytes: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0_usize;
    let mut brackets = 0_usize;
    let mut previous = 0_u8;
    for (at, byte) in bytes.iter().copied().enumerate().skip(open) {
        match byte {
            b'(' | b'[' | b'{' => brackets = brackets.saturating_add(1),
            b')' | b']' | b'}' => brackets = brackets.checked_sub(1)?,
            b'<' => depth = depth.saturating_add(1),
            b'>' if previous == b'=' => {}
            b'>' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(at);
                }
            }
            b';' => return None,
            _ => {}
        }
        previous = byte;
    }
    None
}

/// The position of the quote that closes the one at `open`.
fn after_quote(bytes: &[u8], open: usize) -> usize {
    let quote = bytes.get(open).copied();
    let mut at = open.saturating_add(1);
    while let Some(byte) = bytes.get(at).copied() {
        if byte == b'\\' {
            at = at.saturating_add(1);
        } else if Some(byte) == quote {
            return at;
        }
        at = at.saturating_add(1);
    }
    at
}

/// The last position of the comment opened at `open`.
fn after_comment(bytes: &[u8], open: usize) -> usize {
    if bytes.get(open.saturating_add(1)) == Some(&b'/') {
        return after_line(bytes, open);
    }
    let mut at = open.saturating_add(2);
    while at < bytes.len() {
        if bytes.get(at) == Some(&b'*') && bytes.get(at.saturating_add(1)) == Some(&b'/') {
            return at.saturating_add(1);
        }
        at = at.saturating_add(1);
    }
    at
}

/// The end of the line `from` is on.
fn after_line(bytes: &[u8], from: usize) -> usize {
    bytes
        .iter()
        .enumerate()
        .skip(from)
        .find(|(_, byte)| **byte == b'\n')
        .map_or(bytes.len(), |(at, _)| at)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A parameter ends at its own comma or parenthesis, not at one inside its
    /// type, its default or a comment.
    #[test]
    fn a_parameter_ends_at_its_own_depth() {
        for (text, rest) in [
            ("a: unknown, b)", ": unknown"),
            ("a: Map<string, [x, y]>, b)", ": Map<string, [x, y]>"),
            ("a: (x: A, y: B) => C, b)", ": (x: A, y: B) => C"),
            ("a = f(1, \",)\"))", " = f(1, \",)\")"),
            ("a /* , */: T)", " /* , */: T"),
            (
                "a: Record<string, () => void>)",
                ": Record<string, () => void>",
            ),
            ("a: bool = 1 < 2, b)", ": bool = 1 < 2"),
        ] {
            let end = declaration_end(text, 1).and_then(|end| usize::try_from(end).ok());
            assert_eq!(end.and_then(|end| text.get(1..end)), Some(rest), "{text}");
        }
    }
}
