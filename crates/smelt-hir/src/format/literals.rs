//! Literal and pattern formatting helpers.

use crate::body::{Body, Pattern};
use crate::expr::Literal;
use crate::ids::PatternId;

use super::local_ref;

/// Formats a pattern as text.
pub(super) fn pattern_text(body: &Body, pattern: PatternId) -> String {
    let Some(pattern_idx) = usize::try_from(pattern.0).ok() else {
        return "<invalid-pattern>".to_owned();
    };
    let Some(pattern_value) = body.patterns.get(pattern_idx) else {
        return "<missing-pattern>".to_owned();
    };
    match pattern_value {
        Pattern::Binding(local) => local_ref(*local),
        Pattern::Tuple(items) => {
            let tuple_items = items
                .iter()
                .map(|item| pattern_text(body, *item))
                .collect::<Vec<_>>()
                .join(", ");
            format!("({tuple_items})")
        }
    }
}

/// Formats a literal as text.
pub(super) fn literal_text(literal: &Literal) -> String {
    match literal {
        Literal::Bool(value) => value.to_string(),
        Literal::Int(value) => value.to_string(),
        Literal::Float(value) => {
            if value.fract() == 0.0 {
                format!("{value:.1}")
            } else {
                value.to_string()
            }
        }
        Literal::BigInt(digits) => format!("{digits}n"),
        Literal::String(value) => format!("\"{value}\""),
        Literal::StringUnits(units) => format!("\"{}\"", string_units_text(units)),
        Literal::Symbol(value) => format!("symbol({value:?})"),
        Literal::Undefined => "undefined".to_owned(),
        Literal::None => "none".to_owned(),
        Literal::Declined => "declined".to_owned(),
    }
}

/// The text of a string held as UTF-16 code units: its characters, with each
/// lone surrogate written as the JavaScript escape `\uXXXX`.
#[must_use]
pub fn string_units_text(units: &[u16]) -> String {
    char::decode_utf16(units.iter().copied())
        .map(|decoded| {
            decoded.map_or_else(
                |lone| format!("\\u{:04X}", lone.unpaired_surrogate()),
                String::from,
            )
        })
        .collect()
}
