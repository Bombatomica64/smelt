// The options of `Intl.DateTimeFormat`, and the pattern they ask for.
//
// ECMA-402 11.1.2 (`CreateDateTimeFormat`) with V8's choices where it leaves one
// open (`js-date-time-format.cc`): which skeleton a set of options gives, and how
// `dateStyle` and `timeStyle` follow another clock than the locale's.

// @smelt:item SmeltDateOptions when locale_options
/// The options that decide the fields of a date and how each is written.
#[derive(Clone, Copy, Debug, Default)]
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
    /// Two that are read only to be refused.
    locale_matcher: Option<&'a str>,
    format_matcher: Option<&'a str>,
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

    /// What is wrong with the options, as `method` says it: the class of the error and its message.
    fn mistake(&self, method: &str, required: SmeltDateHalf) -> Option<(&'static str, String)> {
        const NAMES: &[&str] = &["narrow", "short", "long"];
        const NUMBERS: &[&str] = &["2-digit", "numeric"];
        const STYLES: &[&str] = &["full", "long", "medium", "short"];
        let words: [(&str, Option<&str>, &[&str]); 15] = [
            ("localeMatcher", self.locale_matcher, &["lookup", "best fit"]), ("hourCycle", self.hour_cycle, &["h11", "h12", "h23", "h24"]),
            ("weekday", self.weekday, NAMES), ("era", self.era, NAMES), ("year", self.year, NUMBERS), ("month", self.month, &["2-digit", "numeric", "narrow", "short", "long"]), ("day", self.day, NUMBERS),
            ("dayPeriod", self.day_period, NAMES), ("hour", self.hour, NUMBERS), ("minute", self.minute, NUMBERS), ("second", self.second, NUMBERS),
            ("timeZoneName", self.time_zone_name, &["short", "long", "shortOffset", "longOffset", "shortGeneric", "longGeneric"]),
            ("formatMatcher", self.format_matcher, &["basic", "best fit"]), ("dateStyle", self.date_style, STYLES), ("timeStyle", self.time_style, STYLES),
        ];
        for (property, value, known) in words {
            if let Some(value) = value.filter(|value| !known.contains(value)) { return Some(("RangeError", format!("Value {value} out of range for {method} options property {property}"))); }
        }
        let names_field = self.weekday.or(self.era).or(self.year).or(self.month).or(self.day).or(self.day_period).or(self.hour).or(self.minute).or(self.second).or(self.time_zone_name).is_some() || self.fractional_second_digits.is_some();
        let refused = match required {
            _ if self.date_style.or(self.time_style).is_some() && names_field => "option",
            SmeltDateHalf::Date if self.time_style.is_some() => "timeStyle",
            SmeltDateHalf::Time if self.date_style.is_some() => "dateStyle",
            _ => return None,
        };
        Some(("TypeError", format!("Invalid option : {refused}")))
    }

    /// The letter of the hour: what the options ask for, then the locale's extension, then its people.
    fn clock(&self, table: &SmeltLocaleTable, tag: &str, extension: Option<char>) -> char {
        let usual = table.get(tag, "clock").and_then(|clock| clock.chars().next()).unwrap_or('H');
        match self.hour12 {
            Some(true) => if tag.ends_with("-JP") { 'K' } else if usual == 'K' { usual } else { 'h' },
            Some(false) => 'H',
            None => self.hour_cycle.map(smelt_clock_letter).or(extension).unwrap_or(usual),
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

    /// The pattern of these options in the locale `tag`, which asks for the clock `extension`; `calendar` is the start of
    /// the calendar's keys, `patterns` the locale's own, `clock` the letter of the hour.
    /// Answers the numerals the locale's own pattern asks for too.
    fn pattern(&self, table: &SmeltLocaleTable, tag: &str, calendar: &str, patterns: &SmeltDatePatterns, extension: Option<char>, clock: char) -> (String, &'static str) {
        //~ The hour is written with the clock asked for, whatever clock the locale's pattern has.
        let choose = |skeleton: &str| smelt_pattern_with_clock(&patterns.choose(skeleton), clock);
        if self.date_style.or(self.time_style).is_none() { return (choose(&self.skeleton(clock)), ""); }
        let style = |value: Option<&str>| value.and_then(|value| ["full", "long", "medium", "short"].iter().position(|style| *style == value));
        let listed = |kind: &str, style: usize| table.get(tag, &format!("{calendar}.{kind}")).and_then(|list| list.split('|').nth(style)).unwrap_or_default();
        let (date, time) = (style(self.date_style), style(self.time_style));
        //~ For a tag with a clock, and for one whose data is another language's or region's, ICU does not take the
        //~ locale's time of this length: it puts one together for the clock.
        let joined = extension.or_else(|| table.get(tag, "time.own").and_then(|_| table.get(tag, "clock")?.chars().next()));
        let time_text = |style: usize| match joined {
            None => listed("time", style).to_owned(),
            Some(own) => {
                let fields = ["mmsszzzz", "mmssz", "mmss", "mm"].get(style).copied().unwrap_or_default();
                smelt_pattern_with_clock(&SmeltDatePatterns::without_styles(table, tag, calendar).choose(&format!("{own}{fields}")), own)
            }
        };
        let text = match (date.map(|style| listed("date", style)), time.map(time_text)) {
            (Some(date_text), Some(time_text)) => patterns.glue.get(date.unwrap_or_default()).map_or("{1} {0}", |glue| glue).replace("{1}", date_text).replace("{0}", &time_text),
            (text, other) => other.or(text.map(str::to_owned)).unwrap_or_default(),
        };
        let fields = SmeltSkeleton::of(&text);
        if fields.0[SMELT_HOUR].is_none_or(|(letter, _)| letter == clock) { return (text, date.map_or("", |style| listed("numerals", style))); }
        //~ The half of the day is for the other clock's pattern to show.
        let fields: String = fields.only(|field| field != SMELT_HALF_DAY).0.iter().flatten().map(|(letter, count)| letter.to_string().repeat(*count)).collect();
        (choose(&smelt_pattern_with_clock(&fields, clock)), "")
    }
}
// @smelt:item-end

// @smelt:item smelt_fraction_digits when date_format_choice
impl SmeltDateFormat {
    /// The format for the options of a call of `method`, which shows `defaults` when they name no field of `required`.
    fn asked(method: &str, [required, defaults]: [SmeltDateHalf; 2], locale: SmeltFormatLocale, options: SmeltDateOptions<'_>, zone: Option<SmeltFormatZone>) -> Self {
        if let Some((class, message)) = options.mistake(method, required) { smelt_format_error(class, message); }
        let table = &*SMELT_LOCALES;
        let options = options.with_defaults(required, defaults);
        let (pattern, numerals) = options.pattern(table, locale.tag, locale.code(), &SmeltDatePatterns::new(table, locale.tag, locale.code(), locale.of_digits("decimal")), locale.clock, options.clock(table, locale.tag, locale.clock));
        let style = |style: Option<&str>| ["full", "long", "medium", "short"].into_iter().find(|name| Some(*name) == style).unwrap_or_default();
        Self::with(locale, pattern, numerals, [style(options.date_style), style(options.time_style)], zone/*@if date_format_range*/, None/*@end*/)
    }
}

/// The value of `fractionalSecondDigits`.
fn smelt_fraction_digits(digits: f64) -> usize {
    if !(1.0..=3.0).contains(&digits) { smelt_format_error("RangeError", "fractionalSecondDigits value is out of range.".to_owned()); }
    digits as usize
}
// @smelt:item-end
