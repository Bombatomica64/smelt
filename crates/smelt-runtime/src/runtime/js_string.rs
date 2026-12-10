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
// live on `JsStr`; the `SmeltJsText` trait forwards them so a `JsString`
// answers them too (the part `Deref` plays for `String`), and `JsString` adds
// what needs ownership. A clone shares the buffer.
// Appending (`a + &b`, `push_str`) writes in place when the handle is the only
// one and copies first when the buffer is shared: the emitter compiles
// `text += piece` to `text = text + &piece` with `text` moved into the `+`, so a
// builder loop stays linear.
//
// Text leaves through `Display`, which writes UTF-8 and replaces a lone
// surrogate with U+FFFD, as Node does on stdout.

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

impl<'a> JsStr<'a> {
    //~ Views code units as a string.
    const fn from_units(units: &'a [u16]) -> Self {
        Self(units)
    }

    //~ The code units.
    const fn units(self) -> &'a [u16] {
        self.0
    }

    //~ An owned copy (`to_owned` on `&self`, so it is found before the
    //~ `ToOwned` every `Clone` type has, which would copy the view).
    #[allow(clippy::wrong_self_convention, clippy::trivially_copy_pass_by_ref)]
    fn to_owned(&self) -> JsString {
        JsString::from_units(self.0)
    }

    //~ The JavaScript `length`: the number of code units.
    const fn len(self) -> usize {
        self.0.len()
    }

    //~ Whether this is the empty string.
    const fn is_empty(self) -> bool {
        self.0.is_empty()
    }

    //~ The code unit at `index` (`charCodeAt`), if any.
    fn unit_at(self, index: usize) -> Option<u16> {
        self.0.get(index).copied()
    }

    //~ The one-unit string at `index` (`charAt`, `s[i]`), if any. At either
    //~ half of a surrogate pair this is that lone half.
    fn char_at(self, index: usize) -> Option<JsString> {
        self.0.get(index).map(|unit| JsString::from_units(&[*unit]))
    }

    //~ The code point at `index` (`codePointAt`): a whole surrogate pair when
    //~ `index` holds its leading half, else the unit there.
    fn code_point_at(self, index: usize) -> Option<u32> {
        let first = *self.0.get(index)?;
        //~ No let chain: generated crates may use an edition before 2024.
        let second = self.0.get(index + 1).copied().filter(|unit| (0xD800..0xDC00).contains(&first) && (0xDC00..0xE000).contains(unit));
        Some(second.map_or_else(|| u32::from(first), |second| 0x10000 + ((u32::from(first) - 0xD800) << 10) + (u32::from(second) - 0xDC00)))
    }

    //~ The code units `start..end`, clamped to the string; empty when
    //~ `end <= start`. A cut may split a surrogate pair, leaving lone halves.
    fn slice(self, start: usize, end: usize) -> JsString {
        let end = end.min(self.0.len());
        if end <= start { return JsString::default(); }
        JsString::from_units(&self.0[start..end])
    }

    //~ [`Self::slice`] as a borrowed view.
    fn sub(self, start: usize, end: usize) -> Self {
        let end = end.min(self.0.len());
        Self::from_units(self.0.get(start.min(end)..end).unwrap_or(&[]))
    }

    //~ The first index at or after `from` where `needle` occurs (`indexOf`).
    //~
    //~ `from` past the end is the end, so an empty needle is found at
    //~ `min(from, length)`, as in JavaScript.
    fn index_of(self, needle: impl SmeltJsPattern, from: usize) -> Option<usize> {
        needle.with_units(|needle| self.index_of_units(needle, from))
    }

    //~ [`Self::index_of`] over a needle's code units.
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

    //~ The last index at or before `from` where `needle` occurs (`lastIndexOf`).
    fn last_index_of(self, needle: impl SmeltJsPattern, from: usize) -> Option<usize> {
        needle.with_units(|needle| {
        let haystack = self.0;
        let last_start = haystack.len().checked_sub(needle.len())?;
        (0..=from.min(last_start)).rev().find(|at| haystack[*at..*at + needle.len()] == *needle)
        })
    }

    //~ Whether `needle` occurs anywhere (`includes`).
    fn contains(self, needle: impl SmeltJsPattern) -> bool {
        self.index_of(needle, 0).is_some()
    }

    //~ Whether the string starts with `prefix` (`startsWith`).
    fn starts_with(self, prefix: impl SmeltJsPattern) -> bool {
        prefix.with_units(|prefix| self.0.starts_with(prefix))
    }

    //~ Whether the string ends with `suffix` (`endsWith`).
    fn ends_with(self, suffix: impl SmeltJsPattern) -> bool {
        suffix.with_units(|suffix| self.0.ends_with(suffix))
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

    //~ The string repeated `count` times (`repeat`).
    fn repeat(self, count: usize) -> JsString {
        JsString::from(self.0.repeat(count))
    }

    //~ The pieces between occurrences of `separator` (`split`), at most
    //~ `limit` of them. An empty separator splits into single code units.
    fn split(self, separator: impl SmeltJsPattern, limit: usize) -> Vec<JsString> {
        separator.with_units(|separator| self.split_units(separator, limit))
    }

    //~ [`Self::split`] over a separator's code units.
    fn split_units(self, separator: &[u16], limit: usize) -> Vec<JsString> {
        let mut pieces = Vec::new();
        if limit == 0 { return pieces; }
        if separator.is_empty() {
            pieces.extend(self.0.iter().take(limit).map(|unit| JsString::from_units(&[*unit])));
            return pieces;
        }
        let mut start = 0;
        while let Some(at) = self.index_of_units(separator, start) {
            pieces.push(self.slice(start, at));
            if pieces.len() == limit { return pieces; }
            start = at + separator.len();
        }
        pieces.push(self.slice(start, self.len()));
        pieces
    }

    //~ The string with its first occurrence of `pattern` replaced by
    //~ `replacement` (`replace` with a string pattern and a plain
    //~ replacement, no `$` substitutions).
    fn replace_first(self, pattern: impl SmeltJsPattern, replacement: impl SmeltJsText) -> JsString {
        let replacement = replacement.as_js_str();
        pattern.with_units(|pattern| self.index_of_units(pattern, 0).map_or_else(|| self.to_owned(), |at| {
            let mut out = Vec::with_capacity(self.len() - pattern.len() + replacement.len());
            out.extend_from_slice(&self.0[..at]);
            out.extend_from_slice(replacement.0);
            out.extend_from_slice(&self.0[at + pattern.len()..]);
            JsString::from(out)
        }))
    }

    //~ The string with every occurrence of `pattern` replaced by `replacement`
    //~ (`replaceAll` with a string pattern and a plain replacement). An empty
    //~ pattern matches before every unit and at the end.
    fn replace_all(self, pattern: impl SmeltJsPattern, replacement: impl SmeltJsText) -> JsString {
        let replacement = replacement.as_js_str();
        pattern.with_units(|pattern| self.replace_all_units(pattern, replacement))
    }

    //~ [`Self::replace_all`] over a pattern's code units.
    fn replace_all_units(self, pattern: &[u16], replacement: JsStr<'_>) -> JsString {
        let mut out = Vec::with_capacity(self.len());
        if pattern.is_empty() {
            for unit in self.0 {
                out.extend_from_slice(replacement.0);
                out.push(*unit);
            }
            out.extend_from_slice(replacement.0);
            return JsString::from(out);
        }
        let mut start = 0;
        while let Some(at) = self.index_of_units(pattern, start) {
            out.extend_from_slice(&self.0[start..at]);
            out.extend_from_slice(replacement.0);
            start = at + pattern.len();
        }
        out.extend_from_slice(&self.0[start..]);
        JsString::from(out)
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

    //~ One string per code point (`[...s]`): a surrogate pair is one piece.
    fn code_point_strings(self) -> Vec<JsString> {
        let mut pieces = Vec::with_capacity(self.len());
        let mut at = 0;
        while at < self.0.len() {
            let width = if self.code_point_at(at).is_some_and(|point| point > 0xFFFF) { 2 } else { 1 };
            pieces.push(JsString::from_units(&self.0[at..at + width]));
            at += width;
        }
        pieces
    }

    //~ Whether the string has no lone surrogate (`isWellFormed`).
    fn is_well_formed(self) -> bool {
        self.chars_lossless().all(|decoded| decoded.is_ok())
    }

    //~ The string with each lone surrogate replaced by U+FFFD (`toWellFormed`).
    fn to_well_formed(self) -> JsString {
        if self.is_well_formed() { return self.to_owned(); }
        let mut out = Vec::with_capacity(self.len());
        for decoded in self.chars_lossless() {
            let mut buffer = [0; 2];
            out.extend_from_slice(decoded.unwrap_or('\u{FFFD}').encode_utf16(&mut buffer));
        }
        JsString::from(out)
    }

    //~ UTF-8 text, a lone surrogate becoming U+FFFD: what Node writes to stdout.
    fn to_string_lossy(self) -> String {
        if self.0.iter().all(|unit| *unit < 0x80) {
            //~ ASCII: every unit is one byte.
            return self.0.iter().map(|unit| char::from(u8::try_from(*unit).unwrap_or(b'?'))).collect();
        }
        self.chars_lossless().map(|decoded| decoded.unwrap_or('\u{FFFD}')).collect()
    }

    //~ UTF-8 text when the string is well formed, `None` when it holds a lone
    //~ surrogate.
    fn to_str_exact(self) -> Option<String> {
        self.chars_lossless().collect::<Result<String, u16>>().ok()
    }

    //~ The string upper-cased by the Unicode default rules (`toUpperCase`); a
    //~ lone surrogate passes through unchanged.
    fn to_upper_case(self) -> JsString {
        self.map_case(u8::to_ascii_uppercase, str::to_uppercase)
    }

    //~ The string lower-cased by the Unicode default rules (`toLowerCase`); a
    //~ lone surrogate passes through unchanged.
    fn to_lower_case(self) -> JsString {
        self.map_case(u8::to_ascii_lowercase, str::to_lowercase)
    }

    //~ Case mapping: `ascii` per unit when the text is ASCII, else `full` over
    //~ each well-formed run, so the standard library's special casing and
    //~ final-sigma rules apply and lone surrogates stay where they are.
    fn map_case(self, ascii: fn(&u8) -> u8, full: fn(&str) -> String) -> JsString {
        if self.0.iter().all(|unit| *unit < 0x80) {
            return JsString::from(self.0.iter().map(|unit| u16::from(ascii(&u8::try_from(*unit).unwrap_or(b'?')))).collect::<Vec<u16>>());
        }
        let mut out = Vec::with_capacity(self.len());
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

    //~ Whether the string starts with the text `prefix`.
    fn eq_str_prefix(self, prefix: &str) -> bool {
        let mut units = self.0.iter();
        prefix.encode_utf16().all(|unit| units.next() == Some(&unit))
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

    //~ Whether the string holds exactly the text `other`.
    fn eq_str(self, other: &str) -> bool {
        //~ Compare without encoding `other` into a buffer: equal strings
        //~ have equal unit counts, and the encoder yields units in order.
        let mut units = other.encode_utf16();
        self.0.iter().all(|unit| units.next() == Some(*unit)) && units.next().is_none()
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

    //~ Appends `other`, in place when this handle is the buffer's only owner.
    fn push_str(&mut self, other: impl SmeltJsText) {
        let other = other.as_js_str();
        if other.is_empty() { return; }
        ::std::rc::Rc::make_mut(&mut self.0).extend_from_slice(other.0);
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
//~ What `Deref<Target = str>` is to `String`: the read-only string methods
//~ are [`JsStr`]'s, and this trait forwards each one so a `JsString` (or a
//~ reference to either) answers it too. A read-only parameter takes
//~ `impl SmeltJsText`, as `std` takes `impl AsRef<Path>`, so `&text`,
//~ `&view` and `view` are all arguments.
pub trait SmeltJsText {
    //~ The borrowed view.
    fn as_js_str(&self) -> JsStr<'_>;

    //~ An owned copy: the `JsString` itself (a shared handle) or a copy of a
    //~ view's units.
    fn to_js_string(&self) -> JsString { self.as_js_str().to_owned() }
    //~ See [`JsStr::units`].
    fn units(&self) -> &[u16] { self.as_js_str().units() }
    //~ See [`JsStr::len`].
    fn len(&self) -> usize { self.as_js_str().len() }
    //~ See [`JsStr::is_empty`].
    fn is_empty(&self) -> bool { self.as_js_str().is_empty() }
    //~ See [`JsStr::unit_at`].
    fn unit_at(&self, index: usize) -> Option<u16> { self.as_js_str().unit_at(index) }
    //~ See [`JsStr::char_at`].
    fn char_at(&self, index: usize) -> Option<JsString> { self.as_js_str().char_at(index) }
    //~ See [`JsStr::code_point_at`].
    fn code_point_at(&self, index: usize) -> Option<u32> { self.as_js_str().code_point_at(index) }
    //~ See [`JsStr::slice`].
    fn slice(&self, start: usize, end: usize) -> JsString { self.as_js_str().slice(start, end) }
    //~ See [`JsStr::sub`].
    fn sub(&self, start: usize, end: usize) -> JsStr<'_> { self.as_js_str().sub(start, end) }
    //~ See [`JsStr::index_of`].
    fn index_of(&self, needle: impl SmeltJsPattern, from: usize) -> Option<usize> { self.as_js_str().index_of(needle, from) }
    //~ See [`JsStr::index_of_units`].
    fn index_of_units(&self, needle: &[u16], from: usize) -> Option<usize> { self.as_js_str().index_of_units(needle, from) }
    //~ See [`JsStr::last_index_of`].
    fn last_index_of(&self, needle: impl SmeltJsPattern, from: usize) -> Option<usize> { self.as_js_str().last_index_of(needle, from) }
    //~ See [`JsStr::contains`].
    fn contains(&self, needle: impl SmeltJsPattern) -> bool { self.as_js_str().contains(needle) }
    //~ See [`JsStr::starts_with`].
    fn starts_with(&self, prefix: impl SmeltJsPattern) -> bool { self.as_js_str().starts_with(prefix) }
    //~ See [`JsStr::ends_with`].
    fn ends_with(&self, suffix: impl SmeltJsPattern) -> bool { self.as_js_str().ends_with(suffix) }
    //~ See [`JsStr::trim`].
    fn trim(&self) -> JsStr<'_> { self.as_js_str().trim() }
    //~ See [`JsStr::trim_start`].
    fn trim_start(&self) -> JsStr<'_> { self.as_js_str().trim_start() }
    //~ See [`JsStr::trim_end`].
    fn trim_end(&self) -> JsStr<'_> { self.as_js_str().trim_end() }
    //~ See [`JsStr::repeat`].
    fn repeat(&self, count: usize) -> JsString { self.as_js_str().repeat(count) }
    //~ See [`JsStr::split`].
    fn split(&self, separator: impl SmeltJsPattern, limit: usize) -> Vec<JsString> { self.as_js_str().split(separator, limit) }
    //~ See [`JsStr::replace_first`].
    fn replace_first(&self, pattern: impl SmeltJsPattern, replacement: impl SmeltJsText) -> JsString { self.as_js_str().replace_first(pattern, replacement) }
    //~ See [`JsStr::replace_all`].
    fn replace_all(&self, pattern: impl SmeltJsPattern, replacement: impl SmeltJsText) -> JsString { self.as_js_str().replace_all(pattern, replacement) }
    //~ See [`JsStr::chars_lossless`].
    fn chars_lossless(&self) -> impl Iterator<Item = Result<char, u16>> + '_ { self.as_js_str().chars_lossless() }
    //~ See [`JsStr::code_points`].
    fn code_points(&self) -> impl Iterator<Item = u32> + '_ { self.as_js_str().code_points() }
    //~ See [`JsStr::code_point_strings`].
    fn code_point_strings(&self) -> Vec<JsString> { self.as_js_str().code_point_strings() }
    //~ See [`JsStr::is_well_formed`].
    fn is_well_formed(&self) -> bool { self.as_js_str().is_well_formed() }
    //~ See [`JsStr::to_well_formed`].
    fn to_well_formed(&self) -> JsString { self.as_js_str().to_well_formed() }
    //~ See [`JsStr::to_string_lossy`].
    fn to_string_lossy(&self) -> String { self.as_js_str().to_string_lossy() }
    //~ See [`JsStr::to_str_exact`].
    fn to_str_exact(&self) -> Option<String> { self.as_js_str().to_str_exact() }
    //~ See [`JsStr::to_upper_case`].
    fn to_upper_case(&self) -> JsString { self.as_js_str().to_upper_case() }
    //~ See [`JsStr::to_lower_case`].
    fn to_lower_case(&self) -> JsString { self.as_js_str().to_lower_case() }
    //~ See [`JsStr::eq_str_prefix`].
    fn eq_str_prefix(&self, prefix: &str) -> bool { self.as_js_str().eq_str_prefix(prefix) }
    //~ See [`JsStr::strip_str_prefix`].
    fn strip_str_prefix(&self, prefix: &str) -> Option<JsStr<'_>> { self.as_js_str().strip_str_prefix(prefix) }
    //~ See [`JsStr::eq_str`].
    fn eq_str(&self, other: &str) -> bool { self.as_js_str().eq_str(other) }
}

impl SmeltJsText for JsString {
    fn as_js_str(&self) -> JsStr<'_> {
        JsStr(&self.0)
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
        Self::from(text.encode_utf16().collect::<Vec<u16>>())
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
        text.to_owned()
    }
}

impl From<&JsStr<'_>> for JsString {
    fn from(text: &JsStr<'_>) -> Self {
        text.to_owned()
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
