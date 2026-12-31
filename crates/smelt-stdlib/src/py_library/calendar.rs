//! Python calendar dates, day intervals and IANA time zones.
use super::PyLibraryKind::{ClassAttribute, ClassMethod, Constructor, Method, Property};
use super::PyLibraryRow;

/// A value derived from its arguments, without calling user code.
const fn checked(
    kind: super::PyLibraryKind,
    name: &'static str,
    signature: &'static str,
    rust: &'static str,
) -> PyLibraryRow {
    PyLibraryRow::new(kind, name, signature, rust).only_answers()
}

/// Operations on calendar values.
pub(super) const ROWS: &[PyLibraryRow] = &[
    checked(
        Constructor,
        "zoneinfo.ZoneInfo",
        "(key: str) -> ZoneInfo",
        "SmeltPyZoneInfo::new",
    ),
    checked(
        Property,
        "zoneinfo.ZoneInfo.key",
        "(self) -> str",
        "SmeltPyZoneInfo::key",
    )
    .never_raises(),
    checked(
        Constructor,
        "datetime.date",
        "(year: int, month: int, day: int) -> date",
        "SmeltPyDate::new",
    ),
    checked(
        ClassMethod,
        "datetime.date.fromisoformat",
        "(object: str, /) -> date",
        "SmeltPyDate::parse",
    ),
    checked(
        Method,
        "datetime.date.isoformat",
        "(self, /) -> str",
        "SmeltPyDate::iso",
    )
    .never_raises(),
    checked(
        Property,
        "datetime.date.year",
        "(self) -> int",
        "SmeltPyDate::year",
    )
    .never_raises(),
    checked(
        Property,
        "datetime.date.month",
        "(self) -> int",
        "SmeltPyDate::month",
    )
    .never_raises(),
    checked(
        Property,
        "datetime.date.day",
        "(self) -> int",
        "SmeltPyDate::day",
    )
    .never_raises(),
    checked(
        Constructor,
        "datetime.timedelta",
        "(days: int = 0, *, weeks: int = 0) -> timedelta",
        "SmeltPyTimeDelta::new",
    ),
    checked(
        Property,
        "datetime.timedelta.days",
        "(self) -> int",
        "SmeltPyTimeDelta::days",
    )
    .never_raises(),
    checked(
        Method,
        "datetime.date.__add__",
        "(self, value: timedelta, /) -> date",
        "SmeltPyDate::add",
    ),
    checked(
        Method,
        "datetime.date.__radd__",
        "(self, value: timedelta, /) -> date",
        "SmeltPyDate::add",
    ),
    checked(
        Method,
        "datetime.date.__sub__",
        "(self, value: timedelta, /) -> date",
        "SmeltPyDate::subtract",
    ),
    checked(
        ClassMethod,
        "datetime.datetime.fromisoformat",
        "(object: str, /) -> datetime",
        "SmeltPyDateTime::parse",
    ),
    checked(
        Method,
        "datetime.datetime.astimezone",
        "(self, tz: ZoneInfo) -> datetime",
        "SmeltPyDateTime::in_zone",
    ),
    checked(
        Method,
        "datetime.datetime.isoformat",
        "(self, sep: str = 'T', timespec: str = 'auto') -> str",
        "SmeltPyDateTime::iso",
    ),
    checked(
        Method,
        "datetime.datetime.date",
        "(self, /) -> date",
        "SmeltPyDateTime::date",
    )
    .never_raises(),
    checked(
        ClassAttribute,
        "datetime.timezone.utc",
        "() -> tzinfo",
        "SmeltPyTzInfo::utc",
    )
    .never_raises(),
    checked(
        Property,
        "datetime.datetime.tzinfo",
        "(self) -> tzinfo | None",
        "SmeltPyDateTime::tzinfo",
    )
    .never_raises(),
    checked(
        Method,
        "datetime.datetime.replace",
        "(self, *, tzinfo: tzinfo | None) -> datetime",
        "SmeltPyDateTime::replace_zone",
    ),
    checked(
        Method,
        "datetime.datetime.replace",
        "(self, *, microsecond: int) -> datetime",
        "SmeltPyDateTime::replace_microsecond",
    ),
    checked(
        Method,
        "datetime.datetime.replace",
        "(self, *, microsecond: int, tzinfo: tzinfo | None) -> datetime",
        "SmeltPyDateTime::replace_zone_and_microsecond",
    ),
];
