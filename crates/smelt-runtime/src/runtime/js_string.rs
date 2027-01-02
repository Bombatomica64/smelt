// JavaScript strings: UTF-16 code units, shared by reference count.
//
// A JavaScript string is a sequence of UTF-16 code units, and V8 stores it that
// way. Every index (`length`, `slice`, `charCodeAt`, a match's `index`) counts
// code units, a lone surrogate is an ordinary value (`"😀".slice(0, 1)` is
// `"\ud83d"`), and `<` and `sort()` compare code unit by code unit. Generated
// crates store a JavaScript string the same way, so each of those is O(1) per
// index and exact, with no translation from UTF-8 offsets.
//
// `JsString` is the owned string and `JsStr<'_>` the borrowed view, as `String`
// and `&str` are. The view is a `Copy` handle on the code units rather than an
// unsized `&JsStr`, so a cut of it needs no pointer cast. Read-only operations
// live on the `SmeltJsText` trait, which both implement (the part `Deref`
// plays for `String`); the ones returning part of the string are `JsStr`'s,
// and `JsString` adds what needs ownership. A clone shares the buffer.
// Appending (`a + &b`, `push_str`) writes in place when the handle is the only
// one and copies first when the buffer is shared: the emitter compiles
// `text += piece` to `text = text + &piece` with `text` moved into the `+`, so a
// builder loop stays linear.
//
// Text leaves through `Display`, which writes UTF-8 and replaces a lone
// surrogate with U+FFFD, as Node does on stdout.

// @smelt:item smelt_js_substitution when js_substitution & js_string
/// Expand one JavaScript replacement pattern against a match (ECMA-262 `GetSubstitution`).
//~
//~ `$$` is a literal `$`, `$&` the match, `` $` `` and `$'` the text before
//~ and after it, `$n`/`$nn` a numbered group (two digits preferred when that
//~ group exists), `$<name>` a named group. Anything else, including a `$n`
//~ past the last group and a `$<name>` of a match that names no group, is
//~ left exactly as written. A text pattern has no groups at all. Every
//~ position is a code unit of `haystack`.
fn smelt_js_substitution(replacement: &[u16], haystack: &[u16], found: ::std::ops::Range<usize>, groups: &[Option<::std::ops::Range<usize>>], named: Option<&dyn Fn(&str) -> Option<::std::ops::Range<usize>>>, out: &mut Vec<u16>) {
    let dollar = u16::from(b'$');
    let range_units = |range: Option<::std::ops::Range<usize>>| range.and_then(|range| haystack.get(range)).unwrap_or(&[]);
    let mut index = 0usize;
    while let Some(&unit) = replacement.get(index) {
        if unit != dollar { out.push(unit); index = index.saturating_add(1); continue; }
        let next = replacement.get(index.saturating_add(1)).and_then(|next| u8::try_from(*next).ok());
        match next {
            Some(b'$') => { out.push(dollar); index = index.saturating_add(2); }
            Some(b'&') => { out.extend_from_slice(range_units(Some(found.clone()))); index = index.saturating_add(2); }
            Some(b'`') => { out.extend_from_slice(haystack.get(..found.start).unwrap_or(&[])); index = index.saturating_add(2); }
            Some(b'\'') => { out.extend_from_slice(haystack.get(found.end..).unwrap_or(&[])); index = index.saturating_add(2); }
            Some(b'<') => {
                let open = index.saturating_add(2);
                let close = (open..replacement.len()).find(|position| replacement.get(*position) == Some(&u16::from(b'>')));
                if let (Some(named), Some(close)) = (named, close) {
                    let name = String::from_utf16_lossy(replacement.get(open..close).unwrap_or(&[]));
                    out.extend_from_slice(range_units(named(&name)));
                    index = close.saturating_add(1);
                } else {
                    out.push(dollar);
                    index = index.saturating_add(1);
                }
            }
            Some(digit) if digit.is_ascii_digit() => {
                let first = usize::from(digit - b'0');
                let second = replacement.get(index.saturating_add(2)).and_then(|next| u8::try_from(*next).ok()).filter(u8::is_ascii_digit);
                let two_digit = second.map(|value| first.saturating_mul(10).saturating_add(usize::from(value - b'0')));
                let total = groups.len().saturating_add(1);
                let selected = match two_digit { Some(group) if group >= 1 && group < total => Some((group, 3usize)), _ => if first >= 1 && first < total { Some((first, 2usize)) } else { None } };
                if let Some((group, width)) = selected {
                    out.extend_from_slice(range_units(groups.get(group.saturating_sub(1)).cloned().flatten()));
                    index = index.saturating_add(width);
                } else {
                    out.push(dollar);
                    index = index.saturating_add(1);
                }
            }
            _ => { out.push(dollar); index = index.saturating_add(1); }
        }
    }
}
// @smelt:item-end

// @smelt:item JsString when js_string
/// A count or index of code units as a JavaScript number: exact, since a
/// string's length is far below 2^53.
#[allow(dead_code)]
const fn smelt_units_to_number(units: usize) -> f64 {
    units as f64
}

/// A JavaScript number as a count or index of code units: truncated toward
/// zero, NaN and negatives `0`, anything past `usize::MAX` saturating.
#[allow(dead_code)]
const fn smelt_units_from_number(number: f64) -> usize {
    number as usize
}

/// A JavaScript string: immutable UTF-16 code units, shared by reference count.
//~
//~ Lone surrogates are representable. Equality, hashing and ordering are by
//~ code unit, which is ECMAScript's order (`"😀" < "\u{FFFF}"`). A clone shares
//~ the buffer; [`JsString::push_str`] and `+` append in place when this handle
//~ is the buffer's only owner and copy it first when it is shared.
#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JsString(::std::rc::Rc<Vec<u16>>);

/// A borrowed JavaScript string: a view of UTF-16 code units.
//~
//~ What [`SmeltJsText::as_js_str`] gives for a `JsString`, the way `&str` is
//~ the view of a `String`. It is a `Copy` handle rather than an unsized
//~ `&JsStr`, so a cut (`sub`, `trim`) is a new view of the same units, built
//~ without a pointer cast. Equality, hash and order are the code units'.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JsStr<'a>(&'a [u16]);

//~ What stays on the view itself: the operations that return part of it (a
//~ view or an iterator living as long as the units, not as long as a borrow
//~ of the handle), and the unit loops the trait's methods share.
impl<'a> JsStr<'a> {
    //~ Views code units as a string.
    const fn from_units(units: &'a [u16]) -> Self {
        Self(units)
    }

    //~ The code units.
    const fn units(self) -> &'a [u16] {
        self.0
    }

    //~ Appends the ASCII units it starts with, as far as `is_plain` holds and 64
    //~ at most, and says how many they are. They are narrowed and checked as a
    //~ block, not one `char` at a time.
    fn push_plain(self, out: &mut String, is_plain: impl Fn(u16) -> bool) -> usize {
        let mut bytes = [0_u8; 64];
        let count = self.0.iter().zip(&mut bytes).take_while(|(unit, _)| is_plain(**unit)).map(|(unit, byte)| *byte = unit.to_le_bytes()[0]).count();
        out.push_str(::std::str::from_utf8(&bytes[..count]).unwrap_or_default());
        count
    }

    //~ The code units `start..end` as a view, clamped like
    //~ [`SmeltJsText::slice`].
    fn sub(self, start: usize, end: usize) -> Self {
        let end = end.min(self.0.len());
        Self::from_units(self.0.get(start.min(end)..end).unwrap_or(&[]))
    }

    //~ The string with JavaScript white space removed from both ends (`trim`).
    fn trim(self) -> Self {
        self.trim_start().trim_end()
    }

    //~ The string with leading JavaScript white space removed (`trimStart`).
    fn trim_start(self) -> Self {
        let start = self.0.iter().position(|unit| !js_is_white_space(*unit)).unwrap_or(self.0.len());
        Self::from_units(&self.0[start..])
    }

    //~ The string with trailing JavaScript white space removed (`trimEnd`).
    fn trim_end(self) -> Self {
        let end = self.0.iter().rposition(|unit| !js_is_white_space(*unit)).map_or(0, |last| last + 1);
        Self::from_units(&self.0[..end])
    }

    //~ The rest of the string after the text `prefix`, when it starts with it.
    fn strip_str_prefix(self, prefix: &str) -> Option<Self> {
        let mut at = 0;
        for unit in prefix.encode_utf16() {
            if self.0.get(at) != Some(&unit) { return None; }
            at += 1;
        }
        Some(Self::from_units(&self.0[at..]))
    }

    //~ The characters, decoded: `Ok` for a scalar value, `Err` for a lone
    //~ surrogate.
    fn chars_lossless(self) -> impl Iterator<Item = Result<char, u16>> + 'a {
        char::decode_utf16(self.0.iter().copied()).map(|decoded| decoded.map_err(|lone| lone.unpaired_surrogate()))
    }

    //~ The code points (`for...of`, `Array.from`, `[...s]`): a surrogate pair
    //~ is one code point, a lone surrogate is its own.
    fn code_points(self) -> impl Iterator<Item = u32> + 'a {
        self.chars_lossless().map(|decoded| decoded.map_or_else(u32::from, u32::from))
    }

    //~ The first index at or after `from` where `needle` occurs.
    //~
    //~ `from` past the end is the end, so an empty needle is found at
    //~ `min(from, length)`, as in JavaScript.
    fn index_of_units(self, needle: &[u16], from: usize) -> Option<usize> {
        let haystack = self.0;
        let from = from.min(haystack.len());
        let Some((&first, rest)) = needle.split_first() else { return Some(from) };
        let last_start = haystack.len().checked_sub(needle.len())?;
        let mut at = from;
        while at <= last_start {
            //~ Scan for the first unit, then compare the rest in place.
            at += haystack[at..=last_start].iter().position(|unit| *unit == first)?;
            if haystack[at + 1..at + needle.len()] == *rest { return Some(at); }
            at += 1;
        }
        None
    }

    //~ [`SmeltJsText::split`] over a separator's code units.
    fn split_units(self, separator: &[u16], limit: usize) -> Vec<JsString> {
        let mut pieces = Vec::new();
        if limit == 0 { return pieces; }
        if separator.is_empty() {
            pieces.extend(self.0.iter().take(limit).map(|unit| JsString::from_units(&[*unit])));
            return pieces;
        }
        let mut start = 0;
        while let Some(at) = self.index_of_units(separator, start) {
            pieces.push(JsString::from_units(&self.0[start..at]));
            if pieces.len() == limit { return pieces; }
            start = at + separator.len();
        }
        pieces.push(JsString::from_units(&self.0[start..]));
        pieces
    }

    //~ This string with the occurrences of `pattern`, or only the first
    //~ unless `all`, each replaced by what `write` appends for its index;
    //~ `None` when there is none. An empty pattern occurs before every unit
    //~ and at the end.
    fn replace_units(self, pattern: &[u16], all: bool, mut write: impl FnMut(usize, &mut Vec<u16>)) -> Option<JsString> {
        let mut next = Some(self.index_of_units(pattern, 0)?);
        let mut out = Vec::with_capacity(self.0.len());
        let mut start = 0;
        while let Some(at) = next {
            out.extend_from_slice(&self.0[start..at]);
            write(at, &mut out);
            start = at + pattern.len();
            let from = start.max(at + 1);
            next = if all && from <= self.0.len() { self.index_of_units(pattern, from) } else { None };
        }
        out.extend_from_slice(&self.0[start..]);
        Some(JsString::from(out))
    }

    //~ [`JsStr::replace_units`] by a replacement text, whose `$` patterns
    //~ are expanded (ECMA-262 `GetSubstitution`). A program whose
    //~ replacements hold none is emitted without the expansion.
    fn replace_text(self, pattern: &[u16], all: bool, replacement: JsStr<'_>) -> Option<JsString> {
// @smelt:if js_substitution
        self.replace_units(pattern, all, |at, out| smelt_js_substitution(replacement.0, self.0, at..at + pattern.len(), &[], None, out))
// @smelt:else
//=         self.replace_units(pattern, all, |_, out| out.extend_from_slice(replacement.0))
// @smelt:end
    }

    //~ Case mapping: `ascii` per unit when the text is ASCII, else `full` over
    //~ each well-formed run, so the standard library's special casing and
    //~ final-sigma rules apply and lone surrogates stay where they are.
    fn map_case(self, ascii: fn(&u8) -> u8, full: fn(&str) -> String) -> JsString {
        if self.0.iter().all(|unit| *unit < 0x80) {
            return JsString::from(self.0.iter().map(|unit| u16::from(ascii(&u8::try_from(*unit).unwrap_or(b'?')))).collect::<Vec<u16>>());
        }
        let mut out = Vec::with_capacity(self.0.len());
        let mut run = String::new();
        for decoded in self.chars_lossless() {
            match decoded {
                Ok(ch) => run.push(ch),
                Err(lone) => {
                    out.extend(full(&run).encode_utf16());
                    run.clear();
                    out.push(lone);
                }
            }
        }
        out.extend(full(&run).encode_utf16());
        JsString::from(out)
    }
}

//~ Whether `unit` is JavaScript white space or a line terminator, the set
//~ `trim` removes: TAB, VT, FF, SP, NBSP, ZWNBSP, the `Zs` category, LF, CR,
//~ LS and PS.
const fn js_is_white_space(unit: u16) -> bool {
    matches!(unit, 0x09..=0x0D | 0x20 | 0xA0 | 0x1680 | 0x2000..=0x200A | 0x2028 | 0x2029 | 0x202F | 0x205F | 0x3000 | 0xFEFF)
}

impl JsString {
    //~ The empty string.
    fn new() -> Self {
        Self::default()
    }

    //~ A string holding a copy of `units`.
    fn from_units(units: &[u16]) -> Self {
        Self(::std::rc::Rc::new(units.to_vec()))
    }

    //~ The `pieces` after one another, in a buffer of their size.
    fn concat(pieces: &[JsStr<'_>]) -> Self {
        let mut out = Vec::with_capacity(pieces.iter().map(|piece| piece.0.len()).sum());
        for piece in pieces { out.extend_from_slice(piece.0); }
        Self::from(out)
    }

    //~ Appends `other`, in place when this handle is the buffer's only owner.
    fn push_str(&mut self, other: impl SmeltJsText) {
        let other = other.as_js_str();
        if other.is_empty() { return; }
        match ::std::rc::Rc::get_mut(&mut self.0) {
            Some(units) => units.extend_from_slice(other.0),
            None => *self = Self::concat(&[self.as_js_str(), other]),
        }
    }

    //~ Appends one code unit, in place when this handle is the only owner.
    fn push_unit(&mut self, unit: u16) {
        ::std::rc::Rc::make_mut(&mut self.0).push(unit);
    }

    //~ The pieces joined with `separator` between them (`Array.join`).
    fn join<I>(pieces: I, separator: impl SmeltJsText) -> Self
    where
        I: IntoIterator,
        I::Item: SmeltJsText,
    {
        let separator = separator.as_js_str();
        let mut out = Vec::new();
        for (index, piece) in pieces.into_iter().enumerate() {
            if index > 0 { out.extend_from_slice(separator.0); }
            out.extend_from_slice(piece.as_js_str().0);
        }
        Self::from(out)
    }
}

/// A JavaScript string, owned or borrowed: anything with a [`JsStr`] view.
//~
//~ What `Deref<Target = str>` is to `String`, and where the read-only string
//~ methods live, so a `JsString`, a `JsStr` and a reference to either all
//~ answer them. A read-only parameter takes `impl SmeltJsText`, as `std`
//~ takes `impl AsRef<Path>`, so `&text`, `&view` and `view` are all
//~ arguments. The methods returning part of the string are [`JsStr`]'s,
//~ forwarded here.
pub trait SmeltJsText {
    //~ The borrowed view.
    fn as_js_str(&self) -> JsStr<'_>;

    //~ An owned string: a copy of a view's units; a `JsString` overrides it
    //~ to share its buffer.
    fn to_js_string(&self) -> JsString { JsString::from_units(self.as_js_str().0) }

    //~ The code units.
    fn units(&self) -> &[u16] { self.as_js_str().units() }

    //~ The JavaScript `length`: the number of code units.
    fn len(&self) -> usize { self.as_js_str().0.len() }

    //~ Whether this is the empty string.
    fn is_empty(&self) -> bool { self.as_js_str().0.is_empty() }

    //~ The code unit at `index` (`charCodeAt`), if any.
    fn unit_at(&self, index: usize) -> Option<u16> { self.as_js_str().0.get(index).copied() }

    //~ The one-unit string at `index` (`charAt`, `s[i]`), if any. At either
    //~ half of a surrogate pair this is that lone half.
    fn char_at(&self, index: usize) -> Option<JsString> {
        self.as_js_str().0.get(index).map(|unit| JsString::from_units(&[*unit]))
    }

    //~ The code point at `index` (`codePointAt`): a whole surrogate pair when
    //~ `index` holds its leading half, else the unit there.
    fn code_point_at(&self, index: usize) -> Option<u32> {
        let units = self.as_js_str().0;
        let first = *units.get(index)?;
        //~ No let chain: generated crates may use an edition before 2024.
        let second = units.get(index + 1).copied().filter(|unit| (0xD800..0xDC00).contains(&first) && (0xDC00..0xE000).contains(unit));
        Some(second.map_or_else(|| u32::from(first), |second| 0x10000 + ((u32::from(first) - 0xD800) << 10) + (u32::from(second) - 0xDC00)))
    }

    //~ The code units `start..end`, clamped to the string; empty when
    //~ `end <= start`. A cut may split a surrogate pair, leaving lone halves.
    fn slice(&self, start: usize, end: usize) -> JsString { JsString::from_units(self.as_js_str().sub(start, end).0) }

    //~ See [`JsStr::sub`].
    fn sub(&self, start: usize, end: usize) -> JsStr<'_> { self.as_js_str().sub(start, end) }

    //~ The first index at or after `from` where `needle` occurs (`indexOf`).
    //~
    //~ `from` past the end is the end, so an empty needle is found at
    //~ `min(from, length)`, as in JavaScript.
    fn index_of(&self, needle: impl SmeltJsPattern, from: usize) -> Option<usize> {
        let text = self.as_js_str();
        needle.with_units(|needle| text.index_of_units(needle, from))
    }

    //~ The last index at or before `from` where `needle` occurs (`lastIndexOf`).
    fn last_index_of(&self, needle: impl SmeltJsPattern, from: usize) -> Option<usize> {
        let haystack = self.as_js_str().0;
        needle.with_units(|needle| {
            let last_start = haystack.len().checked_sub(needle.len())?;
            (0..=from.min(last_start)).rev().find(|at| haystack[*at..*at + needle.len()] == *needle)
        })
    }

    //~ Whether `needle` occurs anywhere (`includes`).
    fn contains(&self, needle: impl SmeltJsPattern) -> bool { self.index_of(needle, 0).is_some() }

    //~ Whether the string starts with `prefix` (`startsWith`).
    fn starts_with(&self, prefix: impl SmeltJsPattern) -> bool {
        let units = self.as_js_str().0;
        prefix.with_units(|prefix| units.starts_with(prefix))
    }

    //~ Whether the string ends with `suffix` (`endsWith`).
    fn ends_with(&self, suffix: impl SmeltJsPattern) -> bool {
        let units = self.as_js_str().0;
        suffix.with_units(|suffix| units.ends_with(suffix))
    }

    //~ See [`JsStr::trim`].
    fn trim(&self) -> JsStr<'_> { self.as_js_str().trim() }
    //~ See [`JsStr::trim_start`].
    fn trim_start(&self) -> JsStr<'_> { self.as_js_str().trim_start() }
    //~ See [`JsStr::trim_end`].
    fn trim_end(&self) -> JsStr<'_> { self.as_js_str().trim_end() }

    //~ The string repeated `count` times (`repeat`).
    fn repeat(&self, count: usize) -> JsString { JsString::from(self.as_js_str().0.repeat(count)) }

    //~ The pieces between occurrences of `separator` (`split`), at most
    //~ `limit` of them. An empty separator splits into single code units.
    fn split(&self, separator: impl SmeltJsPattern, limit: usize) -> Vec<JsString> {
        let text = self.as_js_str();
        separator.with_units(|separator| text.split_units(separator, limit))
    }

    //~ The string with its first occurrence of `pattern` replaced
    //~ (`replace` with a string pattern).
    fn replace_first(&self, pattern: impl SmeltJsPattern, replacement: impl SmeltJsText) -> JsString {
        pattern.with_units(|pattern| self.as_js_str().replace_text(pattern, false, replacement.as_js_str())).unwrap_or_else(|| self.to_js_string())
    }

    //~ The string with every occurrence of `pattern` replaced (`replaceAll`
    //~ with a string pattern).
    fn replace_all(&self, pattern: impl SmeltJsPattern, replacement: impl SmeltJsText) -> JsString {
        pattern.with_units(|pattern| self.as_js_str().replace_text(pattern, true, replacement.as_js_str())).unwrap_or_else(|| self.to_js_string())
    }

    //~ `replace`, or with `all` `replaceAll`, by what `replacer` answers for
    //~ the index of each occurrence.
    fn replace_by(&self, pattern: impl SmeltJsPattern, all: bool, mut replacer: impl FnMut(usize) -> JsString) -> JsString {
        pattern.with_units(|pattern| self.as_js_str().replace_units(pattern, all, |at, out| out.extend_from_slice(replacer(at).units()))).unwrap_or_else(|| self.to_js_string())
    }

    //~ See [`JsStr::chars_lossless`].
    fn chars_lossless(&self) -> impl Iterator<Item = Result<char, u16>> + '_ { self.as_js_str().chars_lossless() }
    //~ See [`JsStr::code_points`].
    fn code_points(&self) -> impl Iterator<Item = u32> + '_ { self.as_js_str().code_points() }

    //~ One string per code point (`[...s]`): a surrogate pair is one piece.
    fn code_point_strings(&self) -> Vec<JsString> {
        let text = self.as_js_str();
        let mut pieces = Vec::with_capacity(text.0.len());
        let mut at = 0;
        while at < text.0.len() {
            let width = if text.code_point_at(at).is_some_and(|point| point > 0xFFFF) { 2 } else { 1 };
            pieces.push(JsString::from_units(&text.0[at..at + width]));
            at += width;
        }
        pieces
    }

    //~ Whether the string has no lone surrogate (`isWellFormed`).
    fn is_well_formed(&self) -> bool { self.as_js_str().chars_lossless().all(|decoded| decoded.is_ok()) }

    //~ The string with each lone surrogate replaced by U+FFFD (`toWellFormed`).
    fn to_well_formed(&self) -> JsString {
        let text = self.as_js_str();
        if text.is_well_formed() { return self.to_js_string(); }
        let mut out = Vec::with_capacity(text.0.len());
        for decoded in text.chars_lossless() {
            let mut buffer = [0; 2];
            out.extend_from_slice(decoded.unwrap_or('\u{FFFD}').encode_utf16(&mut buffer));
        }
        JsString::from(out)
    }

    //~ UTF-8 text, a lone surrogate becoming U+FFFD: what Node writes to stdout.
    fn to_string_lossy(&self) -> String {
        let text = self.as_js_str();
        if text.0.iter().all(|unit| *unit < 0x80) {
            //~ ASCII: every unit is one byte.
            //~ Narrow straight into the final byte buffer. Collecting chars
            //~ encodes each scalar separately even after proving ASCII.
            let bytes = text.0.iter().map(|unit| u8::try_from(*unit).unwrap_or(b'?')).collect();
            return String::from_utf8(bytes).unwrap_or_default();
        }
        let mut out = String::with_capacity(text.0.len());
        let mut rest = text;
        while !rest.0.is_empty() {
            let plain = rest.push_plain(&mut out, |unit| unit < 0x80);
            //~ An ASCII unit never stands inside a surrogate pair.
            let wide = rest.0[plain..].iter().take_while(|unit| **unit >= 0x80).count();
            out.extend(JsStr::from_units(&rest.0[plain..plain + wide]).chars_lossless().map(|decoded| decoded.unwrap_or('\u{FFFD}')));
            rest = JsStr::from_units(&rest.0[plain + wide..]);
        }
        out
    }

    //~ UTF-8 text when the string is well formed, `None` when it holds a lone
    //~ surrogate.
    fn to_str_exact(&self) -> Option<String> { self.as_js_str().chars_lossless().collect::<Result<String, u16>>().ok() }

    //~ The string upper-cased by the Unicode default rules (`toUpperCase`); a
    //~ lone surrogate passes through unchanged.
    fn to_upper_case(&self) -> JsString { self.as_js_str().map_case(u8::to_ascii_uppercase, str::to_uppercase) }

    //~ The string lower-cased by the Unicode default rules (`toLowerCase`); a
    //~ lone surrogate passes through unchanged.
    fn to_lower_case(&self) -> JsString { self.as_js_str().map_case(u8::to_ascii_lowercase, str::to_lowercase) }

    //~ Whether the string starts with the text `prefix`.
    fn eq_str_prefix(&self, prefix: &str) -> bool {
        let mut units = self.as_js_str().0.iter();
        prefix.encode_utf16().all(|unit| units.next() == Some(&unit))
    }

    //~ See [`JsStr::strip_str_prefix`].
    fn strip_str_prefix(&self, prefix: &str) -> Option<JsStr<'_>> { self.as_js_str().strip_str_prefix(prefix) }

    //~ Whether the string holds exactly the text `other`.
    #[inline]
    fn eq_str(&self, other: &str) -> bool {
        //~ Compare without encoding `other` into a buffer: equal strings
        //~ have equal unit counts, and the encoder yields units in order.
        let units = self.as_js_str().0;
        if other.is_ascii() {
            return units.len() == other.len()
                && units.iter().zip(other.bytes()).all(|(&unit, byte)| unit == u16::from(byte));
        }
        units.iter().copied().eq(other.encode_utf16())
    }
}

impl SmeltJsText for JsString {
    fn as_js_str(&self) -> JsStr<'_> {
        JsStr(&self.0)
    }

    //~ A clone: the buffer is shared, and copied only if one side appends.
    fn to_js_string(&self) -> JsString {
        self.clone()
    }
}

impl SmeltJsText for JsStr<'_> {
    fn as_js_str(&self) -> JsStr<'_> {
        *self
    }
}

impl<T: SmeltJsText + ?Sized> SmeltJsText for &T {
    fn as_js_str(&self) -> JsStr<'_> {
        (**self).as_js_str()
    }

    fn to_js_string(&self) -> JsString {
        (**self).to_js_string()
    }
}

//~ A `JsString` key is found by its code units: `[u16]` is the borrowed form
//~ that hashes and compares as the key does, which a `JsStr` view (a value,
//~ not a place to borrow) cannot be.
impl ::std::borrow::Borrow<[u16]> for JsString {
    fn borrow(&self) -> &[u16] {
        &self.0
    }
}

impl From<Vec<u16>> for JsString {
    fn from(units: Vec<u16>) -> Self {
        Self(::std::rc::Rc::new(units))
    }
}

impl From<&str> for JsString {
    fn from(text: &str) -> Self {
        //~ ASCII has one code unit per byte. The exact length iterator
        //~ lets Vec allocate once and widen bytes without a UTF-8 decoder.
        if text.is_ascii() {
            return Self::from(text.bytes().map(u16::from).collect::<Vec<_>>());
        }
        //~ Other text is mostly ASCII too: widen each run of it the same way.
        let mut units = Vec::with_capacity(text.len());
        let mut rest = text;
        while !rest.is_empty() {
            let (plain, other) = rest.split_at(rest.bytes().position(|byte| !byte.is_ascii()).unwrap_or(rest.len()));
            units.extend(plain.bytes().map(u16::from));
            let (wide, next) = other.split_at(other.bytes().position(|byte| byte.is_ascii()).unwrap_or(other.len()));
            units.extend(wide.encode_utf16());
            rest = next;
        }
        Self::from(units)
    }
}

impl From<String> for JsString {
    fn from(text: String) -> Self {
        Self::from(text.as_str())
    }
}

impl From<&String> for JsString {
    fn from(text: &String) -> Self {
        Self::from(text.as_str())
    }
}

impl From<char> for JsString {
    fn from(ch: char) -> Self {
        let mut buffer = [0; 2];
        Self::from_units(ch.encode_utf16(&mut buffer))
    }
}

impl From<JsStr<'_>> for JsString {
    fn from(text: JsStr<'_>) -> Self {
        text.to_js_string()
    }
}

impl From<&JsStr<'_>> for JsString {
    fn from(text: &JsStr<'_>) -> Self {
        text.to_js_string()
    }
}

impl From<&Self> for JsString {
    fn from(text: &Self) -> Self {
        text.clone()
    }
}

impl<T: SmeltJsText + ?Sized> ::std::ops::Add<&T> for JsString {
    type Output = Self;

    //~ `text + &piece` moves `text` in, so a builder's handle is the only one
    //~ and the append is in place.
    fn add(mut self, other: &T) -> Self {
        self.push_str(other);
        self
    }
}

impl ::std::ops::Add<JsStr<'_>> for JsString {
    type Output = Self;

    fn add(mut self, other: JsStr<'_>) -> Self {
        self.push_str(other);
        self
    }
}

impl<T: SmeltJsText + ?Sized> ::std::ops::AddAssign<&T> for JsString {
    fn add_assign(&mut self, other: &T) {
        self.push_str(other);
    }
}

impl<P: SmeltJsText> FromIterator<P> for JsString {
    fn from_iter<I: IntoIterator<Item = P>>(pieces: I) -> Self {
        let mut out = Vec::new();
        for piece in pieces { out.extend_from_slice(piece.as_js_str().0); }
        Self::from(out)
    }
}

impl PartialEq<str> for JsStr<'_> {
    fn eq(&self, other: &str) -> bool {
        self.eq_str(other)
    }
}

impl PartialEq<&str> for JsStr<'_> {
    fn eq(&self, other: &&str) -> bool {
        self.eq_str(other)
    }
}

impl PartialEq<str> for JsString {
    fn eq(&self, other: &str) -> bool {
        self.eq_str(other)
    }
}

impl PartialEq<&str> for JsString {
    fn eq(&self, other: &&str) -> bool {
        self.eq_str(other)
    }
}

impl PartialEq<JsStr<'_>> for JsString {
    fn eq(&self, other: &JsStr<'_>) -> bool {
        self.as_js_str() == *other
    }
}

impl PartialEq<JsString> for JsStr<'_> {
    fn eq(&self, other: &JsString) -> bool {
        *self == other.as_js_str()
    }
}

impl ::std::fmt::Display for JsStr<'_> {
    //~ Writes UTF-8 in stack-sized chunks, a lone surrogate as U+FFFD, so
    //~ printing builds no `String`.
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        let mut buffer = [0u8; 256];
        let mut filled = 0;
        for decoded in self.chars_lossless() {
            if filled + 4 > buffer.len() {
                formatter.write_str(::std::str::from_utf8(&buffer[..filled]).map_err(|_utf8| ::std::fmt::Error)?)?;
                filled = 0;
            }
            filled += decoded.unwrap_or('\u{FFFD}').encode_utf8(&mut buffer[filled..]).len();
        }
        formatter.write_str(::std::str::from_utf8(&buffer[..filled]).map_err(|_utf8| ::std::fmt::Error)?)
    }
}

impl ::std::fmt::Display for JsString {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        ::std::fmt::Display::fmt(&self.as_js_str(), formatter)
    }
}

impl ::std::fmt::Debug for JsStr<'_> {
    //~ Quoted like `str`'s `Debug`, with a lone surrogate as `\u{d83d}`.
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        use ::std::fmt::Write as _;
        formatter.write_char('"')?;
        for decoded in self.chars_lossless() {
            match decoded {
                Ok(ch) => for escaped in ch.escape_debug() { formatter.write_char(escaped)?; },
                Err(lone) => write!(formatter, "\\u{{{lone:x}}}")?,
            }
        }
        formatter.write_char('"')
    }
}

impl ::std::fmt::Debug for JsString {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        ::std::fmt::Debug::fmt(&self.as_js_str(), formatter)
    }
}

//~ A search argument of the string methods: a JavaScript string, or text the
//~ emitter wrote as a Rust `&str` literal, encoded without allocating when it
//~ is short.
pub trait SmeltJsPattern {
    //~ Calls `read` with the pattern's code units.
    fn with_units<R>(&self, read: impl FnOnce(&[u16]) -> R) -> R;
}

impl SmeltJsPattern for str {
    fn with_units<R>(&self, read: impl FnOnce(&[u16]) -> R) -> R {
        let mut buffer = [0u16; 64];
        if self.len() <= buffer.len() {
            //~ A UTF-16 encoding is never longer than the UTF-8 one.
            let mut filled = 0;
            for unit in self.encode_utf16() { buffer[filled] = unit; filled += 1; }
            return read(&buffer[..filled]);
        }
        read(&self.encode_utf16().collect::<Vec<u16>>())
    }
}

impl SmeltJsPattern for String {
    fn with_units<R>(&self, read: impl FnOnce(&[u16]) -> R) -> R {
        self.as_str().with_units(read)
    }
}

impl SmeltJsPattern for JsStr<'_> {
    fn with_units<R>(&self, read: impl FnOnce(&[u16]) -> R) -> R {
        read(self.0)
    }
}

impl SmeltJsPattern for JsString {
    fn with_units<R>(&self, read: impl FnOnce(&[u16]) -> R) -> R {
        read(&self.0)
    }
}

impl<T: SmeltJsPattern + ?Sized> SmeltJsPattern for &T {
    fn with_units<R>(&self, read: impl FnOnce(&[u16]) -> R) -> R {
        (**self).with_units(read)
    }
}

/// The reads of a `HashMap` keyed by JavaScript strings by a key the emitter
/// spelled as a Rust `&str` literal (a source property name).
pub trait SmeltJsKeyedMap<V> {
    //~ The value at the key `key`, if any.
    fn get_text(&self, key: &str) -> Option<&V>;
}

impl<V, S: ::std::hash::BuildHasher> SmeltJsKeyedMap<V> for ::std::collections::HashMap<JsString, V, S> {
    fn get_text(&self, key: &str) -> Option<&V> {
        key.with_units(|units| self.get(units))
    }
}

impl SmeltHostText for JsStr<'_> {
    fn host_text(&self) -> ::std::borrow::Cow<'_, str> {
        ::std::borrow::Cow::Owned(self.to_string_lossy())
    }

    fn has_lone_surrogate(&self) -> bool {
        !self.is_well_formed()
    }
}

impl SmeltHostText for JsString {
    fn host_text(&self) -> ::std::borrow::Cow<'_, str> {
        ::std::borrow::Cow::Owned(self.to_string_lossy())
    }

    fn has_lone_surrogate(&self) -> bool {
        !self.is_well_formed()
    }
}

// @smelt:item-end

// @smelt:item smelt_text when js_string
/// What a string literal says.
#[allow(dead_code)]
#[derive(Clone, Copy)]
enum SmeltLiteral { Text(&'static str), Units(&'static [u16]) }

//~ One function for all literals: a lazy initializer in each `thread_local!` was a
//~ sixth of a program's unoptimised code.
/// The text of the literal `slot` belongs to, built when it is first read.
#[allow(dead_code)]
#[inline]
fn smelt_literal_text(slot: &'static ::std::thread::LocalKey<::std::cell::Cell<Option<&'static JsString>>>, literal: SmeltLiteral) -> &'static JsString {
    if let Some(text) = slot.get() { return text; }
    let text = smelt_new_literal_text(literal);
    slot.set(Some(text));
    text
}

#[allow(dead_code)]
#[cold]
#[inline(never)]
fn smelt_new_literal_text(literal: SmeltLiteral) -> &'static JsString {
    Box::leak(Box::new(match literal { SmeltLiteral::Text(text) => JsString::from(text), SmeltLiteral::Units(units) => JsString::from_units(units) }))
}

/// The text of a string literal: built once, and lent to each evaluation.
//~
//~ A `JsString` never changes under another handle (`push_str` copies a shared
//~ buffer first), and JavaScript strings have no identity, so one text serves
//~ every evaluation. It is never freed, so a destructor that runs at thread exit
//~ can still evaluate a literal.
#[allow(unused_macros)]
macro_rules! smelt_text {
    (@shared $text:expr) => {{
        thread_local! { static TEXT: ::std::cell::Cell<Option<&'static JsString>> = const { ::std::cell::Cell::new(None) }; }
        smelt_literal_text(&TEXT, $text)
    }};
    ([$($unit:literal),*]) => { smelt_text!(@shared SmeltLiteral::Units(&[$($unit),*])) };
    ($text:literal) => { smelt_text!(@shared SmeltLiteral::Text($text)) };
}
#[allow(unused_imports)]
pub(crate) use smelt_text;

/// A template or a sum of several pieces, each a text, in a buffer of their size.
#[allow(unused_macros)]
macro_rules! smelt_concat {
    ($($piece:expr),+) => { JsString::concat(&[$($piece.as_js_str()),+]) };
}
#[allow(unused_imports)]
pub(crate) use smelt_concat;

// @smelt:item-end

// @smelt:item impl_serde_for_JsString when dep_serde_json & js_string
//~ JSON text is UTF-8 in serde's data model, so a string crosses it as its
//~ UTF-8 text; a lone surrogate becomes U+FFFD there. `JSON.stringify` does
//~ not go through serde for strings (`smelt_json_stringify` writes them).
impl serde::Serialize for JsString {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error> where S: serde::Serializer {
        serializer.serialize_str(&self.to_string_lossy())
    }
}

impl<'de> serde::Deserialize<'de> for JsString {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error> where D: serde::Deserializer<'de> {
        <String as serde::Deserialize>::deserialize(deserializer).map(Self::from)
    }
}

// @smelt:item-end

//~ Emitted in every crate: a host item (headers, URLs, JSON, parsing) takes
//~ its text arguments through this trait whichever language called it, and
//~ the `JsString` item adds the impls for JavaScript strings.
// @smelt:item SmeltHostText
/// Text a host API reads as UTF-8: URLs, header names and values, request
/// bodies, digests.
//~ Host internals keep `String`, because their data model is
//~ UTF-8 bytes on the wire; a JavaScript string crosses into them here, a
//~ lone surrogate becoming U+FFFD as it does on Node's wire.
pub trait SmeltHostText {
    //~ The UTF-8 text, borrowed when it already is UTF-8.
    fn host_text(&self) -> ::std::borrow::Cow<'_, str>;

    //~ Whether the text holds a lone surrogate, which has no UTF-8 spelling
    //~ (only a JavaScript string can).
    fn has_lone_surrogate(&self) -> bool {
        false
    }

    //~ The UTF-8 text as an owned `String`, for a host value that keeps it.
    fn into_host_string(self) -> String where Self: Sized {
        self.host_text().into_owned()
    }
}

impl SmeltHostText for str {
    fn host_text(&self) -> ::std::borrow::Cow<'_, str> {
        ::std::borrow::Cow::Borrowed(self)
    }
}

impl SmeltHostText for String {
    fn host_text(&self) -> ::std::borrow::Cow<'_, str> {
        ::std::borrow::Cow::Borrowed(self)
    }

    fn into_host_string(self) -> String {
        self
    }
}

impl<T: SmeltHostText + ?Sized> SmeltHostText for &T {
    fn host_text(&self) -> ::std::borrow::Cow<'_, str> {
        (**self).host_text()
    }

    fn has_lone_surrogate(&self) -> bool {
        (**self).has_lone_surrogate()
    }
}

// @smelt:item-end
