// Python's regular expression syntax, for the `fancy-regex` engine behind `re`.
//
// The engine's syntax and character classes differ from Python's in what a
// program can observe. The reader below reads a pattern as CPython's
// `re._parser` does, with its rules and messages, and writes the same pattern in
// the engine's syntax with every such difference spelled out.

// @smelt:item SmeltPyPatternReader when py_re
/// Why a pattern or a replacement template is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
enum SmeltPyPatternError {
    /// `re.PatternError`: the message, and the character it is about.
    Pattern(String, Option<usize>),
    /// `OverflowError`: a repetition count past the limit.
    Overflow,
    /// `ValueError`: flags that exclude each other.
    Flags(&'static str),
    /// Python runs this pattern and the engine cannot.
    Engine(String),
}

/// The flags of `re`, by `CPython`'s values.
struct SmeltPyReFlag;
#[allow(dead_code)]
impl SmeltPyReFlag {
    const IGNORECASE: u32 = 2;
    const LOCALE: u32 = 4;
    const MULTILINE: u32 = 8;
    const DOTALL: u32 = 16;
    const UNICODE: u32 = 32;
    const VERBOSE: u32 = 64;
    const DEBUG: u32 = 128;
    const ASCII: u32 = 256;
    const TYPES: u32 = Self::ASCII | Self::LOCALE | Self::UNICODE;
    fn of(letter: &str) -> Option<u32> {
        Some(match letter {
            "i" => Self::IGNORECASE,
            "L" => Self::LOCALE,
            "m" => Self::MULTILINE,
            "s" => Self::DOTALL,
            "x" => Self::VERBOSE,
            "a" => Self::ASCII,
            "u" => Self::UNICODE,
            _ => return None,
        })
    }
}

/// What a text needs from the engine's pattern beyond the plain case.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
struct SmeltPyTextNeeds {
    /// The text ends with a newline, before which `$` matches too.
    last_newline: bool,
    /// The text has characters that are a word's to Python and not to the
    /// engine, or the other way round: `\b` is written with Python's words.
    wide_words: bool,
}

/// A pattern as read: the engine's text, and the facts a program can ask.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct SmeltPyPatternText {
    engine: String,
    flags: u32,
    /// The name of each group, the first being group 1.
    names: Vec<Option<String>>,
    /// Whether each group takes part in every match.
    always: Vec<bool>,
    /// The groups in the order they close.
    closing: Vec<usize>,
    /// The fewest characters a match has.
    shortest: usize,
    /// Whether the references that take either case do so for ASCII letters only.
    ascii_references: bool,
}

/// A piece of a pattern: its width in characters and the groups in it that
/// take part whenever it matches.
#[derive(Clone, Debug, Default)]
struct SmeltPyPiece {
    shortest: usize,
    longest: usize,
    always: Vec<usize>,
}

impl SmeltPyPiece {
    const fn of_width(shortest: usize, longest: usize) -> Self { Self { shortest, longest, always: Vec::new() } }
    fn then(&mut self, next: Self) {
        self.shortest = self.shortest.saturating_add(next.shortest);
        self.longest = self.longest.saturating_add(next.longest);
        self.always.extend(next.always);
    }
    fn or(&mut self, other: &Self) {
        self.shortest = self.shortest.min(other.shortest);
        self.longest = self.longest.max(other.longest);
        self.always.retain(|group| other.always.contains(group));
    }
}

/// What the last item of a sequence is, to a repetition after it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SmeltPyItem { Nothing, Position, Repetition, Other }

/// A member of a character set.
enum SmeltPySetItem { One(char), Class(char) }

/// The characters of a pattern or template, an escape being one with the
/// character after its backslash.
struct SmeltPyTokens { chars: Vec<char>, next_at: usize, next: Option<String> }

impl SmeltPyTokens {
    fn new(text: &str) -> Result<Self, SmeltPyPatternError> {
        let mut tokens = Self { chars: text.chars().collect(), next_at: 0, next: None };
        tokens.seek(0)?;
        Ok(tokens)
    }
    fn seek(&mut self, position: usize) -> Result<(), SmeltPyPatternError> {
        self.next_at = position;
        self.next = match self.chars.get(position) {
            None => None,
            Some('\\') => match self.chars.get(position.saturating_add(1)) {
                Some(escaped) => Some(format!("\\{escaped}")),
                None => return Err(SmeltPyPatternError::Pattern("bad escape (end of pattern)".to_owned(), Some(position))),
            },
            Some(plain) => Some(plain.to_string()),
        };
        Ok(())
    }
    fn next(&self) -> &str { self.next.as_deref().unwrap_or("") }
    fn next_is(&self, accepts: impl Fn(char) -> bool) -> bool {
        let mut chars = self.next().chars();
        matches!((chars.next(), chars.next()), (Some(only), None) if accepts(only))
    }
    fn get(&mut self) -> Result<Option<String>, SmeltPyPatternError> {
        let Some(this) = self.next.take() else { return Ok(None) };
        self.seek(self.next_at.saturating_add(this.chars().count()))?;
        Ok(Some(this))
    }
    fn matches(&mut self, token: &str) -> Result<bool, SmeltPyPatternError> {
        let found = self.next.as_deref() == Some(token);
        if found { self.get()?; }
        Ok(found)
    }
    fn get_while(&mut self, most: usize, into: &mut String, accepts: impl Fn(char) -> bool) -> Result<(), SmeltPyPatternError> {
        for _ in 0..most {
            if !self.next_is(&accepts) { break; }
            into.push_str(&self.get()?.unwrap_or_default());
        }
        Ok(())
    }
    fn get_until(&mut self, terminator: &str, what: &str) -> Result<String, SmeltPyPatternError> {
        let mut text = String::new();
        loop {
            match self.get()? {
                None if text.is_empty() => return Err(self.error(format!("missing {what}"), 0)),
                None => return Err(self.error(format!("missing {terminator}, unterminated name"), text.chars().count())),
                Some(end) if end == terminator => {
                    if text.is_empty() { return Err(self.error(format!("missing {what}"), 1)); }
                    return Ok(text);
                }
                Some(part) => text.push_str(&part),
            }
        }
    }
    fn error(&self, message: impl Into<String>, back: usize) -> SmeltPyPatternError {
        SmeltPyPatternError::Pattern(message.into(), Some(self.next_at.saturating_sub(back)))
    }
    fn error_from(&self, message: impl Into<String>, start: usize) -> SmeltPyPatternError {
        SmeltPyPatternError::Pattern(message.into(), Some(start.min(self.next_at)))
    }
    fn check_name(&self, name: &str) -> Result<(), SmeltPyPatternError> {
        let mut chars = name.chars();
        let starts = chars.next().is_some_and(|first| first == '_' || first.is_alphabetic());
        if starts && chars.all(|next| next == '_' || next.is_alphanumeric()) { return Ok(()); }
        Err(self.error(format!("bad character in group name {}", smelt_py_quoted(name)), name.chars().count().saturating_add(1)))
    }
    /// `\x..`, `\u....`, `\U........` and `\N{...}`, the same in and out of a set.
    fn coded(&mut self, escape: &mut String) -> Result<Option<char>, SmeltPyPatternError> {
        let digits = match escape.as_str() { "\\x" => 2, "\\u" => 4, "\\U" => 8, "\\N" => return self.named_character().map(Some), _ => return Ok(None) };
        self.get_while(digits, escape, |digit| digit.is_ascii_hexdigit())?;
        let size = escape.chars().count();
        if size != digits.saturating_add(2) { return Err(self.error(format!("incomplete escape {escape}"), size)); }
        let code = u32::from_str_radix(escape.get(2..).unwrap_or(""), 16).unwrap_or(u32::MAX);
        if code > 0x10_FFFF { return Err(self.error(format!("bad escape {escape}"), size)); }
        char::from_u32(code).map(Some).ok_or_else(|| SmeltPyPatternError::Engine(format!("the surrogate {escape}")))
    }
    fn named_character(&mut self) -> Result<char, SmeltPyPatternError> {
        if !self.matches("{")? { return Err(self.error("missing {", 0)); }
        let name = self.get_until("}", "character name")?;
        // @smelt:if py_character_names
        if let Some((_, character)) = smelt_py_named_character(&name) {
            return character.ok_or_else(|| self.error(format!("undefined character name {}", smelt_py_quoted(&name)), name.chars().count().saturating_add(4)));
        }
        // @smelt:end
        Err(SmeltPyPatternError::Engine(format!("the character name \\N{{{name}}}, which no text of the program has")))
    }
    fn octal(&self, escape: &str) -> Result<char, SmeltPyPatternError> {
        let code = u32::from_str_radix(escape.get(1..).unwrap_or(""), 8).unwrap_or(0);
        match u8::try_from(code) {
            Ok(byte) => Ok(char::from(byte)),
            Err(_) => Err(self.error(format!("octal escape value {escape} outside of range 0-0o377"), escape.chars().count())),
        }
    }
}

/// A name in the quotes `repr` gives it.
fn smelt_py_quoted(name: &str) -> String {
    let quote = if name.contains('\'') && !name.contains('"') { '"' } else { '\'' };
    let mut text = String::from(quote);
    for letter in name.chars() {
        match letter {
            '\\' => text.push_str("\\\\"),
            '\n' => text.push_str("\\n"),
            '\t' => text.push_str("\\t"),
            '\r' => text.push_str("\\r"),
            '\'' if quote == '\'' => text.push_str("\\'"),
            _ => text.push(letter),
        }
    }
    text.push(quote);
    text
}

/// The character of `\n` and its like, in patterns and in templates.
fn smelt_py_control_escape(escape: &str) -> Option<char> {
    Some(match escape {
        "\\a" => '\x07',
        "\\b" => '\x08',
        "\\f" => '\x0c',
        "\\n" => '\n',
        "\\r" => '\r',
        "\\t" => '\t',
        "\\v" => '\x0b',
        "\\\\" => '\\',
        _ => return None,
    })
}

/// Reads one pattern.
struct SmeltPyPatternReader {
    tokens: SmeltPyTokens,
    flags: u32,
    needs: SmeltPyTextNeeds,
    out: String,
    names: Vec<Option<String>>,
    /// The width of each group, none while it is open.
    widths: Vec<Option<(usize, usize)>>,
    closing: Vec<usize>,
    /// The groups there were when the outermost look-behind began.
    behind: Option<usize>,
    /// Whether a look-behind has no single width, which `CPython` says last.
    uneven_behind: bool,
    /// Conditions on a group by number, which may be defined later.
    conditions: Vec<(usize, usize)>,
    /// Whether the references that take either case do so for ASCII letters only.
    ascii_references: Option<bool>,
}

impl SmeltPyPatternReader {
    //~ The most a repetition can count to (`MAXREPEAT`).
    const MOST: usize = 4_294_967_295;

    fn read(pattern: &str, flags: u32, needs: SmeltPyTextNeeds) -> Result<SmeltPyPatternText, SmeltPyPatternError> {
        if flags & SmeltPyReFlag::LOCALE != 0 { return Err(SmeltPyPatternError::Flags("cannot use LOCALE flag with a str pattern")); }
        let mut reader = Self {
            tokens: SmeltPyTokens::new(pattern)?,
            flags,
            needs,
            out: String::new(),
            names: Vec::new(),
            widths: Vec::new(),
            closing: Vec::new(),
            behind: None,
            uneven_behind: false,
            conditions: Vec::new(),
            ascii_references: None,
        };
        if Self::folds(flags) { reader.out.push_str("(?i)"); }
        let whole = reader.branches(flags, true)?.1;
        if reader.flags & SmeltPyReFlag::ASCII == 0 {
            reader.flags |= SmeltPyReFlag::UNICODE;
        } else if reader.flags & SmeltPyReFlag::UNICODE != 0 {
            return Err(SmeltPyPatternError::Flags("ASCII and UNICODE flags are incompatible"));
        }
        if reader.tokens.next.is_some() { return Err(reader.tokens.error("unbalanced parenthesis", 0)); }
        for &(group, position) in &reader.conditions {
            if group > reader.names.len() {
                return Err(SmeltPyPatternError::Pattern(format!("invalid group reference {group}"), Some(position)));
            }
        }
        if reader.uneven_behind { return Err(SmeltPyPatternError::Pattern("look-behind requires fixed-width pattern".to_owned(), None)); }
        let always = (1..=reader.names.len()).map(|group| whole.always.contains(&group)).collect();
        Ok(SmeltPyPatternText {
            engine: reader.out,
            flags: reader.flags,
            names: reader.names,
            always,
            closing: reader.closing,
            shortest: whole.shortest,
            ascii_references: reader.ascii_references == Some(true),
        })
    }

    /// `a|b|c`, with the flags in force after it.
    fn branches(&mut self, flags: u32, outermost: bool) -> Result<(u32, SmeltPyPiece), SmeltPyPatternError> {
        let (mut flags, mut all) = self.sequence(flags, outermost)?;
        while self.tokens.matches("|")? {
            self.out.push('|');
            let (after, piece) = self.sequence(flags, false)?;
            flags = after;
            all.or(&piece);
        }
        Ok((flags, all))
    }

    fn sequence(&mut self, mut flags: u32, may_set_flags: bool) -> Result<(u32, SmeltPyPiece), SmeltPyPatternError> {
        let mut done = SmeltPyPiece::default();
        let mut last = SmeltPyPiece::default();
        let mut item = SmeltPyItem::Nothing;
        let mut start = self.out.len();
        while !matches!(self.tokens.next(), "" | "|" | ")") {
            let Some(this) = self.tokens.get()? else { break };
            if flags & SmeltPyReFlag::VERBOSE != 0 {
                if matches!(this.as_str(), " " | "\t" | "\n" | "\r" | "\x0b" | "\x0c") { continue; }
                if this == "#" {
                    while !matches!(self.tokens.get()?.as_deref(), None | Some("\n")) {}
                    continue;
                }
            }
            if matches!(this.as_str(), "*" | "+" | "?" | "{") {
                let at = self.tokens.next_at.saturating_sub(1);
                let Some((fewest, most)) = self.counts(&this)? else {
                    done.then(::std::mem::take(&mut last));
                    start = self.out.len();
                    self.literal('{', flags);
                    last = SmeltPyPiece::of_width(1, 1);
                    item = SmeltPyItem::Other;
                    continue;
                };
                self.repeat(item, (start, at), (fewest, most), last.longest == 0)?;
                last = SmeltPyPiece {
                    shortest: last.shortest.saturating_mul(fewest),
                    longest: last.longest.saturating_mul(most),
                    always: if fewest == 0 { Vec::new() } else { last.always },
                };
                item = SmeltPyItem::Repetition;
                continue;
            }
            let from = self.out.len();
            let read = match this.as_str() {
                "(" => match self.group(&mut flags, may_set_flags && item == SmeltPyItem::Nothing)? { Some(piece) => (SmeltPyItem::Other, piece), None => continue },
                "[" => { self.set(flags)?; (SmeltPyItem::Other, SmeltPyPiece::of_width(1, 1)) }
                "." => { self.out.push_str(if flags & SmeltPyReFlag::DOTALL != 0 { "(?s:.)" } else { "[^\\n]" }); (SmeltPyItem::Other, SmeltPyPiece::of_width(1, 1)) }
                "^" => { self.out.push_str(if flags & SmeltPyReFlag::MULTILINE != 0 { "(?m:^)" } else { "\\A" }); (SmeltPyItem::Position, SmeltPyPiece::default()) }
                "$" => {
                    self.out.push_str(if flags & SmeltPyReFlag::MULTILINE != 0 { "(?m:$)" } else if self.needs.last_newline { "(?=\\n?\\z)" } else { "\\z" });
                    (SmeltPyItem::Position, SmeltPyPiece::default())
                }
                _ if this.starts_with('\\') => self.escape(this, flags)?,
                _ => { this.chars().for_each(|letter| self.literal(letter, flags)); (SmeltPyItem::Other, SmeltPyPiece::of_width(1, 1)) }
            };
            done.then(::std::mem::replace(&mut last, read.1));
            item = read.0;
            start = from;
        }
        done.then(last);
        Ok((flags, done))
    }

    /// The bounds of a repetition; none when a `{` is only a brace.
    fn counts(&mut self, this: &str) -> Result<Option<(usize, usize)>, SmeltPyPatternError> {
        match this { "?" => return Ok(Some((0, 1))), "*" => return Ok(Some((0, usize::MAX))), "+" => return Ok(Some((1, usize::MAX))), _ => {} }
        if self.tokens.next() == "}" { return Ok(None); }
        let here = self.tokens.next_at;
        let (mut low, mut high) = (String::new(), String::new());
        self.tokens.get_while(usize::MAX, &mut low, |digit| digit.is_ascii_digit())?;
        if self.tokens.matches(",")? { self.tokens.get_while(usize::MAX, &mut high, |digit| digit.is_ascii_digit())?; } else { high.clone_from(&low); }
        if !self.tokens.matches("}")? { self.tokens.seek(here)?; return Ok(None); }
        let bound = |digits: &str, missing: usize| match digits.parse::<usize>() {
            _ if digits.is_empty() => Ok(missing),
            Ok(count) if count < Self::MOST => Ok(count),
            _ => Err(SmeltPyPatternError::Overflow),
        };
        let (least, most) = (bound(&low, 0)?, bound(&high, usize::MAX)?);
        if most < least { return Err(self.tokens.error_from("min repeat greater than max repeat", here)); }
        Ok(Some((least, most)))
    }

    /// Repeat the item written from `start` on; the repetition is at `at`.
    fn repeat(&mut self, item: SmeltPyItem, (start, at): (usize, usize), (least, most): (usize, usize), empty: bool) -> Result<(), SmeltPyPatternError> {
        match item {
            SmeltPyItem::Nothing | SmeltPyItem::Position => return Err(self.tokens.error_from("nothing to repeat", at)),
            SmeltPyItem::Repetition => return Err(self.tokens.error_from("multiple repeat", at)),
            SmeltPyItem::Other => {}
        }
        let count = match (least, most) {
            (0, 1) => "?".to_owned(),
            (0, usize::MAX) => "*".to_owned(),
            (1, usize::MAX) => "+".to_owned(),
            (_, usize::MAX) => format!("{{{least},}}"),
            _ => format!("{{{least},{most}}}"),
        };
        let atom = self.out.split_off(start);
        if empty {
            //~ The engine repeats nothing that has no width, and once is as good.
            let lazy = self.tokens.matches("?")?;
            if !lazy { self.tokens.matches("+")?; }
            self.out.extend(match (least, lazy) { (0, true) => ["(?:|", &atom, ")"], (0, false) => ["(?:", &atom, "|)"], _ => ["(?:", &atom, ")"] });
        } else if self.tokens.matches("?")? {
            self.out.extend(["(?:", &atom, ")", &count, "?"]);
        } else if self.tokens.matches("+")? {
            self.out.extend(["(?>(?:", &atom, ")", &count, ")"]);
        } else {
            self.out.extend(["(?:", &atom, ")", &count]);
        }
        Ok(())
    }

    /// Everything after a `(`; none when it holds nothing to match.
    fn group(&mut self, flags: &mut u32, may_set_flags: bool) -> Result<Option<SmeltPyPiece>, SmeltPyPatternError> {
        let start = self.tokens.next_at.saturating_sub(1);
        let mut name = None;
        let mut inner = *flags;
        let opening = if self.tokens.matches("?")? {
            let Some(kind) = self.tokens.get()? else { return Err(self.tokens.error("unexpected end of pattern", 0)) };
            match kind.as_str() {
                "P" => match self.python_group(*flags)? {
                    ::std::ops::ControlFlow::Continue(given) => { name = Some(given); "(" }
                    ::std::ops::ControlFlow::Break(piece) => return Ok(Some(piece)),
                },
                ":" => "(?:",
                ">" => "(?>",
                "#" => loop {
                    match self.tokens.get()?.as_deref() {
                        None => return Err(self.tokens.error_from("missing ), unterminated comment", start)),
                        Some(")") => return Ok(None),
                        Some(_) => {}
                    }
                },
                "=" | "!" => return self.look(&kind, false, *flags, start).map(Some),
                "<" => {
                    let Some(kind) = self.tokens.get()? else { return Err(self.tokens.error("unexpected end of pattern", 0)) };
                    if kind != "=" && kind != "!" { return Err(self.tokens.error(format!("unknown extension ?<{kind}"), kind.chars().count().saturating_add(2))); }
                    return self.look(&kind, true, *flags, start).map(Some);
                }
                "(" => return self.condition(*flags, start).map(Some),
                letter if letter == "-" || SmeltPyReFlag::of(letter).is_some() => {
                    let Some((added, removed)) = self.inline_flags(&kind)? else {
                        if !may_set_flags { return Err(self.tokens.error_from("global flags not at the start of the expression", start)); }
                        *flags = self.flags;
                        if Self::folds(*flags) && !self.out.starts_with("(?i)") { self.out.insert_str(0, "(?i)"); }
                        return Ok(None);
                    };
                    if added & SmeltPyReFlag::TYPES != 0 { inner &= !SmeltPyReFlag::TYPES; }
                    inner = (inner | added) & !removed;
                    if Self::folds(inner) { "(?i:" } else { "(?-i:" }
                }
                _ => return Err(self.tokens.error(format!("unknown extension ?{kind}"), kind.chars().count().saturating_add(1))),
            }
        } else { "(" };
        let captures = opening == "(";
        if captures { self.open(name)?; }
        let group = self.names.len();
        self.out.push_str(opening);
        let mut piece = self.branches(inner, false)?.1;
        self.close(start)?;
        if captures {
            if let Some(width) = self.widths.get_mut(group.saturating_sub(1)) { *width = Some((piece.shortest, piece.longest)); }
            self.closing.push(group);
            piece.always.push(group);
        }
        Ok(Some(piece))
    }

    /// Everything after a `(?P`: the name a group gets, or a group matched once more.
    fn python_group(&mut self, flags: u32) -> Result<::std::ops::ControlFlow<SmeltPyPiece, String>, SmeltPyPatternError> {
        if self.tokens.matches("<")? {
            let given = self.tokens.get_until(">", "group name")?;
            self.tokens.check_name(&given)?;
            return Ok(::std::ops::ControlFlow::Continue(given));
        }
        if self.tokens.matches("=")? {
            let given = self.tokens.get_until(")", "group name")?;
            self.tokens.check_name(&given)?;
            let back = given.chars().count().saturating_add(1);
            let group = self.named(&given, back)?;
            return self.reference(group, back, flags).map(::std::ops::ControlFlow::Break);
        }
        let Some(kind) = self.tokens.get()? else { return Err(self.tokens.error("unexpected end of pattern", 0)) };
        Err(self.tokens.error(format!("unknown extension ?P{kind}"), kind.chars().count().saturating_add(2)))
    }

    /// Count a group that captures, by its `name` when it has one.
    fn open(&mut self, name: Option<String>) -> Result<(), SmeltPyPatternError> {
        if let Some(given) = &name && let Some(before) = self.names.iter().position(|known| known.as_ref() == Some(given)) {
            let group = self.names.len().saturating_add(1);
            return Err(self.tokens.error(
                format!("redefinition of group name {} as group {group}; was group {}", smelt_py_quoted(given), before.saturating_add(1)),
                given.chars().count().saturating_add(1),
            ));
        }
        self.names.push(name);
        self.widths.push(None);
        Ok(())
    }

    fn close(&mut self, start: usize) -> Result<(), SmeltPyPatternError> {
        if !self.tokens.matches(")")? { return Err(self.tokens.error_from("missing ), unterminated subpattern", start)); }
        self.out.push(')');
        Ok(())
    }

    /// Whether the engine's own case folding is on: with `re.ASCII` each letter
    /// is written in both cases instead.
    const fn folds(flags: u32) -> bool { flags & SmeltPyReFlag::IGNORECASE != 0 && flags & SmeltPyReFlag::ASCII == 0 }

    /// `(?=...)`, `(?!...)`, `(?<=...)` and `(?<!...)`.
    fn look(&mut self, kind: &str, behind: bool, flags: u32, start: usize) -> Result<SmeltPyPiece, SmeltPyPatternError> {
        self.out.push_str(if behind { "(?<" } else { "(?" });
        self.out.push_str(kind);
        let outer = self.behind;
        if behind && outer.is_none() { self.behind = Some(self.names.len()); }
        let piece = self.branches(flags, false)?.1;
        if behind { self.behind = outer; }
        self.close(start)?;
        self.uneven_behind |= behind && piece.shortest != piece.longest;
        Ok(SmeltPyPiece { shortest: 0, longest: 0, always: if kind == "=" { piece.always } else { Vec::new() } })
    }

    /// `(?(group)yes|no)`.
    fn condition(&mut self, flags: u32, start: usize) -> Result<SmeltPyPiece, SmeltPyPatternError> {
        let given = self.tokens.get_until(")", "group name")?;
        let back = given.chars().count().saturating_add(1);
        let group = if given.bytes().all(|digit| digit.is_ascii_digit()) {
            let group = given.parse::<usize>().unwrap_or(usize::MAX);
            if group == 0 { return Err(self.tokens.error("bad group number", back)); }
            if group >= Self::MOST / 4 { return Err(self.tokens.error(format!("invalid group reference {given}"), back)); }
            self.conditions.push((group, self.tokens.next_at.saturating_sub(back)));
            group
        } else {
            self.tokens.check_name(&given)?;
            self.named(&given, back)?
        };
        self.check_behind(group)?;
        self.out.extend(["(?(", &group.to_string(), ")"]);
        let mut piece = self.sequence(flags, false)?.1;
        self.out.push('|');
        if self.tokens.matches("|")? {
            let no = self.sequence(flags, false)?.1;
            piece.or(&no);
            if self.tokens.next() == "|" { return Err(self.tokens.error("conditional backref with more than two branches", 0)); }
        } else {
            piece.or(&SmeltPyPiece::default());
        }
        self.close(start)?;
        Ok(piece)
    }

    fn named(&self, name: &str, back: usize) -> Result<usize, SmeltPyPatternError> {
        self.names.iter().position(|known| known.as_deref() == Some(name)).map(|index| index.saturating_add(1))
            .ok_or_else(|| self.tokens.error(format!("unknown group name {}", smelt_py_quoted(name)), back))
    }

    fn check_behind(&self, group: usize) -> Result<(), SmeltPyPatternError> {
        let Some(before) = self.behind else { return Ok(()) };
        if self.widths.get(group.saturating_sub(1)).is_none_or(Option::is_none) { return Err(self.tokens.error("cannot refer to an open group", 0)); }
        if group > before { return Err(self.tokens.error("cannot refer to group defined in the same lookbehind subpattern", 0)); }
        Ok(())
    }

    /// The text a group matched, once more.
    fn reference(&mut self, group: usize, back: usize, flags: u32) -> Result<SmeltPyPiece, SmeltPyPatternError> {
        let Some(&width) = self.widths.get(group.saturating_sub(1)) else { return Err(self.tokens.error(format!("invalid group reference {group}"), back.saturating_sub(1))) };
        let Some((shortest, longest)) = width else { return Err(self.tokens.error("cannot refer to an open group", back)) };
        self.check_behind(group)?;
        let either_case = flags & SmeltPyReFlag::IGNORECASE != 0;
        if either_case {
            let ascii = flags & SmeltPyReFlag::ASCII != 0;
            if *self.ascii_references.get_or_insert(ascii) != ascii { return Err(SmeltPyPatternError::Engine("references to groups in either case, some with re.ASCII and some without".to_owned())); }
        }
        self.out.extend([if either_case { "(?i:\\" } else { "(?:\\" }, &group.to_string(), ")"]);
        Ok(SmeltPyPiece::of_width(shortest, longest))
    }

    /// The flags of `(?ims)`, which are the whole pattern's (none), or of `(?i-s:`.
    fn inline_flags(&mut self, first: &str) -> Result<Option<(u32, u32)>, SmeltPyPatternError> {
        let (mut added, mut removed) = (0, 0);
        let mut letter = first.to_owned();
        let unknown = |letter: &str, otherwise: &'static str| if letter.chars().all(char::is_alphabetic) { "unknown flag" } else { otherwise };
        while letter != "-" {
            let flag = SmeltPyReFlag::of(&letter).unwrap_or(0);
            if letter == "L" { return Err(self.tokens.error("bad inline flags: cannot use 'L' flag with a str pattern", 0)); }
            added |= flag;
            if flag & SmeltPyReFlag::TYPES != 0 && added & SmeltPyReFlag::TYPES != flag {
                return Err(self.tokens.error("bad inline flags: flags 'a', 'u' and 'L' are incompatible", 0));
            }
            let Some(next) = self.tokens.get()? else { return Err(self.tokens.error("missing -, : or )", 0)) };
            letter = next;
            if matches!(letter.as_str(), ")" | ":" | "-") { break; }
            if SmeltPyReFlag::of(&letter).is_none() { return Err(self.tokens.error(unknown(&letter, "missing -, : or )"), letter.chars().count())); }
        }
        if letter == ")" { self.flags |= added; return Ok(None); }
        if letter == "-" {
            let Some(next) = self.tokens.get()? else { return Err(self.tokens.error("missing flag", 0)) };
            letter = next;
            if SmeltPyReFlag::of(&letter).is_none() { return Err(self.tokens.error(unknown(&letter, "missing flag"), letter.chars().count())); }
            loop {
                let flag = SmeltPyReFlag::of(&letter).unwrap_or(0);
                if flag & SmeltPyReFlag::TYPES != 0 { return Err(self.tokens.error("bad inline flags: cannot turn off flags 'a', 'u' and 'L'", 0)); }
                removed |= flag;
                let Some(next) = self.tokens.get()? else { return Err(self.tokens.error("missing :", 0)) };
                letter = next;
                if letter == ":" { break; }
                if SmeltPyReFlag::of(&letter).is_none() { return Err(self.tokens.error(unknown(&letter, "missing :"), letter.chars().count())); }
            }
        }
        if added & removed != 0 { return Err(self.tokens.error("bad inline flags: flag turned on and off", 1)); }
        Ok(Some((added, removed)))
    }

    /// An escape outside a set.
    fn escape(&mut self, mut escape: String, flags: u32) -> Result<(SmeltPyItem, SmeltPyPiece), SmeltPyPatternError> {
        let ascii = flags & SmeltPyReFlag::ASCII != 0;
        let position = match escape.as_str() {
            "\\A" => Some("\\A".to_owned()),
            "\\Z" | "\\z" => Some("\\z".to_owned()),
            "\\b" | "\\B" => {
                let word = Self::class('w', ascii);
                Some(match (ascii || self.needs.wide_words, escape == "\\b") {
                    (false, true) => "\\b".to_owned(),
                    (false, false) => "\\B".to_owned(),
                    (true, true) => format!("(?:(?<=[{word}])(?![{word}])|(?<![{word}])(?=[{word}]))"),
                    (true, false) => format!("(?:(?<=[{word}])(?=[{word}])|(?<![{word}])(?![{word}]))"),
                })
            }
            _ => None,
        };
        if let Some(position) = position {
            self.out.push_str(&position);
            return Ok((SmeltPyItem::Position, SmeltPyPiece::default()));
        }
        let one = (SmeltPyItem::Other, SmeltPyPiece::of_width(1, 1));
        let letter = escape.chars().nth(1).unwrap_or('\\');
        if matches!(letter, 'd' | 'D' | 's' | 'S' | 'w' | 'W') {
            //~ One mark (U+0345) folds to a letter: the class itself has no case.
            self.out.extend(["(?-i:[", Self::class(letter, ascii), "])"]);
            return Ok(one);
        }
        let read = if let Some(control) = smelt_py_control_escape(&escape) { Some(control) } else { self.tokens.coded(&mut escape)? };
        if let Some(read) = read { self.literal(read, flags); return Ok(one); }
        let octal = |digit: char| ('0'..='7').contains(&digit);
        if letter == '0' {
            self.tokens.get_while(2, &mut escape, octal)?;
            let read = self.tokens.octal(&escape)?;
            self.literal(read, flags);
            return Ok(one);
        }
        if letter.is_ascii_digit() {
            self.tokens.get_while(1, &mut escape, |digit| digit.is_ascii_digit())?;
            if escape.chars().count() == 3 && escape.chars().skip(1).all(octal) && self.tokens.next_is(octal) {
                self.tokens.get_while(1, &mut escape, octal)?;
                let read = self.tokens.octal(&escape)?;
                self.literal(read, flags);
                return Ok(one);
            }
            let group = escape.get(1..).and_then(|digits| digits.parse().ok()).unwrap_or(0);
            return Ok((SmeltPyItem::Other, self.reference(group, escape.chars().count(), flags)?));
        }
        if letter.is_ascii_alphabetic() { return Err(self.tokens.error(format!("bad escape {escape}"), 2)); }
        self.literal(letter, flags);
        Ok(one)
    }

    /// What `\d`, `\s`, `\w` and their opposites stand for, inside a set.
    const fn class(letter: char, ascii: bool) -> &'static str {
        match (letter, ascii) {
            ('d', true) => "0-9",
            ('D', true) => "[^0-9]",
            ('s', true) => " \\t\\n\\r\\x0b\\x0c",
            ('S', true) => "[^ \\t\\n\\r\\x0b\\x0c]",
            ('w', true) => "a-zA-Z0-9_",
            ('W', true) => "[^a-zA-Z0-9_]",
            ('d', false) => "\\p{Nd}",
            ('D', false) => "\\P{Nd}",
            ('s', false) => "\\s\\x1c-\\x1f",
            ('S', false) => "[^\\s\\x1c-\\x1f]",
            ('w', false) => "\\p{L}\\p{N}_",
            _ => "[^\\p{L}\\p{N}_]",
        }
    }

    /// The letters `re.IGNORECASE` takes for this one beyond the engine's folding.
    const fn also(letter: char, flags: u32) -> &'static str {
        match letter { 'i' | 'I' | '\u{130}' | '\u{131}' if flags & SmeltPyReFlag::IGNORECASE != 0 && flags & SmeltPyReFlag::ASCII == 0 => "iI\u{130}\u{131}", _ => "" }
    }

    fn literal(&mut self, letter: char, flags: u32) {
        let ascii_case = flags & SmeltPyReFlag::IGNORECASE != 0 && flags & SmeltPyReFlag::ASCII != 0 && letter.is_ascii_alphabetic();
        let also = Self::also(letter, flags);
        if ascii_case {
            self.out.extend(['[', letter.to_ascii_lowercase(), letter.to_ascii_uppercase(), ']']);
        } else if !also.is_empty() {
            self.out.extend(["[", also, "]"]);
        } else {
            if "\\.+*?()|[]{}^$#".contains(letter) { self.out.push('\\'); }
            self.out.push(letter);
        }
    }

    /// Everything after a `[`.
    fn set(&mut self, flags: u32) -> Result<(), SmeltPyPatternError> {
        let start = self.tokens.next_at.saturating_sub(1);
        self.out.push('[');
        if self.tokens.matches("^")? { self.out.push('^'); }
        let mut empty = true;
        loop {
            let Some(this) = self.tokens.get()? else { return Err(self.tokens.error_from("unterminated character set", start)) };
            if this == "]" && !empty { break; }
            empty = false;
            let (shown, low) = self.set_item(this)?;
            if !self.tokens.matches("-")? { self.push_set_item(&low, flags); continue; }
            let Some(that) = self.tokens.get()? else { return Err(self.tokens.error_from("unterminated character set", start)) };
            if that == "]" {
                self.push_set_item(&low, flags);
                self.push_set_item(&SmeltPySetItem::One('-'), flags);
                break;
            }
            let (that, high) = self.set_item(that)?;
            match (low, high) {
                (SmeltPySetItem::One(low), SmeltPySetItem::One(high)) if low <= high => self.push_range(low, high, flags),
                _ => {
                    let width = shown.chars().count().saturating_add(that.chars().count()).saturating_add(1);
                    return Err(self.tokens.error(format!("bad character range {shown}-{that}"), width));
                }
            }
        }
        self.out.push(']');
        Ok(())
    }

    /// One member of a set, with the text `CPython` names it by.
    fn set_item(&mut self, this: String) -> Result<(String, SmeltPySetItem), SmeltPyPatternError> {
        let mut letters = this.chars();
        let (Some(_), Some(letter)) = (letters.next(), letters.next()) else { let only = this.chars().next().unwrap_or(' '); return Ok((this, SmeltPySetItem::One(only))) };
        if matches!(letter, 'd' | 'D' | 's' | 'S' | 'w' | 'W') { return Ok((this, SmeltPySetItem::Class(letter))); }
        if let Some(control) = smelt_py_control_escape(&this) { return Ok((this, SmeltPySetItem::One(control))); }
        let mut escape = this.clone();
        if let Some(read) = self.tokens.coded(&mut escape)? { return Ok((this, SmeltPySetItem::One(read))); }
        if ('0'..='7').contains(&letter) {
            self.tokens.get_while(2, &mut escape, |digit| ('0'..='7').contains(&digit))?;
            let read = self.tokens.octal(&escape)?;
            return Ok((this, SmeltPySetItem::One(read)));
        }
        if letter.is_ascii_alphanumeric() { return Err(self.tokens.error(format!("bad escape {escape}"), 2)); }
        Ok((this, SmeltPySetItem::One(letter)))
    }

    fn push_set_item(&mut self, item: &SmeltPySetItem, flags: u32) {
        match *item {
            SmeltPySetItem::Class(letter) => self.out.push_str(Self::class(letter, flags & SmeltPyReFlag::ASCII != 0)),
            SmeltPySetItem::One(letter) => self.push_range(letter, letter, flags),
        }
    }

    fn push_range(&mut self, low: char, high: char, flags: u32) {
        self.push_set_char(low);
        if low != high { self.out.push('-'); self.push_set_char(high); }
        if flags & SmeltPyReFlag::IGNORECASE == 0 { return; }
        if flags & SmeltPyReFlag::ASCII != 0 {
            for letter in ('a'..='z').chain('A'..='Z').filter(|letter| (low..=high).contains(letter)) {
                self.out.push(if letter.is_ascii_lowercase() { letter.to_ascii_uppercase() } else { letter.to_ascii_lowercase() });
            }
        } else if let Some(letter) = ['i', 'I', '\u{130}', '\u{131}'].into_iter().find(|letter| (low..=high).contains(letter)) {
            self.out.push_str(Self::also(letter, flags));
        }
    }

    fn push_set_char(&mut self, letter: char) {
        if "\\[]^-&~|".contains(letter) { self.out.push('\\'); }
        self.out.push(letter);
    }
}
// @smelt:item-end
