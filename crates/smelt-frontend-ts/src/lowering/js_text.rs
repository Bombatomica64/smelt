//! Conversion of oxc JavaScript string values into Rust text.
//!
//! Since oxc 0.157 the AST stores string values (string literals, cooked template text, static
//! property names) as [`JSStr`], a canonical WTF-8 string that can hold JavaScript lone
//! surrogates such as `"\uD800"`. Rust's `str`/`String` cannot represent lone surrogates, and
//! Smelt never modeled them: the HIR, the stdlib and the generated Rust all carry UTF-8 text.
//!
//! This module is the single place where the frontend crosses from `JSStr` to Rust text. Every
//! value that is valid UTF-8 (all ordinary source) is borrowed unchanged, so lowering behaves
//! exactly as it did when oxc handed out `&str`. A string *literal* value goes through
//! [`js_str_literal`], which keeps a lone surrogate as UTF-16 code units. Every other value
//! containing a lone surrogate (a property name, a template quasi) is converted lossily,
//! replacing each lone surrogate with U+FFFD — the same result as `String::from_utf16_lossy`
//! applied to the value's UTF-16 encoding. Never use `display()` for values, keys or
//! comparisons: its escaping is for diagnostics and is not injective.

use std::borrow::Cow;

use oxc::ast::StaticPropertyName;
use oxc::ast::ast::TemplateElementValue;
use oxc::str::JSStr;

/// Returns the Rust text of a JavaScript string value.
///
/// Borrows the value when it is valid UTF-8; otherwise builds a `String` in which every lone
/// surrogate becomes U+FFFD (identical to `String::from_utf16_lossy` on the UTF-16 encoding,
/// because canonical WTF-8 never stores a surrogate pair as two halves).
#[expect(
    clippy::redundant_pub_crate,
    reason = "the module graph reads it; `pub` here would be an unreachable_pub"
)]
pub(crate) fn js_str_text(value: JSStr<'_>) -> Cow<'_, str> {
    value.as_str().map_or_else(
        || {
            Cow::Owned(
                value
                    .chars()
                    .map(|ch| ch.to_char().unwrap_or(char::REPLACEMENT_CHARACTER))
                    .collect(),
            )
        },
        Cow::Borrowed,
    )
}

/// Returns a JavaScript string value as a HIR literal.
///
/// A value that is valid UTF-8 is [`Literal::String`]; one holding a lone
/// surrogate (`"\uD83D"`) keeps its exact UTF-16 code units as
/// [`Literal::StringUnits`], which the generated `JsString` can hold.
pub(in crate::lowering) fn js_str_literal(value: JSStr<'_>) -> smelt_hir::Literal {
    value.as_str().map_or_else(
        || smelt_hir::Literal::StringUnits(value.encode_utf16().collect()),
        |text| smelt_hir::Literal::String(text.to_owned()),
    )
}

/// Whether a JavaScript string value holds a lone surrogate, which Rust text
/// (a field name, an interned member name) cannot spell exactly.
pub(in crate::lowering) fn has_lone_surrogate(value: JSStr<'_>) -> bool {
    value.as_str().is_none()
}

/// The diagnostic for a name a lone surrogate would have to be replaced in.
pub(in crate::lowering) const LONE_SURROGATE_NAME: &str = "a member name holding a lone surrogate cannot be a Rust field; use a string-keyed record (`Record<string, T>`)";

/// Returns the Rust text of an optional JavaScript string value (see [`js_str_text`]).
pub(in crate::lowering) fn opt_js_str_text(value: Option<JSStr<'_>>) -> Option<Cow<'_, str>> {
    value.map(js_str_text)
}

/// Returns the Rust text of a statically known property name (see [`js_str_text`]).
///
/// Borrowed AST names keep their lifetime; numeric keys, which oxc already owns as text, become
/// an owned `String`.
#[expect(
    clippy::redundant_pub_crate,
    reason = "`crate::loaded_modules` reads it; `pub` here would be an unreachable_pub"
)]
pub(crate) fn static_name_text(name: StaticPropertyName<'_>) -> Cow<'_, str> {
    match name {
        StaticPropertyName::Borrowed(value) => js_str_text(value),
        StaticPropertyName::Owned(value) => Cow::Owned(value.into_string()),
    }
}

/// The text JavaScript gives the number `value`, which is also the name of the
/// property it is the key of: `{ 0x10: x }` has a property `"16"`.
#[expect(
    clippy::redundant_pub_crate,
    reason = "`crate::program_facts` reads it; `pub` here would be an unreachable_pub"
)]
pub(crate) fn number_text(value: f64) -> String {
    ryu_js::Buffer::new().format(value).to_owned()
}

/// Returns a template literal quasi as a HIR literal: its cooked value (see
/// [`js_str_literal`], so a lone surrogate keeps its code units), or the raw source text
/// when the quasi has no cooked value.
pub(in crate::lowering) fn template_element_literal(
    value: &TemplateElementValue<'_>,
) -> smelt_hir::Literal {
    value.cooked.map_or_else(
        || smelt_hir::Literal::String(value.raw.as_str().to_owned()),
        js_str_literal,
    )
}

#[cfg(test)]
mod tests {
    //! The UTF-8 and lone-surrogate paths of [`js_str_text`] and [`js_str_literal`].

    use std::borrow::Cow;

    use oxc::allocator::Allocator;
    use oxc::str::{JSStr, JSStrBuilder};

    use super::{js_str_literal, js_str_text, number_text};

    /// A number names a property by the text JavaScript gives it.
    #[test]
    fn numbers_are_spelled_as_javascript_does() {
        let spelled = [7.0_f64, 16.0_f64, 1.5_f64, -0.0_f64, 1e21_f64, 1e-7_f64].map(number_text);
        assert_eq!(spelled, ["7", "16", "1.5", "0", "1e+21", "1e-7"]);
    }

    #[test]
    fn utf8_values_are_borrowed_unchanged() {
        let text = js_str_text(JSStr::from("héllo 🦀"));
        assert!(matches!(text, Cow::Borrowed("héllo 🦀")), "got {text:?}");
    }

    #[test]
    fn lone_surrogates_become_replacement_characters() {
        let allocator = Allocator::new();
        let mut builder = JSStrBuilder::new_in(&&allocator);
        builder.push('a');
        builder.push_code_unit(0xD800);
        builder.push('b');
        builder.push_code_unit(0xDC00);
        let value = builder.into_js_str();
        let expected = String::from_utf16_lossy(&value.encode_utf16().collect::<Vec<_>>());
        assert_eq!(
            js_str_text(value),
            expected,
            "lossy text must match from_utf16_lossy"
        );
        assert_eq!(
            expected, "a\u{FFFD}b\u{FFFD}",
            "each lone surrogate is one U+FFFD"
        );
    }

    #[test]
    fn a_literal_keeps_its_lone_surrogates_as_code_units() {
        let allocator = Allocator::new();
        let mut builder = JSStrBuilder::new_in(&&allocator);
        builder.push('a');
        builder.push_code_unit(0xD83D);
        let value = builder.into_js_str();
        assert_eq!(
            js_str_literal(value),
            smelt_hir::Literal::StringUnits(vec![0x61, 0xD83D]),
            "the exact units"
        );
        assert_eq!(
            js_str_literal(JSStr::from("é🦀")),
            smelt_hir::Literal::String("é🦀".to_owned()),
            "valid text stays text"
        );
    }
}
