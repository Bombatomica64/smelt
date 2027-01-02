// `Intl.DateTimeFormat`, and the `toLocale*String` methods of a date, which make one.
//
// A format is a locale with its calendar and digits, a pattern and a time zone.
// The compiler settles what a program writes out. A locale written out needs no
// reader of language tags, and options written out no choice of a pattern: the
// patterns they ask for stand in the program's table, which the compiler cuts from
// the whole one (`crates/smelt-runtime/src/locale.rs`).

// @smelt:item SmeltDateFormat when date_format
/// From CLDR. Copyright (c) 1991-2025 Unicode, Inc. Unicode License V3: <https://www.unicode.org/license.txt>
static SMELT_LOCALE_TEXT: &str =
// @smelt:if !date_format
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/dates.txt"))
// @smelt:end
// @smelt:slot locale_text
;
static SMELT_LOCALES: ::std::sync::LazyLock<SmeltLocaleTable> = ::std::sync::LazyLock::new(|| SmeltLocaleTable::new(SMELT_LOCALE_TEXT));

/// The locale of a format.
#[derive(Clone)]
struct SmeltFormatLocale {
    /// Its name in the table.
    tag: &'static str,
    calendar: &'static str,
    /// The name of its digits.
    numbering: ::std::borrow::Cow<'static, str>,
    /// The letter of the hour the tag asks for.
    clock: Option<char>,
    /// Whether the options of the format name a clock, which then stands before the tag's.
    own_clock: bool,
    /// The name `resolvedOptions()` gives it, with the clock its tag asks for.
    name: ::std::borrow::Cow<'static, str>,
}

/// The calendars, by the name each has after `-u-ca-`, with the start of its keys in the table.
const SMELT_CALENDARS: [(&str, &str); 18] = [
    ("gregory", "gr"), ("buddhist", "bu"), ("chinese", "ch"), ("coptic", "co"), ("dangi", "da"), ("ethiopic", "et"), ("ethioaa", "ea"), ("hebrew", "he"), ("indian", "in"),
    ("islamic", "is"), ("islamic-civil", "ic"), ("islamic-rgsa", "ir"), ("islamic-tbla", "it"), ("islamic-umalqura", "iu"), ("iso8601", "86"), ("japanese", "ja"), ("persian", "pe"), ("roc", "ro"),
];

fn smelt_calendar_code(calendar: &str) -> Option<(&'static str, &'static str)> { SMELT_CALENDARS.into_iter().find(|(name, _)| *name == calendar) }

// @smelt:if date_format_resolved
/// The value of `hourCycle` for a letter of the hour.
fn smelt_clock_name(letter: char) -> &'static str { match letter { 'K' => "h11", 'h' => "h12", 'H' => "h23", _ => "h24" } }
// @smelt:end
/// The letter of the hour for a value of `hourCycle`.
fn smelt_clock_letter(cycle: &str) -> char { match cycle { "h11" => 'K', "h12" => 'h', "h24" => 'k', _ => 'H' } }

impl SmeltFormatLocale {
    fn code(&self) -> &'static str { smelt_calendar_code(self.calendar).map_or("gr", |(_, code)| code) }

    /// The text `key` has for the locale's digits, or else for the plain ones.
    fn of_digits(&self, key: &str) -> &'static str { SMELT_LOCALES.get(self.tag, &format!("{}.{key}", self.numbering)).or_else(|| SMELT_LOCALES.get(self.tag, &format!("latn.{key}"))).unwrap_or_default() }

    /// The name at a place in the list for letters of a pattern.
    fn name_at(&self, key: &str, at: usize) -> &'static str {
        match key {
            "parts" | "week" => SMELT_LOCALES.get(self.tag, key).unwrap_or_default(),
            "minus" => self.of_digits("minus"),
            "gannen" => if self.tag == "ja" || self.tag.starts_with("ja-") { "yes" } else { "" },
            "starts" => SMELT_LOCALES.get("root", "ja.starts").unwrap_or_default(),
            //~ The halves and parts of the day are the same in every calendar.
            _ => SMELT_LOCALES.item(self.tag, &format!("{}.{key}", if key.starts_with(['a', 'B']) { "gr" } else { self.code() }), at),
        }
    }
}

/// How a format writes a date.
struct SmeltDateForm {
    locale: SmeltFormatLocale,
    /// The ten digits.
    digits: &'static str,
    pattern: String,
    /// The numerals the pattern asks for.
    numerals: &'static str,
    /// The names of `dateStyle` and `timeStyle`, as far as the program gave them.
    styles: [&'static str; 2],
    /// The time zone; none is that of the machine.
    zone: Option<SmeltFormatZone>,
// @smelt:if date_format_range
    range: ::std::cell::OnceCell<SmeltRangeChoice>,
    /// The format as the table lists it, if it does.
    listed: Option<usize>,
// @smelt:end
}

/// The time zone of a format, by the name a program reads back.
#[derive(Clone)]
struct SmeltFormatZone { name: ::std::borrow::Cow<'static, str>, clock: SmeltZoneClock }

/// How far a time zone is ahead of UTC.
#[derive(Clone)]
enum SmeltZoneClock {
    /// Always as many seconds.
    Fixed(i32),
// @smelt:if zones
    Zone(::std::rc::Rc<SmeltZone>),
// @smelt:end
}

/// An `Intl.DateTimeFormat`.
#[derive(Clone)]
pub struct SmeltDateFormat { id: usize, form: ::std::rc::Rc<SmeltDateForm> }

impl PartialEq for SmeltDateFormat { fn eq(&self, other: &Self) -> bool { self.id == other.id } }
impl Default for SmeltDateFormat {
    /// What a variable holds before it has a format.
    fn default() -> Self {
        let locale = SmeltFormatLocale { tag: "en-US", calendar: "gregory", numbering: "latn".into(), clock: None, own_clock: false, name: "en-US".into() };
        Self::with(locale, String::new(), "", ["", ""], None/*@if date_format_range*/, None/*@end*/)
    }
}
impl ::std::fmt::Debug for SmeltDateFormat { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.write_str("Intl.DateTimeFormat {}") } }

/// Throw the error V8 has for a wrong locale, option or date.
fn smelt_format_error(class: &str, message: String) -> ! { smelt_panic_raise(SmeltPanic { class: class.to_owned(), message }) }

/// V8 writes a plain space for CLDR's narrow one in the text of a single date, but not in its parts nor in a span.
fn smelt_plain_spaces(text: String) -> String { if text.contains('\u{202f}') { text.replace('\u{202f}', " ") } else { text } }

/// The text the table has for the format it lists under a number, in a locale and calendar: the parts stand between `|`.
//~ Most calendars share their patterns with the one CLDR calls generic, and a time of day is the same in all.
fn smelt_listed_format(table: &SmeltLocaleTable, tag: &str, format: usize, code: &str, clock: Option<char>) -> Option<&'static str> {
    let find = |clock: &str| [code, "ge", "gr"].iter().find_map(|code| table.get(tag, &format!("f{format}.{code}{clock}")));
    clock.and_then(|clock| find(&format!(".{clock}"))).or_else(|| find(""))
}

impl SmeltDateFormat {
    fn with(locale: SmeltFormatLocale, pattern: String, numerals: &'static str, styles: [&'static str; 2], zone: Option<SmeltFormatZone>/*@if date_format_range*/, listed: Option<usize>/*@end*/) -> Self {
        let digits = SMELT_LOCALES.get("root", &format!("{}.digits", locale.numbering)).unwrap_or("0123456789");
        Self { id: smelt_next_object_id(), form: ::std::rc::Rc::new(SmeltDateForm { locale, digits, pattern, numerals, styles, zone, /*@if date_format_range*/range: ::std::cell::OnceCell::new(), listed/*@end*/ }) }
    }

// @smelt:if date_format_listed
    /// The format whose options the table lists under `format`.
    fn listed(format: usize, locale: SmeltFormatLocale, zone: Option<SmeltFormatZone>) -> Self {
        let mut parts = smelt_listed_format(&SMELT_LOCALES, locale.tag, format, locale.code(), locale.clock).unwrap_or_default().split('|');
        let mut part = || parts.next().unwrap_or_default();
        let (pattern, numerals, date, time) = (part(), part(), part(), part());
        Self::with(locale.clone(), locale.written(pattern), numerals, [date, time], zone/*@if date_format_range*/, Some(format)/*@end*/)
    }
// @smelt:end

    /// The milliseconds the format's zone is ahead of UTC at `time`.
    fn offset(&self, time: f64) -> i64 {
        let seconds = match self.form.zone.as_ref().map(|zone| &zone.clock) {
            Some(SmeltZoneClock::Fixed(seconds)) => *seconds,
// @smelt:if zones
            Some(SmeltZoneClock::Zone(zone)) => zone.offset(time as i64),
// @smelt:end
            None => smelt_date_local_offset(time as i64).unwrap_or_default(),
        };
        i64::from(seconds) * 1_000
    }

    /// The name of the format's zone at `time`, for the letters of a pattern.
    fn zone_name(&self, letter: char, count: usize, time: f64) -> String {
// @smelt:if locale_zone
        let form = &self.form;
        let time = time as i64;
        let (name, now) = match form.zone.as_ref() {
            Some(SmeltFormatZone { name, clock: SmeltZoneClock::Fixed(offset) }) => (name.to_string(), SmeltZoneTime { offset: *offset, summer: false, changes: false }),
// @smelt:if zones
            Some(SmeltFormatZone { clock: SmeltZoneClock::Zone(zone), .. }) => (zone.name.clone(), zone.time(time)),
// @smelt:end
            None => smelt_zone_named(&smelt_date_zone_id()).map_or_else(|| (String::new(), SmeltZoneTime { offset: smelt_date_local_offset(time).unwrap_or_default(), summer: false, changes: false }), |zone| (zone.name.clone(), zone.time(time))),
        };
        let at = |zone: &str, local: i64| { let held = smelt_zone_named(zone)?.wall(local); Some((held.offset, held.summer)) };
        return SmeltZoneNames { table: &SMELT_ZONE_NAMES, tag: form.locale.tag, zone: &name, digits: form.digits }.name(letter, count, time, now, &at);
// @smelt:else
//=         String::new()
// @smelt:end
    }

    /// Gives `style` the means to write a date.
    fn styled<T>(&self, style: impl FnOnce(SmeltDateStyle<'_>) -> T) -> T {
        let form = &self.form;
        style(SmeltDateStyle { pattern: &form.pattern, calendar: form.locale.calendar, digits: form.digits, names: &|key, at| form.locale.name_at(key, at), numerals: form.numerals })
    }

    /// The pieces of the text for `time`, each with its type.
    fn pieces(&self, time: f64, each: &mut dyn FnMut(&'static str, &str)) {
        if !(time.abs() <= 8.64e15) { smelt_format_error("RangeError", "Invalid time value".to_owned()); }
        let time = time.trunc();
        self.styled(|style| style.pieces(time, self.offset(time), &|letter, count| self.zone_name(letter, count, time), each));
    }

    /// What tells two formats apart.
    pub const fn id(&self) -> usize { self.id }

    /// `format(time)`.
    pub fn format(&self, time: f64) -> String {
        let mut text = String::new();
        self.pieces(time, &mut |_, piece| text.push_str(piece));
        smelt_plain_spaces(text)
    }

    /// `toLocaleString()` and its like: a date that is none has a text of its own.
    pub fn date_text(&self, time: f64) -> String { if time.is_nan() { "Invalid Date".to_owned() } else { self.format(time) } }

// @smelt:if date_format_parts
    /// `formatToParts(time)`: the type and the text of each part.
    pub fn parts(&self, time: f64) -> Vec<[String; 2]> {
        let mut parts = Vec::new();
        self.pieces(time, &mut |kind, text| smelt_add_part(&mut parts, [kind], text));
        parts.into_iter().map(|([kind], text)| [kind.to_owned(), text]).collect()
    }
// @smelt:end

// @smelt:if date_format_range
    fn range_pieces(&self, ends: [f64; 2]) -> Vec<SmeltRangePiece> {
        if ends.iter().any(|end| !(end.abs() <= 8.64e15)) { smelt_format_error("RangeError", "Invalid time value".to_owned()); }
        let [first, last] = ends.map(f64::trunc);
        let form = &self.form;
        let choice = form.range.get_or_init(|| form.range_choice());
        let range = SmeltDateRange { patterns: ::std::array::from_fn(|at| &*choice.patterns[at]), each: &choice.each, between: &choice.between, within_day: choice.within_day.as_ref().map(|parts| ::std::array::from_fn(|at| &*parts[at])) };
        self.styled(|style| style.range(&range, [(first, self.offset(first)), (last, self.offset(last))], [&|letter, count| self.zone_name(letter, count, first), &|letter, count| self.zone_name(letter, count, last)]))
    }

    /// `formatRange(first, last)`.
    pub fn range(&self, first: f64, last: f64) -> String {
        let pieces = self.range_pieces([first, last]);
        let single = pieces.iter().all(|piece| piece.of == "shared");
        let text: String = pieces.into_iter().map(|piece| piece.text).collect();
        if single { smelt_plain_spaces(text) } else { text }
    }

// @smelt:if date_format_parts
    /// `formatRangeToParts(first, last)`: the type, the text and the source of each part.
    pub fn range_parts(&self, first: f64, last: f64) -> Vec<[String; 3]> {
        let mut parts = Vec::new();
        for piece in self.range_pieces([first, last]) { smelt_add_part(&mut parts, [piece.kind, piece.of], &piece.text); }
        parts.into_iter().map(|([kind, of], text)| [kind.to_owned(), text, of.to_owned()]).collect()
    }
// @smelt:end
// @smelt:end

// @smelt:if date_format_resolved
    /// The name of the time zone, as `resolvedOptions()` has it.
    pub fn time_zone(&self) -> String {
        self.form.zone.as_ref().map_or_else(|| smelt_shown_zone(&smelt_date_zone_id()), |zone| zone.name.to_string())
    }

    /// The value `resolvedOptions()` has for a property, if it has it.
    pub fn resolved(&self, property: &str) -> Option<String> {
        let form = &self.form;
        let style = |at: usize| Some(form.styles[at]).filter(|style| !style.is_empty()).map(str::to_owned);
        let field = |letters: &str| smelt_pattern_runs(&form.pattern).into_iter().find_map(|run| match run { SmeltPatternRun::Field(letter, count) if letters.contains(letter) => Some((letter, count)), _ => None });
        let letters = match property {
            "locale" => {
                let name = form.locale.name.to_string();
                //~ The tag's clock is not part of the name where the options name one and the hours are not written by the tag's.
                let other = form.locale.clock.filter(|clock| form.locale.own_clock && field("KhHk").is_none_or(|(letter, _)| letter != *clock));
                let Some(clock) = other else { return Some(name) };
                return Some(name.replace(&format!("-hc-{}", smelt_clock_name(clock)), "").trim_end_matches("-u").to_owned());
            }
            "calendar" => return Some(form.locale.calendar.to_owned()),
            "numberingSystem" => return Some(form.locale.numbering.to_string()),
            "timeZone" => return Some(self.time_zone()),
            "dateStyle" => return style(0),
            "timeStyle" => return style(1),
            "hourCycle" => return field("KhHk").map(|(letter, _)| smelt_clock_name(letter).to_owned()),
            //~ A format by styles does not say which fields it shows.
            _ if style(0).or_else(|| style(1)).is_some() => return None,
            "fractionalSecondDigits" => return Some(form.pattern.matches('S').count().min(3)).filter(|count| *count > 0).map(|count| count.to_string()),
            //~ V8 looks for the letters anywhere in the pattern, its words included, in this order.
            "weekday" => "EEEEE narrow EEEE long EEE short ccccc narrow cccc long ccc short",
            "era" => "GGGGG narrow GGGG long GGG short",
            "year" => "yy 2-digit y numeric",
            "month" => "MMMMM narrow MMMM long MMM short MM 2-digit M numeric LLLLL narrow LLLL long LLL short LL 2-digit L numeric",
            "day" => "dd 2-digit d numeric",
            "dayPeriod" => "BBBBB narrow bbbbb narrow BBBB long bbbb long B short b short",
            "hour" => "HH 2-digit H numeric hh 2-digit h numeric kk 2-digit k numeric KK 2-digit K numeric",
            "minute" => "mm 2-digit m numeric",
            "second" => "ss 2-digit s numeric",
            _ => "zzzz long z short OOOO longOffset O shortOffset vvvv longGeneric v shortGeneric",
        };
        let mut words = letters.split(' ');
        while let (Some(letters), Some(value)) = (words.next(), words.next()) { if form.pattern.contains(letters) { return Some(value.to_owned()); } }
        None
    }
// @smelt:end
}

impl SmeltFormatLocale {
    /// A pattern of the table with the locale's own decimal sign, and with the clock its tag asks for where its options name none.
    fn written(&self, pattern: &str) -> String {
        let pattern = if pattern.contains('\u{2396}') { pattern.replace('\u{2396}', self.of_digits("decimal")) } else { pattern.to_owned() };
        self.clock.filter(|_| !self.own_clock).map_or_else(|| pattern.clone(), |clock| smelt_pattern_with_clock(&pattern, clock))
    }
}
// @smelt:item-end

// @smelt:item smelt_add_part when date_format_parts
/// Adds a part to the parts of a text. A part has one text, so two texts of the pattern beside each other are one.
fn smelt_add_part<const KINDS: usize>(parts: &mut Vec<([&'static str; KINDS], String)>, kinds: [&'static str; KINDS], text: &str) {
    if text.is_empty() { return; }
    match parts.last_mut() { Some((last, before)) if *last == kinds && kinds[0] == "literal" => before.push_str(text), _ => parts.push((kinds, text.to_owned())) }
}
// @smelt:item-end

// @smelt:item impl_SmeltDateForm_range_choice when date_format_range
impl SmeltDateForm {
    /// How the format writes a span of time.
    fn range_choice(&self) -> SmeltRangeChoice {
        let locale = &self.locale;
// @smelt:if date_format_listed
        if let Some(parts) = self.listed.and_then(|format| smelt_listed_format(&SMELT_LOCALES, locale.tag, format, locale.code(), locale.clock)) {
            let mut parts = parts.split('|').skip(4);
            let between = parts.next().unwrap_or_default().to_owned();
            let mut patterns = parts.map(|part| locale.written(part));
            let mut pattern = || patterns.next().unwrap_or_default();
            let (each, own, within_day): (_, _, [String; 3]) = (pattern(), ::std::array::from_fn(|_| pattern()), ::std::array::from_fn(|_| pattern()));
            return SmeltRangeChoice { patterns: own, each, between, within_day: Some(within_day).filter(|[day, ..]| !day.is_empty()) };
        }
// @smelt:end
// @smelt:if date_format_choice
        return smelt_date_range(&SMELT_LOCALES, locale.tag, locale.code(), SmeltDatePatterns::new(&SMELT_LOCALES, locale.tag, locale.code(), locale.of_digits("decimal")), &self.pattern);
// @smelt:else
//=         unreachable!("every format of this program is listed")
// @smelt:end
    }
}
// @smelt:item-end

// @smelt:item smelt_kept_format when date_format_kept
/// How many formats a program keeps for `toLocaleString()` and its like, which name theirs again for every date.
const SMELT_KEPT_FORMATS: usize = 64;

/// The format of `key`, made once.
fn smelt_kept_format(key: String, make: impl FnOnce() -> SmeltDateFormat) -> SmeltDateFormat {
    thread_local! { static KEPT: ::std::cell::RefCell<::std::collections::HashMap<String, SmeltDateFormat>> = ::std::cell::RefCell::default(); }
    if let Some(format) = KEPT.with_borrow(|kept| kept.get(&key).cloned()) { return format; }
    let format = make();
    KEPT.with_borrow_mut(|kept| { if kept.len() >= SMELT_KEPT_FORMATS { kept.clear(); } kept.insert(key, format.clone()); });
    format
}
// @smelt:item-end

// @smelt:item SMELT_ZONE_NAMES when zone_names
/// From CLDR. Copyright (c) 1991-2025 Unicode, Inc. Unicode License V3: <https://www.unicode.org/license.txt>
static SMELT_ZONE_TEXT: &str =
// @smelt:if !zone_names
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/zones.txt"))
// @smelt:end
// @smelt:slot zone_text
;
static SMELT_ZONE_NAMES: ::std::sync::LazyLock<SmeltLocaleTable> = ::std::sync::LazyLock::new(|| SmeltLocaleTable::new(SMELT_ZONE_TEXT));
// @smelt:item-end

// @smelt:item smelt_shown_zone when zone_shown
/// The name by which `resolvedOptions()` knows the zone `name`: ICU's for it, and `UTC` for that time by any name.
fn smelt_shown_zone(name: &str) -> String {
    match SMELT_ZONE_NAMES.get("root", &format!("alias.{name}")).unwrap_or(name) { "Etc/UTC" | "Etc/GMT" => "UTC".to_owned(), name => name.to_owned() }
}
// @smelt:item-end

// @smelt:item smelt_zone_distance when zone_asked
impl SmeltFormatZone {
    /// The zone a program names, by its name in the tz database or by its distance from UTC.
    fn asked(asked: &str) -> Self {
        if let Some(seconds) = smelt_zone_distance(asked) { return Self::fixed(seconds); }
        let zone = if matches!(asked, "Factory" | "Etc/Unknown") { None } else { smelt_zone_named(asked) };
        let Some(zone) = zone else { smelt_format_error("RangeError", format!("Invalid time zone specified: {asked}")) };
        Self { name: smelt_shown_zone(&zone.name).into(), clock: SmeltZoneClock::Zone(zone) }
    }

    /// The zone that is always as far ahead of UTC.
    fn fixed(seconds: i32) -> Self {
        let minutes = seconds.abs() / 60;
        Self { name: format!("{}{:02}:{:02}", if seconds < 0 { '-' } else { '+' }, minutes / 60, minutes % 60).into(), clock: SmeltZoneClock::Fixed(seconds) }
    }
}

/// The seconds of `+01`, `+0130` and `+01:30`.
fn smelt_zone_distance(text: &str) -> Option<i32> {
    let (sign, rest) = if let Some(rest) = text.strip_prefix('+') { (1, rest) } else { (-1, text.strip_prefix(['-', '\u{2212}'])?) };
    let (hours, minutes) = match rest.len() { 2 => (rest, "00"), 4 => rest.split_at_checked(2)?, 5 => rest.split_once(':')?, _ => return None };
    let number = |text: &str, limit: i32| -> Option<i32> { if text.len() == 2 && text.bytes().all(|byte| byte.is_ascii_digit()) { text.parse().ok().filter(|number| *number < limit) } else { None } };
    Some(sign * (number(hours, 24)? * 3_600 + number(minutes, 60)? * 60))
}
// @smelt:item-end

// @smelt:item impl_SmeltFormatZone_written when written_zones
impl SmeltFormatZone {
    /// A zone that the program writes out: the name a program reads back, and the one its changes stand under.
    fn written(name: &'static str, zone: &str) -> Self { Self { name: name.into(), clock: smelt_zone_named(zone).map_or(SmeltZoneClock::Fixed(0), SmeltZoneClock::Zone) } }
}
// @smelt:item-end

// @smelt:item impl_SmeltDateFormat_date_text_in when date_format & date_timezone_context
impl SmeltDateFormat {
    /// The text of a date that has a time zone of its own, for a format that names none.
    fn date_text_in(&self, time: f64, zone: Option<::std::rc::Rc<SmeltZone>>) -> String {
        let form = &self.form;
        let (None, Some(zone)) = (&form.zone, zone) else { return self.date_text(time) };
        let zone = SmeltFormatZone { name: zone.name.clone().into(), clock: SmeltZoneClock::Zone(zone) };
        Self::with(form.locale.clone(), form.pattern.clone(), form.numerals, form.styles, Some(zone)/*@if date_format_range*/, form.listed/*@end*/).date_text(time)
    }
}
// @smelt:item-end
