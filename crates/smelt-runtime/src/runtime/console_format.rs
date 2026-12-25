// The format string of a `console` call: Node's `util.format`.
//
// A format written in the call is applied when the program is compiled. The
// items here serve the rest: a first argument whose text is only known when
// the program runs, and `console` itself held as a value.

// @smelt:item smelt_console_format when console_format
/// One argument of a `console` call whose format is only known at run time.
trait SmeltFormatArg {
    //~ The argument without a directive, as `console.log(value)` prints it.
    fn smelt_plain(&self, out: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result;
    //~ The argument as `directive` (`s`, `d`, `i`, `f`, `j`, `O` or `o`) writes it.
    fn smelt_directive(&self, directive: char) -> String;
    //~ The string this argument holds, which a first argument formats with.
    fn smelt_format_text(&self) -> Option<::std::borrow::Cow<'_, JsString>> { None }
}

/// `console.log(first, ...rest)`, or `console.error` with `stderr`.
#[allow(dead_code)]
fn smelt_console_format(stderr: bool, args: &[&dyn SmeltFormatArg]) {
    let line = |text: ::std::fmt::Arguments<'_>| if stderr { smelt_console_error(text) } else { smelt_console_log(text) };
    match smelt_format(args) {
        Some((text, [])) => line(format_args!("{text}")),
        Some((text, rest)) => line(format_args!("{text} {}", SmeltFormatPlain(rest))),
        None => line(format_args!("{}", SmeltFormatPlain(args))),
    }
}

/// Arguments printed without a format, a space between them.
struct SmeltFormatPlain<'a>(&'a [&'a dyn SmeltFormatArg]);

impl ::std::fmt::Display for SmeltFormatPlain<'_> {
    fn fmt(&self, out: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        for (index, arg) in self.0.iter().enumerate() {
            if index > 0 { out.write_str(" ")?; }
            arg.smelt_plain(out)?;
        }
        Ok(())
    }
}

/// The formatted text and the arguments no directive took; `None` when the
/// first argument is no format.
//~ `formatWithOptionsInternal`. A first argument without `%` costs the search.
fn smelt_format<'a>(args: &'a [&'a dyn SmeltFormatArg]) -> Option<(String, &'a [&'a dyn SmeltFormatArg])> {
    let (first, mut rest) = args.split_first()?;
    if rest.is_empty() { return None; }
    let format = first.smelt_format_text()?;
    let units = format.units();
    if !units.contains(&u16::from(b'%')) { return None; }
    let (mut text, mut written, mut index) = (String::new(), 0, 0);
    while index + 1 < units.len() {
        if units[index] != u16::from(b'%') { index += 1; continue; }
        let directive = char::from_u32(u32::from(units[index + 1])).unwrap_or('\0');
        let value = match (directive, rest) {
            ('%', _) => "%".to_owned(),
            ('c', [_, after @ ..]) => { rest = after; String::new() }
            ('s' | 'd' | 'i' | 'f' | 'j' | 'O' | 'o', [arg, after @ ..]) => { rest = after; arg.smelt_directive(directive) }
            _ => { index += 2; continue; }
        };
        text.push_str(&String::from_utf16_lossy(&units[written..index]));
        text.push_str(&value);
        index += 2;
        written = index;
    }
    if written == 0 { return None; }
    text.push_str(&String::from_utf16_lossy(&units[written..]));
    Some((text, rest))
}

impl SmeltFormatArg for f64 {
    fn smelt_plain(&self, out: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { out.write_str(&smelt_console_number(*self)) }
    fn smelt_directive(&self, directive: char) -> String {
        match directive {
            'i' => smelt_console_number(smelt_parse_int(smelt_number_to_string(*self).as_str(), 0.0)),
            'f' => smelt_console_number(smelt_parse_float(smelt_number_to_string(*self).as_str())),
            'j' if !self.is_finite() => "null".to_owned(),
            'j' => smelt_number_to_string(*self),
            _ => smelt_console_number(*self),
        }
    }
}

// @smelt:if int32_values
impl SmeltFormatArg for i32 {
    fn smelt_plain(&self, out: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { f64::from(*self).smelt_plain(out) }
    fn smelt_directive(&self, directive: char) -> String { f64::from(*self).smelt_directive(directive) }
}

// @smelt:end
impl SmeltFormatArg for bool {
    fn smelt_plain(&self, out: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { ::std::fmt::Display::fmt(self, out) }
    fn smelt_directive(&self, directive: char) -> String {
        match directive {
            'd' => u8::from(*self).to_string(),
            'i' | 'f' => "NaN".to_owned(),
            _ => self.to_string(),
        }
    }
}

impl SmeltFormatArg for JsString {
    fn smelt_plain(&self, out: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { ::std::fmt::Display::fmt(self, out) }
    fn smelt_directive(&self, directive: char) -> String {
        match directive {
            'd' => smelt_console_number(smelt_js_string_to_number(self)),
            'i' => smelt_console_number(smelt_parse_int(self, 0.0)),
            'f' => smelt_console_number(smelt_parse_float(self)),
            'j' => { let mut out = String::new(); smelt_json_quote(self, &mut out); out }
            'O' | 'o' => smelt_inspect_string(&SmeltInspectContext::default(), self),
            _ => self.to_string_lossy(),
        }
    }
    fn smelt_format_text(&self) -> Option<::std::borrow::Cow<'_, JsString>> { Some(::std::borrow::Cow::Borrowed(self)) }
}

impl SmeltFormatArg for () {
    fn smelt_plain(&self, out: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { out.write_str("undefined") }
    fn smelt_directive(&self, directive: char) -> String { if matches!(directive, 'd' | 'i' | 'f') { "NaN" } else { "undefined" }.to_owned() }
}

/// `null`, or a value: a `T | null` argument.
#[allow(dead_code)]
struct SmeltFormatNullable<'a, T>(&'a Option<T>);

impl<T: SmeltFormatArg> SmeltFormatArg for SmeltFormatNullable<'_, T> {
    fn smelt_plain(&self, out: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        match self.0 { Some(value) => value.smelt_plain(out), None => out.write_str("null") }
    }
    fn smelt_directive(&self, directive: char) -> String {
        match (self.0, directive) { (Some(value), _) => value.smelt_directive(directive), (None, 'd') => "0".to_owned(), (None, 'i' | 'f') => "NaN".to_owned(), (None, _) => "null".to_owned() }
    }
    fn smelt_format_text(&self) -> Option<::std::borrow::Cow<'_, JsString>> { self.0.as_ref()?.smelt_format_text() }
}

impl<T: SmeltFormatArg> SmeltFormatArg for Option<T> {
    fn smelt_plain(&self, out: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        match self { Some(value) => value.smelt_plain(out), None => ().smelt_plain(out) }
    }
    fn smelt_directive(&self, directive: char) -> String {
        self.as_ref().map_or_else(|| ().smelt_directive(directive), |value| value.smelt_directive(directive))
    }
    fn smelt_format_text(&self) -> Option<::std::borrow::Cow<'_, JsString>> { self.as_ref()?.smelt_format_text() }
}

// @smelt:if bigint
impl SmeltFormatArg for ::num_bigint::BigInt {
    fn smelt_plain(&self, out: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { write!(out, "{self}n") }
    fn smelt_directive(&self, directive: char) -> String {
        match directive {
            'f' => smelt_console_number(smelt_parse_float(self.to_string().as_str())),
            'j' => smelt_panic_raise(SmeltPanic { class: "TypeError".to_owned(), message: "Do not know how to serialize a BigInt".to_owned() }),
            _ => format!("{self}n"),
        }
    }
}

// @smelt:end
// @smelt:item-end

// @smelt:item SmeltFormatObject when console_format_object
/// An argument that is no primitive: drawn at its own type, and erased only
/// where a directive takes it.
#[allow(dead_code)]
struct SmeltFormatValue<'a, T>(&'a T);

impl<T: SmeltInspect + IntoSmeltUnknown + Clone> SmeltFormatArg for SmeltFormatValue<'_, T> {
    fn smelt_plain(&self, out: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { out.write_str(&self.0.smelt_console_text()) }
    fn smelt_directive(&self, directive: char) -> String {
        match directive {
            'O' => return smelt_inspect_styled(self.0, SmeltInspectStyle::Console),
            'o' => return smelt_inspect_styled(self.0, SmeltInspectStyle::Hidden),
            _ => {}
        }
        match self.0.clone().into_smelt_unknown() {
            SmeltUnknown::Object(object) if directive == 's' && !smelt_converts_itself(&object) => smelt_inspect_styled(self.0, SmeltInspectStyle::Shallow),
            erased => erased.smelt_directive(directive),
        }
    }
}

/// A first argument that is a string or something else, with the string it holds.
#[allow(dead_code)]
struct SmeltFormatFirst<'a>(&'a dyn SmeltFormatArg, Option<&'a JsString>);

impl SmeltFormatArg for SmeltFormatFirst<'_> {
    fn smelt_plain(&self, out: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { self.0.smelt_plain(out) }
    fn smelt_directive(&self, directive: char) -> String { self.0.smelt_directive(directive) }
    fn smelt_format_text(&self) -> Option<::std::borrow::Cow<'_, JsString>> { self.1.map(::std::borrow::Cow::Borrowed) }
}

/// [`SmeltFormatValue`] of a type whose text or erasure its impls do not say.
#[allow(dead_code)]
struct SmeltFormatObject<'a, T> { value: &'a T, plain: fn(&T) -> String, erased: fn(T) -> SmeltUnknown }

impl<T: Clone> SmeltFormatArg for SmeltFormatObject<'_, T> {
    fn smelt_plain(&self, out: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { out.write_str(&(self.plain)(self.value)) }
    fn smelt_directive(&self, directive: char) -> String { (self.erased)(self.value.clone()).smelt_directive(directive) }
    fn smelt_format_text(&self) -> Option<::std::borrow::Cow<'_, JsString>> { if let SmeltUnknown::String(text) = (self.erased)(self.value.clone()) { Some(::std::borrow::Cow::Owned(text)) } else { None } }
}

impl SmeltFormatArg for SmeltUnknown {
    fn smelt_plain(&self, out: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { out.write_str(&self.smelt_console_text()) }
    fn smelt_directive(&self, directive: char) -> String {
        match (directive, self) {
// @smelt:if bigint
            ('s' | 'd' | 'i' | 'f' | 'j', Self::BigInt(value)) => value.smelt_directive(directive),
// @smelt:end
            ('s' | 'd', Self::Number(value)) => value.smelt_directive(directive),
            ('s', Self::Object(object)) if !smelt_converts_itself(object) => smelt_inspect_styled(self, SmeltInspectStyle::Shallow),
            ('s', Self::Array(_)) => smelt_inspect_styled(self, SmeltInspectStyle::Shallow),
            ('s', _) => smelt_erased_to_js_string(self).to_string_lossy(),
            ('d' | 'i' | 'f', Self::Symbol(_)) => "NaN".to_owned(),
            ('d', Self::Array(_)) | ('i' | 'f', _) => smelt_erased_to_js_string(self).smelt_directive(directive),
            ('d', _) => smelt_console_number(smelt_unknown_to_number(self)),
            ('j', _) => match smelt_json_stringify_value(self) {
                Ok(text) => text.unwrap_or_else(|| "undefined".to_owned()),
                Err(message) => smelt_panic_throw(smelt_prototype_type_error(message.to_owned())),
            },
            ('o', _) => smelt_inspect_styled(self, SmeltInspectStyle::Hidden),
            _ => smelt_inspect_styled(self, SmeltInspectStyle::Console),
        }
    }
    fn smelt_format_text(&self) -> Option<::std::borrow::Cow<'_, JsString>> { if let Self::String(text) = self { Some(::std::borrow::Cow::Borrowed(text)) } else { None } }
}

/// Whether `object` has a `toString` of its own making, which `%s` calls; any
/// other object is drawn.
fn smelt_converts_itself(object: &SmeltObject) -> bool {
    ["toString", "__smelt_proto:toString", "__smelt_method:toString", "__smelt_symbol_to_primitive", "__smelt_method:__smelt_symbol_to_primitive"].iter().any(|name| object.contains_key(*name))
}
// @smelt:item-end
