//! Token spans on one generated line: where each erased token sits, and which
//! part of the line a boundary marker governs.
//!
//! # Why a marker governs an element, not a line
//!
//! The report counts erased TOKENS (`SmeltUnknown`, `SmeltErasedFunction`), but
//! until 2026-12 it classified whole LINES: one boundary marker anywhere on a
//! line made every token on it legitimate. A generated line often holds several
//! values (a call's arguments, a struct literal's fields, two statements), so a
//! boundary adapter on one of them laundered avoidable erasure on its
//! neighbours, and typing the adapter's value away made those neighbours flip
//! to avoidable. The ratchet then moved for a reason unrelated to what changed.
//!
//! A marker now governs its ELEMENT: the comma- or semicolon-separated item of
//! the innermost bracket group that holds the whole marker, together with every
//! group nested in that item. In `f(x.into_smelt_unknown(), y: SmeltUnknown)` the
//! adapter's element is `x.into_smelt_unknown()`, so `y`'s token is judged on its
//! own; in `fn __smelt_from_unknown_record_3(smelt_value: SmeltUnknown) -> T {`
//! the helper prefix sits at the top level, so its element is the whole
//! signature and the parameter it exists to take stays covered.
//!
//! # Soundness of the parse
//!
//! The parse is lexical: `(`/`[`/`{` and their closers, `<`/`>` when they read as
//! generic brackets, string and char literals skipped. Every way it can be
//! wrong NARROWS an element and never widens it, except one: a `<` taken for a
//! generic opener that is really a comparison and is then closed by a `>`
//! comparison before any enclosing closer. The opener test (an identifier or
//! `:` right before, no whitespace or `=` right after) keeps that to unspaced
//! comparisons, which the emitter does not write. A bracket group that a
//! previous line opened, or that a later line closes, ends the element at the
//! line edge, as the line classification did.

use std::ops::Range;

/// The token spellings the report counts as an erased value (see
/// `count_value_erasures` in `scan.rs`): the erased runtime's own, and those of
/// a Python value of no static type ([`PYTHON_TOKENS`]).
pub(super) const ERASED_TOKENS: [&str; 9] = [
    "SmeltUnknown",
    "SmeltErasedFunction",
    PYTHON_TOKENS[0],
    PYTHON_TOKENS[1],
    PYTHON_TOKENS[2],
    PYTHON_TOKENS[3],
    PYTHON_TOKENS[4],
    PYTHON_TOKENS[5],
    PYTHON_TOKENS[6],
];

/// The spellings of a Python value of no static type: its type, the store that
/// makes one from a typed value, its checked read, and its crossings to and
/// from the erased runtime.
pub(super) const PYTHON_TOKENS: [&str; 7] = [
    smelt_codegen_rust::PYTHON_VALUE_TYPE,
    smelt_codegen_rust::PYTHON_VALUE_STORE_FN,
    smelt_codegen_rust::PYTHON_VALUE_READ_FN,
    smelt_codegen_rust::PYTHON_VALUE_INTO_ERASED_FN,
    smelt_codegen_rust::PYTHON_VALUE_INTO_JS_FN,
    smelt_codegen_rust::PYTHON_VALUE_FROM_ERASED_FN,
    smelt_codegen_rust::PYTHON_TESTED_READ_FN,
];

/// Whether the counted token at `span` on `line` is a Python value's.
pub(super) fn is_python_token(line: &str, span: &Range<usize>) -> bool {
    line.get(span.clone())
        .is_some_and(|token| PYTHON_TOKENS.contains(&token))
}

/// Byte ranges of every counted erased token on `line`, in order.
///
/// No spelling contains another, so the searches never count one byte twice.
pub(super) fn erased_token_spans(line: &str) -> Vec<Range<usize>> {
    let mut spans: Vec<Range<usize>> = ERASED_TOKENS
        .iter()
        .flat_map(|token| {
            line.match_indices(token)
                .map(|(start, text)| start..start.saturating_add(text.len()))
        })
        .collect();
    spans.sort_by_key(|span| span.start);
    spans
}

/// The bracket structure of one line: its groups and its separators.
pub(super) struct LineSyntax {
    /// Every bracket group as `(open, close)` byte offsets: the opener's
    /// offset and the closer's (the line length when the group runs past the
    /// line). Includes the whole line as a pseudo-group opened before byte 0.
    groups: Vec<Group>,
    /// Separator offsets (`,`, `;`, and closers of groups opened on earlier
    /// lines), each tagged with the group it separates items of.
    separators: Vec<(usize, usize)>,
}

/// What a marker governs on its line ([`LineSyntax::reach_of`]).
pub(super) struct Reach {
    /// The governed spans: the marker's element, then each frame climbed.
    pub(super) spans: Vec<Range<usize>>,
    /// The outermost item reached: the statement or argument the marker's
    /// value ends up as.
    pub(super) item: Range<usize>,
}

/// One bracket group's extent.
#[derive(Debug, Clone, Copy)]
struct Group {
    /// Offset of the opener, `None` for the whole-line pseudo-group.
    open: Option<usize>,
    /// Offset of the closer, or the line length when it is unclosed.
    close: usize,
}

impl Group {
    /// Whether the group strictly contains `span` (between its brackets).
    fn contains(self, span: &Range<usize>) -> bool {
        self.open.is_none_or(|open| open < span.start) && span.end <= self.close
    }

    /// Byte width between the brackets, to pick the innermost group.
    fn width(self) -> usize {
        self.close
            .saturating_sub(self.open.map_or(0, |open| open.saturating_add(1)))
    }
}

/// One lexical bracket event in a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    /// `(`, `[`, `{`, a generic `<`, or a closure's opening `|`.
    Open(u8),
    /// `)`, `]`, `}`, a generic `>`, or a closure's closing `|`.
    Close(u8),
    /// `,` or `;`.
    Separator,
}

impl LineSyntax {
    /// Parse `line`'s bracket structure.
    pub(super) fn of(line: &str) -> Self {
        let events = lex(line);
        let matched_angles = matched_angles(&events);
        let mut groups = vec![Group {
            open: None,
            close: line.len(),
        }];
        let mut separators = Vec::new();
        // Stack of indices into `groups`; the pseudo-group is never popped.
        let mut stack: Vec<usize> = vec![0];
        for &(offset, event) in &events {
            let is_angle = matches!(event, Event::Open(b'<') | Event::Close(b'>'));
            if is_angle && matched_angles.binary_search(&offset).is_err() {
                continue;
            }
            match event {
                Event::Open(_) => {
                    groups.push(Group {
                        open: Some(offset),
                        close: line.len(),
                    });
                    stack.push(groups.len().saturating_sub(1));
                }
                Event::Close(closer) => {
                    let opener = opener_of(closer);
                    let top = stack.last().copied().unwrap_or(0);
                    let top_opener = groups
                        .get(top)
                        .and_then(|group| group.open)
                        .and_then(|open| line.as_bytes().get(open).copied());
                    if top != 0 && top_opener == Some(opener) {
                        if let Some(group) = groups.get_mut(top) {
                            group.close = offset;
                        }
                        stack.pop();
                    } else {
                        // A closer of a group some earlier line opened: what
                        // precedes it belongs to that group, so it ends an item.
                        separators.push((offset, top));
                    }
                }
                Event::Separator => separators.push((offset, stack.last().copied().unwrap_or(0))),
            }
        }
        Self { groups, separators }
    }

    /// The spans a marker at `marker` governs: its element (the
    /// separator-delimited item of the innermost group holding the whole
    /// marker), then, while that item IS the value of its group, the frame of
    /// the item that group sits in (see [`LineSyntax::passes_value_out`]).
    ///
    /// A frame never includes a sibling item: climbing out of `{ a; M }` to
    /// `let x: T = { a; M };` adds `let x: T = {` and `};`, not `a`.
    ///
    /// The first span is the marker's own element; the last item climbed to
    /// (the whole extent of the outermost frame) is [`Reach::item`].
    pub(super) fn reach_of(&self, line: &str, marker: &Range<usize>) -> Reach {
        let (mut group_index, mut element) = self.element_of(marker);
        let mut reach = vec![element.clone()];
        while let Some(group) = self.groups.get(group_index).copied() {
            let Some(open) = group.open else { break };
            if !self.passes_value_out(line, group_index, &element) {
                break;
            }
            let close_end = group.close.saturating_add(1).min(line.len());
            let (parent_index, parent) = self.element_of(&(open..close_end));
            reach.push(parent.start..open.saturating_add(1));
            reach.push(group.close..parent.end);
            group_index = parent_index;
            element = parent;
        }
        Reach {
            spans: reach,
            item: element,
        }
    }

    /// The top-level statement holding `marker`: the item of the whole line
    /// between the line's own `;` separators, every nested group included.
    pub(super) fn statement_of(&self, marker: &Range<usize>) -> Reach {
        let mut start = 0;
        let mut end = self.groups.first().map_or(marker.end, |line| line.close);
        for &(offset, owner) in &self.separators {
            if owner != 0 {
                continue;
            }
            if offset < marker.start {
                start = start.max(offset.saturating_add(1));
            } else if offset >= marker.end {
                end = end.min(offset);
            }
        }
        let item = start..end;
        Reach {
            spans: vec![item.clone()],
            item,
        }
    }

    /// Whether `element`, an item of group `index`, is the value that group
    /// evaluates to, so whatever consumes the group consumes the element.
    ///
    /// - a parenthesized expression `(M)` (not a call's argument list: no
    ///   identifier, `)`, `]`, `>` or `!` right before the `(`), holding `M` alone;
    /// - the erased carrier's own constructor around `M` alone
    ///   (`SmeltUnknown::Array(M)`): the same value, tagged;
    /// - a value-preserving wrapper around `M` alone (`Some(M)`, `Ok(M)`,
    ///   `Rc::new(M)`): the same value behind an option, result or pointer;
    /// - a block `{ ..; M }` whose tail expression is `M`.
    ///
    /// A call `f(M)` is not one: its value is `f`'s result, not `M`. Neither is
    /// an array, an index, or any group where `M` has a sibling item.
    fn passes_value_out(&self, line: &str, index: usize, element: &Range<usize>) -> bool {
        let Some(group) = self.groups.get(index).copied() else {
            return false;
        };
        let Some((open, opener)) = group
            .open
            .and_then(|open| Some((open, *line.as_bytes().get(open)?)))
        else {
            return false;
        };
        let mut owned = self
            .separators
            .iter()
            .filter(|&&(_, owner)| owner == index)
            .map(|&(offset, _)| offset);
        let head = &line[..open];
        match opener {
            b'(' => {
                if owned.next().is_some() {
                    return false;
                }
                let called = head.bytes().last().is_some_and(|byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b')' | b']' | b'>' | b'!')
                });
                !called || is_carrier_constructor(head) || is_value_wrapper(head)
            }
            b'{' => owned.all(|offset| offset < element.start) && group.close > open,
            _ => false,
        }
    }

    /// The separator-delimited item of the innermost group holding the whole
    /// of `marker`, with that group's index.
    fn element_of(&self, marker: &Range<usize>) -> (usize, Range<usize>) {
        let (index, group) = self
            .groups
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, group)| group.contains(marker))
            .min_by_key(|(_, group)| group.width())
            .unwrap_or((
                0,
                Group {
                    open: None,
                    close: marker.end,
                },
            ));
        let mut start = group.open.map_or(0, |open| open.saturating_add(1));
        let mut end = group.close;
        for &(offset, owner) in &self.separators {
            if owner != index {
                continue;
            }
            if offset < marker.start {
                start = start.max(offset.saturating_add(1));
            } else if offset >= marker.end {
                end = end.min(offset);
            }
        }
        (index, start..end)
    }
}

/// Whether `head`, the text before a `(`, ends in a wrapper that keeps its
/// argument as the value (`Some(M)`, `Ok(M)`, `Err(M)`, `Rc::new(M)`,
/// `Box::new(M)`): an option, a result or a pointer around the same value.
fn is_value_wrapper(head: &str) -> bool {
    const WRAPPERS: [&str; 6] = ["Some", "Ok", "Err", "Rc::new", "Box::new", "RefCell::new"];
    WRAPPERS.iter().any(|wrapper| {
        head.strip_suffix(wrapper).is_some_and(|before| {
            !before.ends_with(|ch: char| ch.is_ascii_alphanumeric() || ch == '_')
        })
    })
}

/// Whether `head`, the text before a `(`, ends in a constructor of the erased
/// carrier itself (`SmeltUnknown::Array`): wrapping a value in its tag keeps it
/// the same value.
fn is_carrier_constructor(head: &str) -> bool {
    let name_start = head
        .rfind(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
        .map_or(0, |at| at.saturating_add(1));
    head[..name_start].ends_with("SmeltUnknown::")
}

/// The opener a closer matches.
const fn opener_of(closer: u8) -> u8 {
    match closer {
        b'|' => b'|',
        b')' => b'(',
        b']' => b'[',
        b'}' => b'{',
        _ => b'<',
    }
}

/// Lex `line` into bracket and separator events, skipping string and char
/// literals.
fn lex(line: &str) -> Vec<(usize, Event)> {
    let bytes = line.as_bytes();
    let mut events = Vec::new();
    let mut index = 0usize;
    // The closing `|` of an open closure parameter list.
    let mut closure_params_end: Option<usize> = None;
    while let Some(&byte) = bytes.get(index) {
        if closure_params_end == Some(index) {
            events.push((index, Event::Close(b'|')));
            closure_params_end = None;
            index = index.saturating_add(1);
            continue;
        }
        match byte {
            b'"' => {
                index = skip_string(bytes, index);
                continue;
            }
            b'\'' => {
                index = skip_char_literal(bytes, index);
                continue;
            }
            b'(' | b'[' | b'{' => events.push((index, Event::Open(byte))),
            b')' | b']' | b'}' => events.push((index, Event::Close(byte))),
            b',' | b';' => events.push((index, Event::Separator)),
            b'<' if opens_generic(bytes, index) => events.push((index, Event::Open(b'<'))),
            b'>' if closes_generic(bytes, index) => events.push((index, Event::Close(b'>'))),
            b'|' if closure_params_end.is_none() => {
                if let Some(end) = closure_params_close(bytes, index) {
                    events.push((index, Event::Open(b'|')));
                    closure_params_end = Some(end);
                }
            }
            _ => {}
        }
        index = index.saturating_add(1);
    }
    events
}

/// The offset of the `|` closing a closure parameter list opened by the `|`
/// at `index`, if that `|` opens one: it follows `move `, `(`, `[`, `{`, `,`,
/// `=` or the line start and is followed by a parameter (no space, no second
/// `|`), unlike an or-pattern's ` | ` or a `||`. The list ends at the next `|`.
fn closure_params_close(bytes: &[u8], index: usize) -> Option<usize> {
    let after = *bytes.get(index.saturating_add(1))?;
    if after.is_ascii_whitespace() || after == b'|' {
        return None;
    }
    let before = std::str::from_utf8(bytes.get(..index)?).ok()?.trim_end();
    let opens = before.is_empty()
        || before.ends_with("move")
        || before.ends_with(['(', '[', '{', ',', '=']);
    if !opens {
        return None;
    }
    let rest = bytes.get(index.saturating_add(1)..)?;
    rest.iter()
        .position(|&byte| byte == b'|')
        .map(|offset| index.saturating_add(1).saturating_add(offset))
}

/// The offset just past the string literal opening at `start`.
fn skip_string(bytes: &[u8], start: usize) -> usize {
    let mut index = start.saturating_add(1);
    while let Some(&byte) = bytes.get(index) {
        match byte {
            b'\\' => index = index.saturating_add(2),
            b'"' => return index.saturating_add(1),
            _ => index = index.saturating_add(1),
        }
    }
    bytes.len()
}

/// The offset just past a char literal opening at `start`, or just past the
/// quote when it opens a lifetime (`'a`, `'static`).
fn skip_char_literal(bytes: &[u8], start: usize) -> usize {
    let next = start.saturating_add(1);
    match bytes.get(next) {
        Some(b'\\') => {
            // `'\n'`, `'\''`, `'\u{..}'`: the closing quote follows the escape.
            let mut index = next.saturating_add(2);
            while let Some(&byte) = bytes.get(index) {
                if byte == b'\'' {
                    return index.saturating_add(1);
                }
                index = index.saturating_add(1);
            }
            bytes.len()
        }
        Some(_) => {
            // A one-character literal closes right after its character (which
            // may be multi-byte); anything else is a lifetime.
            let char_len = bytes
                .get(next..)
                .and_then(|rest| std::str::from_utf8(rest).ok())
                .and_then(|rest| rest.chars().next())
                .map_or(1, char::len_utf8);
            let close = next.saturating_add(char_len);
            if bytes.get(close) == Some(&b'\'') {
                close.saturating_add(1)
            } else {
                next
            }
        }
        None => next,
    }
}

/// Whether the `<` at `index` reads as a generic opener (`Vec<`, `::<`,
/// `impl<`), not a comparison or shift: an identifier or `:` right before it,
/// and no whitespace, `=` or `<` right after it.
fn opens_generic(bytes: &[u8], index: usize) -> bool {
    let before = index.checked_sub(1).and_then(|at| bytes.get(at));
    let after = bytes.get(index.saturating_add(1));
    let after_ok =
        after.is_some_and(|&byte| !byte.is_ascii_whitespace() && byte != b'=' && byte != b'<');
    before.is_some_and(|&byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b':')
        && after_ok
}

/// Whether the `>` at `index` can close a generic: not the arrow of `->` or
/// `=>`, and not a `>=` comparison.
fn closes_generic(bytes: &[u8], index: usize) -> bool {
    let before = index.checked_sub(1).and_then(|at| bytes.get(at));
    let after = bytes.get(index.saturating_add(1));
    !matches!(before, Some(b'-' | b'=')) && after != Some(&b'=')
}

/// Offsets of the `<` and `>` events that pair up as generic brackets.
///
/// A `<` still open when an enclosing `)`, `]` or `}` arrives (or the line
/// ends) was a comparison after all and is dropped, so it can never hide a
/// separator of the group around it.
fn matched_angles(events: &[(usize, Event)]) -> Vec<usize> {
    let mut matched = Vec::new();
    let mut stack: Vec<(usize, u8)> = Vec::new();
    for &(offset, event) in events {
        match event {
            Event::Open(opener) => stack.push((offset, opener)),
            Event::Close(b'>') => {
                if let Some(&(open, b'<')) = stack.last() {
                    stack.pop();
                    matched.push(open);
                    matched.push(offset);
                }
            }
            Event::Close(closer) => {
                while stack.last().is_some_and(|&(_, opener)| opener == b'<') {
                    stack.pop();
                }
                if stack
                    .last()
                    .is_some_and(|&(_, opener)| opener == opener_of(closer))
                {
                    stack.pop();
                }
            }
            Event::Separator => {}
        }
    }
    matched.sort_unstable();
    matched
}
