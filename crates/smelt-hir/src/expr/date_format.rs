//! The operations of `Intl.DateTimeFormat`.

use std::fmt;

use serde::{Deserialize, Serialize};

/// What makes a date format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DateFormatCall {
    /// `new Intl.DateTimeFormat(locales, options)`.
    Constructor,
    /// `date.toLocaleString(locales, options)`.
    LocaleString,
    /// `date.toLocaleDateString(locales, options)`.
    LocaleDateString,
    /// `date.toLocaleTimeString(locales, options)`.
    LocaleTimeString,
}

impl DateFormatCall {
    /// The call as an error message of V8 names it.
    #[must_use]
    pub const fn js_name(self) -> &'static str {
        match self {
            Self::Constructor => "Intl.DateTimeFormat",
            Self::LocaleString => "Date.prototype.toLocaleString",
            Self::LocaleDateString => "Date.prototype.toLocaleDateString",
            Self::LocaleTimeString => "Date.prototype.toLocaleTimeString",
        }
    }

    /// The method of a date by this name.
    #[must_use]
    pub fn from_method(name: &str) -> Option<Self> {
        [
            Self::LocaleString,
            Self::LocaleDateString,
            Self::LocaleTimeString,
        ]
        .into_iter()
        .find(|call| call.js_name().ends_with(&format!(".{name}")))
    }
}

impl fmt::Display for DateFormatCall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.js_name())
    }
}

/// The kind of value an option of a date format has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateFormatOptionKind {
    /// A text.
    Text,
    /// A truth value.
    Bool,
    /// A number.
    Number,
}

/// An option of a date format, in the order in which ECMA-402 reads them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[expect(
    missing_docs,
    reason = "each is the option of its name, `DateFormatOption::property`"
)]
pub enum DateFormatOption {
    LocaleMatcher,
    Calendar,
    NumberingSystem,
    Hour12,
    HourCycle,
    TimeZone,
    Weekday,
    Era,
    Year,
    Month,
    Day,
    DayPeriod,
    Hour,
    Minute,
    Second,
    FractionalSecondDigits,
    TimeZoneName,
    FormatMatcher,
    DateStyle,
    TimeStyle,
}

impl DateFormatOption {
    /// Every option.
    pub const ALL: [Self; 20] = [
        Self::LocaleMatcher,
        Self::Calendar,
        Self::NumberingSystem,
        Self::Hour12,
        Self::HourCycle,
        Self::TimeZone,
        Self::Weekday,
        Self::Era,
        Self::Year,
        Self::Month,
        Self::Day,
        Self::DayPeriod,
        Self::Hour,
        Self::Minute,
        Self::Second,
        Self::FractionalSecondDigits,
        Self::TimeZoneName,
        Self::FormatMatcher,
        Self::DateStyle,
        Self::TimeStyle,
    ];

    /// The property of the options, and the field of the runtime's `SmeltDateOptions`.
    const fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::LocaleMatcher => ("localeMatcher", "locale_matcher"),
            Self::Calendar => ("calendar", "calendar"),
            Self::NumberingSystem => ("numberingSystem", "numbering_system"),
            Self::Hour12 => ("hour12", "hour12"),
            Self::HourCycle => ("hourCycle", "hour_cycle"),
            Self::TimeZone => ("timeZone", "time_zone"),
            Self::Weekday => ("weekday", "weekday"),
            Self::Era => ("era", "era"),
            Self::Year => ("year", "year"),
            Self::Month => ("month", "month"),
            Self::Day => ("day", "day"),
            Self::DayPeriod => ("dayPeriod", "day_period"),
            Self::Hour => ("hour", "hour"),
            Self::Minute => ("minute", "minute"),
            Self::Second => ("second", "second"),
            Self::FractionalSecondDigits => ("fractionalSecondDigits", "fractional_second_digits"),
            Self::TimeZoneName => ("timeZoneName", "time_zone_name"),
            Self::FormatMatcher => ("formatMatcher", "format_matcher"),
            Self::DateStyle => ("dateStyle", "date_style"),
            Self::TimeStyle => ("timeStyle", "time_style"),
        }
    }

    /// Its property.
    #[must_use]
    pub const fn property(self) -> &'static str {
        self.names().0
    }

    /// Its field in the runtime's `SmeltDateOptions`, which has all but the calendar, the digits and the time zone.
    #[must_use]
    pub const fn field(self) -> &'static str {
        self.names().1
    }

    /// The option a property names.
    #[must_use]
    pub fn from_property(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|option| option.property() == name)
    }

    /// The kind of its value.
    #[must_use]
    pub const fn kind(self) -> DateFormatOptionKind {
        match self {
            Self::Hour12 => DateFormatOptionKind::Bool,
            Self::FractionalSecondDigits => DateFormatOptionKind::Number,
            _ => DateFormatOptionKind::Text,
        }
    }
}

impl fmt::Display for DateFormatOption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.property())
    }
}

/// A property of `resolvedOptions()`, in the order the object has them.
pub const DATE_FORMAT_RESOLVED: [(&str, DateFormatOptionKind); 19] = [
    ("locale", DateFormatOptionKind::Text),
    ("calendar", DateFormatOptionKind::Text),
    ("numberingSystem", DateFormatOptionKind::Text),
    ("timeZone", DateFormatOptionKind::Text),
    ("hourCycle", DateFormatOptionKind::Text),
    ("hour12", DateFormatOptionKind::Bool),
    ("weekday", DateFormatOptionKind::Text),
    ("era", DateFormatOptionKind::Text),
    ("year", DateFormatOptionKind::Text),
    ("month", DateFormatOptionKind::Text),
    ("day", DateFormatOptionKind::Text),
    ("dayPeriod", DateFormatOptionKind::Text),
    ("hour", DateFormatOptionKind::Text),
    ("minute", DateFormatOptionKind::Text),
    ("second", DateFormatOptionKind::Text),
    ("fractionalSecondDigits", DateFormatOptionKind::Number),
    ("timeZoneName", DateFormatOptionKind::Text),
    ("dateStyle", DateFormatOptionKind::Text),
    ("timeStyle", DateFormatOptionKind::Text),
];

/// A member of a date format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DateFormatOp {
    /// `format(date)`.
    Format,
    /// The text a `toLocaleString` method answers, which has one for a date that is none.
    DateText,
    /// `formatToParts(date)`: the type and the value of each part.
    Parts,
    /// `formatRange(start, end)`.
    Range,
    /// `formatRangeToParts(start, end)`: the type, the value and the source of each part.
    RangeParts,
    /// The property of `resolvedOptions()` at this place of [`DATE_FORMAT_RESOLVED`].
    Resolved(u8),
}

impl DateFormatOp {
    /// The reading of a property of `resolvedOptions()`.
    #[must_use]
    pub fn resolved(property: &str) -> Option<Self> {
        let at = DATE_FORMAT_RESOLVED
            .iter()
            .position(|(name, _)| *name == property)?;
        u8::try_from(at).ok().map(Self::Resolved)
    }

    /// The property of `resolvedOptions()` it reads, with its kind.
    #[must_use]
    pub fn resolved_property(self) -> Option<(&'static str, DateFormatOptionKind)> {
        match self {
            Self::Resolved(at) => DATE_FORMAT_RESOLVED.get(usize::from(at)).copied(),
            Self::Format | Self::DateText | Self::Parts | Self::Range | Self::RangeParts => None,
        }
    }
}

impl fmt::Display for DateFormatOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Format => "format",
            Self::DateText => "date_text",
            Self::Parts => "parts",
            Self::Range => "range",
            Self::RangeParts => "range_parts",
            Self::Resolved(_) => self
                .resolved_property()
                .map_or("resolved", |(name, _)| name),
        })
    }
}
