// Generated runtime for the JavaScript `Date` class.
//
// # `SmeltDate`
//
// A `Date` is a mutable reference object: `d.setDate(1)` changes the date
// every alias of `d` sees, `a === b` asks whether two dates are the same
// object, and `new Date(d)` makes a fresh one. `SmeltDate` is therefore a
// handle on one shared cell holding the time value — milliseconds since the
// epoch as an `f64`, `NaN` for an Invalid Date, exactly the value the
// specification stores — and cloning the handle aliases, never copies.
//
// The date arithmetic itself (getters, setters, constructors, formatting)
// stays in the emitter's timestamp templates (`emitter/strings_io.rs`): they
// read the handle's time value, and a setter writes its result back into the
// same cell (`SmeltDate::set_time`).
//
// # Dynamic boundary
//
// An erased `Date` is the marker record `{ "__smelt_date": <time value> }`,
// the shape the erased date paths (and a time-zone context's
// `__smelt_timezone` metadata) already read. Erasing keeps the live handle in
// the record's origin slot, so narrowing the record back hands out the SAME
// date. A record that did not come from an erasure — a hand-built marker, a
// number, a string — is rebuilt as a fresh date from the value it carries.
// These adapters are the only place a `SmeltDate` meets `SmeltUnknown`.

// Emit the `SmeltDate` runtime type, plus its dynamic-boundary adapters when
// the crate carries the erased value.
// @smelt:item SmeltDate when date
/// A JavaScript `Date`: a shared, mutable time value (ms since the epoch, `NaN`
/// for an Invalid Date).
//~ Cloning aliases the same date.
#[derive(Clone)]
pub struct SmeltDate { id: usize, time: ::std::rc::Rc<::std::cell::Cell<f64>> /*@if date_timezone_context*/, zone: Option<chrono_tz::Tz> /*@end*/}

//~ Structural equality over the time value is what `expect(a).toEqual(b)`
//~ observes on two dates; `===` compares `id()` (see `binary_ops`).
impl PartialEq for SmeltDate { fn eq(&self, other: &Self) -> bool { let (left, right) = (self.get_time(), other.get_time()); left == right || (left.is_nan() && right.is_nan()) } }
impl PartialOrd for SmeltDate { fn partial_cmp(&self, other: &Self) -> Option<::std::cmp::Ordering> { self.get_time().partial_cmp(&other.get_time()) } }
impl ::std::fmt::Debug for SmeltDate { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.write_str(&self.to_iso_string()) } }
//~ `Default` exists for the generated-type bounds (`T: Default`) and the
//~ defaulted slots of generated structs; JavaScript has no default date,
//~ so it is the Invalid Date rather than an arbitrary instant.
impl Default for SmeltDate { fn default() -> Self { Self::new(f64::NAN) } }

#[allow(dead_code)]
impl SmeltDate {
    //~ A fresh date holding `time_ms` (any non-finite value is an Invalid Date).
    pub fn new(time_ms: f64) -> Self { Self { id: smelt_next_object_id(), time: ::std::rc::Rc::new(::std::cell::Cell::new(Self::clip(time_ms))) /*@if date_timezone_context*/, zone: None /*@end*/} }
// @smelt:if date_timezone_context
    //~ A fresh date whose local fields use the given time zone.
    fn with_zone(time_ms: f64, zone: chrono_tz::Tz) -> Self { Self { zone: Some(zone), ..Self::new(time_ms) } }
    //~ Its explicit local time zone, if it has one.
    const fn zone(&self) -> Option<chrono_tz::Tz> { self.zone }
// @smelt:end
    //~ `TimeClip`: a non-finite or out-of-range time value is `NaN`.
    fn clip(time_ms: f64) -> f64 { if time_ms.is_finite() && time_ms.abs() <= 8.64e15 && time_ms != i64::MIN as f64 { time_ms.trunc() + 0.0 } else { f64::NAN } }
    //~ `getTime()` / `valueOf()`: the time value.
    pub fn get_time(&self) -> f64 { self.time.get() }
    //~ Store a new time value in place, so every alias observes it; answers
    //~ the same date, as the setters' callers re-bind their receiver to it.
    pub fn set_time(&self, time_ms: f64) -> Self { self.time.set(Self::clip(time_ms)); self.clone() }
    //~ JavaScript reference identity of this date, shared by every alias and
    //~ by every erased view of it.
    pub fn id(&self) -> usize { self.id }
    //~ `toISOString()`, `Invalid Date` for an invalid time value.
    pub fn to_iso_string(&self) -> String { let time_ms = self.get_time(); /*@if date_timezone_context*/if let Some(zone) = self.zone() { return smelt_date_context_iso(time_ms, zone); } /*@end*/ smelt_date_iso_string(time_ms) }
}

//~ Emit `DateLike`, the trait a `D extends Date` parameter lifts to
//~ (`fn f<D: DateLike + ..>(d: D)`).
//~
//~ The frontend dispatches every member of a `Date`-bounded receiver as the
//~ `Date` operation it is (`d.getTime()`, `d.setDate(..)`), so the generic
//~ body only needs the date behind a `D`: `smelt_date()` hands out the same
//~ shared handle, and the emitter's date templates run on it. A call that
//~ gives anything but a `Date` (an `any`, a `Date` subclass) is made at the
//~ erased value, which hands out the date it holds.
/// What generic code reads through a `Date` bound: the date itself.
#[allow(dead_code)]
pub trait DateLike {
    //~ The shared date handle behind this value (an alias, not a copy).
    fn smelt_date(&self) -> SmeltDate;
    //~ `getTime()`.
    fn get_time(&self) -> f64 { self.smelt_date().get_time() }
    //~ `setTime(..)` and what every other setter stores; answers the time value.
    fn set_smelt_time(&self, time_ms: f64) -> f64 { self.smelt_date().set_time(time_ms).get_time() }
}
impl DateLike for SmeltDate { fn smelt_date(&self) -> SmeltDate { self.clone() } }

// @smelt:item-end

// @smelt:item impl_DateLike_for_SmeltUnknown when date & unknown
/// The date behind an erased value, which a caller that has only an `any` gives.
//~ A `Date` subclass keeps its time value in its marker record, so a setter
//~ writes there; the record of a plain `Date` writes through to the date.
impl DateLike for SmeltUnknown {
    fn smelt_date(&self) -> SmeltDate { SmeltDate::smelt_from_unknown(self.clone()) }
    fn set_smelt_time(&self, time_ms: f64) -> f64 { let time_ms = SmeltDate::clip(time_ms); if let Self::Object(date) = self { date.insert("__smelt_date", Self::Number(time_ms)); } time_ms }
}

// @smelt:item-end

// Emit the `Date` dynamic-boundary adapters (see the module docs).
// @smelt:item impl_IntoSmeltUnknown_for_SmeltDate when date & unknown
/// Erase a date for a dynamic boundary: its marker record, with the live
/// handle kept in the origin slot.
smelt_key_by_erasure!(SmeltDate);
impl IntoSmeltUnknown for SmeltDate {
    fn into_smelt_unknown(self) -> SmeltUnknown {
        let smelt_host_origin = self.clone();
// @smelt:if date_timezone_context
        if let Some(zone) = self.zone() {
            let object = SmeltObject::with_id(self.id, Vec::from([
                ("__smelt_date".to_owned(), SmeltUnknown::Number(self.get_time())),
                ("__smelt_timezone".to_owned(), SmeltUnknown::String(zone.name().into())),
            ]));
            return smelt_with_host_origin(SmeltUnknown::Object(object), smelt_host_origin);
        }
// @smelt:end
        smelt_with_host_origin(SmeltUnknown::Object(SmeltObject::with_id(self.id, Vec::from([("__smelt_date".to_owned(), SmeltUnknown::Number(self.get_time()))]))), smelt_host_origin)
    }
}

/// Recover a date from an erased value: the retained handle, else a fresh
/// date from the time value a marker record, a number or a string carries.
impl SmeltFromUnknown for SmeltDate {
    fn smelt_from_unknown(value: SmeltUnknown) -> Self {
        let value = smelt_not_null(value, "Date");
        if let Some(origin) = smelt_restore_host_origin::<Self>(&value) { return origin; }
        let time_ms = match &value { SmeltUnknown::Number(time_ms) => *time_ms, SmeltUnknown::Object(map) => match map.get("__smelt_date") { Some(SmeltUnknown::Number(time_ms)) => time_ms, _ => f64::NAN }, SmeltUnknown::String(text) => smelt_date_from_text(text), _ => f64::NAN };
// @smelt:if date_timezone_context
        if let Some(zone) = smelt_unknown_date_zone(&value) { return Self::with_zone(time_ms, zone); }
// @smelt:end
        Self::new(time_ms)
    }
}

// @smelt:item-end

// The calendar fields of a time value, and its texts in UTC.
// @smelt:item smelt_date_utc when date_fields
/// The UTC date and time of the time value `t`, and how many years before `t`
/// it lies: `chrono` stops at the year 262142 and a `Date` at 275760, so past
/// 8.2e15 it is the date 40 times 400 years nearer, where the calendar is the same.
fn smelt_date_utc(t: i64) -> Option<(chrono::DateTime<chrono::Utc>, i32)> {
    let cycles = if t.abs() > 8_200_000_000_000_000 { 40 * t.signum() as i32 } else { 0 };
    chrono::DateTime::from_timestamp_millis(t - i64::from(cycles) * 12_622_780_800_000).map(|date| (date, cycles * 400))
}
/// The ISO text of `date`, which stands for the date `years` later. A year of more
/// than four digits or before 0 has a sign and six digits.
fn smelt_date_iso_text<Z: chrono::TimeZone>(date: &chrono::DateTime<Z>, years: i32, zulu: bool) -> String where Z::Offset: ::std::fmt::Display {
    let text = date.to_rfc3339_opts(chrono::SecondsFormat::Millis, zulu);
    let year = chrono::Datelike::year(date) + years;
    if (0..=9999).contains(&year) { return text; }
    let after_year = text.len() - if zulu { "-01-01T00:00:00.000Z".len() } else { "-01-01T00:00:00.000+00:00".len() };
    format!("{year:+07}{}", &text[after_year..])
}
/// `toISOString()` of a time value, `Invalid Date` for an invalid one.
#[allow(dead_code)]
fn smelt_date_iso_string(t: f64) -> String {
    let date = if t.is_finite() { smelt_date_utc(t as i64) } else { None };
    date.map_or_else(|| "Invalid Date".to_owned(), |(date, years)| smelt_date_iso_text(&date, years, true))
}
// @smelt:item-end

// @smelt:item smelt_date_year_text when date_year_text
/// A year in the texts of a date other than the ISO one: at least four digits,
/// after a `-` before 0.
fn smelt_date_year_text(year: i32) -> String { if year < 0 { format!("{year:05}") } else { format!("{year:04}") } }
// @smelt:item-end

// @smelt:item smelt_date_utc_string when date_utc_string
/// `toUTCString()` of a time value, `Invalid Date` for an invalid one.
fn smelt_date_utc_string(t: f64) -> String {
    let date = if t.is_finite() { smelt_date_utc(t as i64) } else { None };
    date.map_or_else(|| "Invalid Date".to_owned(), |(date, years)| format!("{} {} {}", date.format("%a, %d %b"), smelt_date_year_text(chrono::Datelike::year(&date) + years), date.format("%H:%M:%S GMT")))
}
// @smelt:item-end

// Local time. ECMA-262 states every local-time `Date` operation through two
// conversions of the time value (21.4.1.25 LocalTime, 21.4.1.26 UTC): a
// getter reads its field from `LocalTime(t)`, a setter or `new Date(y, m, ..)`
// builds a local time value and stores `UTC(that)`. The emitter's date
// templates do their calendar arithmetic on UTC fields, so a local-time
// operation is the same template between these two conversions; these
// helpers answer the offsets, and the templates (`emitter/strings_io.rs`)
// apply them to the time value. The process
// time zone is the one `chrono::Local` reads (`TZ`, else `/etc/localtime`),
// which is where Node reads it too; under UTC both are the identity.
// @smelt:item smelt_date_local_offset when date_local_time
/// The local time zone's offset from UTC, in seconds, at the time value `t`
/// (`LocalTZA(t, true)`); `None` past chrono's range.
fn smelt_date_local_offset(t: i64) -> Option<i32> { smelt_date_offset_in(t, &chrono::Local) }
/// `LocalTime(t)`: `t` plus that offset, `NaN` where there is none.
#[allow(dead_code)]
fn smelt_date_local_time(t: f64) -> f64 { if !t.is_finite() { return f64::NAN; } smelt_date_local_offset(t as i64).map_or(f64::NAN, |offset| t + f64::from(offset * 1000)) }
/// The offset at a UTC instant in the selected zone.
fn smelt_date_offset_in(t: i64, zone: &impl chrono::TimeZone) -> Option<i32> { use chrono::Offset as _; smelt_date_utc(t).map(|(utc, _)| zone.offset_from_utc_datetime(&utc.naive_utc()).fix().local_minus_utc()) }
//~ A wall-clock time the zone skips (the spring-forward gap) is read with the
//~ offset in effect before the transition, and one it repeats (the fall-back
//~ hour) as its earlier instant, the larger offset, as the specification
//~ (and Node) do.
/// The offset, in seconds, that `UTC(t)` subtracts from the local time value
/// `t` (whose UTC fields are the wall-clock time); `None` past chrono's range.
fn smelt_date_utc_offset_for_local(t: i64) -> Option<i32> { smelt_date_wall_offset_in(t, &chrono::Local) }
/// `UTC(t)` of the local time value `t`: `t` minus the offset the process zone
/// gives that wall-clock time.
#[allow(dead_code)]
fn smelt_date_utc_from_local(t: i64) -> i64 { if t == i64::MIN { return t; } smelt_date_utc_offset_for_local(t).map_or(i64::MIN, |offset| t - i64::from(offset) * 1000) }
/// The offset used to interpret wall-clock fields in the selected zone.
//~ `chrono` also calls the second after a repeated hour repeated: the earlier instant
//~ counts only if its offset is in effect there.
fn smelt_date_wall_offset_in(t: i64, zone: &impl chrono::TimeZone) -> Option<i32> { use chrono::Offset as _; let naive = smelt_date_utc(t)?.0.naive_utc(); match zone.offset_from_local_datetime(&naive) { chrono::LocalResult::Single(local) => Some(local.fix().local_minus_utc()), chrono::LocalResult::Ambiguous(first, second) => { let (first, second) = (first.fix().local_minus_utc(), second.fix().local_minus_utc()); let earlier = first.max(second); if smelt_date_offset_in(t - i64::from(earlier) * 1000, zone) == Some(earlier) { Some(earlier) } else { Some(first.min(second)) } }, chrono::LocalResult::None => naive.checked_sub_signed(chrono::TimeDelta::days(1)).map(|before| zone.offset_from_utc_datetime(&before).fix().local_minus_utc()) } }
// @smelt:item-end

// @smelt:item smelt_date_from_parts when date_from_parts
/// ECMA-262 `MakeDate` and `TimeClip` of a year, a month and what follows, as
/// milliseconds: each part is truncated and may lie outside its calendar range,
/// carrying into the next unit; a year in 0..=99 means 19xx. `i64::MIN` is `NaN`.
//~ Only the year and the month go through the calendar; the rest is arithmetic, as
//~ the specification states it.
//~ The limits of the year and the month are V8's.
fn smelt_date_from_parts(parts: [f64; 7]) -> i64 {
    if !parts.iter().all(|part| part.is_finite()) { return i64::MIN; }
    let [year, month, day, hour, minute, second, milli] = parts.map(f64::trunc);
    let year = if (0.0..=99.0).contains(&year) { 1900.0 + year } else { year };
    if year.abs() > 1e6 || month.abs() > 1e7 { return i64::MIN; }
    let days = i32::try_from(smelt_date_days((year + (month / 12.0).floor()) as i64, month.rem_euclid(12.0) as i64 + 1)).map_or(f64::NAN, f64::from);
    let units = [(days + day - 1.0, 86_400_000.0), (hour, 3_600_000.0), (minute, 60_000.0), (second, 1_000.0), (milli, 1.0)];
    let time = units.map(|(count, unit)| count * unit).iter().sum::<f64>();
    if time.abs() <= 8.64e15 { time as i64 } else { i64::MIN }
}
// @smelt:item-end

// @smelt:item smelt_time_value when time_value
/// The number a time value is: `i64::MIN`, past every date, stands for `NaN`.
fn smelt_time_value(ms: f64) -> f64 { if ms.abs() <= 8.64e15 { ms } else { f64::NAN } }
// @smelt:item-end

// @smelt:item smelt_unknown_date_zone when date_timezone_context
/// Read the zone at the existing Date erasure boundary.
fn smelt_unknown_date_zone(value: &SmeltUnknown) -> Option<chrono_tz::Tz> {
    if let Some(date) = smelt_restore_host_origin::<SmeltDate>(value) { return date.zone(); }
    let SmeltUnknown::Object(object) = value else { return None; };
    let SmeltUnknown::String(zone) = object.get("__smelt_timezone")? else { return None; };
    zone.to_string_lossy().parse().ok()
}

/// The offset for an instant, using the date's zone when it has one.
fn smelt_date_context_offset(t: i64, zone: Option<chrono_tz::Tz>) -> Option<i32> {
    zone.map_or_else(|| smelt_date_local_offset(t), |zone| smelt_date_offset_in(t, &zone))
}

/// The offset for wall-clock fields, using the date's zone when it has one.
fn smelt_date_context_wall_offset(t: i64, zone: Option<chrono_tz::Tz>) -> Option<i32> {
    zone.map_or_else(|| smelt_date_utc_offset_for_local(t), |zone| smelt_date_wall_offset_in(t, &zone))
}

/// Convert a finite JavaScript Date time value to integral epoch milliseconds.
#[expect(clippy::cast_possible_truncation, reason = "Date time values are clipped to integral milliseconds; non-finite inputs are invalid")]
fn smelt_date_epoch_ms(time: f64) -> Option<i64> {
    time.is_finite().then_some(time as i64)
}

/// Format an instant in the date's zone, retaining even a zero UTC offset.
fn smelt_date_context_iso(t: f64, zone: chrono_tz::Tz) -> String {
    let utc = smelt_date_epoch_ms(t).and_then(smelt_date_utc);
    utc.map_or_else(|| "Invalid Date".to_owned(), |(date, years)| smelt_date_iso_text(&date.with_timezone(&zone), years, false))
}
// @smelt:item-end

// The local-time string methods: `toString`, `toDateString`, `toTimeString`,
// and the `toLocale*String` family in the default `en-US` locale. The zone's
// long name in `toString` is the one ICU (and so Node) prints: the table below
// was generated from Node's `Intl.DateTimeFormat('en-US', { timeZoneName:
// 'long' })` for every tzdata zone, standard and daylight; a zone without one
// prints the `GMT+hh:mm` form, as Node does.
// @smelt:item smelt_date_local_string when date_local_string
/// The IANA name of the process time zone: `TZ`, else the `/etc/localtime`
/// link's path under `zoneinfo/`, else `UTC`.
fn smelt_date_zone_id() -> String { if let Ok(zone) = ::std::env::var("TZ") { let zone = zone.trim_start_matches(':'); if !zone.is_empty() { return zone.strip_prefix("/usr/share/zoneinfo/").unwrap_or(zone).to_owned(); } } ::std::fs::read_link("/etc/localtime").ok().and_then(|path| path.to_str().and_then(|path| path.split_once("zoneinfo/").map(|(_, zone)| zone.to_owned()))).unwrap_or_else(|| "UTC".to_owned()) }
/// The en-US long names (standard, daylight) of tzdata zone `zone`.
fn smelt_date_zone_names(zone: &str) -> Option<(&'static str, &'static str)> { match zone { "Africa/Abidjan" | "Africa/Accra" | "Africa/Bamako" | "Africa/Banjul" | "Africa/Bissau" | "Africa/Conakry" | "Africa/Dakar" | "Africa/Freetown" | "Africa/Lome" | "Africa/Monrovia" | "Africa/Nouakchott" | "Africa/Ouagadougou" | "Africa/Sao_Tome" | "Africa/Timbuktu" | "America/Danmarkshavn" | "Atlantic/Reykjavik" | "Atlantic/St_Helena" | "Etc/GMT+0" | "Etc/GMT-0" | "Etc/GMT0" | "Etc/Greenwich" => Some(("Greenwich Mean Time", "Greenwich Mean Time")), "Africa/Addis_Ababa" | "Africa/Asmara" | "Africa/Dar_es_Salaam" | "Africa/Djibouti" | "Africa/Kampala" | "Africa/Mogadishu" | "Africa/Nairobi" | "Indian/Antananarivo" | "Indian/Comoro" | "Indian/Mayotte" => Some(("East Africa Time", "East Africa Time")), "Africa/Algiers" | "Africa/Tunis" => Some(("Central European Standard Time", "Central European Standard Time")), "Africa/Bangui" | "Africa/Brazzaville" | "Africa/Douala" | "Africa/Kinshasa" | "Africa/Lagos" | "Africa/Libreville" | "Africa/Luanda" | "Africa/Malabo" | "Africa/Ndjamena" | "Africa/Niamey" | "Africa/Porto-Novo" => Some(("West Africa Time", "West Africa Time")), "Africa/Blantyre" | "Africa/Bujumbura" | "Africa/Gaborone" | "Africa/Harare" | "Africa/Juba" | "Africa/Khartoum" | "Africa/Kigali" | "Africa/Lubumbashi" | "Africa/Lusaka" | "Africa/Maputo" | "Africa/Windhoek" => Some(("Central Africa Time", "Central Africa Time")), "Africa/Cairo" | "Asia/Beirut" | "Asia/Famagusta" | "Asia/Gaza" | "Asia/Hebron" | "Asia/Nicosia" | "Europe/Athens" | "Europe/Bucharest" | "Europe/Chisinau" | "Europe/Helsinki" | "Europe/Kyiv" | "Europe/Mariehamn" | "Europe/Nicosia" | "Europe/Riga" | "Europe/Sofia" | "Europe/Tallinn" | "Europe/Tiraspol" | "Europe/Vilnius" => Some(("Eastern European Standard Time", "Eastern European Summer Time")), "Africa/Ceuta" | "Arctic/Longyearbyen" | "Atlantic/Jan_Mayen" | "Europe/Amsterdam" | "Europe/Andorra" | "Europe/Belgrade" | "Europe/Berlin" | "Europe/Bratislava" | "Europe/Brussels" | "Europe/Budapest" | "Europe/Busingen" | "Europe/Copenhagen" | "Europe/Gibraltar" | "Europe/Ljubljana" | "Europe/Luxembourg" | "Europe/Madrid" | "Europe/Malta" | "Europe/Monaco" | "Europe/Oslo" | "Europe/Paris" | "Europe/Podgorica" | "Europe/Prague" | "Europe/Rome" | "Europe/San_Marino" | "Europe/Sarajevo" | "Europe/Skopje" | "Europe/Stockholm" | "Europe/Tirane" | "Europe/Vaduz" | "Europe/Vatican" | "Europe/Vienna" | "Europe/Warsaw" | "Europe/Zagreb" | "Europe/Zurich" => Some(("Central European Standard Time", "Central European Summer Time")), "Africa/Johannesburg" | "Africa/Maseru" | "Africa/Mbabane" => Some(("South Africa Standard Time", "South Africa Standard Time")), "Africa/Tripoli" | "Europe/Kaliningrad" => Some(("Eastern European Standard Time", "Eastern European Standard Time")), "America/Adak" | "America/Atka" => Some(("Hawaii-Aleutian Standard Time", "Hawaii-Aleutian Daylight Time")), "America/Anchorage" | "America/Juneau" | "America/Metlakatla" | "America/Nome" | "America/Sitka" | "America/Yakutat" => Some(("Alaska Standard Time", "Alaska Daylight Time")), "America/Anguilla" | "America/Antigua" | "America/Aruba" | "America/Barbados" | "America/Blanc-Sablon" | "America/Curacao" | "America/Dominica" | "America/Grenada" | "America/Guadeloupe" | "America/Kralendijk" | "America/Lower_Princes" | "America/Marigot" | "America/Martinique" | "America/Montserrat" | "America/Port_of_Spain" | "America/Puerto_Rico" | "America/Santo_Domingo" | "America/St_Barthelemy" | "America/St_Kitts" | "America/St_Lucia" | "America/St_Thomas" | "America/St_Vincent" | "America/Tortola" | "America/Virgin" => Some(("Atlantic Standard Time", "Atlantic Standard Time")), "America/Araguaina" | "America/Bahia" | "America/Belem" | "America/Fortaleza" | "America/Maceio" | "America/Recife" | "America/Santarem" | "America/Sao_Paulo" => Some(("Brasilia Standard Time", "Brasilia Standard Time")), "America/Argentina/Buenos_Aires" | "America/Argentina/Catamarca" | "America/Argentina/Cordoba" | "America/Argentina/Jujuy" | "America/Argentina/La_Rioja" | "America/Argentina/Mendoza" | "America/Argentina/Rio_Gallegos" | "America/Argentina/Salta" | "America/Argentina/San_Juan" | "America/Argentina/San_Luis" | "America/Argentina/Tucuman" | "America/Argentina/Ushuaia" => Some(("Argentina Standard Time", "Argentina Standard Time")), "America/Asuncion" => Some(("Paraguay Standard Time", "Paraguay Summer Time")), "America/Atikokan" | "America/Cancun" | "America/Cayman" | "America/Coral_Harbour" | "America/Jamaica" | "America/Panama" => Some(("Eastern Standard Time", "Eastern Standard Time")), "America/Bahia_Banderas" | "America/Belize" | "America/Chihuahua" | "America/Costa_Rica" | "America/El_Salvador" | "America/Guatemala" | "America/Managua" | "America/Merida" | "America/Mexico_City" | "America/Monterrey" | "America/Regina" | "America/Swift_Current" | "America/Tegucigalpa" => Some(("Central Standard Time", "Central Standard Time")), "America/Boa_Vista" | "America/Campo_Grande" | "America/Cuiaba" | "America/Manaus" | "America/Porto_Velho" => Some(("Amazon Standard Time", "Amazon Standard Time")), "America/Bogota" => Some(("Colombia Standard Time", "Colombia Standard Time")), "America/Boise" | "America/Cambridge_Bay" | "America/Ciudad_Juarez" | "America/Denver" | "America/Edmonton" | "America/Inuvik" | "America/Shiprock" | "America/Yellowknife" => Some(("Mountain Standard Time", "Mountain Daylight Time")), "America/Caracas" => Some(("Venezuela Time", "Venezuela Time")), "America/Cayenne" => Some(("French Guiana Time", "French Guiana Time")), "America/Chicago" | "America/Indiana/Knox" | "America/Indiana/Tell_City" | "America/Matamoros" | "America/Menominee" | "America/North_Dakota/Beulah" | "America/North_Dakota/Center" | "America/North_Dakota/New_Salem" | "America/Ojinaga" | "America/Rainy_River" | "America/Rankin_Inlet" | "America/Resolute" | "America/Winnipeg" => Some(("Central Standard Time", "Central Daylight Time")), "America/Coyhaique" | "America/Santiago" => Some(("Chile Standard Time", "Chile Summer Time")), "America/Creston" | "America/Dawson_Creek" | "America/Fort_Nelson" | "America/Phoenix" => Some(("Mountain Standard Time", "Mountain Standard Time")), "America/Dawson" | "America/Whitehorse" => Some(("Yukon Time", "Yukon Time")), "America/Detroit" | "America/Grand_Turk" | "America/Indiana/Indianapolis" | "America/Indiana/Marengo" | "America/Indiana/Petersburg" | "America/Indiana/Vevay" | "America/Indiana/Vincennes" | "America/Indiana/Winamac" | "America/Iqaluit" | "America/Kentucky/Louisville" | "America/Kentucky/Monticello" | "America/Montreal" | "America/Nassau" | "America/New_York" | "America/Nipigon" | "America/Pangnirtung" | "America/Port-au-Prince" | "America/Thunder_Bay" | "America/Toronto" => Some(("Eastern Standard Time", "Eastern Daylight Time")), "America/Eirunepe" | "America/Porto_Acre" | "America/Rio_Branco" => Some(("Acre Standard Time", "Acre Standard Time")), "America/Ensenada" | "America/Los_Angeles" | "America/Santa_Isabel" | "America/Tijuana" | "America/Vancouver" => Some(("Pacific Standard Time", "Pacific Daylight Time")), "America/Glace_Bay" | "America/Goose_Bay" | "America/Halifax" | "America/Moncton" | "America/Thule" | "Atlantic/Bermuda" => Some(("Atlantic Standard Time", "Atlantic Daylight Time")), "America/Guayaquil" => Some(("Ecuador Time", "Ecuador Time")), "America/Guyana" => Some(("Guyana Time", "Guyana Time")), "America/Havana" => Some(("Cuba Standard Time", "Cuba Daylight Time")), "America/Hermosillo" | "America/Mazatlan" => Some(("Mexican Pacific Standard Time", "Mexican Pacific Standard Time")), "America/La_Paz" => Some(("Bolivia Time", "Bolivia Time")), "America/Lima" => Some(("Peru Standard Time", "Peru Standard Time")), "America/Miquelon" => Some(("St. Pierre & Miquelon Standard Time", "St. Pierre & Miquelon Daylight Time")), "America/Montevideo" => Some(("Uruguay Standard Time", "Uruguay Standard Time")), "America/Noronha" => Some(("Fernando de Noronha Standard Time", "Fernando de Noronha Standard Time")), "America/Nuuk" => Some(("West Greenland Standard Time", "Greenland Summer Time")), "America/Paramaribo" => Some(("Suriname Time", "Suriname Time")), "America/Scoresbysund" => Some(("East Greenland Standard Time", "Greenland Summer Time")), "America/St_Johns" => Some(("Newfoundland Standard Time", "Newfoundland Daylight Time")), "Antarctica/Casey" | "Australia/Perth" => Some(("Australian Western Standard Time", "Australian Western Standard Time")), "Antarctica/Davis" => Some(("Davis Time", "Davis Time")), "Antarctica/DumontDUrville" => Some(("Dumont d’Urville Time", "Dumont d’Urville Time")), "Antarctica/Macquarie" | "Australia/Canberra" | "Australia/Currie" | "Australia/Hobart" | "Australia/Melbourne" | "Australia/Sydney" => Some(("Australian Eastern Standard Time", "Australian Eastern Daylight Time")), "Antarctica/Mawson" => Some(("Mawson Time", "Mawson Time")), "Antarctica/McMurdo" | "Pacific/Auckland" => Some(("New Zealand Standard Time", "New Zealand Daylight Time")), "Antarctica/Rothera" => Some(("Rothera Time", "Rothera Time")), "Antarctica/Syowa" => Some(("Syowa Time", "Syowa Time")), "Antarctica/Troll" => Some(("Greenwich Mean Time", "GMT+02:00")), "Antarctica/Vostok" => Some(("Vostok Time", "Vostok Time")), "Asia/Aden" | "Asia/Baghdad" | "Asia/Bahrain" | "Asia/Kuwait" | "Asia/Qatar" | "Asia/Riyadh" => Some(("Arabian Standard Time", "Arabian Standard Time")), "Asia/Almaty" | "Asia/Qostanay" => Some(("Kazakhstan Time", "East Kazakhstan Time")), "Asia/Anadyr" | "Asia/Kamchatka" => Some(("Kamchatka Standard Time", "Kamchatka Standard Time")), "Asia/Aqtau" | "Asia/Aqtobe" | "Asia/Atyrau" | "Asia/Oral" | "Asia/Qyzylorda" => Some(("West Kazakhstan Time", "Kazakhstan Time")), "Asia/Ashgabat" => Some(("Turkmenistan Standard Time", "Turkmenistan Standard Time")), "Asia/Baku" => Some(("Azerbaijan Standard Time", "Azerbaijan Standard Time")), "Asia/Bangkok" | "Asia/Ho_Chi_Minh" | "Asia/Phnom_Penh" | "Asia/Vientiane" => Some(("Indochina Time", "Indochina Time")), "Asia/Barnaul" | "Asia/Krasnoyarsk" | "Asia/Novokuznetsk" | "Asia/Novosibirsk" | "Asia/Tomsk" => Some(("Krasnoyarsk Standard Time", "Krasnoyarsk Standard Time")), "Asia/Bishkek" => Some(("Kyrgyzstan Time", "Kyrgyzstan Time")), "Asia/Brunei" => Some(("Brunei Time", "Brunei Time")), "Asia/Chita" | "Asia/Khandyga" | "Asia/Yakutsk" => Some(("Yakutsk Standard Time", "Yakutsk Standard Time")), "Asia/Chongqing" | "Asia/Harbin" | "Asia/Macau" | "Asia/Shanghai" => Some(("China Standard Time", "China Standard Time")), "Asia/Colombo" | "Asia/Kolkata" => Some(("India Standard Time", "India Standard Time")), "Asia/Dhaka" => Some(("Bangladesh Standard Time", "Bangladesh Standard Time")), "Asia/Dili" => Some(("Timor-Leste Time", "Timor-Leste Time")), "Asia/Dubai" | "Asia/Muscat" => Some(("Gulf Standard Time", "Gulf Standard Time")), "Asia/Dushanbe" => Some(("Tajikistan Time", "Tajikistan Time")), "Asia/Hong_Kong" => Some(("Hong Kong Standard Time", "Hong Kong Standard Time")), "Asia/Hovd" => Some(("Khovd Standard Time", "Khovd Standard Time")), "Asia/Irkutsk" => Some(("Irkutsk Standard Time", "Irkutsk Standard Time")), "Asia/Istanbul" | "Europe/Istanbul" => Some(("Türkiye Standard Time", "Türkiye Standard Time")), "Asia/Jakarta" | "Asia/Pontianak" => Some(("Western Indonesia Time", "Western Indonesia Time")), "Asia/Jayapura" => Some(("Eastern Indonesia Time", "Eastern Indonesia Time")), "Asia/Jerusalem" | "Asia/Tel_Aviv" => Some(("Israel Standard Time", "Israel Daylight Time")), "Asia/Kabul" => Some(("Afghanistan Time", "Afghanistan Time")), "Asia/Karachi" => Some(("Pakistan Standard Time", "Pakistan Standard Time")), "Asia/Kathmandu" => Some(("Nepal Time", "Nepal Time")), "Asia/Kuala_Lumpur" | "Asia/Kuching" => Some(("Malaysia Time", "Malaysia Time")), "Asia/Magadan" | "Asia/Sakhalin" | "Asia/Srednekolymsk" => Some(("Magadan Standard Time", "Magadan Standard Time")), "Asia/Makassar" => Some(("Central Indonesia Time", "Central Indonesia Time")), "Asia/Manila" => Some(("Philippine Standard Time", "Philippine Standard Time")), "Asia/Omsk" => Some(("Omsk Standard Time", "Omsk Standard Time")), "Asia/Pyongyang" | "Asia/Seoul" => Some(("Korean Standard Time", "Korean Standard Time")), "Asia/Samarkand" | "Asia/Tashkent" => Some(("Uzbekistan Standard Time", "Uzbekistan Standard Time")), "Asia/Singapore" => Some(("Singapore Standard Time", "Singapore Standard Time")), "Asia/Taipei" => Some(("Taiwan Standard Time", "Taiwan Standard Time")), "Asia/Tbilisi" => Some(("Georgia Standard Time", "Georgia Standard Time")), "Asia/Tehran" => Some(("Iran Standard Time", "Iran Standard Time")), "Asia/Thimphu" => Some(("Bhutan Time", "Bhutan Time")), "Asia/Tokyo" => Some(("Japan Standard Time", "Japan Standard Time")), "Asia/Ulaanbaatar" => Some(("Ulaanbaatar Standard Time", "Ulaanbaatar Standard Time")), "Asia/Ust-Nera" | "Asia/Vladivostok" => Some(("Vladivostok Standard Time", "Vladivostok Standard Time")), "Asia/Yangon" => Some(("Myanmar Time", "Myanmar Time")), "Asia/Yekaterinburg" => Some(("Yekaterinburg Standard Time", "Yekaterinburg Standard Time")), "Asia/Yerevan" => Some(("Armenia Standard Time", "Armenia Standard Time")), "Atlantic/Azores" => Some(("Azores Standard Time", "Azores Summer Time")), "Atlantic/Canary" | "Atlantic/Faroe" | "Atlantic/Madeira" | "Europe/Lisbon" => Some(("Western European Standard Time", "Western European Summer Time")), "Atlantic/Cape_Verde" => Some(("Cape Verde Standard Time", "Cape Verde Standard Time")), "Atlantic/South_Georgia" => Some(("South Georgia Time", "South Georgia Time")), "Atlantic/Stanley" => Some(("Falkland Islands Standard Time", "Falkland Islands Standard Time")), "Australia/Adelaide" | "Australia/Broken_Hill" | "Australia/Yancowinna" => Some(("Australian Central Standard Time", "Australian Central Daylight Time")), "Australia/Brisbane" | "Australia/Lindeman" => Some(("Australian Eastern Standard Time", "Australian Eastern Standard Time")), "Australia/Darwin" => Some(("Australian Central Standard Time", "Australian Central Standard Time")), "Australia/Eucla" => Some(("Australian Central Western Standard Time", "Australian Central Western Standard Time")), "Australia/Lord_Howe" => Some(("Lord Howe Standard Time", "Lord Howe Daylight Time")), "Etc/GMT" | "Etc/UCT" | "Etc/UTC" | "Etc/Universal" | "Etc/Zulu" | "GMT" | "UTC" => Some(("Coordinated Universal Time", "Coordinated Universal Time")), "Europe/Astrakhan" | "Europe/Samara" | "Europe/Saratov" | "Europe/Ulyanovsk" => Some(("Samara Standard Time", "Samara Standard Time")), "Europe/Belfast" | "Europe/London" => Some(("Greenwich Mean Time", "British Summer Time")), "Europe/Dublin" => Some(("Greenwich Mean Time", "Irish Standard Time")), "Europe/Guernsey" | "Europe/Isle_of_Man" | "Europe/Jersey" => Some(("Greenwich Mean Time", "GMT+01:00")), "Europe/Kirov" | "Europe/Minsk" | "Europe/Moscow" | "Europe/Simferopol" | "Europe/Volgograd" => Some(("Moscow Standard Time", "Moscow Standard Time")), "Indian/Chagos" => Some(("Indian Ocean Time", "Indian Ocean Time")), "Indian/Christmas" => Some(("Christmas Island Time", "Christmas Island Time")), "Indian/Cocos" => Some(("Cocos Islands Time", "Cocos Islands Time")), "Indian/Kerguelen" => Some(("French Southern & Antarctic Time", "French Southern & Antarctic Time")), "Indian/Mahe" => Some(("Seychelles Time", "Seychelles Time")), "Indian/Maldives" => Some(("Maldives Time", "Maldives Time")), "Indian/Mauritius" => Some(("Mauritius Standard Time", "Mauritius Standard Time")), "Indian/Reunion" => Some(("Réunion Time", "Réunion Time")), "Pacific/Apia" => Some(("Samoa Standard Time", "Samoa Standard Time")), "Pacific/Chatham" => Some(("Chatham Standard Time", "Chatham Daylight Time")), "Pacific/Chuuk" | "Pacific/Yap" => Some(("Chuuk Time", "Chuuk Time")), "Pacific/Easter" => Some(("Easter Island Standard Time", "Easter Island Summer Time")), "Pacific/Efate" => Some(("Vanuatu Standard Time", "Vanuatu Standard Time")), "Pacific/Fakaofo" => Some(("Tokelau Time", "Tokelau Time")), "Pacific/Fiji" => Some(("Fiji Standard Time", "Fiji Standard Time")), "Pacific/Funafuti" => Some(("Tuvalu Time", "Tuvalu Time")), "Pacific/Galapagos" => Some(("Galapagos Time", "Galapagos Time")), "Pacific/Gambier" => Some(("Gambier Time", "Gambier Time")), "Pacific/Guadalcanal" => Some(("Solomon Islands Time", "Solomon Islands Time")), "Pacific/Guam" | "Pacific/Saipan" => Some(("Chamorro Standard Time", "Chamorro Standard Time")), "Pacific/Honolulu" | "Pacific/Johnston" => Some(("Hawaii-Aleutian Standard Time", "Hawaii-Aleutian Standard Time")), "Pacific/Kanton" => Some(("Phoenix Islands Time", "Phoenix Islands Time")), "Pacific/Kiritimati" => Some(("Line Islands Time", "Line Islands Time")), "Pacific/Kosrae" => Some(("Kosrae Time", "Kosrae Time")), "Pacific/Kwajalein" | "Pacific/Majuro" => Some(("Marshall Islands Time", "Marshall Islands Time")), "Pacific/Marquesas" => Some(("Marquesas Time", "Marquesas Time")), "Pacific/Midway" | "Pacific/Pago_Pago" | "Pacific/Samoa" => Some(("American Samoa Standard Time", "American Samoa Standard Time")), "Pacific/Nauru" => Some(("Nauru Time", "Nauru Time")), "Pacific/Niue" => Some(("Niue Time", "Niue Time")), "Pacific/Norfolk" => Some(("Norfolk Island Standard Time", "Norfolk Island Daylight Time")), "Pacific/Noumea" => Some(("New Caledonia Standard Time", "New Caledonia Standard Time")), "Pacific/Palau" => Some(("Palau Time", "Palau Time")), "Pacific/Pitcairn" => Some(("Pitcairn Time", "Pitcairn Time")), "Pacific/Pohnpei" => Some(("Pohnpei Time", "Pohnpei Time")), "Pacific/Port_Moresby" => Some(("Papua New Guinea Time", "Papua New Guinea Time")), "Pacific/Rarotonga" => Some(("Cook Islands Standard Time", "Cook Islands Standard Time")), "Pacific/Tahiti" => Some(("Tahiti Time", "Tahiti Time")), "Pacific/Tarawa" => Some(("Gilbert Islands Time", "Gilbert Islands Time")), "Pacific/Tongatapu" => Some(("Tonga Standard Time", "Tonga Standard Time")), "Pacific/Wake" => Some(("Wake Island Time", "Wake Island Time")), "Pacific/Wallis" => Some(("Wallis & Futuna Time", "Wallis & Futuna Time")), _ => None } }
/// The long name of the process time zone at instant `utc`, whose offset is
/// `offset` seconds: its daylight name when that exceeds the smaller of the
/// year's January and July offsets, its standard name otherwise.
fn smelt_date_zone_long_name(utc: chrono::DateTime<chrono::Utc>, offset: i32, zone_id: &str, offset_at: &impl Fn(i64) -> Option<i32>) -> String { use chrono::Datelike as _; let probe = |month: u32| chrono::NaiveDate::from_ymd_opt(utc.year(), month, 1).and_then(|day| day.and_hms_opt(0, 0, 0)).and_then(|naive| offset_at(naive.and_utc().timestamp_millis())).unwrap_or(offset); let standard = probe(1).min(probe(7)); smelt_date_zone_names(zone_id).map_or_else(|| { let minutes = offset / 60; format!("GMT{}{:02}:{:02}", if minutes < 0 { '-' } else { '+' }, minutes.unsigned_abs() / 60, minutes.unsigned_abs() % 60) }, |(standard_name, daylight_name)| (if offset > standard { daylight_name } else { standard_name }).to_owned()) }
/// The text of local-time string method `style` (`full`, `date`, `time`,
/// `locale`, `locale_date`, `locale_time`) for the finite time value `t`.
fn smelt_date_local_string(t: i64, style: &str) -> String { smelt_date_string_in(t, style, smelt_date_zone_id, smelt_date_local_offset) }
// @smelt:if date_timezone_context
/// Format local date fields in the date's zone, or in the process zone.
fn smelt_date_context_string(t: i64, style: &str, zone: Option<chrono_tz::Tz>) -> String {
    zone.map_or_else(
        || smelt_date_local_string(t, style),
        |zone| smelt_date_string_in(t, style, || zone.name().to_owned(), |t| smelt_date_offset_in(t, &zone)),
    )
}
// @smelt:end
// @smelt:if date_timezone_context
/// Format an erased Date time value with its runtime zone.
fn smelt_date_context_string_value(time: f64, style: &str, zone: Option<chrono_tz::Tz>) -> String {
    smelt_date_epoch_ms(time).map_or_else(|| "Invalid Date".to_owned(), |instant| smelt_date_context_string(instant, style, zone))
}

/// The string fallback when an erased zoned Date has no method override.
fn smelt_erased_zoned_date_to_string(object: &SmeltObject) -> Option<String> {
    let SmeltUnknown::Number(time) = object.get("__smelt_date")? else { return None; };
    let zone = smelt_unknown_date_zone(&SmeltUnknown::Object(object.clone()))?;
    Some(smelt_date_context_string_value(time, "full", Some(zone)))
}

/// Resolve string methods and valueOf at the Date erasure boundary.
fn smelt_zoned_date_method(object: &SmeltObject, name: &str) -> Option<SmeltUnknown> {
    let style = match name {
        "toString" => Some("full"),
        "toDateString" => Some("date"),
        "toTimeString" => Some("time"),
        "toLocaleString" => Some("locale"),
        "toLocaleDateString" => Some("locale_date"),
        "toLocaleTimeString" => Some("locale_time"),
        "valueOf" => None,
        _ => return None,
    };
    if !object.contains_key("__smelt_date") || !object.contains_key("__smelt_timezone") { return None; }
    let date = SmeltUnknown::Object(object.clone());
    Some(SmeltUnknown::Function(::std::rc::Rc::new(move |_| {
        let time = smelt_unknown_date_value(&date);
        let Some(style) = style else { return Ok(SmeltUnknown::Number(time)); };
        let text = smelt_date_context_string_value(time, style, smelt_unknown_date_zone(&date));
        Ok(SmeltUnknown::String(text.into()))
    })))
}
// @smelt:end
/// The common date formatter, parameterized by the time zone's name and offsets.
fn smelt_date_string_in(t: i64, style: &str, zone_id: impl FnOnce() -> String, offset_at: impl Fn(i64) -> Option<i32>) -> String { use chrono::{Datelike as _, Timelike as _}; let Some((utc, years)) = smelt_date_utc(t) else { return "Invalid Date".to_owned(); }; let offset = offset_at(t).unwrap_or(0); let Some(local) = utc.naive_utc().checked_add_signed(chrono::TimeDelta::seconds(i64::from(offset))) else { return "Invalid Date".to_owned(); }; let minutes = offset / 60; let zone = || format!("GMT{}{:02}{:02} ({})", if minutes < 0 { '-' } else { '+' }, minutes.unsigned_abs() / 60, minutes.unsigned_abs() % 60, smelt_date_zone_long_name(utc, offset, &zone_id(), &offset_at)); let year = local.year() + years; let date = format!("{} {}", local.format("%a %b %d"), smelt_date_year_text(year)); let time = local.format("%H:%M:%S").to_string(); let locale_date = format!("{}/{}/{}", local.month(), local.day(), if year > 0 { year } else { 1 - year }); let hour12 = match local.hour() % 12 { 0 => 12, hour => hour }; let locale_time = format!("{hour12}:{:02}:{:02} {}", local.minute(), local.second(), if local.hour() < 12 { "AM" } else { "PM" }); match style { "date" => date, "time" => format!("{time} {}", zone()), "locale" => format!("{locale_date}, {locale_time}"), "locale_date" => locale_date, "locale_time" => locale_time, _ => format!("{date} {time} {}", zone()) } }
// @smelt:item-end
