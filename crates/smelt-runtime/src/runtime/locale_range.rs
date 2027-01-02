// The text of a span of time: `formatRange`.
//
// CLDR has patterns for a span by its fields and by the largest field in which its
// ends differ, "MMM d – d". The choice among them is ICU's (`dtitvfmt.cpp`,
// `dtitvinf.cpp`). The compiler makes it for a format that is written out.

// @smelt:item SmeltDateRange when locale_range
/// How one format writes a span.
struct SmeltDateRange<'a> {
    /// For each of `SMELT_RANGE_FIELDS` the pattern of spans whose ends first differ there. With a `^` in front it is
    /// the pattern of each end, for `between`; an empty one leaves that to `each`.
    patterns: [&'a str; 7],
    each: &'a str,
    /// "{0} – {1}".
    between: &'a str,
    /// The pattern of the day and that of the time, and how the two stand together, for a span within a day.
    within_day: Option<[&'a str; 3]>,
}

/// The choice of `SmeltDateRange`, with the texts it is made of.
struct SmeltRangeChoice { patterns: [String; 7], each: String, between: String, within_day: Option<[String; 3]> }

const SMELT_RANGE_FIELDS: [char; 7] = ['G', 'y', 'M', 'd', 'a', 'h', 'm'];

/// How small the unit of a letter is: a pattern shows the difference of two dates if it has a letter as small as that.
fn smelt_pattern_unit(letter: char) -> usize {
    match letter { 'G' => 0, 'y' | 'Y' | 'u' | 'U' | 'r' => 1, 'M' | 'L' | 'Q' | 'q' | 'w' => 2, 'd' | 'E' | 'e' | 'c' | 'D' | 'F' | 'W' | 'g' => 3, 'a' => 4, 'h' | 'H' | 'k' | 'K' => 5, 'm' => 6, 's' => 7, 'S' | 'A' => 8, _ => 0 }
}

fn smelt_pattern_shows(pattern: &str, unit: usize) -> bool {
    smelt_pattern_runs(pattern).iter().any(|run| matches!(run, SmeltPatternRun::Field(letter, _) if smelt_pattern_unit(*letter) >= unit))
}

/// A piece of a span's text: its type, its text, the letter of its field, and the end of the span it is from.
struct SmeltRangePiece { kind: &'static str, text: String, letter: char, of: &'static str }

impl SmeltDateStyle<'_> {
    /// The pieces of the text for the span between two times, each with its offset from UTC in ms.
    fn range(&self, range: &SmeltDateRange<'_>, ends: [(f64, i64); 2], zone: [&dyn Fn(char, usize) -> String; 2]) -> Vec<SmeltRangePiece> {
        //~ A span has the plain numerals.
        let plain = Self { numerals: "", ..*self };
        //~ The format does not show that they differ.
        let single = || {
            let mut pieces = Vec::new();
            self.lettered_pieces(self.pattern, ends[0].0, ends[0].1, zone[0], &mut |kind, letter, text| pieces.push(SmeltRangePiece { kind, text: text.to_owned(), letter, of: "shared" }));
            pieces
        };
        let mut pieces = Vec::new();
        let mut put = |pattern: &str, end: usize| {
            let (time, offset) = ends[end];
            plain.lettered_pieces(pattern, time, offset, zone[end], &mut |kind, letter, text| pieces.push(SmeltRangePiece { kind, text: text.to_owned(), letter, of: "shared" }));
        };
        let fields = ends.map(|(time, offset)| {
            let local = time as i64 + offset;
            let (date, of_day) = (self.calendar_date(local.div_euclid(86_400_000)), local.rem_euclid(86_400_000));
            [date.era as i64, date.year, date.month as i64, date.day, of_day / 43_200_000, of_day / 3_600_000, of_day / 60_000, of_day / 1_000, of_day]
        });
        let unit = (0..9).find(|unit| fields[0][*unit] != fields[1][*unit]);
        let pattern = unit.and_then(|unit| range.patterns.get(unit).copied()).unwrap_or_default();
        let Some(unit) = unit.filter(|unit| !pattern.is_empty() || smelt_pattern_shows(range.each, *unit)) else { return single() };
        if let Some(both) = (!pattern.is_empty() && !pattern.starts_with('^')).then_some(pattern) {
            //~ The second end starts with the first field that comes again.
            let mut seen = Vec::new();
            let mut at = 0;
            for run in smelt_pattern_runs(both) {
                match run { SmeltPatternRun::Field(letter, _) if seen.contains(&letter) => break, SmeltPatternRun::Field(letter, count) => { seen.push(letter); at += count; } SmeltPatternRun::Text(text) => at += text.len() }
            }
            put(&both[..at], 0);
            put(&both[at..], 1);
        } else {
            let each = pattern.strip_prefix('^').unwrap_or(range.each);
            let (before, each, after) = match range.within_day.filter(|_| unit > 3) {
                //~ The day is written once.
                Some([day, time, glue]) => { let (before, after) = glue.split_once("{0}").unwrap_or((glue, "")); (before.replace("{1}", day), time, after.replace("{1}", day)) }
                None => (String::new(), each, String::new()),
            };
            put(&before, 0);
            let (first, rest) = range.between.split_once("{0}").unwrap_or_default();
            let (middle, last) = rest.split_once("{1}").unwrap_or_default();
            for (text, end) in [(first, None), (each, Some(0)), (middle, None), (each, Some(1)), (last, None)] {
                match end { Some(end) => put(each, end), None if text.is_empty() => {} None => put(&format!("'{text}'"), 0) }
            }
            put(&after, 0);
        }
        //~ An end is what stands between the first and the last field that both ends have.
        let mut spans = [None::<(usize, usize)>; 2];
        for first in 0..pieces.len() {
            //~ A calendar may have no name for an era: that is no field.
            if pieces[first].text.is_empty() { continue; }
            let Some(second) = (first + 1..pieces.len()).find(|second| pieces[*second].kind != "literal" && pieces[*second].letter == pieces[first].letter) else { continue };
            for (span, at) in spans.iter_mut().zip([first, second]) { *span = Some(span.map_or((at, at), |(from, to)| (from.min(at), to.max(at)))); }
        }
        if spans[0].is_none() { return single(); }
        for (span, name) in spans.into_iter().zip(["startRange", "endRange"]) { if let Some((from, to)) = span { for piece in &mut pieces[from..=to] { piece.of = name; } } }
        pieces
    }
}
// @smelt:item-end

// @smelt:item smelt_date_range when locale_range_choice
/// How many letters of each kind a skeleton has.
fn smelt_letter_counts(skeleton: &str) -> [i32; 128] {
    let mut counts = [0; 128];
    for letter in skeleton.bytes() { counts[usize::from(letter) % 128] += 1; }
    counts
}

/// The span patterns of a locale: `yMMMd/d MMM d – d, y`.
struct SmeltRangeTable<'a> { entries: Vec<(&'a str, &'a str, &'a str)> }

impl SmeltRangeTable<'_> {
    fn pattern(&self, skeleton: &str, field: char) -> Option<String> {
        self.entries.iter().find(|(own, letter, _)| *own == skeleton && (letter.starts_with(field) || field == 'h' && *letter == "H" || field == 'a' && *letter == "B")).map(|(_, _, pattern)| (*pattern).to_owned())
    }

    /// The nearest skeleton, and what it lacks: -1 for a field, 1 for a width, 2 for a letter that stands for another.
    fn nearest(&self, asked: &str) -> Option<(String, i32)> {
        let plain: String = asked.chars().filter_map(|letter| match letter { 'z' => Some('v'), 'k' => Some('H'), 'K' => Some('h'), 'a' | 'b' => None, _ => Some(letter) }).collect();
        let wanted = smelt_letter_counts(&plain);
        let mut best: Option<(i32, &str, i32)> = None;
        for (skeleton, ..) in &self.entries {
            let has = smelt_letter_counts(skeleton);
            let (mut distance, mut lacks) = (0, 1);
            for letter in 0..128 {
                let (asked, has) = (wanted[letter], has[letter]);
                if asked == has { continue; }
                if asked == 0 || has == 0 { lacks = -1; distance += 0x1000; }
                else if letter == usize::from(b'M') && (asked <= 2) != (has <= 2) { distance += 0x100; }
                else { distance += (asked - has).abs(); }
            }
            if distance == 0 { lacks = 0; }
            if best.is_none_or(|(least, ..)| distance < least) { best = Some((distance, skeleton, lacks)); }
        }
        best.map(|(_, skeleton, lacks)| (skeleton.to_owned(), if plain != asked && lacks != -1 { 2 } else { lacks }))
    }
}

/// `pattern`, of the skeleton `own`, with the widths and letters of the skeleton `asked`.
fn smelt_range_pattern(pattern: &str, asked: &str, own: &str, lacks: i32) -> String {
    if lacks == 0 { return pattern.to_owned(); }
    let (wanted, mut has) = (smelt_letter_counts(asked), smelt_letter_counts(own));
    for letter in *b"aB" { let count = &mut has[usize::from(letter)]; *count = (*count).max(1); }
    smelt_pattern_runs(pattern).into_iter().map(|run| {
        let (letter, count) = match run { SmeltPatternRun::Text(text) => return text.to_owned(), SmeltPatternRun::Field(letter, count) => (letter, count) };
        let letter = match letter { 'v' if asked.contains('z') => 'z', 'H' if asked.contains('k') => 'k', 'h' if asked.contains('K') => 'K', 'a' if asked.contains('b') => 'b', _ => letter };
        let place = match letter { 'L' => b'M', 'z' if lacks == 2 => b'v', 'k' => b'H', 'K' => b'h', _ => letter as u8 };
        let asked_count = wanted[usize::from(letter as u8)].max(wanted[usize::from(place)]);
        let count = if has[usize::from(place)] == count as i32 && asked_count > count as i32 { asked_count as usize } else { count };
        letter.to_string().repeat(count)
    }).collect()
}

/// How the format with `pattern` writes spans in the locale `tag`, whose own patterns are `known`.
fn smelt_date_range(table: &SmeltLocaleTable, tag: &str, calendar: &str, known: SmeltDatePatterns, pattern: &str) -> SmeltRangeChoice {
    //~ The nearest locale's pattern for a skeleton stands.
    let lists: Vec<_> = table.each(tag, &format!("{calendar}.interval"));
    let between = lists.iter().flat_map(|list| list.split('|')).find_map(|entry| entry.strip_prefix("fallback ")).unwrap_or("{0} \u{2013} {1}");
    let ranges = SmeltRangeTable { entries: lists.iter().flat_map(|list| list.split('|')).filter_map(|entry| { let (key, pattern) = entry.split_once(' ')?; let (skeleton, field) = key.split_once('/')?; Some((skeleton, field, pattern)) }).collect() };
    let known = SmeltDatePatterns { own_hours: true, ..known };
    let glue: Vec<_> = table.get(tag, "gr.glue").unwrap_or_default().split('|').collect();
    let mut runs: Vec<(char, usize)> = smelt_pattern_runs(pattern).into_iter().filter_map(|run| match run { SmeltPatternRun::Field(letter, count) => Some((letter, count)), SmeltPatternRun::Text(_) => None }).collect();
    runs.sort_by_key(|(letter, _)| smelt_pattern_field(*letter));
    //~ ICU has no place for an offset in a span's time: only the patterns made of all the fields show it.
    let part = |time: bool, normal: bool| -> String {
        runs.iter().filter(|(letter, _)| *letter != 'O' && (smelt_pattern_field(*letter) >= SMELT_FIRST_OF_TIME) == time).map(|(letter, count)| {
            let count = match letter { 'd' | 'h' | 'H' | 'k' | 'K' | 'm' | 'z' | 'v' if normal => 1, 'M' if normal && *count < 3 => 1, 'E' if normal && *count <= 3 => 1, 'a' if normal => 0, _ => *count };
            letter.to_string().repeat(count)
        }).collect()
    };
    let (date, time, normal_date, normal_time) = (part(false, false), part(true, false), part(false, true), part(true, true));
    //~ The width of an hour is left to the locale.
    let one_hour = |skeleton: &str| skeleton.replace("HH", "H").replace("hh", "h").replace("KK", "K").replace("kk", "k");
    let offset: String = runs.iter().filter(|(letter, _)| *letter == 'O').map(|(letter, count)| letter.to_string().repeat(*count)).collect();
    let (whole, time) = (date.clone() + &time + &offset, one_hour(&time));
    let mut found: [String; 7] = ::std::array::from_fn(|_| String::new());
    let clock = runs.iter().find(|(letter, _)| smelt_pattern_field(*letter) == SMELT_HOUR).map_or('H', |(letter, _)| *letter);
    let choose = |skeleton: &str| smelt_pattern_with_clock(&known.choose(skeleton), clock);
    let full = |skeleton: &str| format!("^{}", choose(skeleton));
    //~ ICU joins the two as it joins a Gregorian date and a time of medium length, whatever they are.
    let within_day = (!date.is_empty() && !time.is_empty()).then(|| [choose(&normal_date), choose(&normal_time), glue.get(2).map_or("{1} {0}", |glue| glue).to_owned()]);
    let skeleton = if time.is_empty() { &normal_date } else { &normal_time };
    let mut nearest = ranges.nearest(skeleton).filter(|(_, lacks)| *lacks != -1);
    if let Some((best, lacks)) = nearest.as_mut() {
        let (mut asked, mut lacks) = (skeleton.clone(), *lacks);
        for field in if time.is_empty() { ['d', 'M', 'y', 'G'].iter() } else { ['m', 'h', 'a'].iter() } {
            let place = SMELT_RANGE_FIELDS.iter().position(|own| own == field).unwrap_or_default();
            if let Some(pattern) = ranges.pattern(best, *field) { found[place] = smelt_range_pattern(&pattern, &asked, best, lacks); continue; }
            if !smelt_pattern_shows(best, place) { continue; }
            if *field == 'a' { if let Some(pattern) = ranges.pattern(best, 'h') { found[place] = smelt_range_pattern(&pattern, &asked, best, lacks); } continue; }
            if !time.is_empty() || *field == 'd' { continue; }
            //~ No pattern for a change of the year in "MMMd": the one of "yMMMd" has it.
            let (wider, mut own) = (format!("{field}{asked}"), format!("{field}{best}"));
            let mut pattern = ranges.pattern(&own, *field);
            if pattern.is_none() && lacks == 0 && let Some((other, other_lacks)) = ranges.nearest(&own).filter(|(_, lacks)| *lacks != -1) {
                pattern = ranges.pattern(&other, *field);
                (own, lacks) = (other, other_lacks);
            }
            if let Some(pattern) = pattern {
                found[place] = smelt_range_pattern(&pattern, &wider, &own, lacks);
                if *field == 'M' { (asked, *best) = (wider, own); }
            }
        }
    }
    if date.is_empty() && !time.is_empty() {
        //~ Times of two days: each end with its day.
        for (place, more) in [(3, "yMd"), (2, "yMd"), (1, "yMd"), (0, "GyMd")] { found[place] = full(&format!("{more}{time}")); }
    } else if let Some([.., glue]) = within_day.as_ref().filter(|_| nearest.is_some()) {
        let mut skeleton = whole.clone();
        for (place, letter) in [(3, 'd'), (2, 'M'), (1, 'y'), (0, 'G')] { if !date.contains(letter) { skeleton.insert(0, letter); found[place] = full(&skeleton); } }
        let day = choose(&date);
        for pattern in &mut found[4..] { if !pattern.is_empty() { *pattern = glue.replace("{1}", &day).replace("{0}", pattern); } }
    }
    SmeltRangeChoice { patterns: found, each: choose(&whole), between: between.to_owned(), within_day }
}
// @smelt:item-end
