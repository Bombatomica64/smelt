// The format string of a `console` call: Node's `util.format`.
//
// A format written in the call is applied when the program is compiled. The
// items here serve the rest: a first argument whose text is only known when
// the program runs, and `console` itself held as a value.

// @smelt:item smelt_console_format when console_format
/// One argument of a `console` call whose format is only known at run time.
#[allow(dead_code)]
#[derive(Clone, Copy)]
enum SmeltFormatArg<'a> {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    Text(&'a JsString),
// @smelt:if bigint
    BigInt(&'a ::num_bigint::BigInt),
// @smelt:end
// @smelt:if inspect_styles
    //~ Anything else, drawn and converted at its own type.
    Value(&'a dyn SmeltInspect),
// @smelt:end
}

/// The argument without a directive, as `console.log(value)` prints it.
impl ::std::fmt::Display for SmeltFormatArg<'_> {
    fn fmt(&self, out: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        match self {
            Self::Undefined => out.write_str("undefined"),
            Self::Null => out.write_str("null"),
            Self::Bool(value) => ::std::fmt::Display::fmt(value, out),
            Self::Number(value) => out.write_str(&smelt_console_number(value)),
            Self::Text(value) => ::std::fmt::Display::fmt(value, out),
// @smelt:if bigint
            Self::BigInt(value) => write!(out, "{value}n"),
// @smelt:end
// @smelt:if inspect_styles
            Self::Value(value) => out.write_str(&value.smelt_console_text()),
// @smelt:end
        }
    }
}

#[allow(dead_code)]
impl SmeltFormatArg<'_> {
    /// The argument as `directive` (`s`, `d`, `i`, `f`, `j`, `O` or `o`) writes it.
    fn directive(self, directive: char) -> String {
        match (directive, self) {
// @smelt:if inspect_styles
            ('s', Self::Value(value)) => smelt_inspect_styled(value, SmeltInspectStyle::Shallow),
            ('o', Self::Value(value)) => smelt_inspect_styled(value, SmeltInspectStyle::Hidden),
            ('j', Self::Value(value)) => smelt_inspect_json(value),
            ('d', Self::Value(value)) => smelt_console_number(smelt_string_to_number(&smelt_inspect_styled(value, SmeltInspectStyle::Number))),
// @smelt:end
// @smelt:if bigint
            ('j', Self::BigInt(_)) => smelt_json_bigint(),
            ('i', Self::BigInt(_)) => self.to_string(),
// @smelt:end
            ('d', Self::Undefined) => "NaN".to_owned(),
            ('d', Self::Null) => "0".to_owned(),
            ('d', Self::Bool(value)) => u8::from(value).to_string(),
            ('d', Self::Text(value)) => smelt_console_number(smelt_js_string_to_number(value)),
            ('i', _) => smelt_console_number(smelt_parse_int(self.converted().as_str(), 0.0)),
            ('f', _) => smelt_console_number(smelt_parse_float(self.converted().as_str())),
            ('j', Self::Number(value)) if !value.is_finite() => "null".to_owned(),
            ('j', Self::Number(_)) => self.converted(),
            ('j', Self::Text(value)) => { let mut out = String::new(); smelt_json_quote(value, &mut out); out }
            ('O' | 'o', Self::Text(value)) => smelt_inspect_string(0, value),
            _ => self.to_string(),
        }
    }
    /// `String(value)`.
    fn converted(self) -> String {
        match self {
            Self::Number(value) => smelt_number_to_string(value),
// @smelt:if bigint
            Self::BigInt(value) => value.to_string(),
// @smelt:end
// @smelt:if inspect_styles
            Self::Value(value) => smelt_inspect_styled(value, SmeltInspectStyle::Text),
// @smelt:end
            _ => self.to_string(),
        }
    }
}

/// `console.log(first, ...rest)`, or `console.error` with `stderr`.
#[allow(dead_code)]
fn smelt_console_format(stderr: bool, args: &[SmeltFormatArg<'_>]) {
    let formatted = smelt_format(args);
    let line = SmeltFormatLine(formatted.as_ref().map(|(text, _)| text), formatted.as_ref().map_or(args, |(_, rest)| rest));
    if stderr { smelt_console_error(format_args!("{line}")); } else { smelt_console_log(format_args!("{line}")); }
}

/// The formatted text, if there is one, and the arguments after it.
struct SmeltFormatLine<'a>(Option<&'a String>, &'a [SmeltFormatArg<'a>]);

impl ::std::fmt::Display for SmeltFormatLine<'_> {
    fn fmt(&self, out: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        if let Some(text) = self.0 { out.write_str(text)?; }
        for (index, arg) in self.1.iter().enumerate() {
            if index > 0 || self.0.is_some() { out.write_str(" ")?; }
            ::std::fmt::Display::fmt(arg, out)?;
        }
        Ok(())
    }
}

/// The formatted text and the arguments no directive took; `None` when the
/// first argument is no format.
//~ `formatWithOptionsInternal`. A first argument without `%` costs the search.
fn smelt_format<'a>(args: &'a [SmeltFormatArg<'a>]) -> Option<(String, &'a [SmeltFormatArg<'a>])> {
    let [SmeltFormatArg::Text(format), rest @ ..] = args else { return None };
    let (units, mut rest) = (format.units(), rest);
    if rest.is_empty() || !units.contains(&u16::from(b'%')) { return None; }
    let (mut text, mut written, mut index) = (String::new(), 0, 0);
    while index + 1 < units.len() {
        if units[index] != u16::from(b'%') { index += 1; continue; }
        let directive = char::from_u32(u32::from(units[index + 1])).unwrap_or('\0');
        let value = match (directive, rest) {
            ('%', _) => "%".to_owned(),
            ('c', [_, after @ ..]) => { rest = after; String::new() }
            ('s' | 'd' | 'i' | 'f' | 'j' | 'O' | 'o', [arg, after @ ..]) => { rest = after; arg.directive(directive) }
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
// @smelt:item-end

// @smelt:item smelt_json_bigint when bigint & console_format
/// The `TypeError` a bigint raises in JSON.
fn smelt_json_bigint() -> ! { smelt_panic_raise(SmeltPanic { class: "TypeError".to_owned(), message: "Do not know how to serialize a BigInt".to_owned() }) }
// @smelt:item-end
