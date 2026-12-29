// Python's `bytes`: an immutable run of bytes, shared by the names bound to it.

// @smelt:item SmeltPyBytes when py_bytes
/// A Python `bytes`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[allow(dead_code)]
struct SmeltPyBytes(::std::rc::Rc<[u8]>);

#[allow(dead_code)]
impl SmeltPyBytes {
    fn new(bytes: &[u8]) -> Self { Self(bytes.into()) }
    //~ `text.encode(encoding, errors)`.
    fn encoded(text: &str, encoding: &str, errors: &str) -> Result<Self, Box<dyn ::std::error::Error>> {
        Ok(Self(SmeltPyEncoding::named(encoding)?.encode(text, SmeltPyOnError::named(errors)?)?.into()))
    }
    fn len(&self) -> SmeltPyInt { self.0.len().into() }
    fn hex(&self) -> String { self.0.iter().flat_map(|&byte| Self::hex_digits(byte)).collect() }
    fn from_hex(text: &str) -> Result<Self, Box<dyn ::std::error::Error>> {
        let invalid = |i| smelt_py_value_error(&format!("non-hexadecimal number found in fromhex() arg at position {i}"));
        // CPython checks ASCII before parsing pairs. Whitespace may separate
        // bytes, but cannot split a byte into two individual digits.
        if let Some(i) = text.bytes().position(|b| !b.is_ascii()) { return Err(invalid(i)); }
        let mut bytes = Vec::with_capacity(text.len() / 2);
        let mut input = text.bytes().enumerate();
        while let Some((i, first)) = input.next() {
            if first.is_ascii_whitespace() || first == 0x0b { continue; }
            if !first.is_ascii_hexdigit() { return Err(invalid(i)); }
            let Some((j, _)) = input.next() else {
                return Err(smelt_py_value_error("fromhex() arg must contain an even number of hexadecimal digits"));
            };
            // The first digit was checked above, so only the second can fail.
            let Ok(byte) = u8::from_str_radix(&text[i..=j], 16) else { return Err(invalid(j)); };
            bytes.push(byte);
        }
        Ok(Self(bytes.into()))
    }
    fn grouped_hex(&self, sep: &str, width: &SmeltPyInt) -> Result<String, Box<dyn ::std::error::Error>> {
        if sep.chars().count() != 1 { return Err(smelt_py_value_error("sep must be length 1.")); }
        if !sep.is_ascii() { return Err(smelt_py_value_error("sep must be ASCII.")); }
        let width = width.as_small().and_then(|n| i32::try_from(n).ok())
            .ok_or_else(|| smelt_py_overflow_error("Python int too large to convert to C int"))?;
        let size = width.unsigned_abs() as usize;
        if size == 0 || size >= self.0.len() { return Ok(self.hex()); }
        let mut result = String::new();
        for (i, &byte) in self.0.iter().enumerate() {
            let distance = if width < 0 { i } else { self.0.len() - i };
            if i != 0 && distance.is_multiple_of(size) { result.push_str(sep); }
            result.extend(Self::hex_digits(byte));
        }
        Ok(result)
    }
    fn hex_digits(byte: u8) -> [char; 2] { [byte >> 4, byte & 15].map(|half| char::from_digit(u32::from(half), 16).unwrap_or('0')) }
    fn starts_with(&self, prefix: &Self) -> bool { self.0.starts_with(&prefix.0) }
    fn ends_with(&self, suffix: &Self) -> bool { self.0.ends_with(&suffix.0) }
    fn plus(&self, other: &Self) -> Self { Self([&*self.0, &*other.0].concat().into()) }
    fn contains(&self, part: &Self) -> bool { part.0.is_empty() || self.0.windows(part.0.len()).any(|window| window == &*part.0) }
    fn decode(&self, encoding: &str, errors: &str) -> Result<String, Box<dyn ::std::error::Error>> {
        SmeltPyEncoding::named(encoding)?.decode(&self.0, SmeltPyOnError::named(errors)?)
    }
}

impl Default for SmeltPyBytes { fn default() -> Self { Self::new(&[]) } }

impl SmeltPyRepr for SmeltPyBytes {
    fn py_repr(&self) -> String {
        let quote = if self.0.contains(&b'\'') && !self.0.contains(&b'"') { '"' } else { '\'' };
        let mut text = format!("b{quote}");
        for &byte in &*self.0 {
            match byte {
                b'\\' => text.push_str("\\\\"),
                b'\t' => text.push_str("\\t"),
                b'\n' => text.push_str("\\n"),
                b'\r' => text.push_str("\\r"),
                b'\'' if quote == '\'' => text.push_str("\\'"),
                b' '..=b'~' => text.push(char::from(byte)),
                _ => { text.push_str("\\x"); text.extend(Self::hex_digits(byte)); }
            }
        }
        text.push(quote);
        text
    }
}
// @smelt:if js_keyed
impl SmeltJsKeyEq for SmeltPyBytes { fn same_js_key(&self, other: &Self) -> bool { self == other } fn js_key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(self)) } }
// @smelt:end
impl ::std::fmt::Display for SmeltPyBytes { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.write_str(&self.py_repr()) } }
// @smelt:if unknown
// @smelt:if py_value
impl IntoSmeltUnknown for SmeltPyBytes { fn into_smelt_unknown(self) -> SmeltUnknown { smelt_py_value_into_erased(self.into_py_value()) } }
impl SmeltFromUnknown for SmeltPyBytes { fn smelt_from_unknown(value: SmeltUnknown) -> Self { smelt_py_carried(value).unwrap_or_default() } }
// @smelt:else
//= impl IntoSmeltUnknown for SmeltPyBytes { fn into_smelt_unknown(self) -> SmeltUnknown { SmeltUnknown::String(self.py_repr().into()) } }
//= impl SmeltFromUnknown for SmeltPyBytes { fn smelt_from_unknown(_value: SmeltUnknown) -> Self { Self::default() } }
// @smelt:end
// @smelt:end
// @smelt:item-end
