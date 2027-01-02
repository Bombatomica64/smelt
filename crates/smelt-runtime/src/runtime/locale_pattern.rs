// The choice of a date pattern: which of a locale's patterns shows the fields a
// program asks for, and how it is changed to show them as asked.
//
// This is the rule of CLDR's skeletons (UTS 35, "Matching Skeletons" and "Missing
// Skeleton Fields") the way ICU carries it out (`dtptngen.cpp`), since Node
// answers with ICU's choice. A skeleton is the fields alone, `yMMMd`; a pattern
// has them in the locale's order with its words and signs, `d MMM y`.
//
// The compiler runs it for a program that writes its options out, which then
// holds the pattern only.

// @smelt:item SmeltPatternRun when locale_date
/// A piece of a date pattern.
#[derive(Clone, Copy, PartialEq)]
enum SmeltPatternRun<'a> { Field(char, usize), Text(&'a str) }

/// The pieces of `pattern`: runs of one letter are fields, quotes hold texts.
fn smelt_pattern_runs(pattern: &str) -> Vec<SmeltPatternRun<'_>> {
    let mut runs = Vec::new();
    let mut rest = pattern;
    while let Some(first) = rest.chars().next() {
        let length = if first == '\'' { rest[1..].find('\'').map_or(rest.len(), |end| end + 2) }
            else if first.is_ascii_alphabetic() { rest.len() - rest.trim_start_matches(first).len() }
            else { rest.find(|c: char| c == '\'' || c.is_ascii_alphabetic()).unwrap_or(rest.len()) };
        let (run, after) = rest.split_at(length);
        runs.push(if first.is_ascii_alphabetic() { SmeltPatternRun::Field(first, length) } else { SmeltPatternRun::Text(run) });
        rest = after;
    }
    runs
}

/// `pattern` with every hour written by the letter `clock`.
fn smelt_pattern_with_clock(pattern: &str, clock: char) -> String {
    smelt_pattern_runs(pattern).into_iter().map(|run| match run {
        SmeltPatternRun::Text(text) => text.to_owned(),
        SmeltPatternRun::Field(letter, count) => (if "HhKk".contains(letter) { clock } else { letter }).to_string().repeat(count),
    }).collect()
}
// @smelt:item-end

// @smelt:item SmeltDatePatterns when locale_choice
/// The fields of a date in ICU's order, with the letters that show each.
const SMELT_PATTERN_FIELDS: [&str; 16] = ["G", "yYurU", "Qq", "ML", "w", "W", "Ece", "D", "F", "d", "abB", "HkhK", "m", "s", "S", "vzZOVXx"];
const SMELT_MONTH: usize = 3;
const SMELT_WEEKDAY: usize = 6;
const SMELT_HALF_DAY: usize = 10;
const SMELT_HOUR: usize = 11;
const SMELT_MINUTE: usize = 12;
const SMELT_SECOND: usize = 13;
const SMELT_FRACTION: usize = 14;
/// The first field of a time of day: the fields before it are the date's.
const SMELT_FIRST_OF_TIME: usize = 10;

/// The place of the field `letter` shows in `SMELT_PATTERN_FIELDS`.
fn smelt_pattern_field(letter: char) -> usize { SMELT_PATTERN_FIELDS.iter().position(|letters| letters.contains(letter)).unwrap_or_default() }

/// How far two ways to show one field are apart is the difference of these numbers.
//~ A number is positive, a name negative; letters of one field stand a little apart.
fn smelt_pattern_width(letter: char, count: usize) -> i32 {
    let (apart, number, name) = match letter {
        'G' | 'U' | 'E' | 'a' | 'z' => (0, false, true),
        'b' | 'Z' | 'O' | 'V' | 'X' | 'x' => (1, false, true),
        'v' => (2, false, true),
        'B' => (3, false, true),
        'Q' | 'M' => (0, true, true),
        'q' | 'L' | 'e' => (1, true, true),
        'c' => (2, true, true),
        'Y' | 'K' => (1, true, false),
        'u' => (2, true, false),
        'r' => (3, true, false),
        'H' => (10, true, false),
        'k' => (11, true, false),
        _ => (0, true, false),
    };
    let count = i32::try_from(count).unwrap_or(1);
    if name && (count >= 3 || !number) { -0x0100 - match count { ..=3 => 3, 4 => 4, 5 => 1, _ => 2 } - 0x10 * apart } else { 0x0100 + 0x10 * apart + count }
}

/// The fields of a skeleton or a pattern: the letter and the count for each.
#[derive(Clone, Copy, Default, PartialEq)]
struct SmeltSkeleton([Option<(char, usize)>; 16]);

impl SmeltSkeleton {
    fn of(pattern: &str) -> Self {
        let mut fields = Self::default();
        for run in smelt_pattern_runs(pattern) { if let SmeltPatternRun::Field(letter, count) = run { fields.0[smelt_pattern_field(letter)] = Some((letter, count)); } }
        //~ A 12-hour clock needs its half of the day, a 24-hour one has none.
        match fields.0[SMELT_HOUR] {
            Some(('h' | 'K', _)) => { fields.0[SMELT_HALF_DAY].get_or_insert(('a', 1)); }
            Some(_) => fields.0[SMELT_HALF_DAY] = None,
            None => {}
        }
        //~ A minute and a part of a second have the second between them.
        if fields.0[SMELT_MINUTE].is_some() && fields.0[SMELT_FRACTION].is_some() { fields.0[SMELT_SECOND].get_or_insert(('s', 1)); }
        fields
    }
    fn width(&self, field: usize) -> i32 { self.0[field].map_or(0, |(letter, count)| smelt_pattern_width(letter, count)) }
    fn only(&self, keep: impl Fn(usize) -> bool) -> Self { Self(::std::array::from_fn(|field| self.0[field].filter(|_| keep(field)))) }
    fn is_empty(&self) -> bool { self.0.iter().all(Option::is_none) }
    //~ Two patterns of one key are one entry, and patterns are tried in the order of these keys.
    fn order(&self) -> String {
        let mut key = String::new();
        for (letter, count) in self.0.iter().flatten() {
            if *letter == 'a' { continue; }
            let few = "GUEbBvzZOVXx".contains(*letter);
            let count = match *count { count if few => if count > 3 { count } else { 1 }, count if count >= 3 && "QqMLce".contains(*letter) => count, _ => 1 };
            key.extend(::std::iter::repeat_n(*letter, count));
        }
        key
    }
}

/// One pattern of a locale.
#[derive(Clone)]
struct SmeltDatePattern { key: String, fields: SmeltSkeleton, pattern: &'static str, listed: bool }

/// The patterns of one locale and calendar. With `own_hours` they keep the locale's width of an hour.
#[derive(Clone)]
struct SmeltDatePatterns { patterns: Vec<SmeltDatePattern>, glue: Vec<&'static str>, append: [&'static str; 11], names: [&'static str; 16], decimal: &'static str, own_hours: bool }

/// What the nearest pattern to a skeleton is, and the fields it lacks.
struct SmeltNearestPattern<'a> { pattern: &'a SmeltDatePattern, lacks: u32, exact: bool }

impl SmeltDatePatterns {
    /// The patterns of `tag`; `calendar` is the start of the calendar's keys, `decimal` the sign before a part of a second.
    fn new(table: &SmeltLocaleTable, tag: &str, calendar: &str, decimal: &'static str) -> Self { Self::with_styles(table, tag, calendar, decimal, &["date", "time"]) }

    /// The patterns but for those of `dateStyle` and `timeStyle`, with the locale's width of an hour.
    fn without_styles(table: &SmeltLocaleTable, tag: &str, calendar: &str) -> Self { Self { own_hours: true, ..Self::with_styles(table, tag, calendar, "", &[]) } }

    fn with_styles(table: &SmeltLocaleTable, tag: &str, calendar: &str, decimal: &'static str, styles: &[&str]) -> Self {
        let list = |key: &str| table.get(tag, &format!("{calendar}.{key}")).map_or_else(Vec::new, |list| list.split('|').collect::<Vec<_>>());
        let name = |field: &str| table.get(tag, &format!("field.{field}")).unwrap_or_default();
        let mut found = Self {
            patterns: Vec::new(), append: [""; 11],
            glue: [format!("{calendar}.at"), "gr.at".to_owned(), format!("{calendar}.glue")].iter().find_map(|key| table.get(tag, key)).unwrap_or_default().split('|').collect(),
            decimal,
            own_hours: false,
            names: [name("era"), name("year"), name("quarter"), name("month"), name("week"), "", name("weekday"), "", "", name("day"), name("dayperiod"), name("hour"), name("minute"), name("second"), "F14", name("zone")],
        };
        //~ A locale may have some of these texts only.
        for list in table.each(tag, &format!("{calendar}.append")) { for (text, own) in found.append.iter_mut().zip(list.split('|')) { if text.is_empty() { *text = own; } } }
        for letter in ["G", "y", "Q", "M", "w", "W", "E", "d", "D", "F", "a", "H", "m", "s", "S", "v"] { found.add(letter, None); }
        for pattern in styles.iter().flat_map(|style| list(style)) { found.add(pattern, None); }
        let mut seen = Vec::new();
        for entry in table.each(tag, &format!("{calendar}.available")).into_iter().flat_map(|list| list.split('|')) {
            let Some((skeleton, pattern)) = entry.split_once(' ') else { continue };
            //~ The nearest locale's pattern for a skeleton stands.
            if !seen.contains(&skeleton) { seen.push(skeleton); found.add(pattern, Some(skeleton)); }
        }
        //~ ICU tries them by first letter, and in the order they were added within one.
        found.patterns.sort_by_key(|pattern| pattern.key.chars().next());
        found
    }

    fn add(&mut self, pattern: &'static str, skeleton: Option<&'static str>) {
        let fields = SmeltSkeleton::of(skeleton.unwrap_or(pattern));
        let key = fields.order();
        let found = SmeltDatePattern { key, fields, pattern, listed: skeleton.is_some() };
        if skeleton.is_none() && self.patterns.iter().any(|other| other.key == found.key) { return; }
        match self.patterns.iter_mut().find(|other| other.key == found.key && (0..16).all(|field| other.fields.width(field) == found.fields.width(field))) {
            Some(same) => *same = found,
            None => self.patterns.push(found),
        }
    }

    fn nearest(&self, wanted: &SmeltSkeleton) -> Option<SmeltNearestPattern<'_>> {
        let mut best: Option<(i32, SmeltNearestPattern<'_>)> = None;
        for pattern in &self.patterns {
            let (mut distance, mut lacks) = (0, 0);
            for field in 0..16 {
                let (asked, has) = (wanted.width(field), pattern.fields.width(field));
                distance += if asked == has { 0 } else if asked == 0 { 0x1_0000 } else if has == 0 { lacks |= 1 << field; 0x1000 } else { (asked - has).abs() };
            }
            //~ Of two as near, the one that lacks later fields.
            if best.as_ref().is_none_or(|(least, found)| (distance, ::std::cmp::Reverse(lacks)) < (*least, ::std::cmp::Reverse(found.lacks))) {
                best = Some((distance, SmeltNearestPattern { pattern, lacks, exact: lacks == 0 && distance < 0x1_0000 }));
            }
            if distance == 0 { break; }
        }
        best.map(|(_, found)| found)
    }

    /// `found` with each field shown as `wanted` asks.
    fn adjusted(&self, found: &SmeltDatePattern, wanted: &SmeltSkeleton) -> String {
        let mut text = String::new();
        for run in smelt_pattern_runs(found.pattern) {
            let (mut letter, mut count) = match run { SmeltPatternRun::Text(run) => { text.push_str(run); continue; } SmeltPatternRun::Field(letter, count) => (letter, count) };
            let field = smelt_pattern_field(letter);
            if let Some((asked, asked_count)) = wanted.0[field] {
                let mut length = if asked == 'E' { asked_count.max(3) } else { asked_count };
                //~ The locale knows best how many digits a minute has, and keeps its
                //~ own width where its skeleton already has the count asked for, or
                //~ where one of the two is a name and the other a number.
                let own = found.fields.0[field].map_or(0, |(_, count)| count);
                let kinds_differ = (smelt_pattern_width(letter, count) > 0) != (smelt_pattern_width(asked, asked_count) > 0);
                if matches!(letter, 'm' | 's') || self.own_hours && field == SMELT_HOUR ||  found.listed && !matches!(asked, 'c' | 'e') && (own == length || kinds_differ) { length = count; }
                if !matches!(field, SMELT_HOUR | SMELT_MONTH | SMELT_WEEKDAY) && (field != 1 || asked == 'Y') { letter = asked; }
                count = length;
            }
            text.extend(::std::iter::repeat_n(letter, count));
        }
        text
    }

    /// The pattern of one half, the date or the time: a field no pattern has is added at the end.
    fn half(&self, wanted: &SmeltSkeleton) -> String {
        let Some(found) = self.nearest(wanted).filter(|_| !wanted.is_empty()) else { return String::new() };
        let mut text = self.adjusted(found.pattern, wanted);
        let mut lacks = found.lacks;
        //~ A part of a second belongs to its second.
        if lacks >> SMELT_SECOND & 3 == 2 && wanted.0[SMELT_SECOND].is_some() { text = self.with_fraction(&text, wanted); lacks ^= 1 << SMELT_FRACTION; }
        //~ ICU adds one pattern more, and leaves out what that one lacks too.
        let Some(rest) = self.nearest(&wanted.only(|field| lacks >> field & 1 == 1)).filter(|_| lacks != 0) else { return text };
        let field = (lacks & !rest.lacks).checked_ilog2().unwrap_or_default() as usize;
        //~ CLDR has no words for the fields that have no place here.
        let append = self.append.get([0, 1, 2, 3, 4, 99, 5, 99, 99, 6, 99, 7, 8, 9, 99, 10][field]).filter(|append| !append.is_empty());
        append.unwrap_or(&"{0} \u{251c}{2}: {1}\u{2524}").replace("{0}", &text).replace("{2}", &format!("'{}'", self.names[field])).replace("{1}", &self.adjusted(rest.pattern, wanted))
    }

    /// `pattern` with the part of a second behind the second.
    fn with_fraction(&self, pattern: &str, wanted: &SmeltSkeleton) -> String {
        let digits = wanted.0[SMELT_FRACTION].map_or(0, |(_, count)| count);
        smelt_pattern_runs(pattern).into_iter().map(|run| match run {
            SmeltPatternRun::Text(text) => text.to_owned(),
            SmeltPatternRun::Field('s', count) => "s".repeat(count) + self.decimal + &"S".repeat(digits),
            SmeltPatternRun::Field(letter, count) => letter.to_string().repeat(count),
        }).collect()
    }

    /// The locale's pattern for the fields of `skeleton`.
    fn choose(&self, skeleton: &str) -> String {
        let wanted = SmeltSkeleton::of(skeleton);
        if let Some(found) = self.nearest(&wanted).filter(|found| found.exact) { return self.adjusted(found.pattern, &wanted); }
        let (date, time) = (self.half(&wanted.only(|field| field < SMELT_FIRST_OF_TIME)), self.half(&wanted.only(|field| field >= SMELT_FIRST_OF_TIME)));
        if date.is_empty() || time.is_empty() { return date + &time; }
        let style = match (wanted.0[SMELT_MONTH], wanted.0[SMELT_WEEKDAY]) { (Some((_, 4)), Some(_)) => 0, (Some((_, 4)), None) => 1, (Some((_, 3)), _) => 2, _ => 3 };
        self.glue.get(style).map_or("{1} {0}", |glue| glue).replace("{1}", &date).replace("{0}", &time)
    }
}
// @smelt:item-end
