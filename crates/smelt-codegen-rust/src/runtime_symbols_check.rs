//! Check that every runtime symbol a generated crate names has a definition.
//!
//! The runtime is selected by [`crate::runtime_demand`], so a missing edge in its
//! `requires` graph shows up as a call to a helper the crate never declares. That
//! is an E0425 in the user's build, far from the cause. This check reads the
//! finished text instead, and reports the missing names while the emitter still
//! knows it was the one that named them.
//!
//! It is a lexer, not a parser: it skips comments and string literals, and treats
//! anything that could bind a name (an item keyword, a `let`, a pattern, a
//! parameter) as a definition. It can therefore miss a defect, but it cannot
//! report a name that is bound somewhere in the crate.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible like every other emitter helper"
)]
#![expect(
    clippy::arithmetic_side_effects,
    reason = "every offset is a cursor bounded by the text it walks"
)]

use std::collections::BTreeSet;

/// One token of the generated text the check cares about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Token<'a> {
    /// An identifier or keyword.
    Ident(&'a str),
    /// A single punctuation character.
    Punct(char),
}

/// Returns the runtime names (the emitter-prefixed `smelt_*`, `__smelt_*`,
/// `Smelt*`, see [`crate::names::reserved::has_emitter_prefix`], and
/// [`UNPREFIXED_RUNTIME_TYPES`]) `sources` use without defining, sorted.
///
/// All of a crate's sources are read together: a module may call a helper the
/// crate root defines.
#[must_use]
pub(crate) fn undefined_runtime_symbols<'a>(
    sources: impl IntoIterator<Item = &'a str>,
) -> Vec<String> {
    let mut defined = BTreeSet::new();
    let mut used = BTreeSet::new();
    for source in sources {
        let mut tokens = Tokens::of(source);
        let mut before = None;
        while let Some(token) = tokens.next() {
            let previous = before.replace(token);
            let Token::Ident(name) = token else {
                continue;
            };
            if !is_runtime_symbol(name) {
                continue;
            }
            let mut ahead = tokens.clone();
            let next = ahead.next();
            let binds = if is_constant(name) {
                matches!(previous, Some(Token::Ident("const" | "static")))
            } else {
                binds_a_name(name, previous, next, ahead.next())
            };
            if binds {
                defined.insert(name);
            } else if is_a_use(name, previous, next) {
                used.insert(name);
            }
        }
    }
    used.difference(&defined)
        .map(|name| (*name).to_owned())
        .collect()
}

/// Whether `sources` name any part of the erased carrier: the `SmeltUnknown`
/// value, its conversion traits (`IntoSmeltUnknown`, `SmeltFromUnknown`) or
/// their methods.
///
/// [`undefined_runtime_symbols`] cannot answer this alone: the traits and their
/// methods are named without the emitter prefix (`IntoSmeltUnknown`,
/// `.into_smelt_unknown()`), so a bound conversion in a crate that does not
/// carry them would pass it and fail in rustc. Comments and string literals are
/// skipped, as there.
#[must_use]
pub(crate) fn names_the_carrier<'a>(sources: impl IntoIterator<Item = &'a str>) -> bool {
    sources.into_iter().any(|source| {
        Tokens::of(source).any(|token| {
            matches!(token, Token::Ident(name) if name.contains("SmeltUnknown")
                || name.contains("smelt_unknown")
                || matches!(name, "SmeltFromUnknown" | "smelt_from_unknown"))
        })
    })
}

/// Whether `name` is one the emitter or runtime mints: the reserved prefixes,
/// which no source name renders to. The helpers a reservation declines are
/// `__smelt_*` items, so a check of `smelt_`/`Smelt` alone missed exactly the
/// reference a released ordinal leaves behind.
///
/// The runtime also declares three types without the prefix: the JavaScript
/// string, its borrowed slice, and the bare `null` value. The name allocator
/// keeps every source name off them (`tests::reserved_name_tests`), so a use of either is the runtime's too.
fn is_runtime_symbol(name: &str) -> bool {
    // Most names of a crate start with none of these.
    name.starts_with(['_', 's', 'S', 'J'])
        && (crate::names::reserved::has_emitter_prefix(name)
            || UNPREFIXED_RUNTIME_TYPES.contains(&name))
}

/// The runtime types whose names carry no emitter prefix.
const UNPREFIXED_RUNTIME_TYPES: &[&str] = &["JsString", "JsStr", "JsNull"];

/// Whether the runtime symbol `name` is a constant or a static: a name alone in
/// parentheses is a use of one, where another may be a pattern's.
fn is_constant(name: &str) -> bool {
    name.trim_start_matches('_').starts_with("SMELT")
}

/// Whether `name` is written as a runtime type is.
fn is_a_type(name: &str) -> bool {
    name.starts_with("Smelt") || UNPREFIXED_RUNTIME_TYPES.contains(&name)
}

/// Whether an identifier in this position introduces a name.
fn binds_a_name(
    name: &str,
    previous: Option<Token<'_>>,
    next: Option<Token<'_>>,
    after_next: Option<Token<'_>>,
) -> bool {
    if let Some(Token::Ident(
        "fn" | "struct" | "enum" | "union" | "trait" | "type" | "const" | "static" | "mod" | "let"
        | "mut" | "ref" | "macro_rules",
    )) = previous
    {
        return true;
    }
    // `for x in ..` binds `x`; `impl Trait for Type` names a type it does not define.
    if previous == Some(Token::Ident("for")) {
        return next == Some(Token::Ident("in"));
    }
    // A parameter, field or typed binding, but not a path.
    if next == Some(Token::Punct(':')) && after_next != Some(Token::Punct(':')) {
        return true;
    }
    // A closure parameter or a name bound inside a pattern. A type there is an argument
    // of a type or of a macro.
    !is_a_type(name)
        && matches!(previous, Some(Token::Punct('|' | '(' | ',' | '<')))
        && matches!(next, Some(Token::Punct('|' | ')' | ',' | '>')))
}

/// Whether an identifier in this position needs a definition in the crate.
///
/// A `smelt_*` name is checked where it is called: bare, it can be a local a
/// lowered body bound in a shape this lexer does not model. A `Smelt*` name, and
/// an [`UNPREFIXED_RUNTIME_TYPES`] name, is a type, trait or constructor wherever
/// it stands, and a `SMELT_*` name a constant or a static. A name after `.` or `::` is a
/// member of something else.
fn is_a_use(name: &str, previous: Option<Token<'_>>, next: Option<Token<'_>>) -> bool {
    if matches!(previous, Some(Token::Punct('.' | ':'))) {
        return false;
    }
    is_a_type(name) || is_constant(name) || next == Some(Token::Punct('('))
}

/// The identifiers and punctuation of Rust text, without its comments and its
/// string, raw string, byte string and character literals.
#[derive(Clone)]
struct Tokens<'a> {
    /// The text.
    source: &'a str,
    /// How far it was read.
    at: usize,
}

impl<'a> Tokens<'a> {
    /// The tokens of `source`.
    const fn of(source: &'a str) -> Self {
        Self { source, at: 0 }
    }
}

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        let bytes = self.source.as_bytes();
        while let Some(&byte) = bytes.get(self.at) {
            let at = self.at;
            self.at = match byte {
                b' ' | b'\n' => at + 1,
                b'/' if bytes.get(at + 1) == Some(&b'/') => skip_line(self.source, at),
                b'/' if bytes.get(at + 1) == Some(&b'*') => skip_block_comment(bytes, at),
                b'"' => skip_string(bytes, at),
                b'\'' => skip_char_or_lifetime(bytes, at),
                b'r' | b'b' if raw_string_hashes(bytes, at).is_some() => skip_raw_string(bytes, at),
                b'0'..=b'9' => word_end(bytes, at),
                b'_' | b'a'..=b'z' | b'A'..=b'Z' => {
                    self.at = word_end(bytes, at);
                    return self.source.get(at..self.at).map(Token::Ident);
                }
                _ if byte.is_ascii_whitespace() => at + 1,
                _ => {
                    self.at = at + 1;
                    return Some(Token::Punct(char::from(byte)));
                }
            };
        }
        None
    }
}

/// Returns the offset just past the identifier or number that starts at `at`.
fn word_end(bytes: &[u8], at: usize) -> usize {
    bytes
        .get(at..)
        .and_then(|rest| {
            rest.iter()
                .position(|next| *next != b'_' && !next.is_ascii_alphanumeric())
        })
        .map_or(bytes.len(), |length| at + length)
}

/// Returns the offset just past the line comment that starts at `at`.
fn skip_line(source: &str, at: usize) -> usize {
    source
        .get(at..)
        .and_then(|rest| rest.find('\n'))
        .map_or(source.len(), |length| at + length + 1)
}

/// Returns the offset just past the (possibly nested) block comment at `at`.
fn skip_block_comment(bytes: &[u8], mut at: usize) -> usize {
    let mut depth = 0_usize;
    while at < bytes.len() {
        match (bytes.get(at), bytes.get(at + 1)) {
            (Some(b'/'), Some(b'*')) => {
                depth += 1;
                at += 2;
            }
            (Some(b'*'), Some(b'/')) => {
                depth -= 1;
                at += 2;
                if depth == 0 {
                    return at;
                }
            }
            _ => at += 1,
        }
    }
    at
}

/// Returns the offset just past the string literal whose quote is at `at`.
fn skip_string(bytes: &[u8], mut at: usize) -> usize {
    at += 1;
    while let Some(&byte) = bytes.get(at) {
        match byte {
            b'\\' => at += 2,
            b'"' => return at + 1,
            _ => at += 1,
        }
    }
    at
}

/// Returns the offset past a character literal, or just past the `'` of a lifetime.
fn skip_char_or_lifetime(bytes: &[u8], at: usize) -> usize {
    if bytes.get(at + 1) == Some(&b'\\') {
        let mut end = at + 3;
        while bytes.get(end).is_some_and(|byte| *byte != b'\'') {
            end += 1;
        }
        return end + 1;
    }
    // A literal closes after one character, which may be multi-byte.
    let mut end = at + 2;
    while bytes.get(end).is_some_and(|byte| byte & 0xC0 == 0x80) {
        end += 1;
    }
    if bytes.get(end) == Some(&b'\'') {
        end + 1
    } else {
        at + 1
    }
}

/// Returns the `#` count when a raw string literal starts at `at`.
fn raw_string_hashes(bytes: &[u8], at: usize) -> Option<usize> {
    let mut cursor = at;
    if bytes.get(cursor) == Some(&b'b') {
        cursor += 1;
    }
    if bytes.get(cursor) != Some(&b'r') {
        return None;
    }
    cursor += 1;
    let hashes = bytes
        .iter()
        .skip(cursor)
        .take_while(|byte| **byte == b'#')
        .count();
    (bytes.get(cursor + hashes) == Some(&b'"')).then_some(hashes)
}

/// Returns the offset just past the raw string literal at `at`.
fn skip_raw_string(bytes: &[u8], at: usize) -> usize {
    let hashes = raw_string_hashes(bytes, at).unwrap_or(0);
    let mut cursor = at;
    while bytes.get(cursor).is_some_and(|byte| *byte != b'"') {
        cursor += 1;
    }
    cursor += 1;
    while cursor < bytes.len() {
        if bytes.get(cursor) == Some(&b'"')
            && bytes
                .iter()
                .skip(cursor + 1)
                .take(hashes)
                .filter(|byte| **byte == b'#')
                .count()
                == hashes
        {
            return cursor + 1 + hashes;
        }
        cursor += 1;
    }
    cursor
}

#[cfg(test)]
mod tests {
    use super::undefined_runtime_symbols;

    /// A helper called but never declared is the E0425 the check exists for.
    #[test]
    fn a_called_helper_without_a_definition_is_reported() {
        let missing = undefined_runtime_symbols(["fn main() { smelt_missing(1); }"]);
        assert_eq!(
            missing,
            ["smelt_missing"],
            "the undefined call must be named"
        );
    }

    /// A declined helper reservation leaves a `__smelt_*` call behind: the
    /// emitter's per-program helpers carry that prefix, and a check of
    /// `smelt_`/`Smelt` alone let the E0425 through.
    #[test]
    fn a_called_double_underscore_helper_without_a_definition_is_reported() {
        let missing = undefined_runtime_symbols([
            "fn __smelt_fn_value_1() {} fn main() { __smelt_fn_value_1(); __smelt_record_adapter_7(x); }",
        ]);
        assert_eq!(
            missing,
            ["__smelt_record_adapter_7"],
            "the released helper must be named"
        );
    }

    /// A type named but never declared is the E0412/E0433 sibling.
    #[test]
    fn a_named_type_without_a_definition_is_reported() {
        let missing =
            undefined_runtime_symbols(["fn f() -> SmeltGenerator<f64> { SmeltGenerator::new() }"]);
        assert_eq!(
            missing,
            ["SmeltGenerator"],
            "the undefined type must be named"
        );
    }

    /// A constant stands alone in the parentheses of a call, as a pattern's name does.
    #[test]
    fn a_named_constant_without_a_definition_is_reported() {
        let missing = undefined_runtime_symbols([
            "const SMELT_HELD: u8 = 1; fn f() { g(SMELT_HELD); g(SMELT_LIVE); }",
        ]);
        assert_eq!(
            missing,
            ["SMELT_LIVE"],
            "the undefined constant must be named"
        );
    }

    /// Between commas a type is an argument, not the parameter of a pattern.
    #[test]
    fn a_type_among_arguments_is_a_use() {
        let missing = undefined_runtime_symbols([
            "smelt_clone_by_value!(f64, JsString, String); impl<V> T for Held<SmeltKey, V> {}",
        ]);
        assert_eq!(missing, ["JsString", "SmeltKey"]);
    }

    /// A definition in another source of the crate satisfies the use.
    #[test]
    fn a_definition_in_another_module_counts() {
        let missing =
            undefined_runtime_symbols(["fn smelt_helper() {}", "fn main() { smelt_helper(); }"]);
        assert!(
            missing.is_empty(),
            "a crate-level definition must resolve: {missing:?}"
        );
    }

    /// Locals, parameters and closure parameters bind names too.
    #[test]
    fn local_bindings_are_not_reported() {
        let source = "fn f(smelt_a: fn()) { let smelt_b = smelt_a; smelt_b(); let g = |smelt_c: fn()| smelt_c(); }";
        let missing = undefined_runtime_symbols([source]);
        assert!(
            missing.is_empty(),
            "local callables must not be reported: {missing:?}"
        );
    }

    /// Text in strings and comments is not code.
    #[test]
    fn strings_and_comments_are_skipped() {
        let source = r##"// smelt_comment()
            fn f() -> &'static str { let c = '"'; let r = r#"smelt_raw()"#; "smelt_string()" }"##;
        let missing = undefined_runtime_symbols([source]);
        assert!(
            missing.is_empty(),
            "literals and comments must be skipped: {missing:?}"
        );
    }

    /// A method or a path segment belongs to its receiver, not the crate root.
    #[test]
    fn the_unprefixed_runtime_types_are_checked_and_an_impl_target_is_not_a_definition() {
        let missing = undefined_runtime_symbols([
            "impl SmeltInspect for JsString { fn f(value: &JsStr) {} }",
        ]);
        assert_eq!(missing, ["JsStr", "JsString", "SmeltInspect"]);
        let defined = undefined_runtime_symbols([
            "struct JsString; struct JsStr; trait SmeltInspect {} impl SmeltInspect for JsString {} fn g(v: &JsStr) { for smelt_x in 0..1 {} }",
        ]);
        assert!(defined.is_empty(), "{defined:?}");
    }

    #[test]
    fn members_are_not_uses() {
        let missing =
            undefined_runtime_symbols(["fn f(x: T) { x.smelt_method(); T::smelt_assoc(); }"]);
        assert!(
            missing.is_empty(),
            "members must not be reported: {missing:?}"
        );
    }
}
