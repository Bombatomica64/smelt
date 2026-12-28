// Python's format-spec mini-language: `f"{x:.2f}"`, `format(n, ">8,")`.
//
// `[[fill]align][sign]["z"]["#"]["0"][width][grouping]["." precision][type]`,
// applied to an `int`, a `float` or a `str` with CPython's rules and its
// `ValueError`s for a spec the type does not take. Widths, precisions and
// truncation count code points.

// @smelt:item SmeltPyFormatSpec when py_format
/// A parsed format spec.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
struct SmeltPyFormatSpec {
    //~ The padding character, `None` when the spec names none.
    fill: Option<char>,
    //~ `<`, `>`, `^` or `=`, `None` for the type's default.
    align: Option<char>,
    //~ `+`, `-` or ` `, `None` when the spec names no sign.
    sign: Option<char>,
    //~ `z`: a negative zero formats as zero.
    no_negative_zero: bool,
    //~ `#`: the alternate form.
    alternate: bool,
    //~ The minimum width in code points.
    width: usize,
    //~ `,` or `_`.
    grouping: Option<char>,
    //~ The precision.
    precision: Option<usize>,
    //~ The presentation type.
    kind: Option<char>,
}

/// A `ValueError` with `message`, the error every bad spec raises.
#[allow(dead_code)]
fn smelt_py_format_error(message: &str) -> Box<dyn ::std::error::Error> {
    smelt_py_value_error(message)
}

/// Parse `spec`, refusing one that is malformed for an object of type
/// `type_name`.
#[allow(dead_code)]
fn smelt_py_parse_format_spec(spec: &str, type_name: &str) -> Result<SmeltPyFormatSpec, Box<dyn ::std::error::Error>> {
    let chars: Vec<char> = spec.chars().collect();
    let mut at = 0;
    let is_align = |ch: char| matches!(ch, '<' | '>' | '=' | '^');
    let (mut fill, mut align) = (None, None);
    if chars.len() >= 2 && is_align(chars[1]) {
        fill = Some(chars[0]);
        align = Some(chars[1]);
        at = 2;
    } else if chars.first().copied().is_some_and(is_align) {
        align = chars.first().copied();
        at = 1;
    }
    let sign = chars.get(at).copied().filter(|ch| matches!(ch, '+' | '-' | ' '));
    at += usize::from(sign.is_some());
    let no_negative_zero = chars.get(at) == Some(&'z');
    at += usize::from(no_negative_zero);
    let alternate = chars.get(at) == Some(&'#');
    at += usize::from(alternate);
    //~ A `0` before the width pads with zeros after the sign, unless the
    //~ spec already names a fill or an alignment.
    if chars.get(at) == Some(&'0') {
        fill = fill.or(Some('0'));
        align = align.or(Some('='));
        at += 1;
    }
    let digits = |from: usize| chars[from..].iter().take_while(|ch| ch.is_ascii_digit()).count();
    let width_digits = digits(at);
    let width = chars[at..at + width_digits].iter().collect::<String>().parse::<usize>().unwrap_or(0);
    at += width_digits;
    let grouping = chars.get(at).copied().filter(|ch| matches!(ch, ',' | '_'));
    at += usize::from(grouping.is_some());
    let mut precision = None;
    if chars.get(at) == Some(&'.') {
        let precision_digits = digits(at + 1);
        if precision_digits == 0 {
            return Err(smelt_py_format_error("Format specifier missing precision"));
        }
        precision = chars[at + 1..at + 1 + precision_digits].iter().collect::<String>().parse::<usize>().ok();
        at += 1 + precision_digits;
    }
    let kind = chars.get(at).copied();
    if chars.len() > at + usize::from(kind.is_some()) {
        return Err(smelt_py_format_error(&format!("Invalid format specifier '{spec}' for object of type '{type_name}'")));
    }
    Ok(SmeltPyFormatSpec { fill, align, sign, no_negative_zero, alternate, width, grouping, precision, kind })
}

/// `digits` (ASCII) with `separator` every `every` digits from the right.
#[allow(dead_code)]
fn smelt_py_group_digits(digits: &str, separator: char, every: usize) -> String {
    let mut out = String::with_capacity(digits.len() + digits.len() / every);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(every) {
            out.push(separator);
        }
        out.push(ch);
    }
    out
}

/// Lay out a formatted number: `sign` and `prefix` (`0x`), the `digits`
/// (grouped when the spec asks, and zero-padded through the grouping for
/// `0` padding), then `suffix` (a fraction, an exponent, `%`), padded to the
/// width with the spec's alignment (right by default).
#[allow(dead_code)]
fn smelt_py_format_number(spec: &SmeltPyFormatSpec, sign: &str, prefix: &str, digits: &str, suffix: &str, every: usize) -> String {
    let group = |digits: &str| spec.grouping.map_or_else(|| digits.to_owned(), |separator| smelt_py_group_digits(digits, separator, every));
    let fill = spec.fill.unwrap_or(' ');
    let align = spec.align.unwrap_or('>');
    let mut body = group(digits);
    if align == '=' && fill == '0' && spec.grouping.is_some() {
        //~ Zero padding grows the digits, separators included.
        let mut padded = digits.to_owned();
        while sign.chars().count() + prefix.chars().count() + body.chars().count() + suffix.chars().count() < spec.width {
            padded.insert(0, '0');
            body = group(&padded);
        }
    }
    let content = format!("{body}{suffix}");
    let used = sign.chars().count() + prefix.chars().count() + content.chars().count();
    let pad = spec.width.saturating_sub(used);
    let repeat = |count: usize| ::std::iter::repeat_n(fill, count).collect::<String>();
    match align {
        '<' => format!("{sign}{prefix}{content}{}", repeat(pad)),
        '^' => format!("{}{sign}{prefix}{content}{}", repeat(pad / 2), repeat(pad - pad / 2)),
        '=' => format!("{sign}{prefix}{}{content}", repeat(pad)),
        _ => format!("{}{sign}{prefix}{content}", repeat(pad)),
    }
}

/// The sign text of a number that is `negative`, under the spec's sign.
#[allow(dead_code)]
const fn smelt_py_format_sign(spec: &SmeltPyFormatSpec, negative: bool) -> &'static str {
    match (negative, spec.sign) {
        (true, _) => "-",
        (false, Some('+')) => "+",
        (false, Some(' ')) => " ",
        _ => "",
    }
}

/// `format(n, spec)` for a Python `int`.
#[allow(dead_code)]
fn smelt_py_format_int(value: &SmeltPyInt, spec: &str) -> Result<String, Box<dyn ::std::error::Error>> {
    // @smelt:if int_bools
    if spec.is_empty() {
        return Ok(value.to_string());
    }
    // @smelt:end
    // @smelt:if int_members
    //~ The class of a member says whether its number or its name is formatted.
    if let SmeltPyInt::Member(member) = value {
        return smelt_py_value_format(&member.object, spec);
    }
    // @smelt:end
    let parsed = smelt_py_parse_format_spec(spec, "int")?;
    match parsed.kind {
        Some('e' | 'E' | 'f' | 'F' | 'g' | 'G' | '%') => return smelt_py_format_float_spec(value.to_f64()?, &parsed),
        Some('d' | 'n' | 'b' | 'o' | 'x' | 'X' | 'c') | None => {}
        Some(code) => return Err(smelt_py_format_error(&format!("Unknown format code '{code}' for object of type 'int'"))),
    }
    if parsed.precision.is_some() {
        return Err(smelt_py_format_error("Precision not allowed in integer format specifier"));
    }
    let kind = parsed.kind.unwrap_or('d');
    if parsed.grouping == Some(',') && !matches!(kind, 'd' | 'n') {
        return Err(smelt_py_format_error(&format!("Cannot specify ',' with '{kind}'.")));
    }
    if kind == 'c' {
        if parsed.sign.is_some() {
            return Err(smelt_py_format_error("Sign not allowed with integer format specifier 'c'"));
        }
        let code = value.as_small().and_then(|code| u32::try_from(code).ok()).and_then(char::from_u32);
        let text = code.ok_or_else(|| smelt_py_format_error("%c arg not in range(0x110000)"))?.to_string();
        return Ok(smelt_py_format_number(&parsed, "", "", &text, "", 3));
    }
    let magnitude = value.abs().to_big();
    let (digits, prefix, every) = match kind {
        'b' => (magnitude.to_str_radix(2), "0b", 4),
        'o' => (magnitude.to_str_radix(8), "0o", 4),
        'x' => (magnitude.to_str_radix(16), "0x", 4),
        'X' => (magnitude.to_str_radix(16).to_uppercase(), "0X", 4),
        _ => (magnitude.to_string(), "", 3),
    };
    let sign = smelt_py_format_sign(&parsed, value.is_negative());
    Ok(smelt_py_format_number(&parsed, sign, if parsed.alternate { prefix } else { "" }, &digits, "", every))
}

/// `format(x, spec)` for a `float`.
#[allow(dead_code)]
fn smelt_py_format_float(value: f64, spec: &str) -> Result<String, Box<dyn ::std::error::Error>> {
    let parsed = smelt_py_parse_format_spec(spec, "float")?;
    smelt_py_format_float_spec(value, &parsed)
}

/// Rewrite Rust's `{:e}` exponent (`1.5e3`) the way C writes it (`1.5e+03`).
#[allow(dead_code)]
fn smelt_py_c_exponent(text: &str, upper: bool) -> String {
    let (mantissa, exponent) = text.split_once('e').unwrap_or((text, "0"));
    let (sign, digits) = exponent.strip_prefix('-').map_or(("+", exponent), |digits| ("-", digits));
    let marker = if upper { 'E' } else { 'e' };
    format!("{mantissa}{marker}{sign}{digits:0>2}")
}

/// `format(x, spec)` for a `float` whose spec is parsed.
#[allow(dead_code)]
fn smelt_py_format_float_spec(value: f64, spec: &SmeltPyFormatSpec) -> Result<String, Box<dyn ::std::error::Error>> {
    let kind = spec.kind;
    if let Some(code) = kind.filter(|code| !matches!(code, 'e' | 'E' | 'f' | 'F' | 'g' | 'G' | 'n' | '%')) {
        return Err(smelt_py_format_error(&format!("Unknown format code '{code}' for object of type 'float'")));
    }
    let upper = matches!(kind, Some('E' | 'F' | 'G'));
    let negative = value.is_sign_negative() && !value.is_nan();
    let magnitude = value.abs();
    let (mut text, percent) = if magnitude.is_finite() {
        match kind {
            Some('f' | 'F') => (format!("{magnitude:.*}", spec.precision.unwrap_or(6)), false),
            Some('%') => (format!("{:.*}", spec.precision.unwrap_or(6), magnitude * 100.0), true),
            Some('e' | 'E') => (smelt_py_c_exponent(&format!("{magnitude:.*e}", spec.precision.unwrap_or(6)), upper), false),
            None if spec.precision.is_none() => (smelt_py_float_repr(magnitude), false),
            _ => {
                //~ General format: `precision` significant digits, fixed
                //~ notation while the exponent lies in `[-4, precision)`.
                let precision = spec.precision.unwrap_or(6).max(1);
                let scientific = format!("{magnitude:.*e}", precision - 1);
                let exponent = scientific.split_once('e').and_then(|(_, exponent)| exponent.parse::<i64>().ok()).unwrap_or(0);
                let fixed = (-4..i64::try_from(precision).unwrap_or(i64::MAX)).contains(&exponent);
                let mut body = if fixed {
                    let decimals = usize::try_from(i64::try_from(precision).unwrap_or(0) - 1 - exponent).unwrap_or(0);
                    format!("{magnitude:.decimals$}")
                } else {
                    scientific
                };
                if !spec.alternate {
                    let (mantissa, rest) = body.split_once('e').map_or((body.as_str(), None), |(mantissa, rest)| (mantissa, Some(rest)));
                    let mut trimmed = mantissa.to_owned();
                    if trimmed.contains('.') {
                        trimmed = trimmed.trim_end_matches('0').trim_end_matches('.').to_owned();
                    }
                    body = rest.map_or_else(|| trimmed.clone(), |rest| format!("{trimmed}e{rest}"));
                }
                if kind.is_none() && fixed && !body.contains('.') {
                    body.push_str(".0");
                }
                (if fixed { body } else { smelt_py_c_exponent(&body, upper) }, false)
            }
        }
    } else {
        let word = if magnitude.is_nan() { "nan" } else { "inf" };
        (if upper { word.to_uppercase() } else { word.to_owned() }, kind == Some('%'))
    };
    if spec.alternate && !text.contains('.') && magnitude.is_finite() {
        match text.find(['e', 'E']) {
            Some(at) => text.insert(at, '.'),
            None => text.push('.'),
        }
    }
    let rounds_to_zero = text.chars().all(|ch| matches!(ch, '0' | '.' | 'e' | 'E' | '+' | '-'));
    let shown_negative = negative && !(spec.no_negative_zero && rounds_to_zero);
    let sign = smelt_py_format_sign(spec, shown_negative);
    let split = text.find(['.', 'e', 'E']).unwrap_or(text.len());
    let (digits, rest) = text.split_at(split);
    let suffix = if percent { format!("{rest}%") } else { rest.to_owned() };
    Ok(smelt_py_format_number(spec, sign, "", digits, &suffix, 3))
}

/// `format(text, spec)` for a `str`.
#[allow(dead_code)]
fn smelt_py_format_str(value: &str, spec: &str) -> Result<String, Box<dyn ::std::error::Error>> {
    let parsed = smelt_py_parse_format_spec(spec, "str")?;
    if let Some(code) = parsed.kind.filter(|code| *code != 's') {
        return Err(smelt_py_format_error(&format!("Unknown format code '{code}' for object of type 'str'")));
    }
    if parsed.sign.is_some() {
        return Err(smelt_py_format_error("Sign not allowed in string format specifier"));
    }
    if let Some(separator) = parsed.grouping {
        return Err(smelt_py_format_error(&format!("Cannot specify '{separator}' with 's'.")));
    }
    if parsed.align == Some('=') {
        return Err(smelt_py_format_error("'=' alignment not allowed in string format specifier"));
    }
    let text: String = parsed.precision.map_or_else(|| value.to_owned(), |precision| value.chars().take(precision).collect());
    let fill = parsed.fill.unwrap_or(' ');
    let pad = parsed.width.saturating_sub(text.chars().count());
    let repeat = |count: usize| ::std::iter::repeat_n(fill, count).collect::<String>();
    Ok(match parsed.align.unwrap_or('<') {
        '>' => format!("{}{text}", repeat(pad)),
        '^' => format!("{}{text}{}", repeat(pad / 2), repeat(pad - pad / 2)),
        _ => format!("{text}{}", repeat(pad)),
    })
}
// @smelt:if py_value

/// `format(value, spec)` of a value of no static type, by the type it holds.
#[allow(dead_code)]
fn smelt_py_value_format(value: &SmeltPyValue, spec: &str) -> Result<String, Box<dyn ::std::error::Error>> {
    match value {
        _ if spec.is_empty() => Ok(value.py_str()),
        SmeltPyValue::Bool(flag) => smelt_py_format_int(&SmeltPyInt::from(*flag), spec),
        SmeltPyValue::Int(int) => smelt_py_format_int(int, spec),
        SmeltPyValue::Float(float) => smelt_py_format_float(*float, spec),
        SmeltPyValue::Str(text) => smelt_py_format_str(text, spec),
        // @smelt:if py_int_enum
        //~ One of a `(str, Enum)` is formatted as its own `str`.
        SmeltPyValue::Object(object) if let Some(value) = object.member_value() => {
            let shown = SmeltPyValue::Object(::std::rc::Rc::clone(object)).py_str();
            smelt_py_value_format(&if value.py_str() == shown { value } else { SmeltPyValue::Str(shown) }, spec)
        }
        // @smelt:end
        SmeltPyValue::None | SmeltPyValue::Object(_) | SmeltPyValue::Callable(_) => Err(SmeltPyException::new(&["TypeError", "Exception", "BaseException"], vec![SmeltPyException::arg(&format!("unsupported format string passed to {}.__format__", value.type_name()))]).into_error()),
    }
}
// @smelt:end
// @smelt:if py_percent

/// `template % values`, printf-style formatting whose template or values are
/// known only when it runs.
#[allow(dead_code)]
fn smelt_py_percent(template: &str, values: &SmeltPyValue) -> Result<String, Box<dyn ::std::error::Error>> {
    let mut template = SmeltPyPercent::new(template, values);
    let mut text = String::new();
    while let Some(character) = template.next() {
        if character == '%' { text.push_str(&template.conversion()?); } else { text.push(character); }
    }
    template.finish()?;
    Ok(text)
}

/// A `%` template being read, and the values its conversions take.
struct SmeltPyPercent<'a> {
    characters: Vec<char>,
    at: usize,
    //~ The right operand whole, which a `%(key)s` conversion reads.
    given: &'a SmeltPyValue,
    //~ A tuple gives one value per conversion, any other value is the only one.
    values: ::std::vec::IntoIter<SmeltPyValue>,
}

/// One conversion between its `%` and its letter.
struct SmeltPyConversion { flags: String, width: usize, precision: Option<usize> }

impl SmeltPyConversion {
    fn has(&self, flag: char) -> bool { self.flags.contains(flag) }
    fn left(&self) -> &'static str { if self.has('-') { "<" } else { "" } }
    fn precision(&self) -> String { self.precision.map_or_else(String::new, |digits| format!(".{digits}")) }
    //~ The flags are the format spec's own; `0` pads only on the left.
    fn number(&self, kind: char, width: usize) -> String {
        let sign = if self.has('+') { "+" } else if self.has(' ') { " " } else { "" };
        let alternate = if self.has('#') { "#" } else { "" };
        let zero = if self.has('0') && !self.has('-') { "0" } else { "" };
        let precision = if matches!(kind, 'd' | 'o' | 'x' | 'X') { String::new() } else { self.precision() };
        format!("{}{sign}{alternate}{zero}{}{precision}{kind}", self.left(), if width == 0 { String::new() } else { width.to_string() })
    }
    //~ A precision is the least number of digits: `%.3d` of -5 is `-005`.
    fn int(&self, value: &SmeltPyInt, kind: char) -> Result<String, Box<dyn ::std::error::Error>> {
        let Some(digits) = self.precision else { return smelt_py_format_int(value, &self.number(kind, self.width)); };
        let shown = smelt_py_format_int(value, &self.number(kind, 0))?;
        let prefix = shown.chars().take_while(|character| matches!(character, '+' | '-' | ' ')).count() + if self.has('#') && kind != 'd' { 2 } else { 0 };
        let (prefix, number) = shown.split_at(prefix);
        //~ The `0` flag fills the width too, after the sign and the prefix.
        let least = if self.has('0') && !self.has('-') { digits.max(self.width.saturating_sub(prefix.len())) } else { digits };
        self.text(&format!("{prefix}{number:0>least$}"), "")
    }
    fn text(&self, text: &str, precision: &str) -> Result<String, Box<dyn ::std::error::Error>> {
        let width = if self.width == 0 { String::new() } else { self.width.to_string() };
        smelt_py_format_str(text, &format!("{}{width}{precision}", if self.has('-') { "<" } else { ">" }))
    }
}

impl<'a> SmeltPyPercent<'a> {
    fn new(template: &str, given: &'a SmeltPyValue) -> Self {
        let values = if let Some(SmeltPyParts::Tuple(items)) = given.parts() { items } else { vec![given.clone()] };
        Self { characters: template.chars().collect(), at: 0, given, values: values.into_iter() }
    }
    fn next(&mut self) -> Option<char> {
        let character = self.characters.get(self.at).copied();
        self.at += usize::from(character.is_some());
        character
    }
    fn next_if(&mut self, wanted: impl Fn(char) -> bool) -> Option<char> {
        let character = self.characters.get(self.at).copied().filter(|character| wanted(*character))?;
        self.at += 1;
        Some(character)
    }
    fn value(&mut self) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> {
        self.values.next().ok_or_else(|| smelt_py_type_error("not enough arguments for format string"))
    }
    //~ Values left over are an error, unless the operand is a container that
    //~ `%(key)s` could have read.
    fn finish(&mut self) -> Result<(), Box<dyn ::std::error::Error>> {
        let reads_keys = !matches!(self.given.parts(), None | Some(SmeltPyParts::Tuple(_) | SmeltPyParts::Set(_)));
        if reads_keys || self.values.next().is_none() { Ok(()) } else { Err(smelt_py_type_error("not all arguments converted during string formatting")) }
    }
    //~ The key up to its closing parenthesis, those inside it counted.
    fn key(&mut self) -> Result<String, Box<dyn ::std::error::Error>> {
        let (mut depth, mut key) = (1_usize, String::new());
        while let Some(character) = self.next() {
            match character { '(' => depth += 1, ')' => depth -= 1, _ => {} }
            if depth == 0 { return Ok(key); }
            key.push(character);
        }
        Err(smelt_py_format_error("incomplete format key"))
    }
    fn keyed(&self, key: String) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> {
        let wanted = SmeltPyValue::Str(key);
        match self.given.parts() {
            Some(SmeltPyParts::Dict(entries)) => entries.into_iter().find(|(key, _)| *key == wanted).map(|(_, value)| value)
                .ok_or_else(|| SmeltPyException::new(&["KeyError", "LookupError", "Exception", "BaseException"], vec![SmeltPyException::arg(&wanted)]).into_error()),
            Some(SmeltPyParts::List(_)) => Err(smelt_py_type_error("list indices must be integers or slices, not str")),
            _ => Err(smelt_py_type_error("format requires a mapping")),
        }
    }
    //~ Digits, or `*` for a value of the operand; the `bool` is its sign.
    fn count(&mut self) -> Result<Option<(usize, bool)>, Box<dyn ::std::error::Error>> {
        if self.next_if(|character| character == '*').is_some() {
            let SmeltPyValue::Int(count) = self.value()? else { return Err(smelt_py_type_error("* wants int")); };
            let count = count.to_size()?;
            return Ok(Some((usize::try_from(count.unsigned_abs())?, count < 0)));
        }
        let mut digits = String::new();
        while let Some(digit) = self.next_if(|character| character.is_ascii_digit()) { digits.push(digit); }
        Ok(if digits.is_empty() { None } else { Some((digits.parse()?, false)) })
    }
    fn conversion(&mut self) -> Result<String, Box<dyn ::std::error::Error>> {
        if self.next_if(|character| character == '%').is_some() { return Ok("%".to_owned()); }
        let keyed = if self.next_if(|character| character == '(').is_some() {
            let key = self.key()?;
            Some(self.keyed(key)?)
        } else { None };
        let mut flags = String::new();
        while let Some(flag) = self.next_if(|character| "-+ #0".contains(character)) { flags.push(flag); }
        let width = self.count()?;
        if width.is_some_and(|(_, negative)| negative) { flags.push('-'); }
        let precision = if self.next_if(|character| character == '.').is_some() {
            Some(self.count()?.map_or(0, |(digits, negative)| if negative { 0 } else { digits }))
        } else { None };
        self.next_if(|character| "hlL".contains(character));
        let Some(kind) = self.next() else { return Err(smelt_py_format_error("incomplete format")); };
        let value = if let Some(value) = keyed { value } else { self.value()? };
        self.formatted(&SmeltPyConversion { flags, width: width.map_or(0, |(digits, _)| digits), precision }, kind, &value)
    }
    fn formatted(&self, conversion: &SmeltPyConversion, kind: char, value: &SmeltPyValue) -> Result<String, Box<dyn ::std::error::Error>> {
        let refused = |rule: &str| Err(smelt_py_type_error(&format!("%{kind} {rule}, not {}", value.type_name())));
        match (kind, SmeltPyNumber::of(value)) {
            ('s', _) => conversion.text(&value.py_str(), &conversion.precision()),
            ('r', _) => conversion.text(&value.py_repr(), &conversion.precision()),
            ('a', _) => conversion.text(&smelt_py_str_ascii_escape(&value.py_repr()), &conversion.precision()),
            ('c', number) => match (value, number) {
                (SmeltPyValue::Str(text), _) if text.chars().count() == 1 => conversion.text(text, ""),
                (SmeltPyValue::Str(text), _) => Err(smelt_py_type_error(&format!("%c requires an int or a unicode character, not a string of length {}", text.chars().count()))),
                (_, Some(SmeltPyNumber::Int(code))) => code.to_size().ok().and_then(|code| u32::try_from(code).ok()).and_then(char::from_u32).map_or_else(|| Err(smelt_py_overflow_error("%c arg not in range(0x110000)")), |character| conversion.text(&character.to_string(), "")),
                _ => refused("requires an int or a unicode character"),
            },
            ('d' | 'i' | 'u', Some(SmeltPyNumber::Int(int))) => conversion.int(&int, 'd'),
            ('d' | 'i' | 'u', Some(SmeltPyNumber::Float(float))) => conversion.int(&SmeltPyInt::from_f64(float)?, 'd'),
            ('d' | 'i' | 'u', None) => refused("format: a real number is required"),
            ('o' | 'x' | 'X', Some(SmeltPyNumber::Int(int))) => conversion.int(&int, kind),
            ('o' | 'x' | 'X', _) => refused("format: an integer is required"),
            ('e' | 'E' | 'f' | 'F' | 'g' | 'G', Some(number)) => smelt_py_format_float(number.to_float()?, &conversion.number(kind, conversion.width)),
            ('e' | 'E' | 'f' | 'F' | 'g' | 'G', None) => Err(smelt_py_type_error(&format!("must be real number, not {}", value.type_name()))),
            _ => Err(smelt_py_format_error(&format!("unsupported format character '{}' (0x{:x}) at index {}", if (' '..='~').contains(&kind) { kind } else { '?' }, u32::from(kind), self.at - 1))),
        }
    }
}
// @smelt:end
// @smelt:item-end
