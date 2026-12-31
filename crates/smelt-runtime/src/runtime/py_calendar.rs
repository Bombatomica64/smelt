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
// @smelt:item SmeltPyTzInfo when py_calendar
/// An attached zone is either a fixed ISO offset or a set of IANA rules.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
enum SmeltPyTzInfo {
    Fixed(chrono::FixedOffset),
    Named(SmeltPyZoneInfo),
}
impl SmeltPyTzInfo {
    fn utc() -> Self { Self::Fixed(chrono::Offset::fix(&chrono::Utc)) }
}
impl Default for SmeltPyTzInfo {
    fn default() -> Self { Self::utc() }
}
impl ::std::fmt::Display for SmeltPyTzInfo {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        match self {
            Self::Named(zone) => write!(f, "{zone}"),
            Self::Fixed(offset) if offset.local_minus_utc() == 0 => f.write_str("UTC"),
            Self::Fixed(offset) => write!(f, "UTC{offset}"),
        }
    }
}
impl SmeltPyRepr for SmeltPyTzInfo {
    fn py_str(&self) -> String { self.to_string() }
    fn py_repr(&self) -> String {
        let seconds = match self {
            Self::Named(zone) => return zone.py_repr(),
            Self::Fixed(offset) => offset.local_minus_utc(),
        };
        if seconds == 0 { return "datetime.timezone.utc".to_owned(); }
        let days = if seconds < 0 { "days=-1, " } else { "" };
        format!("datetime.timezone(datetime.timedelta({days}seconds={}))", seconds.rem_euclid(86400))
    }
}
// @smelt:item-end
// @smelt:item SmeltPyDateTime when py_calendar
/// Keep the wall clock and offset together so repeated local hours stay distinct.
#[derive(Clone, Debug, Default)]
struct SmeltPyDateTime {
    wall: chrono::NaiveDateTime,
    offset: Option<chrono::FixedOffset>,
    zone: Option<SmeltPyZoneInfo>,
    fold: bool,
}

#[allow(dead_code)]
impl SmeltPyDateTime {
    fn parse(text: &str) -> Result<Self, Box<dyn ::std::error::Error>> {
        use chrono::Timelike;
        let invalid = || smelt_py_value_error(&format!("Invalid isoformat string: {}", text.to_owned().py_repr()));
        let (date, tail) = [10, 8, 7].into_iter().find_map(|n| {
            let (day, tail) = text.split_at_checked(n)?;
            Some((SmeltPyDate::parse(day).ok()?, tail))
        }).ok_or_else(invalid)?;
        if tail.is_empty() {
            return Ok(Self { wall: date.0.and_time(chrono::NaiveTime::MIN), offset: None, zone: None, fold: false });
        }
        let mut chars = tail.chars();
        chars.next();
        let clock = chars.as_str();
        let (time, zone) = clock.split_at(clock.find(['+', '-', 'Z']).unwrap_or(clock.len()));
        let offset = match zone {
            "" => None,
            "Z" => Some(chrono::Offset::fix(&chrono::Utc)),
            _ => {
                let seconds = Self::clock(&zone[1..]).ok_or_else(invalid)?;
                if seconds.nanosecond() != 0 { return Err(invalid()); }
                let sign = if zone.starts_with('-') { -1 } else if zone.starts_with('+') { 1 } else { return Err(invalid()); };
                Some(chrono::FixedOffset::east_opt(sign * seconds.num_seconds_from_midnight() as i32).ok_or_else(invalid)?)
            }
        };
        let wall = if let Some(rest) = time.strip_prefix("24") {
            if Self::clock(&format!("00{rest}")) != Some(chrono::NaiveTime::MIN) { return Err(invalid()); }
            date.shift(1)?.0.and_time(chrono::NaiveTime::MIN)
        } else {
            date.0.and_time(Self::clock(time).ok_or_else(invalid)?)
        };
        Ok(Self { wall, offset, zone: None, fold: false })
    }

    fn clock(text: &str) -> Option<chrono::NaiveTime> {
        let (time, fraction) = match text.split_once(['.', ',']) {
            Some((time, digits)) if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) => {
                (time, format!("{digits:0<6.6}").parse().ok()?)
            }
            Some(_) => return None,
            None => (text, 0),
        };
        let digits = match time.as_bytes() {
            [_,_,b':',_,_,b':',_,_] | [_,_,b':',_,_] => time.replace(':', ""),
            _ if time.contains(':') => return None,
            _ => time.to_owned(),
        };
        if !matches!(digits.len(), 2 | 4 | 6) || !digits.bytes().all(|b| b.is_ascii_digit()) { return None; }
        let padded = format!("{digits:0<6}");
        chrono::NaiveTime::from_hms_micro_opt(padded[..2].parse().ok()?, padded[2..4].parse().ok()?, padded[4..].parse().ok()?, fraction)
    }

    fn date(&self) -> SmeltPyDate { SmeltPyDate(self.wall.date()) }

    fn in_zone(&self, zone: &SmeltPyZoneInfo) -> Result<Self, Box<dyn ::std::error::Error>> {
        use chrono::{Datelike, Offset};
        let overflow = || smelt_py_overflow_error("date value out of range");
        let instant = match self.offset {
            Some(offset) => self.wall.and_local_timezone(offset).single(),
            None => self.wall.and_local_timezone(chrono::Local).earliest().map(|t| t.fixed_offset()),
        }.ok_or_else(overflow)?;
        let local = instant.with_timezone(&zone.0);
        if !(1..=9999).contains(&instant.naive_utc().year()) || !(1..=9999).contains(&local.year()) {
            return Err(overflow());
        }
        let wall = local.naive_local();
        let fold = wall.and_local_timezone(zone.0).earliest().is_some_and(|first| first != local);
        Ok(Self { wall, offset: Some(local.offset().fix()), zone: Some(zone.clone()), fold })
    }

    fn tzinfo(&self) -> Option<SmeltPyTzInfo> {
        self.zone.clone().map(SmeltPyTzInfo::Named).or_else(|| self.offset.map(SmeltPyTzInfo::Fixed))
    }

    // replace keeps the wall time and fold, even when removing the zone.
    fn replace_zone(&self, value: &Option<SmeltPyTzInfo>) -> Result<Self, Box<dyn ::std::error::Error>> {
        use chrono::Offset;
        let (offset, zone) = match value {
            None => (None, None),
            Some(SmeltPyTzInfo::Fixed(offset)) => (Some(*offset), None),
            Some(SmeltPyTzInfo::Named(zone)) => {
                let times = self.wall.and_local_timezone(zone.0);
                let local = if self.fold { times.latest() } else { times.earliest() };
                // In a spring gap Python uses the offset before the jump for
                // fold=0 and the offset after it for fold=1 (PEP 495).
                let offset = local.map(|t| t.offset().fix()).or_else(|| {
                    let gap = chrono_tz::GapInfo::new(&self.wall, &zone.0)?;
                    if self.fold { Some(gap.end?.offset().fix()) } else { Some(gap.begin?.1.fix()) }
                }).ok_or_else(|| smelt_py_overflow_error("date value out of range"))?;
                (Some(offset), Some(zone.clone()))
            }
        };
        Ok(Self { offset, zone, ..self.clone() })
    }

    fn replace_microsecond(&self, value: &SmeltPyInt) -> Result<Self, Box<dyn ::std::error::Error>> {
        use chrono::Timelike;
        let wall = value.as_small().filter(|v| (0..=999999).contains(v))
            .and_then(|v| self.wall.with_nanosecond(v as u32 * 1000))
            .ok_or_else(|| smelt_py_value_error("microsecond must be in 0..999999"))?;
        Ok(Self { wall, ..self.clone() })
    }

    fn replace_zone_and_microsecond(&self, value: &SmeltPyInt, zone: &Option<SmeltPyTzInfo>) -> Result<Self, Box<dyn ::std::error::Error>> {
        self.replace_microsecond(value)?.replace_zone(zone)
    }

    fn iso(&self, sep: &str, timespec: &str) -> Result<String, Box<dyn ::std::error::Error>> {
        use chrono::Timelike;
        if sep.chars().count() != 1 {
            return Err(smelt_py_error(&["TypeError", "Exception", "BaseException"], "isoformat() argument 1 must be a unicode character, not str"));
        }
        let us = self.wall.nanosecond() / 1000;
        let time = match timespec {
            "hours" => "%H",
            "minutes" => "%H:%M",
            "seconds" => "%H:%M:%S",
            "auto" if us == 0 => "%H:%M:%S",
            "auto" | "microseconds" => "%H:%M:%S%.6f",
            "milliseconds" => "%H:%M:%S%.3f",
            _ => return Err(smelt_py_value_error("Unknown timespec value")),
        };
        let mut output = format!("{}{sep}{}", self.wall.date(), self.wall.format(time));
        if let Some(offset) = self.offset { output.push_str(&offset.to_string()); }
        Ok(output)
    }
}
// Python compares wall times within one zone. Across zones it compares
// instants, except that a repeated hour never compares equal across zones.
impl SmeltPyDateTime {
    fn ambiguous(&self) -> bool {
        self.zone.as_ref().is_some_and(|zone| matches!(self.wall.and_local_timezone(zone.0), chrono::LocalResult::Ambiguous(..)))
    }
    fn utc_wall(&self) -> Option<chrono::NaiveDateTime> {
        self.offset.map(|offset| self.wall - offset)
    }
}
impl PartialEq for SmeltPyDateTime {
    fn eq(&self, other: &Self) -> bool {
        if self.offset.is_none() || other.offset.is_none() {
            return self.offset == other.offset && self.wall == other.wall;
        }
        if self.zone.is_some() && self.zone == other.zone { return self.wall == other.wall; }
        !self.ambiguous() && !other.ambiguous() && self.utc_wall() == other.utc_wall()
    }
}
impl Eq for SmeltPyDateTime {}
impl ::std::hash::Hash for SmeltPyDateTime {
    fn hash<H: ::std::hash::Hasher>(&self, state: &mut H) {
        let key = if self.ambiguous() { self.wall } else { self.utc_wall().unwrap_or(self.wall) };
        ::std::hash::Hash::hash(&key, state);
    }
}
impl SmeltPyRepr for SmeltPyDateTime {
    fn py_str(&self) -> String { self.to_string() }
    fn py_repr(&self) -> String {
        use chrono::{Datelike, Timelike};
        let t = self.wall;
        let mut args = format!("{}, {}, {}, {}, {}", t.year(), t.month(), t.day(), t.hour(), t.minute());
        if t.second() != 0 || t.nanosecond() != 0 { args.push_str(&format!(", {}", t.second())); }
        if t.nanosecond() != 0 { args.push_str(&format!(", {}", t.nanosecond() / 1000)); }
        if self.fold { args.push_str(", fold=1"); }
        if let Some(zone) = self.tzinfo() { args.push_str(&format!(", tzinfo={}", zone.py_repr())); }
        format!("datetime.datetime({args})")
    }
}
impl ::std::fmt::Display for SmeltPyDateTime {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        f.write_str(&self.iso(" ", "auto").map_err(|_| ::std::fmt::Error)?)
    }
}

// @smelt:item-end
