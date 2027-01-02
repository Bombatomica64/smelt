//! The keys of the ambient dictionaries: `RequestInit`, `ResponseInit` and those of
//! `Intl.DateTimeFormat`.
//!
//! One table per dictionary, read by the init literal validator, the ambient
//! interface declaration and utility types composing over the interface, so the
//! three surfaces cannot disagree about which keys exist.

/// The declared type of a fetch init key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchInitKeyKind {
    /// A `number` key (`status`).
    Number,
    /// A `string` key (`statusText`, `method`, the modeled `body` arm, and every
    /// stored `RequestInit` member but `keepalive`).
    Text,
    /// A `boolean` key (`keepalive`).
    Boolean,
    /// The `HeadersInit` union.
    HeadersInit,
    /// An `AbortSignal` (`RequestInit.signal`).
    AbortSignal,
}

/// One init dictionary key: its property spelling and declared type.
pub type FetchInitKey = (&'static str, FetchInitKeyKind);

/// The modeled `ResponseInit` keys.
pub const RESPONSE_INIT_KEYS: &[FetchInitKey] = &[
    ("status", FetchInitKeyKind::Number),
    ("statusText", FetchInitKeyKind::Text),
    ("headers", FetchInitKeyKind::HeadersInit),
];

/// The modeled `RequestInit` keys.
///
/// The first four feed the request's transport identity (or, for `signal`, a
/// dependent-signal follow); the rest are the members a request stores.
pub const REQUEST_INIT_KEYS: &[FetchInitKey] = &[
    ("method", FetchInitKeyKind::Text),
    ("headers", FetchInitKeyKind::HeadersInit),
    ("body", FetchInitKeyKind::Text),
    ("signal", FetchInitKeyKind::AbortSignal),
    ("cache", FetchInitKeyKind::Text),
    ("credentials", FetchInitKeyKind::Text),
    ("integrity", FetchInitKeyKind::Text),
    ("keepalive", FetchInitKeyKind::Boolean),
    ("mode", FetchInitKeyKind::Text),
    ("redirect", FetchInitKeyKind::Text),
    ("referrer", FetchInitKeyKind::Text),
    ("referrerPolicy", FetchInitKeyKind::Text),
];

/// The options of `Intl.DateTimeFormat`.
pub const DATE_FORMAT_OPTIONS_KEYS: &[FetchInitKey] = &[
    ("localeMatcher", FetchInitKeyKind::Text),
    ("calendar", FetchInitKeyKind::Text),
    ("numberingSystem", FetchInitKeyKind::Text),
    ("hour12", FetchInitKeyKind::Boolean),
    ("hourCycle", FetchInitKeyKind::Text),
    ("timeZone", FetchInitKeyKind::Text),
    ("weekday", FetchInitKeyKind::Text),
    ("era", FetchInitKeyKind::Text),
    ("year", FetchInitKeyKind::Text),
    ("month", FetchInitKeyKind::Text),
    ("day", FetchInitKeyKind::Text),
    ("dayPeriod", FetchInitKeyKind::Text),
    ("hour", FetchInitKeyKind::Text),
    ("minute", FetchInitKeyKind::Text),
    ("second", FetchInitKeyKind::Text),
    ("fractionalSecondDigits", FetchInitKeyKind::Number),
    ("timeZoneName", FetchInitKeyKind::Text),
    ("formatMatcher", FetchInitKeyKind::Text),
    ("dateStyle", FetchInitKeyKind::Text),
    ("timeStyle", FetchInitKeyKind::Text),
];

/// What `resolvedOptions()` answers; a format always has the first four.
pub const DATE_FORMAT_RESOLVED_KEYS: &[FetchInitKey] = &[
    ("locale", FetchInitKeyKind::Text),
    ("calendar", FetchInitKeyKind::Text),
    ("numberingSystem", FetchInitKeyKind::Text),
    ("timeZone", FetchInitKeyKind::Text),
    ("hourCycle", FetchInitKeyKind::Text),
    ("hour12", FetchInitKeyKind::Boolean),
    ("weekday", FetchInitKeyKind::Text),
    ("era", FetchInitKeyKind::Text),
    ("year", FetchInitKeyKind::Text),
    ("month", FetchInitKeyKind::Text),
    ("day", FetchInitKeyKind::Text),
    ("dayPeriod", FetchInitKeyKind::Text),
    ("hour", FetchInitKeyKind::Text),
    ("minute", FetchInitKeyKind::Text),
    ("second", FetchInitKeyKind::Text),
    ("fractionalSecondDigits", FetchInitKeyKind::Number),
    ("timeZoneName", FetchInitKeyKind::Text),
    ("dateStyle", FetchInitKeyKind::Text),
    ("timeStyle", FetchInitKeyKind::Text),
];

/// A part that `formatRangeToParts` answers; one of `formatToParts` has no source.
pub const DATE_FORMAT_PART_KEYS: &[FetchInitKey; 3] = &[
    ("type", FetchInitKeyKind::Text),
    ("value", FetchInitKeyKind::Text),
    ("source", FetchInitKeyKind::Text),
];

/// How many keys of the ambient dictionary called `name`, the first ones, are always present.
#[must_use]
pub fn fetch_init_required(name: &str) -> usize {
    match name {
        "Intl.ResolvedDateTimeFormatOptions" => 4,
        "Intl.DateTimeFormatPart" | "Intl.DateTimeRangeFormatPart" => DATE_FORMAT_PART_KEYS.len(),
        _ => 0,
    }
}

/// Return the key table of the ambient dictionary called `name`.
#[must_use]
pub fn fetch_init_keys(name: &str) -> Option<&'static [FetchInitKey]> {
    match name {
        "ResponseInit" => Some(RESPONSE_INIT_KEYS),
        "RequestInit" => Some(REQUEST_INIT_KEYS),
        "Intl.DateTimeFormatOptions" => Some(DATE_FORMAT_OPTIONS_KEYS),
        "Intl.ResolvedDateTimeFormatOptions" => Some(DATE_FORMAT_RESOLVED_KEYS),
        "Intl.DateTimeFormatPart" => DATE_FORMAT_PART_KEYS.get(..2),
        "Intl.DateTimeRangeFormatPart" => Some(DATE_FORMAT_PART_KEYS),
        _ => None,
    }
}
