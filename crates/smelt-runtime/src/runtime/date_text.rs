// The text of a date read as a time value: `new Date(text)` and `Date.parse(text)`.
//
// ECMA-262 fixes one format (21.4.1.32, `YYYY-MM-DDTHH:mm:ss.sssZ` and its
// shorter forms) and leaves every other text to the engine. Programs rely on
// what V8 accepts there (`May 20, 2026`, `20 May 2026 10:00:00 GMT`), so this is
// V8's reader (`src/date/dateparser-inl.h`), in its two steps:
//
// 1. The standard format, read from the start as far as it goes. A whole match
//    is the answer. So is a mismatch after the `T`: no other form has one.
// 2. Any other text goes on from where step 1 stopped, by V8's older rules: a
//    number before a `:` is a time, other numbers are the day, the month and the
//    year, a word is a month, a zone or `AM`/`PM`, a word before the first number
//    is ignored, and so is anything in parentheses.
//
// Step 2 keeps the numbers step 1 read, which is observable: `2026:10` is the
// first of October, although `2026:` alone would start a time.

// The days before a month, shared with `smelt_date_from_parts`.
// @smelt:item smelt_date_days when date_days
/// The days from 1 January 1970 to the first day of `month` (1 to 12) of `year`.
//~ Counts 400-year cycles of years that start in March, so that the leap day is
//~ the last day of its year. `chrono` stops at the year 262142, JavaScript at 275760.
const fn smelt_date_days(year: i64, month: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let of_cycle = year.rem_euclid(400);
    let before_month = (153 * ((month + 9) % 12) + 2) / 5;
    year.div_euclid(400) * 146_097 + of_cycle * 365 + of_cycle / 4 - of_cycle / 100 + before_month - 719_468
}
// @smelt:item-end

// @smelt:item smelt_date_from_text when date_text
/// The time value of the date `text` names, `NaN` when it names none.
fn smelt_date_from_text(text: impl SmeltJsText) -> f64 {
    SmeltDateText(text.units()).time_value().unwrap_or(f64::NAN)
}

/// The numbers of a day (up to 3) or of a time of day (up to 4) in reading order.
struct SmeltDateNumbers<const N: usize> { numbers: [i64; N], count: usize }

//~ In braces, since a class of the program can have the name `N`.
impl<const N: usize> SmeltDateNumbers<{ N }> {
    //~ None read yet; one never read keeps the value `missing`.
    const fn new(missing: i64) -> Self { Self { numbers: [missing; N], count: 0 } }
    //~ Adds a number, `None` when there are `N` already.
    fn add(&mut self, number: i64) -> Option<()> { *self.numbers.get_mut(self.count)? = number; self.count += 1; Some(()) }
}

impl SmeltDateNumbers<4> {
    //~ Whether `number` can be the next part after the hour.
    const fn expects(&self, number: i64) -> bool { matches!((self.count, number), (1 | 2, 0..=59) | (3, 0..=999)) }
}

/// What V8's older rules have read: the numbers, and what the words and signs say.
struct SmeltDateParts {
    day: SmeltDateNumbers<3>,
    time: SmeltDateNumbers<4>,
    month_name: Option<i64>,
    half_day: Option<i64>,
    sign: Option<i64>,
    zone_hour: Option<i64>,
    zone_minute: Option<i64>,
}

impl SmeltDateParts {
    //~ The date the parts make, in the order V8 gives them.
    fn time_value(mut self) -> Option<f64> {
        if self.day.count == 0 { return None; }
        let in_month = |number| (1..=31).contains(&number);
        let [first, second, third] = self.day.numbers;
        let (year, month, date) = match self.month_name {
            None if in_month(first) => (third, first, second),
            None => (first, second, third),
            Some(month) if in_month(first) => (second, month, first),
            Some(month) => (first, month, second),
        };
        let year = match year { 0..=49 => year + 2000, 50..=99 => year + 1900, _ => year };
        if !(1..=12).contains(&month) || !in_month(date) { return None; }
        if let Some(half_day) = self.half_day {
            if self.time.numbers[0] > 12 { return None; }
            self.time.numbers[0] = self.time.numbers[0] % 12 + half_day;
        }
        if !matches!(self.time.numbers, [0..=23, 0..=59, 0..=59, 0..=999] | [24, 0, 0, 0]) { return None; }
        //~ V8 counts these seconds in 32 bits, wrapping, and refuses the upper half.
        let seconds = (self.zone_hour.unwrap_or(0) * 3600 + self.zone_minute.unwrap_or(0) * 60) & 0xFFFF_FFFF;
        if self.sign.is_some() && seconds > i64::from(i32::MAX) { return None; }
        smelt_date_time_value([year, month, date], self.time.numbers, self.sign.map(|sign| sign * seconds))
    }
}

/// The part of a date text that is still to be read.
struct SmeltDateText<'a>(&'a [u16]);

impl SmeltDateText<'_> {
    fn time_value(mut self) -> Option<f64> {
        let mut day = SmeltDateNumbers::<3>::new(1);
        if self.standard_day(&mut day) {
            let time = if self.at_end() { Some(([0; 4], Some(0))) } else if self.skip('T') || self.skip('t') { Some(self.standard_time()?) } else { None };
            if let Some((time, offset)) = time { return smelt_date_time_value(day.numbers, time, offset); }
        }
        self.other_form(day)
    }

    //~ `YYYY`, `YYYY-MM` or `YYYY-MM-DD`, the year also as `+YYYYYY` or `-YYYYYY`;
    //~ whether the text has one. The numbers read before a mismatch stay in `day`.
    fn standard_day(&mut self, day: &mut SmeltDateNumbers<3>) -> bool {
        let sign = if self.skip('+') { 1 } else if self.skip('-') { -1 } else { 0 };
        let Some(year) = self.digits(if sign == 0 { 4 } else { 6 }, 0..=999_999) else { return false };
        if sign < 0 && year == 0 { return false; }
        let mut next = Some(if sign < 0 { -year } else { year });
        for last in [12, 31, 0] {
            let Some(number) = next else { return false };
            if day.add(number).is_none() || last == 0 || !self.skip('-') { break; }
            next = self.digits(2, 1..=last);
        }
        next.is_some()
    }

    //~ `HH:mm`, `HH:mm:ss` or `HH:mm:ss.sss` to the end of the text, then `Z`,
    //~ `+HH:mm`, `+HHmm` or nothing: the time and the zone's offset in seconds.
    fn standard_time(&mut self) -> Option<([i64; 4], Option<i64>)> {
        let hour = self.digits(2, 0..=24)?;
        //~ The hour 24 is the end of the day, so nothing follows it.
        let last = if hour == 24 { 0 } else { 59 };
        let mut time = [hour, self.skip(':').then(|| self.digits(2, 0..=last))??, 0, 0];
        if self.skip(':') {
            time[2] = self.digits(2, 0..=last)?;
            if self.skip('.') {
                let (number, length) = self.number()?;
                if hour == 24 && number > 0 { return None; }
                time[3] = smelt_date_milliseconds(number, length);
            }
        }
        let sign = if self.skip('+') { 1 } else if self.skip('-') { -1 } else { 0 };
        let offset = if sign != 0 {
            let (hour, minute) = if let Some(both) = self.digits(4, 0..=2359) { (both / 100, both % 100) } else {
                let hour = self.digits(2, 0..=23)?;
                (hour, self.skip(':').then(|| self.digits(2, 0..=59))??)
            };
            if minute > 59 { return None; }
            Some(sign * (hour * 3600 + minute * 60))
        } else if self.skip('Z') || self.skip('z') { Some(0) } else { None };
        self.at_end().then_some((time, offset))
    }

    //~ The rest of the text by V8's older rules, after the numbers in `day`.
    fn other_form(mut self, day: SmeltDateNumbers<3>) -> Option<f64> {
        self.0 = self.0.split(|unit| *unit == 0).next().unwrap_or_default();
        let mut read = SmeltDateParts { day, time: SmeltDateNumbers::new(0), month_name: None, half_day: None, sign: None, zone_hour: None, zone_minute: None };
        let mut after_number = read.day.count > 0;
        while let Some(&unit) = self.0.first() {
            let symbol = u8::try_from(unit).unwrap_or(b'A');
            if let Some((number, _)) = self.number() {
                after_number = true;
                if self.skip(':') {
                    if self.skip(':') {
                        if read.time.count > 0 { return None; }
                        read.time.add(number)?;
                        read.time.add(0)?;
                    } else {
                        read.time.add(number)?;
                        self.skip('.');
                    }
                } else if self.skip('.') && read.time.expects(number) {
                    read.time.add(number)?;
                    let (number, length) = self.number()?;
                    //~ A fifth number is dropped.
                    let _ = read.time.add(smelt_date_milliseconds(number, length));
                    read.time.count = 4;
                } else if read.zone_hour.is_some() && read.zone_minute.is_none() && number <= 59 {
                    read.zone_minute = Some(number);
                } else if read.time.expects(number) {
                    read.time.add(number)?;
                    read.time.count = 4;
                    let ends = self.0.first().is_none_or(|unit| (js_is_white_space(*unit) && !smelt_date_word_unit(*unit)) || [u16::from(b'+'), u16::from(b'-')].contains(unit));
                    let zulu = matches!(self.0, [unit, rest @ ..] if unit | 0x20 == u16::from(b'z') && !rest.first().copied().is_some_and(smelt_date_word_unit));
                    if !ends && !zulu { return None; }
                } else {
                    read.day.add(number)?;
                    self.skip('-');
                }
            } else if matches!(symbol, b'+' | b'-') && (read.time.count > 0 || (read.zone_hour, read.zone_minute) == (Some(0), Some(0))) {
                self.0 = &self.0[1..];
                read.sign = Some(if symbol == b'-' { -1 } else { 1 });
                after_number = true;
                let (number, length) = self.number().unwrap_or((0, 0));
                (read.zone_hour, read.zone_minute) = match length {
                    _ if self.0.first() == Some(&u16::from(b':')) => (Some(number), None),
                    1 | 2 => (Some(number), Some(0)),
                    3 | 4 => (Some(number / 100), Some(number % 100)),
                    _ => return None,
                };
            } else if matches!(symbol, b'+' | b'-' | b')') && after_number {
                return None;
            } else if symbol == b'(' {
                self.skip_parentheses();
            } else if smelt_date_word_unit(unit) {
                self.other_word(&mut read, after_number)?;
            } else {
                self.0 = &self.0[1..];
            }
        }
        read.time_value()
    }

    //~ Takes a word: a month, a zone, `AM` or `PM`, or one before the first number.
    fn other_word(&mut self, read: &mut SmeltDateParts, after_number: bool) -> Option<()> {
        let (word, length) = self.word();
        let month = (1..).zip([b"jan", b"feb", b"mar", b"apr", b"may", b"jun", b"jul", b"aug", b"sep", b"oct", b"nov", b"dec"]).find(|(_, name)| **name == word);
        let zone = match &word {
            _ if length > 3 || !after_number => None,
            b"ut\0" | b"utc" | b"z\0\0" | b"gmt" => Some(0),
            b"edt" => Some(-4),
            b"est" | b"cdt" => Some(-5),
            b"cst" | b"mdt" => Some(-6),
            b"mst" | b"pdt" => Some(-7),
            b"pst" => Some(-8),
            _ => None,
        };
        if read.time.count > 0 && matches!(&word, b"am\0" | b"pm\0") {
            read.half_day = Some(if word[0] == b'p' { 12 } else { 0 });
        } else if let Some((month, _)) = month {
            read.month_name = Some(month);
            self.skip('-');
        } else if let Some(hours) = zone {
            read.sign = Some(if hours < 0 { -1_i64 } else { 1 });
            (read.zone_hour, read.zone_minute) = (Some(i64::abs(hours)), Some(0));
        } else if after_number || self.0.first().is_some_and(|unit| (0x30..=0x39).contains(unit)) {
            return None;
        }
        Some(())
    }

    //~ Whether nothing is left to read. V8 stops at a NUL.
    const fn at_end(&self) -> bool { matches!(self.0, [] | [0, ..]) }

    //~ Takes `symbol` when it is next.
    fn skip(&mut self, symbol: char) -> bool {
        let found = self.0.first().is_some_and(|unit| u32::from(*unit) == u32::from(symbol));
        if found { self.0 = &self.0[1..]; }
        found
    }

    //~ Takes the digits that are next: their value and how many they are. Nine
    //~ digits count after the leading zeros, as in V8.
    fn number(&mut self) -> Option<(i64, usize)> {
        let length = self.0.iter().take_while(|unit| (0x30..=0x39).contains(*unit)).count();
        if length == 0 { return None; }
        let (digits, rest) = self.0.split_at(length);
        self.0 = rest;
        Some((digits.iter().skip_while(|unit| **unit == 0x30).take(9).fold(0, |value, unit| value * 10 + i64::from(*unit) - 0x30), length))
    }

    //~ Takes the number that is next if it has `length` digits and is in `range`.
    fn digits(&mut self, length: usize, range: ::std::ops::RangeInclusive<i64>) -> Option<i64> {
        let (digits, rest) = self.0.split_at_checked(length)?;
        let digit = |unit: &u16| Some(unit.wrapping_sub(0x30)).filter(|digit| *digit < 10);
        let number = digits.iter().try_fold(0, |number, unit| Some(number * 10 + i64::from(digit(unit)?)))?;
        if rest.first().and_then(digit).is_some() || !range.contains(&number) { return None; }
        self.0 = rest;
        Some(number)
    }

    //~ Takes the word that is next: its first three letters in lower case, filled
    //~ with NUL, and its length.
    fn word(&mut self) -> ([u8; 3], usize) {
        let length = self.0.iter().take_while(|unit| smelt_date_word_unit(**unit)).count();
        let (word, rest) = self.0.split_at(length);
        self.0 = rest;
        (::std::array::from_fn(|at| word.get(at).map_or(0, |unit| u8::try_from(unit | 0x20).unwrap_or(u8::MAX))), length)
    }

    //~ Takes the text in parentheses that is next, with those inside it.
    fn skip_parentheses(&mut self) {
        let mut open = 0;
        while let Some((&unit, rest)) = self.0.split_first() {
            if unit == u16::from(b'(') { open += 1; } else if unit == u16::from(b')') { open -= 1; }
            self.0 = rest;
            if open == 0 { return; }
        }
    }
}

/// Whether `unit` belongs to a word: `A` and every unit after it, except white space.
//~ The two line terminators past ASCII are no white space to V8 here.
const fn smelt_date_word_unit(unit: u16) -> bool { unit >= 0x41 && (!js_is_white_space(unit) || matches!(unit, 0x2028 | 0x2029)) }

/// The milliseconds the `length` digits after a decimal point mean: the first three.
const fn smelt_date_milliseconds(number: i64, length: usize) -> i64 {
    match length { 1 => number * 100, 2 => number * 10, 3 => number, 4..=8 => number / [10, 100, 1_000, 10_000, 100_000][length - 4], _ => number / 1_000_000 }
}

/// `MakeDate` and `TimeClip` of a year, a month from 1 and a day, a time of day
/// and the seconds its zone is ahead of UTC; without them it is local time.
fn smelt_date_time_value([year, month, date]: [i64; 3], [hour, minute, second, milli]: [i64; 4], offset: Option<i64>) -> Option<f64> {
    //~ Past every date, and small enough not to overflow below.
    if year.abs() > 1_000_000 { return None; }
    let time = (smelt_date_days(year, month) + date - 1) * 86_400_000 + hour * 3_600_000 + minute * 60_000 + second * 1_000 + milli;
    let time = offset.map_or_else(|| smelt_date_utc_from_local(time), |offset| time - offset * 1_000);
    //~ No local time there (`i64::MIN`) is also outside.
    (-8_640_000_000_000_000..=8_640_000_000_000_000).contains(&time).then_some(time as f64)
}
// @smelt:item-end
