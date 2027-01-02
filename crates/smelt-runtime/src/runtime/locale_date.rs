// A date in the words of a locale: `toLocaleDateString(locale, options)` and its
// siblings, and `Intl.DateTimeFormat`.
//
// The steps follow ECMA-402 and, where it leaves the answer open, V8 and ICU:
// options give a skeleton, the skeleton a pattern (`locale_pattern.rs`), and the
// pattern is filled from the date. The compiler takes the first two steps for a
// program that writes its locale and its options out.

// @smelt:item SmeltCalendarDate when locale_date
/// A day in the terms of a calendar: `month` counts from 0 as in the lists of names, `number` from 1 as in a year.
struct SmeltCalendarDate { era: usize, year: i64, related: i64, cyclic: usize, month: usize, number: i64, leap: bool, day: i64 }

// @smelt:if locale_calendars
/// The day `day` days after 1 January 1970 in `calendar`, a name of ECMA-402; `starts` has the first day of each Japanese era.
fn smelt_calendar_date(calendar: &str, day: i64, starts: &str) -> SmeltCalendarDate {
    use icu_calendar::{AnyCalendar, AnyCalendarKind, types::{RataDie, YearInfo}};
    let kind = match calendar {
        "gregory" => return smelt_gregorian_date(day),
        "iso8601" => return smelt_gregorian_date(day),
        "buddhist" => { let date = smelt_switched_date(day); return SmeltCalendarDate { era: 0, year: date.related + 543, ..date }; }
        "roc" => { let date = smelt_switched_date(day); let year = date.related - 1911; return if year > 0 { SmeltCalendarDate { year, ..date } } else { SmeltCalendarDate { era: 0, year: 1 - year, ..date } }; }
        "japanese" => {
            let date = smelt_switched_date(day);
            let first_year = |start: &str| start.split(' ').next().and_then(|year| year.parse::<i64>().ok()).unwrap_or_default();
            let begun = |start: &&str| start.split(' ').filter_map(|part| part.parse::<i64>().ok()).le([date.related, date.number, date.day]);
            let (era, start) = starts.split('|').take_while(begun).enumerate().last().unwrap_or((0, starts));
            return SmeltCalendarDate { era, year: date.related - first_year(start) + 1, ..date };
        }
        "islamic" | "islamic-rgsa" => return smelt_moon_date(day),
        "chinese" => AnyCalendarKind::Chinese,
        "dangi" => AnyCalendarKind::Dangi,
        "coptic" => AnyCalendarKind::Coptic,
        "ethiopic" => AnyCalendarKind::Ethiopian,
        "ethioaa" => AnyCalendarKind::EthiopianAmeteAlem,
        "hebrew" => AnyCalendarKind::Hebrew,
        "indian" => AnyCalendarKind::Indian,
        "islamic-tbla" => AnyCalendarKind::HijriTabularTypeIIThursday,
        "islamic-umalqura" => AnyCalendarKind::HijriUmmAlQura,
        "persian" => AnyCalendarKind::Persian,
        _ => AnyCalendarKind::HijriTabularTypeIIFriday,
    };
    let date = icu_calendar::Date::from_rata_die(RataDie::new(day + 719_163), AnyCalendar::new(kind));
    let month = date.month();
    let (number, leap) = (month.number(), month.to_input().is_leap());
    //~ The list has the first of two Adars before the only one, and the second one last.
    let hebrew = calendar == "hebrew";
    let place = match number { 6 if hebrew && date.is_in_leap_year() => 14, 6.. if hebrew => number + 1, 5 if hebrew && leap => 6, _ => number };
    let (era, year, related, cyclic) = match date.year() {
        //~ The Coptic years before the first count backwards in an era without a name.
        YearInfo::Era(year) if calendar == "coptic" => if year.year > 0 { (1, year.year, year.year, 0) } else { (0, 1 - year.year, year.year, 0) },
        //~ Nor has the Islamic calendar an era before its own, here.
        YearInfo::Era(year) if calendar.starts_with("islamic") => (0, year.extended_year, year.extended_year, 0),
        YearInfo::Era(year) => (usize::from(year.era_index.unwrap_or_default()), year.year, year.extended_year, 0),
        //~ A Chinese year is known by its place in a cycle of 60.
        YearInfo::Cyclic(year) => ((year.related_iso + 2636).div_euclid(60) as usize + 1, i32::from(year.year), year.related_iso, usize::from(year.year) - 1),
        _ => (0, 0, 0, 0),
    };
    SmeltCalendarDate { era, year: i64::from(year), related: i64::from(related), cyclic, month: usize::from(place) - 1, number: i64::from(if hebrew { month.ordinal } else { number }), leap: leap && !hebrew, day: i64::from(date.day_of_month().0) }
}

/// The day in the calendar Europe had: the Julian one up to 4 October 1582, the Gregorian one after it.
fn smelt_switched_date(day: i64) -> SmeltCalendarDate {
    if day >= -141_427 { return smelt_proleptic_date(day); }
    //~ The same count with a leap day every fourth year.
    let days = day + 719_470;
    let years = (days.rem_euclid(1_461) - days.rem_euclid(1_461) / 1_460) / 365;
    smelt_date_since_march(days.div_euclid(1_461) * 4 + years, days.rem_euclid(1_461) - 365 * years)
}

/// The day in the Islamic calendar whose months begin with the new moon.
///
/// The moon is ICU's (`astro.cpp`, `islamcal.cpp`), so that a month begins on the same day as in Node.
fn smelt_moon_date(day: i64) -> SmeltCalendarDate {
    use ::std::f64::consts::{PI, TAU};
    const MONTH: f64 = 29.530588853;
    /// The day before the first of the calendar, 15 July 622.
    const EPOCH: i64 = -492_148;
    /// How far the moon is ahead of the sun at the start of a day, from -PI to PI.
    fn moon_age(day: i64) -> f64 {
        let turn = |angle: f64| angle.rem_euclid(TAU);
        let degrees = PI / 180.0;
        let days = day as f64 - 7_304.0;
        let sun_anomaly = turn(TAU / 365.242191 * days % TAU + (279.403303 - 282.768422) * degrees);
        let mut eccentric = sun_anomaly;
        loop {
            let error = eccentric - 0.016713 * eccentric.sin() - sun_anomaly;
            eccentric -= error / (1.0 - 0.016713 * eccentric.cos());
            if error.abs() <= 1e-5 { break; }
        }
        let sun = turn(2.0 * ((eccentric / 2.0).tan() * (1.016713_f64 / 0.983287).sqrt()).atan() + 282.768422 * degrees);
        let mean = turn(13.1763966 * degrees * days + 318.351648 * degrees);
        let evection = 1.2739 * degrees * (2.0 * (mean - sun) - turn(mean - 0.1114041 * degrees * days - 36.340410 * degrees)).sin();
        let annual = 0.1858 * degrees * sun_anomaly.sin();
        let anomaly = turn(mean - 0.1114041 * degrees * days - 36.340410 * degrees) + evection - annual - 0.37 * degrees * sun_anomaly.sin();
        let mut moon = mean + evection + 6.2886 * degrees * anomaly.sin() - annual + 0.214 * degrees * (2.0 * anomaly).sin();
        moon += 0.6583 * degrees * (2.0 * (moon - sun)).sin();
        let node = turn(318.510107 * degrees - 0.0529539 * degrees * days) - 0.16 * degrees * sun_anomaly.sin();
        let (sin, cos) = (moon - node).sin_cos();
        let age = turn((sin * (5.145366 * degrees).cos()).atan2(cos) + node - sun);
        if age > PI { age - TAU } else { age }
    }
    /// The first day of a month, counted from `EPOCH`.
    fn start(month: i64) -> i64 {
        let mut day = EPOCH + (month as f64 * MONTH).floor() as i64;
        if moon_age(day) >= 0.0 { while moon_age(day) >= 0.0 { day -= 1; } } else { while moon_age(day) < 0.0 { day += 1; } }
        day - EPOCH + 1
    }
    let days = day - EPOCH;
    let mut month = (days as f64 / MONTH).floor() as i64;
    if days - (month as f64 * MONTH).floor() as i64 >= 25 && moon_age(day) > 0.0 { month += 1; }
    while start(month) > days { month -= 1; }
    SmeltCalendarDate { era: 0, year: month.div_euclid(12) + 1, related: month.div_euclid(12) + 1, cyclic: 0, month: month.rem_euclid(12) as usize, number: month.rem_euclid(12) + 1, leap: false, day: days - start(month) + 1 }
}
// @smelt:end

/// The day in the Gregorian calendar, which JavaScript uses for the days before it began too.
fn smelt_proleptic_date(day: i64) -> SmeltCalendarDate {
    //~ Years that start in March, in cycles of 400: the leap day is the last day of its year.
    let days = day + 719_468;
    let of_cycle = days.rem_euclid(146_097);
    let years = (of_cycle - of_cycle / 1_460 + of_cycle / 36_524 - of_cycle / 146_096) / 365;
    let of_year = of_cycle - (365 * years + years / 4 - years / 100);
    smelt_date_since_march(days.div_euclid(146_097) * 400 + years, of_year)
}

/// The day `of_year` days after the first of March of `year`.
fn smelt_date_since_march(year: i64, of_year: i64) -> SmeltCalendarDate {
    let march = (5 * of_year + 2) / 153;
    let month = (march + 2) % 12;
    let year = year + i64::from(month < 2);
    SmeltCalendarDate { era: 1, year, related: year, cyclic: 0, month: month as usize, number: month + 1, leap: false, day: of_year - (153 * march + 2) / 5 + 1 }
}

/// The same with the year as its era counts it: the year before 1 is 1 of the era before.
fn smelt_gregorian_date(day: i64) -> SmeltCalendarDate {
    let date = smelt_proleptic_date(day);
    if date.related > 0 { date } else { SmeltCalendarDate { era: 0, year: 1 - date.related, ..date } }
}
// @smelt:item-end

// @smelt:item SmeltDateStyle when locale_date
/// Everything the text of a date depends on but the date and its time zone.
struct SmeltDateStyle<'a> {
    pattern: &'a str,
    calendar: &'a str,
    /// The ten digits.
    digits: &'a str,
    /// The name at a place in the list for letters of the pattern.
    names: &'a dyn Fn(&str, usize) -> &'a str,
    /// The numerals a pattern of the locale asks for: `hebr` for all its numbers, `d=hanidays` for its days.
    numerals: &'a str,
}

/// A number in the locale's digits, with zeros before it up to `width`, and its sign. A width of 2 shows its last two digits.
fn smelt_locale_number(value: i64, width: usize, digits: &str, minus: &str) -> String {
    let text = format!("{}{:0width$}", if value < 0 { minus } else { "" }, if width == 2 { value.abs() % 100 } else { value.abs() });
    if digits.starts_with('0') { return text; }
    text.chars().map(|c| c.to_digit(10).and_then(|digit| digits.chars().nth(digit as usize)).unwrap_or(c)).collect()
}

const SMELT_HAN_DIGITS: &str = "\u{3007}\u{4e00}\u{4e8c}\u{4e09}\u{56db}\u{4e94}\u{516d}\u{4e03}\u{516b}\u{4e5d}";

/// A day of a Chinese month: the first ten, the teens and the twenties have a sign of their own.
fn smelt_han_day(day: i64) -> String {
    let digit = |digit: i64| SMELT_HAN_DIGITS.chars().nth(digit as usize).unwrap_or_default();
    let ten = '\u{5341}';
    match day {
        10 => format!("\u{521d}{ten}"),
        20 | 30 => format!("{}{ten}", digit(day / 10)),
        _ => format!("{}{}", ['\u{521d}', ten, '\u{5eff}', '\u{5345}'][(day / 10) as usize % 4], digit(day % 10)),
    }
}

/// A number in Hebrew letters, which add up to it, with the marks that tell it from a word.
fn smelt_hebrew_number(value: i64) -> String {
    //~ A year of this millennium leaves its thousands out.
    let value = if (5_001..6_000).contains(&value) { value - 5_000 } else { value };
    let mut letters = Vec::new();
    let mut rest = value % 1_000;
    for (worth, letter) in [(400, '\u{5ea}'), (300, '\u{5e9}'), (200, '\u{5e8}'), (100, '\u{5e7}'), (90, '\u{5e6}'), (80, '\u{5e4}'), (70, '\u{5e2}'), (60, '\u{5e1}'), (50, '\u{5e0}'), (40, '\u{5de}'), (30, '\u{5dc}'), (20, '\u{5db}'), (10, '\u{5d9}')] {
        //~ 15 and 16 are 9 + 6 and 9 + 7: the other way spells a name of God.
        while rest >= worth && !matches!(rest, 15 | 16) { letters.push(letter); rest -= worth; }
    }
    if matches!(rest, 15 | 16) { letters.push('\u{5d8}'); rest -= 9; }
    letters.extend((rest > 0).then(|| char::from_u32(0x5cf + rest as u32)).flatten());
    let marked = match letters.pop() {
        Some(only) if letters.is_empty() => format!("{only}\u{5f3}"),
        Some(last) => format!("{}\u{5f4}{last}", letters.into_iter().collect::<String>()),
        None => String::new(),
    };
    match (value / 1_000, marked.is_empty()) {
        (0, _) => marked,
        (1, true) => "\u{5d0}\u{5dc}\u{5e3}".to_owned(),
        (thousands, true) => format!("{} \u{5d0}\u{5dc}\u{5e4}\u{5d9}\u{5dd}", smelt_hebrew_number(thousands)),
        (thousands, false) => smelt_hebrew_number(thousands) + &marked,
    }
}

impl SmeltDateStyle<'_> {
    /// The date of a day, counted from 1970, in the format's calendar.
    fn calendar_date(&self, day: i64) -> SmeltCalendarDate { /*@if locale_calendars*/smelt_calendar_date(self.calendar, day, (self.names)("starts", 0))/*@end*//*@if !locale_calendars*//*@end*/ }

    /// Gives `each` the pieces of the text for `time`, a time value, in a zone `offset` ms ahead of UTC.
    ///
    /// A piece has the type `formatToParts` names it with.
    fn pieces(&self, time: f64, offset: i64, zone: &dyn Fn(char, usize) -> String, each: &mut dyn FnMut(&'static str, &str)) {
        //~ V8 writes a plain space for the narrow one here, but not in a span.
        self.lettered_pieces(self.pattern, time, offset, zone, &mut |kind, _, text| if text.contains('\u{202f}') { each(kind, &text.replace('\u{202f}', " ")) } else { each(kind, text) });
    }

    /// The same for another pattern, with the letter of each piece's field, a space for a text of the pattern.
    fn lettered_pieces(&self, pattern: &str, time: f64, offset: i64, zone: &dyn Fn(char, usize) -> String, put: &mut dyn FnMut(&'static str, char, &str)) {
        let local = time as i64 + offset;
        let name = self.names;
        let (day, of_day) = (local.div_euclid(86_400_000), local.rem_euclid(86_400_000));
        let date = self.calendar_date(day);
        let hour = of_day / 3_600_000;
        let number = |value: i64, width: usize| smelt_locale_number(value, width, self.digits, if value < 0 { name("minus", 0) } else { "" });
        let counted = |letter: char, value: i64, width: usize| match (self.numerals, letter) {
            ("hebr", _) => smelt_hebrew_number(value),
            ("hanidec", _) => smelt_locale_number(value, width, SMELT_HAN_DIGITS, "-"),
            ("d=hanidays", 'd') => smelt_han_day(value),
            ("M=romanlow", 'M') => ["i", "ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x", "xi", "xii"].get(value as usize - 1).map_or_else(String::new, |text| (*text).to_owned()),
            //~ The first year of an era is the "origin year" in Japanese, where the year has its word; and a year is whole there.
            (_, 'y') if self.calendar == "japanese" && name("gannen", 0) == "yes" && pattern.contains('\u{5e74}') => if value == 1 { "\u{5143}".to_owned() } else { number(value, if (0..100).contains(&value) { width } else { 1 }) },
            _ => number(value, width),
        };
        let runs = smelt_pattern_runs(pattern);
        for run in &runs {
            let (letter, count) = match *run {
                SmeltPatternRun::Text("''") => { put("literal", ' ', "'"); continue; }
                SmeltPatternRun::Text(text) => { put("literal", ' ', text.trim_matches('\'')); continue; }
                SmeltPatternRun::Field(letter, count) => (letter, count),
            };
            let mut each = |kind: &'static str, text: &str| put(kind, letter, text);
            let letters = letter.to_string().repeat(count.max(if matches!(letter, 'E' | 'c') { 3 } else { 1 }));
            match letter {
                //~ The eras of the Chinese calendar are its cycles, which have numbers.
                'G' if matches!(self.calendar, "chinese" | "dangi") => each("era", &number(date.era as i64, 1)),
                //~ ICU has one name of an era for this calendar.
                'G' if self.calendar == "iso8601" && (count != 5 || date.era != 0) => each("era", ""),
                'G' => each("era", name(if count < 4 { "G" } else { &letters }, date.era)),
                'y' => each("year", &counted('y', date.year, count)),
                //~ A few locales write the year of the week. A week is of the year that has its `least` days:
                //~ the year of the last day it could begin on, counted from its end.
                'Y' => {
                    let (first, least) = name("week", 0).split_once(' ').and_then(|(first, least)| Some((first.parse::<i64>().ok()?, least.parse::<i64>().ok()?))).unwrap_or((2, 1));
                    let week = day - (day + 5 - first).rem_euclid(7);
                    each("year", &number(self.calendar_date(week + 7 - least).related, count));
                }
                'r' => each("relatedYear", &number(date.related, if count == 2 { 1 } else { count })),
                'U' => each("yearName", name("U", date.cyclic)),
                'M' | 'L' => {
                    let text = if count < 3 { counted('M', date.number, count) } else { name(&letters, date.month).to_owned() };
                    each("month", &if date.leap { name(&format!("leap{}", if count < 3 { "M" } else { &letters }), 0).replace("{0}", &text) } else { text });
                }
                'd' => each("day", &counted('d', date.day, count)),
                'E' | 'c' | 'e' => each("weekday", name(&letters.replace('e', "E"), (day + 4).rem_euclid(7) as usize)),
                'a' => each("dayPeriod", name(if count < 4 { "a" } else { &letters }, usize::from(hour >= 12))),
                'B' => each("dayPeriod", &self.part_of_day(hour, of_day % 3_600_000, &runs, if count < 4 { "B" } else { &letters })),
                'H' => each("hour", &number(hour, count)),
                'k' => each("hour", &number(if hour == 0 { 24 } else { hour }, count)),
                'h' => each("hour", &number((hour + 11) % 12 + 1, count)),
                'K' => each("hour", &number(hour % 12, count)),
                'm' => each("minute", &number(of_day / 60_000 % 60, count)),
                's' => each("second", &number(of_day / 1_000 % 60, count)),
                //~ Never rounded: the digits asked for are the first ones.
                'S' => each("fractionalSecond", &smelt_locale_number(of_day % 1_000 / [100, 10, 1][count.clamp(1, 3) - 1], count, self.digits, "")),
                _ => each("timeZoneName", &zone(letter, count)),
            }
        }
    }

    /// The name of the part of the day a clock time falls in: "in the morning".
    fn part_of_day(&self, hour: i64, rest: i64, runs: &[SmeltPatternRun<'_>], letters: &str) -> String {
        let shows = |letter: char| runs.iter().any(|run| matches!(run, SmeltPatternRun::Field(field, _) if *field == letter));
        //~ A locale that has not this width of them has another one.
        let name = |at: usize| [letters, "B", "BBBB"].iter().map(|letters| (self.names)(letters, at)).find(|name| !name.is_empty());
        //~ One digit an hour, the place of its part in the list of names.
        let hours = (self.names)("parts", 0);
        let on_the_hour = (!shows('m') || rest / 60_000 == 0) && (!shows('s') || rest / 1_000 % 60 == 0);
        let noon = if hour == 12 && on_the_hour && hours.ends_with("noon") { name(1) } else { None };
        let part = || hours.chars().nth(hour as usize)?.to_digit(10).and_then(|digit| name(digit as usize));
        noon.or_else(part).unwrap_or_else(|| (self.names)(&letters.replace('B', "a"), usize::from(hour >= 12))).to_owned()
    }
}
// @smelt:item-end
