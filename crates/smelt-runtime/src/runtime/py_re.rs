// Python's `re`: patterns and matches, on the `fancy-regex` engine.

// @smelt:item SmeltPyPattern when py_re
/// How the engine is asked to match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
enum SmeltPySearch {
    /// Anywhere from the position on.
    Anywhere,
    /// Anywhere, but not an empty match at the position itself.
    PastEmpty,
    /// At the position.
    Here,
    /// From the position to the end of the text.
    Whole,
}

/// One pattern, with the engine's programs for it, each built when first needed.
struct SmeltPyPatternState {
    source: String,
    given: u32,
    text: SmeltPyPatternText,
    programs: [::std::cell::OnceCell<fancy_regex::Regex>; 12],
}

/// An `re.Pattern`.
#[derive(Clone)]
struct SmeltPyPattern(::std::rc::Rc<SmeltPyPatternState>);

/// Where each group of a match is, in bytes; group 0 is the match.
type SmeltPySpans = Vec<Option<(usize, usize)>>;

impl SmeltPyPatternError {
    /// The exception `CPython` raises about this text.
    fn raised(self, about: &str) -> Box<dyn ::std::error::Error> {
        let pattern = |text: &str| smelt_py_error(&["PatternError", "Exception", "BaseException"], text);
        match self {
            Self::Pattern(message, None) => pattern(&message),
            Self::Pattern(message, Some(position)) => {
                let before: String = about.chars().take(position).collect();
                let place = if about.contains('\n') {
                    let column = before.chars().rev().take_while(|letter| *letter != '\n').count().saturating_add(1);
                    format!(" (line {}, column {column})", before.matches('\n').count().saturating_add(1))
                } else { String::new() };
                pattern(&format!("{message} at position {position}{place}"))
            }
            Self::Overflow => smelt_py_error(&["OverflowError", "ArithmeticError", "Exception", "BaseException"], "the repetition number is too large"),
            Self::Flags(message) => smelt_py_value_error(message),
            Self::Engine(message) => pattern(&format!("this pattern cannot be run here: {message}")),
        }
    }
}

thread_local! {
    /// The patterns built so far, by their text and flags.
    static SMELT_PY_PATTERNS: ::std::cell::RefCell<::std::collections::HashMap<(String, u32), SmeltPyPattern>> = ::std::cell::RefCell::default();
}

#[allow(dead_code)]
//~ Compiled-program budget for one pattern. The engine's default of 10 MiB is for
//~ patterns from untrusted input, and `X{0,4096}` already passes it; without any
//~ budget a runaway pattern would use up the memory instead of raising.
const SMELT_PY_PATTERN_SIZE_LIMIT: usize = 64 * 1024 * 1024;

impl SmeltPyPattern {
    //~ `re.compile(source, flags)`, and what each function of `re` does first.
    fn compile(source: &str, flags: &SmeltPyInt) -> Result<Self, Box<dyn ::std::error::Error>> {
        let flags = u32::try_from(flags.to_i64_saturating()).unwrap_or(0);
        let key = (source.to_owned(), flags);
        if let Some(known) = SMELT_PY_PATTERNS.with(|known| known.borrow().get(&key).cloned()) { return Ok(known); }
        let pattern = Self::read(source, flags).map_err(|error| error.raised(source))?;
        SMELT_PY_PATTERNS.with(|known| known.borrow_mut().insert(key, pattern.clone()));
        Ok(pattern)
    }
    //~ A pattern where its text is accepted too.
    fn recompile(&self, flags: &SmeltPyInt) -> Result<Self, Box<dyn ::std::error::Error>> {
        if flags.to_i64_saturating() != 0 { return Err(smelt_py_value_error("cannot process flags argument with a compiled pattern")); }
        Ok(self.clone())
    }

    fn read(source: &str, flags: u32) -> Result<Self, SmeltPyPatternError> {
        let text = SmeltPyPatternReader::read(source, flags, SmeltPyTextNeeds::default())?;
        let pattern = Self(::std::rc::Rc::new(SmeltPyPatternState { source: source.to_owned(), given: flags, text, programs: ::std::default::Default::default() }));
        pattern.program(SmeltPyTextNeeds::default(), SmeltPySearch::Anywhere)?;
        Ok(pattern)
    }

    fn program(&self, needs: SmeltPyTextNeeds, search: SmeltPySearch) -> Result<&fancy_regex::Regex, SmeltPyPatternError> {
        let kind = match search { SmeltPySearch::Anywhere | SmeltPySearch::Here => 0, SmeltPySearch::PastEmpty => 1, SmeltPySearch::Whole => 2 };
        let place = &self.0.programs[kind * 4 + usize::from(needs.last_newline) * 2 + usize::from(needs.wide_words)];
        if let Some(program) = place.get() { return Ok(program); }
        let SmeltPyPatternText { engine: text, ascii_references, .. } = SmeltPyPatternReader::read(&self.0.source, self.0.given, needs)?;
        let text = match search {
            SmeltPySearch::Anywhere | SmeltPySearch::Here => text,
            SmeltPySearch::PastEmpty => format!("(?:{text})(?!\\G)"),
            SmeltPySearch::Whole => format!("(?:{text})\\z"),
        };
        //~ Python compares the small letters, where the engine would fold the case.
        let lower: fn(char) -> char = if ascii_references { |letter| letter.to_ascii_lowercase() } else { |letter| letter.to_lowercase().next().unwrap_or(letter) };
        let program = fancy_regex::RegexBuilder::new(&text).backtrack_limit(usize::MAX).delegate_size_limit(SMELT_PY_PATTERN_SIZE_LIMIT).backref_fold(Some(lower)).seek(true).build();
        let program = program.map_err(|error| SmeltPyPatternError::Engine(error.to_string()))?;
        Ok(place.get_or_init(|| program))
    }

    /// Where the first match from `start` on is.
    fn spans(&self, text: &str, is_ascii: bool, start: usize, search: SmeltPySearch) -> Result<Option<SmeltPySpans>, Box<dyn ::std::error::Error>> {
        let needs = SmeltPyTextNeeds { last_newline: text.ends_with('\n'), wide_words: !is_ascii };
        let program = self.program(needs, search).map_err(|error| error.raised(&self.0.source))?;
        let input = fancy_regex::RegexInput::new(text).from_pos(start).anchored(matches!(search, SmeltPySearch::Here | SmeltPySearch::Whole));
        let found = if self.0.text.names.is_empty() {
            program.find_input(input).map(|found| found.map(|part| vec![Some((part.start(), part.end()))]))
        } else {
            program.captures_input(input).map(|found| found.map(|groups| (0..groups.len()).map(|group| groups.get(group).map(|part| (part.start(), part.end()))).collect()))
        };
        found.map_err(|error| SmeltPyPatternError::Engine(error.to_string()).raised(&self.0.source))
    }

    fn first(&self, text: &str, pos: &SmeltPyInt, endpos: &SmeltPyInt, search: SmeltPySearch) -> Result<Option<SmeltPyMatch>, Box<dyn ::std::error::Error>> {
        //~ A text searched from its start is copied for a match only.
        if pos.to_i64_saturating() <= 0 && SmeltPyPart::is_past(text, endpos) {
            let found = self.spans(text, text.is_ascii(), 0, search)?;
            return Ok(found.map(|spans| SmeltPyMatch::new(self, &SmeltPySubject::of(text), spans, &SmeltPyPart::whole(text))));
        }
        let subject = SmeltPySubject::of(text);
        let part = SmeltPyPart::of(&subject, pos, endpos);
        let Some(start) = part.start else { return Ok(None) };
        let found = self.spans(text.get(..part.end).unwrap_or(text), subject.is_ascii, start, search)?;
        Ok(found.map(|spans| SmeltPyMatch::new(self, &subject, spans, &part)))
    }
    //~ In the whole text; the functions with `_in` take `pos` and `endpos`.
    fn search(&self, text: &str) -> Result<Option<SmeltPyMatch>, Box<dyn ::std::error::Error>> { self.search_in(text, &0i64.into(), &i64::MAX.into()) }
    fn match_start(&self, text: &str) -> Result<Option<SmeltPyMatch>, Box<dyn ::std::error::Error>> { self.match_start_in(text, &0i64.into(), &i64::MAX.into()) }
    fn full_match(&self, text: &str) -> Result<Option<SmeltPyMatch>, Box<dyn ::std::error::Error>> { self.full_match_in(text, &0i64.into(), &i64::MAX.into()) }
    fn search_in(&self, text: &str, pos: &SmeltPyInt, endpos: &SmeltPyInt) -> Result<Option<SmeltPyMatch>, Box<dyn ::std::error::Error>> { self.first(text, pos, endpos, SmeltPySearch::Anywhere) }
    fn match_start_in(&self, text: &str, pos: &SmeltPyInt, endpos: &SmeltPyInt) -> Result<Option<SmeltPyMatch>, Box<dyn ::std::error::Error>> { self.first(text, pos, endpos, SmeltPySearch::Here) }
    fn full_match_in(&self, text: &str, pos: &SmeltPyInt, endpos: &SmeltPyInt) -> Result<Option<SmeltPyMatch>, Box<dyn ::std::error::Error>> { self.first(text, pos, endpos, SmeltPySearch::Whole) }

    fn matches(&self, text: &str, pos: &SmeltPyInt, endpos: &SmeltPyInt) -> SmeltPyMatches {
        let text = SmeltPySubject::of(text);
        let part = SmeltPyPart::of(&text, pos, endpos);
        SmeltPyMatches { pattern: self.clone(), text, start: part.start.unwrap_or(0), past_empty: false, done: part.start.is_none(), part }
    }
    fn all_spans(&self, text: &str) -> SmeltPyMatches { self.matches(text, &0i64.into(), &i64::MAX.into()) }
    //~ `re.finditer`, each match found when it is asked for.
    // @smelt:if iterator_result
    fn find_iter(&self, text: &str) -> SmeltGenerator<SmeltPyMatch, (), ()> { smelt_py_iterator(self.all_spans(text)) }
    fn find_iter_in(&self, text: &str, pos: &SmeltPyInt, endpos: &SmeltPyInt) -> SmeltGenerator<SmeltPyMatch, (), ()> { smelt_py_iterator(self.matches(text, pos, endpos)) }
    // @smelt:end
    //~ `re.findall`: the group's text, the match's without a group, or the texts of all groups.
    fn find_all<T: SmeltPyGroupTexts>(&self, text: &str) -> Result<SmeltList<T>, Box<dyn ::std::error::Error>> { self.find_all_in(text, &0i64.into(), &i64::MAX.into()) }
    fn find_all_in<T: SmeltPyGroupTexts>(&self, text: &str, pos: &SmeltPyInt, endpos: &SmeltPyInt) -> Result<SmeltList<T>, Box<dyn ::std::error::Error>> {
        let mut matches = self.matches(text, pos, endpos);
        let mut found = Vec::new();
        while let Some(spans) = matches.next_spans()? {
            let groups = if spans.len() > 1 { spans.get(1..).unwrap_or_default() } else { &spans };
            found.push(T::of_texts(&mut groups.iter().map(|span| span.and_then(|(start, end)| text.get(start..end)).unwrap_or("").to_owned())));
        }
        Ok(SmeltList::new(found))
    }
    //~ `re.split`: the text between matches, with the groups of each match.
    fn split(&self, text: &str, most: &SmeltPyInt) -> Result<Vec<Option<String>>, Box<dyn ::std::error::Error>> {
        let (mut parts, mut last, mut left) = (Vec::new(), 0, SmeltPyMatches::count(most));
        let mut matches = self.all_spans(text);
        while left > 0 && let Some(spans) = matches.next_spans()? {
            let mut spans = spans.into_iter();
            let Some((start, end)) = spans.next().flatten() else { break };
            parts.push(text.get(last..start).map(str::to_owned));
            parts.extend(spans.map(|span| span.and_then(|(start, end)| text.get(start..end)).map(str::to_owned)));
            last = end;
            left = left.saturating_sub(1);
        }
        parts.push(text.get(last..).map(str::to_owned));
        Ok(parts)
    }
    // @smelt:if py_value
    fn split_held(&self, text: &str, most: &SmeltPyInt) -> Result<SmeltList<SmeltPyValue>, Box<dyn ::std::error::Error>> { Ok(SmeltList::new(self.split(text, most)?.into_iter().map(SmeltPyTyped::into_py_value).collect())) }
    // @smelt:end
    //~ The same of a pattern whose groups all take part in each match.
    fn split_plain(&self, text: &str, most: &SmeltPyInt) -> Result<SmeltList<String>, Box<dyn ::std::error::Error>> { Ok(SmeltList::new(self.split(text, most)?.into_iter().flatten().collect())) }
    /// The text with each match replaced by what `write` adds, and how many there were.
    fn replaced(&self, text: &str, most: &SmeltPyInt, mut write: impl FnMut(&SmeltPyMatches, SmeltPySpans, &mut String) -> Result<(), Box<dyn ::std::error::Error>>) -> Result<(String, SmeltPyInt), Box<dyn ::std::error::Error>> {
        let (mut out, mut last, mut done, most) = (String::with_capacity(text.len()), 0, 0usize, SmeltPyMatches::count(most));
        let mut matches = self.all_spans(text);
        while done < most && let Some(spans) = matches.next_spans()? {
            let Some((start, end)) = spans.first().copied().flatten() else { break };
            out.push_str(text.get(last..start).unwrap_or(""));
            write(&matches, spans, &mut out)?;
            last = end;
            done = done.saturating_add(1);
        }
        out.push_str(text.get(last..).unwrap_or(""));
        Ok((out, done.into()))
    }
    //~ `re.subn` with a template.
    fn subn(&self, template: &str, text: &str, most: &SmeltPyInt) -> Result<(String, SmeltPyInt), Box<dyn ::std::error::Error>> {
        let template = SmeltPyTemplate::read(template, self)?;
        self.replaced(text, most, |_, spans, out| { template.write(text, &spans, out); Ok(()) })
    }
    fn sub(&self, template: &str, text: &str, most: &SmeltPyInt) -> Result<String, Box<dyn ::std::error::Error>> { Ok(self.subn(template, text, most)?.0) }
    //~ `re.subn` with a function of the match.
    fn subn_with<R: SmeltPyReplacement>(&self, replace: &dyn Fn(SmeltPyMatch) -> R, text: &str, most: &SmeltPyInt) -> Result<(String, SmeltPyInt), Box<dyn ::std::error::Error>> {
        self.replaced(text, most, |matches, spans, out| { out.push_str(&replace(matches.found(spans)).text()?); Ok(()) })
    }
    fn sub_with<R: SmeltPyReplacement>(&self, replace: &dyn Fn(SmeltPyMatch) -> R, text: &str, most: &SmeltPyInt) -> Result<String, Box<dyn ::std::error::Error>> { Ok(self.subn_with(replace, text, most)?.0) }

    fn source(&self) -> String { self.0.source.clone() }
    fn flags(&self) -> SmeltPyInt { i64::from(self.0.text.flags).into() }
    fn group_count(&self) -> SmeltPyInt { self.0.text.names.len().into() }
    fn group_index(&self) -> SmeltRecord<String, SmeltPyInt> { self.named_groups().map(|(name, group)| (name.clone(), group.into())).collect() }
    fn named_groups(&self) -> impl Iterator<Item = (&String, usize)> { self.0.text.names.iter().zip(1usize..).filter_map(|(name, group)| Some((name.as_ref()?, group))) }

    /// The group a number or a name stands for.
    fn group_of(&self, group: &SmeltPyInt) -> Result<usize, Box<dyn ::std::error::Error>> {
        usize::try_from(group.to_i64_saturating()).ok().filter(|group| *group <= self.0.text.names.len()).ok_or_else(smelt_py_no_such_group)
    }
    fn group_called(&self, name: &str) -> Result<usize, Box<dyn ::std::error::Error>> {
        self.named_groups().find(|(known, _)| *known == name).map(|(_, group)| group).ok_or_else(smelt_py_no_such_group)
    }
}

/// Raises `IndexError`: a match has no such group.
fn smelt_py_no_such_group() -> Box<dyn ::std::error::Error> { smelt_py_error(&["IndexError", "LookupError", "Exception", "BaseException"], "no such group") }

/// Two patterns are equal when they are written alike.
impl PartialEq for SmeltPyPattern { fn eq(&self, other: &Self) -> bool { self.0.source == other.0.source && self.0.text.flags == other.0.text.flags } }
impl Eq for SmeltPyPattern {}
impl ::std::hash::Hash for SmeltPyPattern { fn hash<H: ::std::hash::Hasher>(&self, state: &mut H) { (&self.0.source, self.0.text.flags).hash(state); } }

impl SmeltPyRepr for SmeltPyPattern {
    fn py_repr(&self) -> String {
        let names: Vec<&str> = [(2, "re.IGNORECASE"), (8, "re.MULTILINE"), (16, "re.DOTALL"), (64, "re.VERBOSE"), (128, "re.DEBUG"), (256, "re.ASCII")]
            .into_iter().filter(|(flag, _)| self.0.text.flags & flag != 0).map(|(_, name)| name).collect();
        let shown: String = self.0.source.py_repr().chars().take(200).collect();
        if names.is_empty() { format!("re.compile({shown})") } else { format!("re.compile({shown}, {})", names.join("|")) }
    }
}

/// The part of a text a search looks at: `pos` and `endpos`, as characters and as bytes.
#[derive(Clone, Copy)]
struct SmeltPyPart { pos: usize, endpos: usize, start: Option<usize>, end: usize }

impl SmeltPyPart {
    const fn whole(text: &str) -> Self { Self { pos: 0, endpos: usize::MAX, start: Some(0), end: text.len() } }
    fn clamped(position: &SmeltPyInt) -> usize { usize::try_from(position.to_i64_saturating()).unwrap_or(0) }
    //~ No text has more characters than bytes.
    fn is_past(text: &str, position: &SmeltPyInt) -> bool { Self::clamped(position) >= text.len() }
    fn of(subject: &SmeltPySubject, pos: &SmeltPyInt, endpos: &SmeltPyInt) -> Self {
        let text = &subject.text;
        let (endpos, end) = if Self::is_past(text, endpos) { (usize::MAX, text.len()) } else { subject.place(Self::clamped(endpos)) };
        let (pos, start) = subject.place(Self::clamped(pos));
        Self { pos, endpos, start: Some(start).filter(|start| *start <= end), end }
    }
}

/// A text that is searched. `CPython` counts its places in characters, and the
/// engine in bytes.
struct SmeltPySubject {
    text: ::std::rc::Rc<str>,
    is_ascii: bool,
    /// The place asked for last, in characters and in bytes: a scanner asks for
    /// the next one from there.
    near: ::std::cell::Cell<(usize, usize)>,
}

/// From this many bytes on, the text searched last is kept for the next search.
const SMELT_PY_KEPT_SUBJECT: usize = 256;

thread_local! {
    /// The long text searched last: a scanner searches one text from many places.
    static SMELT_PY_SUBJECT: ::std::cell::RefCell<Option<::std::rc::Rc<SmeltPySubject>>> = const { ::std::cell::RefCell::new(None) };
}

impl SmeltPySubject {
    fn of(text: &str) -> ::std::rc::Rc<Self> {
        let made = || ::std::rc::Rc::new(Self { text: text.into(), is_ascii: text.is_ascii(), near: ::std::cell::Cell::default() });
        if text.len() < SMELT_PY_KEPT_SUBJECT { return made(); }
        SMELT_PY_SUBJECT.with(|last| {
            let mut last = last.borrow_mut();
            if last.as_ref().is_none_or(|known| *known.text != *text) { *last = Some(made()); }
            last.clone().unwrap_or_else(made)
        })
    }
    fn length(&self) -> usize { if self.is_ascii { self.text.len() } else { self.text.chars().count() } }
    /// The place of the character `position`, or the end of the text.
    fn place(&self, position: usize) -> (usize, usize) {
        if self.is_ascii { let place = position.min(self.text.len()); return (place, place); }
        let (characters, bytes) = Some(self.near.get()).filter(|near| near.0 <= position).unwrap_or_default();
        let mut after = self.text.get(bytes..).unwrap_or("").char_indices();
        let place = after.nth(position.saturating_sub(characters)).map_or_else(|| (self.length(), self.text.len()), |(at, _)| (position, bytes.saturating_add(at)));
        self.near.set(place);
        place
    }
    /// How many characters come before the place `byte`.
    fn characters(&self, byte: usize) -> usize {
        if self.is_ascii { return byte; }
        let (characters, bytes) = Some(self.near.get()).filter(|near| near.1 <= byte).unwrap_or_default();
        let place = characters.saturating_add(self.text.get(bytes..byte).unwrap_or("").chars().count());
        self.near.set((place, byte));
        place
    }
}

/// The matches of a pattern in a text, one after the other: an empty match may
/// touch the one before it, and not be at the place of an empty one.
struct SmeltPyMatches { pattern: SmeltPyPattern, text: ::std::rc::Rc<SmeltPySubject>, start: usize, past_empty: bool, done: bool, part: SmeltPyPart }

impl SmeltPyMatches {
    fn next_spans(&mut self) -> Result<Option<SmeltPySpans>, Box<dyn ::std::error::Error>> {
        if self.done { return Ok(None); }
        let search = if self.past_empty { SmeltPySearch::PastEmpty } else { SmeltPySearch::Anywhere };
        let found = self.pattern.spans(self.text.text.get(..self.part.end).unwrap_or(&self.text.text), self.text.is_ascii, self.start, search)?;
        match found.as_ref().and_then(|spans| spans.first().copied().flatten()) {
            Some((start, end)) => { self.past_empty = start == end; self.start = end; }
            None => self.done = true,
        }
        Ok(found)
    }
    fn found(&self, spans: SmeltPySpans) -> SmeltPyMatch { SmeltPyMatch::new(&self.pattern, &self.text, spans, &self.part) }
    /// How many matches a `count` or `maxsplit` allows: all for 0, none below.
    fn count(most: &SmeltPyInt) -> usize { match most.to_i64_saturating() { 0 => usize::MAX, most => usize::try_from(most).unwrap_or(0) } }
}

impl Iterator for SmeltPyMatches {
    type Item = SmeltPyMatch;
    //~ Only the engine's stack can give out here, which has no Python exception.
    fn next(&mut self) -> Option<SmeltPyMatch> { let spans = self.next_spans().unwrap_or_else(|error| panic!("{error}"))?; Some(self.found(spans)) }
}

/// What a function that replaces matches answers: a text, or why there is none.
trait SmeltPyReplacement { fn text(self) -> Result<String, Box<dyn ::std::error::Error>>; }
impl SmeltPyReplacement for String { fn text(self) -> Result<String, Box<dyn ::std::error::Error>> { Ok(self) } }
impl SmeltPyReplacement for Result<String, Box<dyn ::std::error::Error>> { fn text(self) -> Result<String, Box<dyn ::std::error::Error>> { self } }

/// The texts of a match's groups, in the shape `re.findall` lists them.
trait SmeltPyGroupTexts { fn of_texts(texts: &mut dyn Iterator<Item = String>) -> Self; }
impl SmeltPyGroupTexts for String { fn of_texts(texts: &mut dyn Iterator<Item = String>) -> Self { texts.next().unwrap_or_default() } }
macro_rules! smelt_py_group_texts {
    ($($text:ident)+) => { impl SmeltPyGroupTexts for ($(smelt_py_group_texts!(@ $text),)+) { fn of_texts(texts: &mut dyn Iterator<Item = String>) -> Self { $(let $text = texts.next().unwrap_or_default();)+ ($($text,)+) } } };
    (@ $text:ident) => { String };
}
smelt_py_group_texts!(a b);
smelt_py_group_texts!(a b c);
smelt_py_group_texts!(a b c d);
smelt_py_group_texts!(a b c d e);
smelt_py_group_texts!(a b c d e f);
smelt_py_group_texts!(a b c d e f g);
smelt_py_group_texts!(a b c d e f g h);
// @smelt:if py_value
impl SmeltPyGroupTexts for SmeltPyValue {
    //~ Of a pattern only the run knows: a text alone, more in a tuple.
    fn of_texts(texts: &mut dyn Iterator<Item = String>) -> Self {
        let first = texts.next().unwrap_or_default();
        let rest: Vec<String> = texts.collect();
        if rest.is_empty() { first.into_py_value() } else { SmeltPyTuple::new(SmeltList::new(::std::iter::once(first).chain(rest).collect())).into_py_value() }
    }
}
// @smelt:end

/// An `re.Match`.
#[derive(Clone)]
struct SmeltPyMatch(::std::rc::Rc<SmeltPyMatchState>);

struct SmeltPyMatchState { pattern: SmeltPyPattern, text: ::std::rc::Rc<SmeltPySubject>, spans: SmeltPySpans, part: SmeltPyPart }

#[allow(dead_code)]
impl SmeltPyMatch {
    fn new(pattern: &SmeltPyPattern, text: &::std::rc::Rc<SmeltPySubject>, spans: SmeltPySpans, part: &SmeltPyPart) -> Self {
        Self(::std::rc::Rc::new(SmeltPyMatchState { pattern: pattern.clone(), text: ::std::rc::Rc::clone(text), spans, part: *part }))
    }
    fn at(&self, group: usize) -> Option<(usize, usize)> { self.0.spans.get(group).copied().flatten() }
    fn text_at(&self, group: usize) -> Option<String> { self.at(group).and_then(|(start, end)| self.0.text.text.get(start..end)).map(str::to_owned) }
    //~ `m.group()`, which every match has.
    fn whole(&self) -> String { self.text_at(0).unwrap_or_default() }
    //~ A group that takes part in every match, which the compiler has checked.
    fn taken(&self, group: &SmeltPyInt) -> String { self.0.pattern.group_of(group).ok().and_then(|group| self.text_at(group)).unwrap_or_default() }
    fn taken_called(&self, name: &str) -> String { self.0.pattern.group_called(name).ok().and_then(|group| self.text_at(group)).unwrap_or_default() }
    fn taken_group_dict(&self) -> SmeltRecord<String, String> { self.group_dict_or("") }
    fn group_dict_or(&self, missing: &str) -> SmeltRecord<String, String> { self.0.pattern.named_groups().map(|(name, group)| (name.clone(), self.text_at(group).unwrap_or_else(|| missing.to_owned()))).collect() }
    fn taken_groups(&self) -> SmeltPyTuple<String> { self.groups_or("") }
    fn groups_or(&self, missing: &str) -> SmeltPyTuple<String> { SmeltPyTuple::new(SmeltList::new((1..self.0.spans.len()).map(|group| self.text_at(group).unwrap_or_else(|| missing.to_owned())).collect())) }
    //~ Of any other group: its text, or `None`.
    // @smelt:if py_value
    fn held(&self, group: usize) -> SmeltPyValue { self.text_at(group).into_py_value() }
    fn group(&self, group: &SmeltPyInt) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> { Ok(self.held(self.0.pattern.group_of(group)?)) }
    fn group_called(&self, name: &str) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> { Ok(self.held(self.0.pattern.group_called(name)?)) }
    fn groups(&self) -> SmeltPyTuple<SmeltPyValue> { SmeltPyTuple::new(SmeltList::new((1..self.0.spans.len()).map(|group| self.held(group)).collect())) }
    fn groups_at(&self, groups: &[&SmeltPyInt]) -> Result<SmeltPyTuple<SmeltPyValue>, Box<dyn ::std::error::Error>> { Ok(SmeltPyTuple::new(SmeltList::new(groups.iter().map(|group| self.group(group)).collect::<Result<_, _>>()?))) }
    fn groups_called(&self, names: &[&dyn AsRef<str>]) -> Result<SmeltPyTuple<SmeltPyValue>, Box<dyn ::std::error::Error>> { Ok(SmeltPyTuple::new(SmeltList::new(names.iter().map(|name| self.group_called((*name).as_ref())).collect::<Result<_, _>>()?))) }
    fn group_dict(&self) -> SmeltRecord<String, SmeltPyValue> { self.0.pattern.named_groups().map(|(name, group)| (name.clone(), self.held(group))).collect() }
    // @smelt:end

    fn span_at(&self, group: usize) -> (SmeltPyInt, SmeltPyInt) { self.at(group).map_or_else(|| ((-1i64).into(), (-1i64).into()), |(start, end)| (self.0.text.characters(start).into(), self.0.text.characters(end).into())) }
    fn span(&self, group: &SmeltPyInt) -> Result<(SmeltPyInt, SmeltPyInt), Box<dyn ::std::error::Error>> { Ok(self.span_at(self.0.pattern.group_of(group)?)) }
    fn span_called(&self, name: &str) -> Result<(SmeltPyInt, SmeltPyInt), Box<dyn ::std::error::Error>> { Ok(self.span_at(self.0.pattern.group_called(name)?)) }
    fn start(&self, group: &SmeltPyInt) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> { Ok(self.span(group)?.0) }
    fn start_called(&self, name: &str) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> { Ok(self.span_called(name)?.0) }
    fn end(&self, group: &SmeltPyInt) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> { Ok(self.span(group)?.1) }
    fn end_called(&self, name: &str) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> { Ok(self.span_called(name)?.1) }

    fn pos(&self) -> SmeltPyInt { self.0.part.pos.into() }
    fn endpos(&self) -> SmeltPyInt { self.0.part.endpos.min(self.0.text.length()).into() }
    fn string(&self) -> String { self.0.text.text.to_string() }
    fn pattern(&self) -> SmeltPyPattern { self.0.pattern.clone() }
    /// The group that closed last.
    fn last_group(&self) -> Option<usize> {
        let closing = &self.0.pattern.0.text.closing;
        closing.iter().enumerate().filter_map(|(rank, group)| Some(((self.at(*group)?.1, rank), *group))).max().map(|(_, group)| group)
    }
    fn last_index(&self) -> Option<SmeltPyInt> { self.last_group().map(Into::into) }
    fn last_name(&self) -> Option<String> { self.0.pattern.0.text.names.get(self.last_group()?.checked_sub(1)?).cloned().flatten() }
    fn expand(&self, template: &str) -> Result<String, Box<dyn ::std::error::Error>> {
        let mut out = String::new();
        SmeltPyTemplate::read(template, &self.0.pattern)?.write(&self.0.text.text, &self.0.spans, &mut out);
        Ok(out)
    }
}

/// A match is equal to itself only.
impl PartialEq for SmeltPyMatch { fn eq(&self, other: &Self) -> bool { ::std::rc::Rc::ptr_eq(&self.0, &other.0) } }
impl Eq for SmeltPyMatch {}
impl ::std::hash::Hash for SmeltPyMatch { fn hash<H: ::std::hash::Hasher>(&self, state: &mut H) { ::std::rc::Rc::as_ptr(&self.0).hash(state); } }

impl SmeltPyRepr for SmeltPyMatch {
    fn py_repr(&self) -> String {
        let (start, end) = self.span_at(0);
        let shown: String = self.whole().py_repr().chars().take(50).collect();
        format!("<re.Match object; span=({start}, {end}), match={shown}>")
    }
}

impl ::std::fmt::Display for SmeltPyPattern { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.write_str(&self.py_repr()) } }
impl ::std::fmt::Debug for SmeltPyPattern { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.write_str(&self.py_repr()) } }
impl ::std::fmt::Display for SmeltPyMatch { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.write_str(&self.py_repr()) } }
impl ::std::fmt::Debug for SmeltPyMatch { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.write_str(&self.py_repr()) } }
// @smelt:if js_keyed
impl SmeltKey for SmeltPyPattern { fn same_key(&self, other: &Self) -> bool { self == other } fn key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(self)) } }
impl SmeltKey for SmeltPyMatch { fn same_key(&self, other: &Self) -> bool { self == other } fn key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(self)) } }
// @smelt:end
//~ What a variable holds before its first store.
impl Default for SmeltPyPattern { fn default() -> Self { Self(::std::rc::Rc::new(SmeltPyPatternState { source: String::new(), given: 0, text: SmeltPyPatternText::default(), programs: ::std::default::Default::default() })) } }
impl Default for SmeltPyMatch { fn default() -> Self { Self::new(&SmeltPyPattern::default(), &SmeltPySubject::of(""), vec![Some((0, 0))], &SmeltPyPart::whole("")) } }
// @smelt:if unknown
// @smelt:if py_value
impl IntoSmeltUnknown for SmeltPyPattern { fn into_smelt_unknown(self) -> SmeltUnknown { smelt_py_value_into_erased(self.into_py_value()) } }
impl SmeltFromUnknown for SmeltPyPattern { fn smelt_from_unknown(value: SmeltUnknown) -> Self { smelt_py_carried(value).unwrap_or_default() } }
impl IntoSmeltUnknown for SmeltPyMatch { fn into_smelt_unknown(self) -> SmeltUnknown { smelt_py_value_into_erased(self.into_py_value()) } }
impl SmeltFromUnknown for SmeltPyMatch { fn smelt_from_unknown(value: SmeltUnknown) -> Self { smelt_py_carried(value).unwrap_or_default() } }
// @smelt:else
//= impl IntoSmeltUnknown for SmeltPyPattern { fn into_smelt_unknown(self) -> SmeltUnknown { SmeltUnknown::String(self.py_repr().into()) } }
//= impl SmeltFromUnknown for SmeltPyPattern { fn smelt_from_unknown(_value: SmeltUnknown) -> Self { Self::default() } }
//= impl IntoSmeltUnknown for SmeltPyMatch { fn into_smelt_unknown(self) -> SmeltUnknown { SmeltUnknown::String(self.py_repr().into()) } }
//= impl SmeltFromUnknown for SmeltPyMatch { fn smelt_from_unknown(_value: SmeltUnknown) -> Self { Self::default() } }
// @smelt:end
// @smelt:end

/// A replacement template: texts, and the groups between them.
struct SmeltPyTemplate(Vec<(String, Option<usize>)>);

impl SmeltPyTemplate {
    fn read(template: &str, pattern: &SmeltPyPattern) -> Result<Self, Box<dyn ::std::error::Error>> {
        //~ Most templates are plain text.
        if !template.contains('\\') { return Ok(Self(vec![(template.to_owned(), None)])); }
        let mut unknown = None;
        Self::parts(template, pattern, &mut unknown).map(Self).map_err(|error| match unknown {
            Some(name) => smelt_py_error(&["IndexError", "LookupError", "Exception", "BaseException"], &format!("unknown group name {}", smelt_py_quoted(&name))),
            None => error.raised(template),
        })
    }

    /// The parts, or why there are none; `unknown` is the name no group has.
    fn parts(template: &str, pattern: &SmeltPyPattern, unknown: &mut Option<String>) -> Result<Vec<(String, Option<usize>)>, SmeltPyPatternError> {
        let mut tokens = SmeltPyTokens::new(template)?;
        let (mut parts, mut literal) = (Vec::new(), String::new());
        let octal = |digit: char| ('0'..='7').contains(&digit);
        while let Some(mut this) = tokens.get()? {
            let mut letters = this.chars();
            let (Some(_), Some(letter)) = (letters.next(), letters.next()) else { literal.push_str(&this); continue };
            let (group, back) = match letter {
                'g' => {
                    if !tokens.matches("<")? { return Err(tokens.error("missing <", 0)); }
                    let name = tokens.get_until(">", "group name")?;
                    let back = name.chars().count().saturating_add(1);
                    if name.bytes().all(|digit| digit.is_ascii_digit()) {
                        match name.parse::<usize>() { Ok(group) => (group, back), Err(_) => return Err(tokens.error(format!("invalid group reference {name}"), back)) }
                    } else {
                        tokens.check_name(&name)?;
                        match pattern.named_groups().find(|(known, _)| **known == name) {
                            Some((_, group)) => (group, back),
                            None => { *unknown = Some(name); return Err(tokens.error("", 0)); }
                        }
                    }
                }
                '0' => { tokens.get_while(2, &mut this, octal)?; literal.push(tokens.octal(&this)?); continue; }
                digit if digit.is_ascii_digit() => {
                    tokens.get_while(1, &mut this, |digit| digit.is_ascii_digit())?;
                    if this.chars().count() == 3 && this.chars().skip(1).all(octal) && tokens.next_is(octal) {
                        tokens.get_while(1, &mut this, octal)?;
                        literal.push(tokens.octal(&this)?);
                        continue;
                    }
                    (this.get(1..).and_then(|digits| digits.parse().ok()).unwrap_or(0), this.chars().count().saturating_sub(1))
                }
                _ => {
                    match smelt_py_control_escape(&this) {
                        Some(control) => literal.push(control),
                        None if letter.is_ascii_alphabetic() => return Err(tokens.error(format!("bad escape {this}"), 2)),
                        None => literal.push_str(&this),
                    }
                    continue;
                }
            };
            if group > pattern.0.text.names.len() { return Err(tokens.error(format!("invalid group reference {group}"), back)); }
            parts.push((::std::mem::take(&mut literal), Some(group)));
        }
        parts.push((literal, None));
        Ok(parts)
    }

    fn write(&self, text: &str, spans: &[Option<(usize, usize)>], out: &mut String) {
        for (literal, group) in &self.0 {
            out.push_str(literal);
            let span = group.and_then(|group| spans.get(group).copied().flatten());
            if let Some((start, end)) = span { out.push_str(text.get(start..end).unwrap_or("")); }
        }
    }
}

/// `re.escape(text)`.
#[allow(dead_code)]
fn smelt_py_re_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for letter in text.chars() {
        if "()[]{}?*+-|^$\\.&~# \t\n\r\x0b\x0c".contains(letter) { out.push('\\'); }
        out.push(letter);
    }
    out
}
// @smelt:item-end

// @smelt:item smelt_py_named_character when py_re & py_character_names
/// The characters that the texts of the program name (`\N{EM DASH}`), none for a name
/// Unicode does not have.
const SMELT_PY_CHARACTER_NAMES: &[(&str, Option<char>)] = &[
// @smelt:slot py_character_names
];
/// The row of `name`, when a text of the program has it.
fn smelt_py_named_character(name: &str) -> Option<&'static (&'static str, Option<char>)> {
    SMELT_PY_CHARACTER_NAMES.iter().find(|(known, _)| known.eq_ignore_ascii_case(name))
}
// @smelt:item-end
