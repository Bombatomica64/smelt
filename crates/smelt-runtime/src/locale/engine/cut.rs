//! What the compiler asks the engine; see [`crate::locale`].

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::*;

/// A locale and what follows from it, for a format whose tags the program writes out.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct KnownLocale {
    /// Its name in the table.
    pub tag: &'static str,
    /// Its calendar, or the one the options name.
    pub calendar: &'static str,
    /// The name of its digits.
    pub numbering: String,
    /// The letter of the hour the tag asks for.
    pub clock: Option<char>,
    /// Whether the options name a clock.
    pub own_clock: bool,
    /// The name `resolvedOptions()` gives it.
    pub name: String,
}

/// The locale for the tags of a format and for its options `calendar` and `numberingSystem`.
/// `own_clock` says that its options name the clock.
///
/// `None` when the program throws for one of them.
#[must_use]
pub fn known_locale(
    tags: &[String],
    calendar: Option<&str>,
    numbering: Option<&str>,
    own_clock: bool,
) -> Option<KnownLocale> {
    let right = tags
        .iter()
        .all(|tag| smelt_canonical_locale(&SMELT_LOCALES, tag).is_ok())
        && calendar
            .iter()
            .chain(&numbering)
            .all(|value| smelt_extension_value(value));
    right.then(|| {
        let locale = smelt_format_locale(tags, calendar, numbering, own_clock);
        KnownLocale {
            tag: locale.tag,
            calendar: locale.calendar,
            numbering: locale.numbering.into_owned(),
            clock: locale.clock,
            own_clock,
            name: locale.name.into_owned(),
        }
    })
}

/// A value the program writes for an option.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum OptionValue {
    /// A text.
    Text(String),
    /// A number.
    Number(f64),
    /// A truth value.
    Bool(bool),
}

/// The half of a date that a method is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DateHalf {
    /// The day.
    Date,
    /// The time of the day.
    Time,
    /// Both.
    Both,
}

impl DateHalf {
    const fn half(self) -> SmeltDateHalf {
        match self {
            Self::Date => SmeltDateHalf::Date,
            Self::Time => SmeltDateHalf::Time,
            Self::Both => SmeltDateHalf::Both,
        }
    }
}

/// The options of a format that the program writes out.
#[derive(Clone, Debug, PartialEq)]
pub struct KnownOptions {
    values: Vec<(String, OptionValue)>,
    required: DateHalf,
    defaults: DateHalf,
}

impl KnownOptions {
    /// The options `values` of a call that shows `defaults` when they name no field of
    /// `required`. Calendar, digits and time zone are not among them.
    ///
    /// `None` when the program throws for them.
    #[must_use]
    pub fn new(
        mut values: Vec<(String, OptionValue)>,
        required: DateHalf,
        defaults: DateHalf,
    ) -> Option<Self> {
        values.sort_by(|(one, _), (other, _)| one.cmp(other));
        let known = Self {
            values,
            required,
            defaults,
        };
        let digits = known
            .values
            .iter()
            .filter(|(name, _)| name == "fractionalSecondDigits")
            .all(|(_, value)| matches!(value, OptionValue::Number(digits) if (1.0..=3.0).contains(digits)));
        (digits && known.engine().mistake("", required.half()).is_none()).then_some(known)
    }

    /// Whether the options name the clock.
    #[must_use]
    pub fn own_clock(&self) -> bool {
        let options = self.engine();
        options.hour12.is_some() || options.hour_cycle.is_some()
    }

    /// The letters of the time zone names that these options show.
    #[must_use]
    pub fn zone_letters(&self) -> Option<(char, usize)> {
        let options = self.engine();
        match options.time_zone_name {
            Some("long") => Some(('z', 4)),
            Some("shortOffset") => Some(('O', 1)),
            Some("longOffset") => Some(('O', 4)),
            Some("shortGeneric") => Some(('v', 1)),
            Some("longGeneric") => Some(('v', 4)),
            Some(_) => Some(('z', 1)),
            None => match options.time_style {
                Some("full") => Some(('z', 4)),
                Some("long") => Some(('z', 1)),
                _ => None,
            },
        }
    }

    fn engine(&self) -> SmeltDateOptions<'_> {
        let text = |name: &str| {
            self.values.iter().find_map(|(own, value)| match value {
                OptionValue::Text(text) if own == name => Some(text.as_str()),
                _ => None,
            })
        };
        SmeltDateOptions {
            hour12: self.values.iter().find_map(|(own, value)| match value {
                OptionValue::Bool(value) if own == "hour12" => Some(*value),
                _ => None,
            }),
            hour_cycle: text("hourCycle"),
            weekday: text("weekday"),
            era: text("era"),
            year: text("year"),
            month: text("month"),
            day: text("day"),
            day_period: text("dayPeriod"),
            hour: text("hour"),
            minute: text("minute"),
            second: text("second"),
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "checked to be from 1 to 3"
            )]
            fractional_second_digits: self.values.iter().find_map(|(own, value)| match value {
                OptionValue::Number(digits) if own == "fractionalSecondDigits" => {
                    Some(*digits as usize)
                }
                _ => None,
            }),
            time_zone_name: text("timeZoneName"),
            date_style: text("dateStyle"),
            time_style: text("timeStyle"),
            locale_matcher: text("localeMatcher"),
            format_matcher: text("formatMatcher"),
        }
        .with_defaults(self.required.half(), self.defaults.half())
    }

    /// What the table has for these options in a locale and a calendar: the parts that
    /// `SmeltDateFormat::listed` and `SmeltDateForm::range_choice` read.
    fn entry(
        &self,
        tag: &str,
        code: &str,
        patterns: &SmeltDatePatterns,
        clock: Option<char>,
        range: bool,
    ) -> String {
        let options = self.engine();
        let letter = options.clock(&SMELT_LOCALES, tag, clock);
        let (pattern, numerals) =
            options.pattern(&SMELT_LOCALES, tag, code, patterns, clock, letter);
        let mut parts = vec![
            pattern,
            numerals.to_owned(),
            options.date_style.unwrap_or_default().to_owned(),
            options.time_style.unwrap_or_default().to_owned(),
        ];
        if range {
            let choice = smelt_date_range(&SMELT_LOCALES, tag, code, patterns.clone(), &parts[0]);
            parts.extend([choice.between, choice.each]);
            parts.extend(choice.patterns);
            parts.extend(choice.within_day.into_iter().flatten());
        }
        parts.join("|").trim_end_matches('|').to_owned()
    }
}

/// Stands in a listed pattern for the sign of the locale's digits.
const DECIMAL_SIGN: &str = "\u{2396}";

/// The time zone for the name of one that the program writes out.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum KnownZone {
    /// Always as many seconds ahead of UTC, by the name `resolvedOptions()` gives it.
    Fixed {
        /// The name.
        name: String,
        /// The seconds.
        seconds: i32,
    },
    /// A zone whose clocks change.
    Changing {
        /// The name `resolvedOptions()` gives it.
        name: String,
        /// Its name in the tz database.
        zone: String,
        /// Its changes, as the program reads them.
        changes: String,
    },
}

/// The time zone called `asked`, or `None` when the program throws for it.
#[must_use]
pub fn known_zone(asked: &str) -> Option<KnownZone> {
    if let Some(seconds) = smelt_zone_distance(asked) {
        let name = SmeltFormatZone::fixed(seconds).name.into_owned();
        return Some(KnownZone::Fixed { name, seconds });
    }
    if matches!(asked, "Factory" | "Etc/Unknown") {
        return None;
    }
    let zone = smelt_zone_named(asked)?;
    let name = smelt_shown_zone(&zone.name);
    let canonical = SMELT_ZONE_NAMES.get("root", &format!("alias.{}", zone.name));
    Some(if canonical.unwrap_or(&zone.name) == "Etc/UTC" {
        KnownZone::Fixed { name, seconds: 0 }
    } else {
        KnownZone::Changing {
            name,
            zone: zone.name.clone(),
            changes: zone.text(),
        }
    })
}

/// Which of some things a program needs.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Reach<T: Ord> {
    /// All, since it finds out which where it runs.
    All,
    /// These.
    Only(BTreeSet<T>),
}

impl<T: Ord> Default for Reach<T> {
    fn default() -> Self {
        Self::Only(BTreeSet::new())
    }
}

impl<T: Ord> Reach<T> {
    /// Adds one thing.
    pub fn add(&mut self, one: T) {
        if let Self::Only(some) = self {
            some.insert(one);
        }
    }

    fn has(&self, one: &T) -> bool {
        match self {
            Self::All => true,
            Self::Only(some) => some.contains(one),
        }
    }
}

/// What the formats of a program need of the tables.
#[derive(Clone, Debug, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a question of its own about the program"
)]
pub struct Needs {
    /// The locales, by their names in the table.
    pub locales: Reach<String>,
    /// The calendars, by their names.
    pub calendars: Reach<String>,
    /// The digits, by their names.
    pub numberings: Reach<String>,
    /// The options that the program writes out; the table lists them by their place here.
    pub formats: Vec<KnownOptions>,
    /// The clocks that the tags ask for, by the letter of the hour.
    pub clocks: Reach<char>,
    /// Whether the program reads the tag of a locale.
    pub reads_tags: bool,
    /// Whether the program has a format at all: one that only asks which locales there are has none.
    pub writes: bool,
    /// Whether the program chooses a pattern.
    pub chooses: bool,
    /// Whether the program writes spans of time.
    pub ranges: bool,
    /// The letters that name a time zone, with their number: `z` is the short name.
    pub zone_letters: BTreeSet<(char, usize)>,
    /// The time zones to name, by their names in the tz database.
    pub zones: Reach<String>,
    /// Whether the program asks for the name of a zone that it does not write out.
    pub shows_zones: bool,
}

impl Needs {
    fn codes(&self) -> Vec<&'static str> {
        SMELT_CALENDARS
            .iter()
            .filter(|(name, _)| self.calendars.has(&(*name).to_owned()))
            .map(|(_, code)| *code)
            .collect()
    }
}

/// The table of dates that a program with `needs` has.
#[must_use]
pub fn date_table(needs: &Needs) -> String {
    let codes = needs.codes();
    let mut keys = BTreeSet::new();
    let mut root_keys = BTreeSet::new();
    let numbering = |key: &str| {
        key.split_once('.')
            .is_some_and(|(name, _)| needs.numberings.has(&name.to_owned()))
    };
    let mut listed = Listed::default();
    if needs.reads_tags {
        root_keys.extend(known_keys(|key| {
            key.starts_with("type.ca.")
                || key.starts_with("type.nu.")
                || !needs.writes && key.starts_with("type.")
        }));
        if needs.writes {
            keys.extend(["calendar", "digits"].map(str::to_owned));
        }
    }
    if needs.writes {
        root_keys.extend(known_keys(|key| key.ends_with(".digits") && numbering(key)));
        keys.extend(known_keys(|key| {
            key.ends_with(".minus") && (numbering(key) || key == "latn.minus")
        }));
        listed.add(needs, &codes);
        keys.extend(listed.names.iter().cloned());
        let fraction = needs.chooses
            || listed
                .values
                .values()
                .any(|text| text.contains(DECIMAL_SIGN));
        if fraction {
            keys.extend(known_keys(|key| {
                key.ends_with(".decimal") && (numbering(key) || key == "latn.decimal")
            }));
        }
    }
    if needs.chooses {
        keys.extend(["clock", "time.own", "week", "parts", "gr.at", "gr.glue"].map(str::to_owned));
        keys.extend(known_keys(|key| {
            key.starts_with("field.") || key.starts_with("gr.a") || key.starts_with("gr.B")
        }));
        keys.extend(known_keys(|key| {
            key.split_once('.').is_some_and(|(code, name)| {
                codes.contains(&code) && (needs.ranges || name != "interval")
            })
        }));
    }
    if codes.contains(&"ja") {
        root_keys.insert("ja.starts".to_owned());
    }
    cut(
        &SMELT_LOCALES,
        &needs.locales,
        keys,
        root_keys,
        &listed.values,
        whole_text,
    )
}

/// The keys of the table of dates that `wanted` says yes to.
fn known_keys(wanted: impl Fn(&str) -> bool) -> impl Iterator<Item = String> {
    let keys: Vec<_> = SMELT_LOCALES
        .keys
        .iter()
        .filter(|key| wanted(key))
        .map(|key| (*key).to_owned())
        .collect();
    keys.into_iter()
}

/// The entries of the options that a program writes out.
#[derive(Default)]
struct Listed {
    /// By the locale and the key.
    values: BTreeMap<(String, String), String>,
    /// The lists of names their patterns read.
    names: BTreeSet<String>,
}

impl Listed {
    /// Adds the patterns of every format in each locale and calendar that the program may come to.
    ///
    /// Only what differs from what the reader would find otherwise is added.
    fn add(&mut self, needs: &Needs, codes: &[&str]) {
        let Reach::Only(tags) = &needs.locales else {
            self.add_everywhere(needs, codes);
            return;
        };
        for tag in tags {
            for code in codes {
                self.add_calendar(&[tag], code, needs);
            }
        }
    }

    fn add_everywhere(&mut self, needs: &Needs, codes: &[&str]) {
        // A locale without an entry that counts here has the patterns of its parent.
        let counts: Vec<bool> = SMELT_LOCALES
            .keys
            .iter()
            .map(|key| {
                let (code, _) = key.split_once('.').unwrap_or((key, ""));
                matches!(code, "ge" | "gr" | "field" | "clock" | "time") || codes.contains(&code)
            })
            .collect();
        let mut tags: Vec<_> = SMELT_LOCALES
            .locales
            .iter()
            .map(|(tag, _)| line_of_parents(tag))
            .collect();
        tags.sort_by_key(Vec::len);
        for line in tags {
            let tag = line.first().copied().unwrap_or_default();
            let own = own_entries(&SMELT_LOCALES, tag)
                .into_iter()
                .any(|(key, _)| counts.get(key).copied().unwrap_or_default());
            if own || tag == "root" || tag.ends_with("-JP") {
                for code in codes {
                    self.add_calendar(&line, code, needs);
                }
            }
        }
    }

    /// Adds the entries of a calendar for the first locale of `line`, whose parents follow it, and those for each clock its tag may ask for.
    fn add_calendar(&mut self, line: &[&str], code: &str, needs: &Needs) {
        let tag = line.first().copied().unwrap_or_default();
        let patterns = SmeltDatePatterns::new(&SMELT_LOCALES, tag, code, DECIMAL_SIGN);
        for (at, format) in needs.formats.iter().enumerate() {
            self.add_clocks(line, at, code, format, &patterns, needs);
        }
    }

    fn add_clocks(
        &mut self,
        line: &[&str],
        at: usize,
        code: &str,
        format: &KnownOptions,
        patterns: &SmeltDatePatterns,
        needs: &Needs,
    ) {
        let clocks = ['h', 'H', 'K', 'k']
            .into_iter()
            .filter(|clock| needs.clocks.has(clock));
        for clock in std::iter::once(None).chain(clocks.map(Some)) {
            let tag = line.first().copied().unwrap_or_default();
            let wanted = format.entry(tag, code, patterns, clock, needs.ranges);
            self.names.extend(pattern_names(&wanted, code));
            let found = self.find(line, at, code, clock);
            let written = clock.filter(|_| !format.own_clock());
            if found.is_none_or(|found| with_clock(found, written) != wanted) {
                let clock = clock.map_or_else(String::new, |clock| format!(".{clock}"));
                self.values
                    .insert((tag.to_owned(), format!("f{at}.{code}{clock}")), wanted);
            }
        }
    }

    /// What `smelt_listed_format` finds.
    fn find(&self, line: &[&str], at: usize, code: &str, clock: Option<char>) -> Option<&str> {
        let get = |clock: &str| {
            [code, "ge", "gr"].iter().find_map(|code| {
                let key = format!("f{at}.{code}{clock}");
                line.iter()
                    .find_map(|tag| self.values.get(&((*tag).to_owned(), key.clone())))
            })
        };
        clock
            .and_then(|clock| get(&format!(".{clock}")))
            .or_else(|| get(""))
            .map(String::as_str)
    }
}

/// The parts of an entry with their patterns as the reader writes them for `clock`.
fn with_clock(entry: &str, clock: Option<char>) -> String {
    let Some(clock) = clock else {
        return entry.to_owned();
    };
    let parts: Vec<_> = entry
        .split('|')
        .enumerate()
        .map(|(at, part)| {
            if matches!(at, 1..=4) {
                part.to_owned()
            } else {
                smelt_pattern_with_clock(part, clock)
            }
        })
        .collect();
    parts.join("|")
}

/// The keys of the lists of names that `SmeltDateStyle` reads for the patterns of an entry.
fn pattern_names(entry: &str, code: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for (at, pattern) in entry.split('|').enumerate() {
        if matches!(at, 1..=4) {
            continue;
        }
        for run in smelt_pattern_runs(pattern) {
            let SmeltPatternRun::Field(letter, count) = run else {
                continue;
            };
            let letters = |letter: char, count: usize| letter.to_string().repeat(count);
            let of = |code: &str, letters: &str| format!("{code}.{letters}");
            match letter {
                'G' => names.extend([of(
                    code,
                    &if count < 4 {
                        "G".to_owned()
                    } else {
                        letters('G', count)
                    },
                )]),
                'U' => names.extend([of(code, "U")]),
                'M' | 'L' => {
                    let own = if count < 3 {
                        "M".to_owned()
                    } else {
                        letters(letter, count)
                    };
                    names.extend([of(code, &own), of(code, &format!("leap{own}"))]);
                }
                'E' | 'e' => names.extend([of(code, &letters('E', count.max(3)))]),
                'c' => names.extend([of(code, &letters('c', count.max(3)))]),
                'Y' => names.extend(["week".to_owned()]),
                'a' | 'B' => {
                    let half = if count < 4 {
                        "a".to_owned()
                    } else {
                        letters('a', count)
                    };
                    names.extend([of("gr", &half)]);
                    if letter == 'B' {
                        names.extend([
                            of("gr", &half.replace('a', "B")),
                            "gr.B".to_owned(),
                            "gr.BBBB".to_owned(),
                            "parts".to_owned(),
                        ]);
                    }
                }
                _ => {}
            }
        }
    }
    names
}

/// A locale and those it inherits from.
fn line_of_parents(tag: &str) -> Vec<&'static str> {
    parents(&SMELT_LOCALES, tag)
}

fn parents(table: &SmeltLocaleTable, tag: &str) -> Vec<&'static str> {
    let mut line = Vec::new();
    let mut next = table.line(tag);
    while let Some((tag, text)) = next {
        line.push(tag);
        next = table.line(text.split(' ').next().unwrap_or_default());
    }
    line
}

/// The entries a locale has of its own: the number of the key, and its text or the key it sends to.
fn own_entries(table: &SmeltLocaleTable, tag: &str) -> Vec<(usize, Result<&'static str, usize>)> {
    let Some((_, own)) = table.line(tag).and_then(|(_, line)| line.split_once(' ')) else {
        return Vec::new();
    };
    let mut next = 0;
    own.split(' ')
        .map(|entry| {
            let (key, value) = entry
                .split_once(':')
                .map_or((next, entry), |(key, value)| (smelt_base36(key), value));
            next = key + 1;
            let value = value.strip_prefix('@').map_or_else(
                || {
                    Ok(table
                        .strings
                        .get(smelt_base36(value))
                        .copied()
                        .unwrap_or_default())
                },
                |alias| Err(smelt_base36(alias)),
            );
            (key, value)
        })
        .collect()
}

/// A text of a table, or the key where it stands.
type Entry = Result<String, String>;

/// The part of `table` with the locales `tags` and the keys `keys`, with those of `root_keys` for `root`, and the entries `more`.
///
/// `text_of` is all that the reader of the table finds for a key in a locale.
fn cut(
    table: &SmeltLocaleTable,
    tags: &Reach<String>,
    mut keys: BTreeSet<String>,
    root_keys: BTreeSet<String>,
    more: &BTreeMap<(String, String), String>,
    text_of: fn(&SmeltLocaleTable, &str, &str) -> Option<String>,
) -> String {
    let mut lines: BTreeMap<String, (String, BTreeMap<String, Entry>)> = BTreeMap::new();
    match tags {
        Reach::All => {
            keys.extend(root_keys);
            // A key that only sends to another one brings that one.
            loop {
                let sent: Vec<String> = own_entries(table, "root")
                    .into_iter()
                    .chain(
                        table
                            .locales
                            .iter()
                            .flat_map(|(tag, _)| own_entries(table, tag)),
                    )
                    .filter_map(|(key, value)| {
                        Some((table.keys.get(key)?, table.keys.get(value.err()?)?))
                    })
                    .filter(|(key, to)| keys.contains(**key) && !keys.contains(**to))
                    .map(|(_, to)| (*to).to_owned())
                    .collect();
                if sent.is_empty() {
                    break;
                }
                keys.extend(sent);
            }
            for (tag, line) in &table.locales {
                let own = own_entries(table, tag)
                    .into_iter()
                    .filter_map(|(key, value)| {
                        let key = table.keys.get(key).filter(|key| keys.contains(**key))?;
                        Some((
                            (*key).to_owned(),
                            match value {
                                Ok(text) => Ok(text.to_owned()),
                                Err(to) => Err((*table.keys.get(to)?).to_owned()),
                            },
                        ))
                    })
                    .collect();
                lines.insert(
                    (*tag).to_owned(),
                    (line.split(' ').next().unwrap_or_default().to_owned(), own),
                );
            }
        }
        Reach::Only(tags) => {
            // Each locale has all it needs in its own line.
            for tag in tags {
                let own = keys
                    .iter()
                    .filter_map(|key| Some((key.clone(), Ok(text_of(table, tag, key)?))))
                    .collect();
                lines.insert(tag.clone(), (String::new(), own));
            }
            let root = lines.entry("root".to_owned()).or_default();
            root.1.extend(root_keys.into_iter().filter_map(|key| {
                let text = table.get("root", &key)?.to_owned();
                Some((key, Ok(text)))
            }));
        }
    }
    for ((tag, key), text) in more {
        if let Some((_, own)) = lines.get_mut(tag) {
            own.insert(key.clone(), Ok(text.clone()));
        }
    }
    written(&lines)
}

/// All that `SmeltLocaleTable` finds for a key, as one text.
fn whole_text(table: &SmeltLocaleTable, tag: &str, key: &str) -> Option<String> {
    let found = table.each(tag, key);
    let first = (*found.first()?).to_owned();
    let (_, name) = key.split_once('.').unwrap_or(("", key));
    Some(match name {
        "available" | "interval" => found.join("|"),
        "date" | "time" | "at" | "glue" | "numerals" => first,
        // A list of names, of which each locale may have some.
        _ => (0..first.split('|').count().max(
            found
                .iter()
                .map(|list| list.split('|').count())
                .max()
                .unwrap_or(0),
        ))
            .map(|at| table.item(tag, key, at))
            .collect::<Vec<_>>()
            .join("|"),
    })
}

/// The text of a table, in the form `scripts/locale_tables.py` describes.
fn written(lines: &BTreeMap<String, (String, BTreeMap<String, Entry>)>) -> String {
    let entries = || lines.values().flat_map(|(_, own)| own);
    let keys: BTreeSet<&str> = entries().map(|(key, _)| key.as_str()).collect();
    let strings: BTreeSet<&str> = entries()
        .filter_map(|(_, value)| value.as_ref().ok().map(String::as_str))
        .collect();
    let numbers = |names: &BTreeSet<&str>| -> HashMap<String, usize> {
        names
            .iter()
            .enumerate()
            .map(|(at, name)| ((*name).to_owned(), at))
            .collect()
    };
    let (key_numbers, string_numbers) = (numbers(&keys), numbers(&strings));
    let number = |numbers: &HashMap<String, usize>, name: &str| {
        base36(numbers.get(name).copied().unwrap_or_default() as u64)
    };
    let mut text = String::from("strings\n");
    for part in strings {
        text.push_str(part);
        text.push('\n');
    }
    text.push_str("keys\n");
    for key in keys {
        text.push_str(key);
        text.push('\n');
    }
    text.push_str("locales\n");
    for (tag, (parent, own)) in lines {
        text.push_str(tag);
        text.push(' ');
        text.push_str(parent);
        let mut next = usize::MAX;
        for (key, value) in own {
            let at = key_numbers.get(key).copied().unwrap_or_default();
            text.push(' ');
            if at != next {
                text.push_str(&base36(at as u64));
                text.push(':');
            }
            next = at + 1;
            match value {
                Ok(value) => text.push_str(&number(&string_numbers, value)),
                Err(to) => {
                    text.push('@');
                    text.push_str(&number(&key_numbers, to));
                }
            }
        }
        text.push('\n');
    }
    text
}

/// The table of time zone names that a program with `needs` has.
#[must_use]
pub fn zone_table(needs: &Needs) -> String {
    let table = &*SMELT_ZONE_NAMES;
    let has = |letter: char, width: usize| {
        needs
            .zone_letters
            .iter()
            .any(|(own, count)| *own == letter && (*count >= 4) == (width >= 4))
    };
    let any = |letter: char| has(letter, 1) || has(letter, 4);
    // The kinds of names: short and long, of the standard time, of summer time and of the whole year.
    let mut kinds = Vec::new();
    for (width, prefix) in [(1, 's'), (4, 'l')] {
        if has('z', width) || has('v', width) {
            kinds.push(format!("{prefix}s"));
        }
        if has('z', width) {
            kinds.push(format!("{prefix}d"));
        }
        if has('v', width) {
            kinds.push(format!("{prefix}g"));
        }
    }
    let root = |key: &str| table.get("root", key);
    // `None` is every zone: what the names of one in general time need of others is not followed.
    let zones: Option<BTreeSet<String>> = match &needs.zones {
        Reach::Only(zones) if !any('v') => Some(
            zones
                .iter()
                .map(|zone| root(&format!("alias.{zone}")).unwrap_or(zone).to_owned())
                .collect(),
        ),
        _ => None,
    };
    let areas: Option<BTreeSet<&str>> = zones.as_ref().map(|zones| {
        zones
            .iter()
            .filter_map(|zone| root(&format!("time.{zone}")))
            .flat_map(|spans| spans.split('|'))
            .filter_map(|span| span.split(' ').next())
            .collect()
    });
    let mut keys = BTreeSet::new();
    let mut root_keys = BTreeSet::new();
    for key in &table.keys {
        let (kind, of) = key.split_once('.').unwrap_or((key, ""));
        let own = match kind {
            "alias" => {
                needs.shows_zones
                    || match &needs.zones {
                        Reach::All => !needs.zone_letters.is_empty(),
                        Reach::Only(zones) => zones.contains(of),
                    }
            }
            _ if needs.zone_letters.is_empty() => false,
            "time" | "summer" => zones.as_ref().is_none_or(|zones| zones.contains(of)),
            "zones" | "country" | "city" | "name" | "partly" | "place" | "region" => any('v'),
            "gmt" | "gmtHour" => true,
            _ => {
                kinds.iter().any(|own| own == kind)
                    && zones
                        .as_ref()
                        .zip(areas.as_ref())
                        .is_none_or(|(zones, areas)| zones.contains(of) || areas.contains(of))
            }
        };
        if own {
            if matches!(kind, "alias" | "time" | "summer" | "zones" | "country") {
                root_keys.insert((*key).to_owned());
            } else {
                keys.insert((*key).to_owned());
            }
        }
    }
    let tags = if needs.zone_letters.is_empty() {
        &Reach::default()
    } else {
        &needs.locales
    };
    // A name that is left empty says that the locale has none: its parent's does not count.
    let nearest =
        |table: &SmeltLocaleTable, tag: &str, key: &str| table.get(tag, key).map(str::to_owned);
    cut(table, tags, keys, root_keys, &BTreeMap::new(), nearest)
}

/// Whether the names for these letters are found in the general time of other zones too.
#[must_use]
pub fn compares_zones(letters: &BTreeSet<(char, usize)>) -> bool {
    letters.iter().any(|(letter, _)| *letter == 'v')
}

impl SmeltZone {
    /// The zone as `SmeltZone::written` reads it.
    fn text(&self) -> String {
        let mut kinds: Vec<(i32, bool)> = Vec::new();
        let mut changes = Vec::new();
        let mut before = 0;
        for change in &self.changes {
            let kind = (change.offset, change.summer);
            let at = kinds
                .iter()
                .position(|known| *known == kind)
                .unwrap_or_else(|| {
                    kinds.push(kind);
                    kinds.len() - 1
                });
            if change.from == i64::MIN {
                continue;
            }
            let seconds = change.from.div_euclid(1_000);
            changes.push(format!(
                "{}{}",
                base36(at as u64),
                signed_base36(seconds - before)
            ));
            before = seconds;
        }
        let kinds: Vec<_> = kinds
            .into_iter()
            .map(|(offset, summer)| format!("{offset}{}", if summer { "s" } else { "" }))
            .collect();
        format!("{}|{}", kinds.join(" "), changes.join(" "))
    }
}

fn signed_base36(number: i64) -> String {
    format!(
        "{}{}",
        if number < 0 { "-" } else { "" },
        base36(number.unsigned_abs())
    )
}

/// `number` in base 36.
fn base36(mut number: u64) -> String {
    let mut digits = Vec::new();
    loop {
        digits.push(char::from_digit((number % 36) as u32, 36).unwrap_or('0'));
        number /= 36;
        if number == 0 {
            return digits.into_iter().rev().collect();
        }
    }
}
