// @smelt:item SmeltPyZoneInfo when py_calendar
/// Python's ZoneInfo retains the IANA key, including aliases.
#[derive(Clone, Debug, Default, Eq, PartialEq, Hash)]
struct SmeltPyZoneInfo(chrono_tz::Tz);

#[allow(dead_code)]
impl SmeltPyZoneInfo {
    fn new(key: &str) -> Result<Self, Box<dyn ::std::error::Error>> {
        if key.starts_with('/') {
            return Err(smelt_py_value_error(&format!("ZoneInfo keys may not be absolute paths, got: {key}")));
        }
        if key.split('/').any(|part| matches!(part, "" | "." | "..")) {
            return Err(smelt_py_value_error(&format!("ZoneInfo keys must be normalized relative paths, got: {key}")));
        }
        key.parse().map(Self).map_err(|_| smelt_py_error(
            &["ZoneInfoNotFoundError", "KeyError", "LookupError", "Exception", "BaseException"],
            &format!("No time zone found with key {key}"),
        ))
    }
    fn key(&self) -> String { self.0.name().to_owned() }
}
impl SmeltPyRepr for SmeltPyZoneInfo {
    fn py_str(&self) -> String { self.key() }
    fn py_repr(&self) -> String { format!("zoneinfo.ZoneInfo(key={})", self.key().py_repr()) }
}
impl ::std::fmt::Display for SmeltPyZoneInfo {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { f.write_str(self.0.name()) }
}

// @smelt:item-end
// @smelt:item SmeltPyTimeDelta when py_calendar
/// Whole-day intervals, in Python's range. Chrono's duration has a different range.
#[derive(Clone, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Hash)]
struct SmeltPyTimeDelta(i64);

#[allow(dead_code)]
impl SmeltPyTimeDelta {
    fn new(days: &SmeltPyInt, weeks: &SmeltPyInt) -> Result<Self, Box<dyn ::std::error::Error>> {
        let total = days.as_small().zip(weeks.as_small()).map(|(d,w)| i128::from(d) + 7 * i128::from(w));
        total.filter(|v| (-999999999..=999999999).contains(v)).map(|v| Self(v as i64))
            .ok_or_else(|| smelt_py_overflow_error("timedelta days out of range"))
    }
    fn days(&self) -> SmeltPyInt { self.0.into() }
}
impl SmeltPyRepr for SmeltPyTimeDelta {
    fn py_str(&self) -> String { self.to_string() }
    fn py_repr(&self) -> String {
        if self.0 == 0 { "datetime.timedelta(0)".to_owned() } else { format!("datetime.timedelta(days={})", self.0) }
    }
}
impl ::std::fmt::Display for SmeltPyTimeDelta {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        if self.0 == 0 { return f.write_str("0:00:00"); }
        write!(f, "{} day{}, 0:00:00", self.0, if self.0.abs() == 1 { "" } else { "s" })
    }
}

// @smelt:item-end
// @smelt:item SmeltPyDate when py_calendar
/// A proleptic Gregorian date in the Python year range.
#[derive(Clone, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Hash)]
struct SmeltPyDate(chrono::NaiveDate);

#[allow(dead_code)]
impl SmeltPyDate {
    fn new(year: &SmeltPyInt, month: &SmeltPyInt, day: &SmeltPyInt) -> Result<Self, Box<dyn ::std::error::Error>> {
        let y = year.as_small().filter(|v| (1..=9999).contains(v)).ok_or_else(|| smelt_py_value_error(&format!("year {year} is out of range")))?;
        let m = month.as_small().filter(|v| (1..=12).contains(v)).ok_or_else(|| smelt_py_value_error("month must be in 1..12"))?;
        let d = day.as_small().and_then(|v| u32::try_from(v).ok()).unwrap_or_default();
        chrono::NaiveDate::from_ymd_opt(y as i32, m as u32, d).map(Self).ok_or_else(|| smelt_py_value_error("day is out of range for month"))
    }
    fn parse(text: &str) -> Result<Self, Box<dyn ::std::error::Error>> {
        let invalid = || smelt_py_value_error(&format!("Invalid isoformat string: {}", text.to_owned().py_repr()));
        // ISO weeks without an explicit weekday start on Monday.
        let (format, suffix) = match text.as_bytes() {
            [_,_,_,_,b'-',b'W',_,_] => ("%G-W%V-%u", "-1"),
            [_,_,_,_,b'W',_,_] => ("%GW%V%u", "1"),
            [_,_,_,_,b'-',b'W',_,_,b'-',_] => ("%G-W%V-%u", ""),
            [_,_,_,_,b'W',_,_,_] => ("%GW%V%u", ""),
            [_,_,_,_,b'-',_,_,b'-',_,_] => ("%Y-%m-%d", ""),
            _ if text.len() == 8 => ("%Y%m%d", ""),
            _ => return Err(invalid()),
        };
        // Chrono accepts spaces and signs in numeric fields. ISO calendar
        // dates in Python have fixed-width decimal fields.
        if !text.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'-' | b'W')) { return Err(invalid()); }
        let input = if suffix.is_empty() { ::std::borrow::Cow::Borrowed(text) } else { ::std::borrow::Cow::Owned(format!("{text}{suffix}")) };
        let date = chrono::NaiveDate::parse_from_str(&input, format).map_err(|_| invalid())?;
        if !(1..=9999).contains(&chrono::Datelike::year(&date)) { return Err(invalid()); }
        Ok(Self(date))
    }
    fn year(&self) -> SmeltPyInt { chrono::Datelike::year(&self.0).into() }
    fn month(&self) -> SmeltPyInt { i64::from(chrono::Datelike::month(&self.0)).into() }
    fn day(&self) -> SmeltPyInt { i64::from(chrono::Datelike::day(&self.0)).into() }
    fn iso(&self) -> String { self.0.to_string() }
    fn shift(&self, days: i64) -> Result<Self, Box<dyn ::std::error::Error>> {
        chrono::TimeDelta::try_days(days).and_then(|delta| self.0.checked_add_signed(delta))
            .filter(|date| (1..=9999).contains(&chrono::Datelike::year(date))).map(Self)
            .ok_or_else(|| smelt_py_overflow_error("date value out of range"))
    }
    fn add(&self, delta: &SmeltPyTimeDelta) -> Result<Self, Box<dyn ::std::error::Error>> { self.shift(delta.0) }
    fn subtract(&self, delta: &SmeltPyTimeDelta) -> Result<Self, Box<dyn ::std::error::Error>> { self.shift(-delta.0) }
}
impl SmeltPyRepr for SmeltPyDate {
    fn py_str(&self) -> String { self.iso() }
    fn py_repr(&self) -> String { format!("datetime.date({}, {}, {})", self.year(), self.month(), self.day()) }
}
impl ::std::fmt::Display for SmeltPyDate {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { f.write_str(&self.iso()) }
}
// @smelt:item-end
