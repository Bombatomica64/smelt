// The options of `Intl.DateTimeFormat`, and the pattern they ask for.
//
// ECMA-402 11.1.2 (`CreateDateTimeFormat`) with V8's choices where it leaves one
// open (`js-date-time-format.cc`): which skeleton a set of options gives, and how
// `dateStyle` and `timeStyle` follow another clock than the locale's.

// @smelt:item SmeltDateOptions when locale_options
/// The options that decide the fields of a date and how each is written.
#[derive(Clone, Copy, Default)]
struct SmeltDateOptions<'a> {
    hour12: Option<bool>,
    hour_cycle: Option<&'a str>,
    weekday: Option<&'a str>,
    era: Option<&'a str>,
    year: Option<&'a str>,
    month: Option<&'a str>,
    day: Option<&'a str>,
    day_period: Option<&'a str>,
    hour: Option<&'a str>,
    minute: Option<&'a str>,
    second: Option<&'a str>,
    fractional_second_digits: Option<usize>,
    time_zone_name: Option<&'a str>,
    date_style: Option<&'a str>,
    time_style: Option<&'a str>,
}

/// The half of a date a method is about: `toLocaleDateString` shows no time unless asked.
#[derive(Clone, Copy, PartialEq)]
enum SmeltDateHalf { Date, Time, Both }

impl<'a> SmeltDateOptions<'a> {
    /// The options with the fields a method shows when they name none.
    ///
    /// `required` is the half in which one field is enough to have named some.
    fn with_defaults(mut self, required: SmeltDateHalf, defaults: SmeltDateHalf) -> Self {
        let names_date = self.weekday.or(self.year).or(self.month).or(self.day).is_some();
        let names_time = self.day_period.or(self.hour).or(self.minute).or(self.second).is_some() || self.fractional_second_digits.is_some();
        let named = required != SmeltDateHalf::Time && names_date || required != SmeltDateHalf::Date && names_time;
        if named || self.date_style.or(self.time_style).is_some() { return self; }
        let numeric = Some("numeric");
        if defaults != SmeltDateHalf::Time { self = Self { year: numeric, month: numeric, day: numeric, ..self }; }
        if defaults != SmeltDateHalf::Date { self = Self { hour: numeric, minute: numeric, second: numeric, ..self }; }
        self
    }

    /// The letter of the hour: what the options ask for, then the locale's extension, then its people.
    fn clock(&self, table: &SmeltLocaleTable, tag: &str, extension: Option<&str>) -> char {
        let usual = table.get(tag, "clock").and_then(|clock| clock.chars().next()).unwrap_or('H');
        match (self.hour12, self.hour_cycle.or(extension)) {
            (Some(true), _) => if tag.ends_with("-JP") { 'K' } else if usual == 'K' { usual } else { 'h' },
            (Some(false), _) | (None, Some("h23")) => 'H',
            (None, Some("h11")) => 'K',
            (None, Some("h12")) => 'h',
            (None, Some("h24")) => 'k',
            _ => usual,
        }
    }

    /// The fields asked for, as the letters of a skeleton.
    fn skeleton(&self, clock: char) -> String {
        let mut skeleton = String::new();
        let mut put = |value: Option<&str>, letter: char| {
            let count = match value { None => return, Some("2-digit") => 2, Some("short") => 3, Some("long") => 4, Some("narrow") => 5, Some(_) => 1 };
            skeleton.extend(::std::iter::repeat_n(letter, count));
        };
        put(self.weekday, 'E');
        put(self.era, 'G');
        put(self.year, 'y');
        put(self.month, 'M');
        put(self.day, 'd');
        put(self.day_period.map(|width| if width == "short" { "numeric" } else { width }), 'B');
        put(self.hour, clock);
        put(self.minute, 'm');
        put(self.second, 's');
        skeleton.push_str(&"S".repeat(self.fractional_second_digits.unwrap_or_default()));
        skeleton.push_str(match self.time_zone_name { None => "", Some("long") => "zzzz", Some("shortOffset") => "O", Some("longOffset") => "OOOO", Some("shortGeneric") => "v", Some("longGeneric") => "vvvv", Some(_) => "z" });
        skeleton
    }

    /// The pattern of these options in the locale `tag`; `calendar` is the start of the calendar's keys, `digits` the name of its numbering system.
    /// Answers the numerals the locale's own pattern asks for too.
    fn pattern(&self, table: &SmeltLocaleTable, tag: &str, calendar: &str, digits: &str, clock: char) -> (String, &'static str) {
        let patterns = SmeltDatePatterns::new(table, tag, calendar, digits);
        //~ The hour is written with the clock asked for, whatever clock the locale's pattern has.
        let choose = |skeleton: &str| smelt_pattern_with_clock(&patterns.choose(skeleton), clock);
        if self.date_style.or(self.time_style).is_none() { return (choose(&self.skeleton(clock)), ""); }
        let style = |value: Option<&str>| value.and_then(|value| ["full", "long", "medium", "short"].iter().position(|style| *style == value));
        let listed = |kind: &str, style: usize| table.get(tag, &format!("{calendar}.{kind}")).and_then(|list| list.split('|').nth(style)).unwrap_or_default();
        let (date, time) = (style(self.date_style), style(self.time_style));
        let text = match (date.map(|style| listed("date", style)), time.map(|style| listed("time", style))) {
            (Some(date_text), Some(time_text)) => patterns.glue.get(date.unwrap_or_default()).map_or("{1} {0}", |glue| glue).replace("{1}", date_text).replace("{0}", time_text),
            (text, other) => text.or(other).unwrap_or_default().to_owned(),
        };
        let fields = SmeltSkeleton::of(&text);
        if fields.0[SMELT_HOUR].is_none_or(|(letter, _)| letter == clock) { return (text, date.map_or("", |style| listed("numerals", style))); }
        //~ The half of the day is for the other clock's pattern to show.
        let fields: String = fields.only(|field| field != SMELT_HALF_DAY).0.iter().flatten().map(|(letter, count)| letter.to_string().repeat(*count)).collect();
        (choose(&smelt_pattern_with_clock(&fields, clock)), "")
    }
}

/// `pattern` with every hour written by the letter `clock`.
fn smelt_pattern_with_clock(pattern: &str, clock: char) -> String {
    smelt_pattern_runs(pattern).into_iter().map(|run| match run {
        SmeltPatternRun::Text(text) => text.to_owned(),
        SmeltPatternRun::Field(letter, count) => (if "HhKk".contains(letter) { clock } else { letter }).to_string().repeat(count),
    }).collect()
}
// @smelt:item-end
