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
    //~ `int.from_bytes` reads a magnitude or a two's-complement integer.
    fn integer(bytes: &Self, byteorder: &str, signed: bool) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> {
        use ::num_bigint::{BigInt, Sign};
        let value = match (byteorder, signed) {
            ("big", false) => BigInt::from_bytes_be(Sign::Plus, &bytes.0),
            ("little", false) => BigInt::from_bytes_le(Sign::Plus, &bytes.0),
            ("big", true) => BigInt::from_signed_bytes_be(&bytes.0),
            ("little", true) => BigInt::from_signed_bytes_le(&bytes.0),
            _ => return Err(smelt_py_value_error("byteorder must be either 'little' or 'big'")),
        };
        Ok(SmeltPyInt::from_big(value))
    }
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

// @smelt:item SmeltPyBase64 when py_base64
/// Python's standard and URL-safe Base64 alphabets.
struct SmeltPyBase64;

#[allow(dead_code)]
impl SmeltPyBase64 {
    fn standard_encode(value: &SmeltPyBytes) -> SmeltPyBytes {
        Self::encode(value, &::base64::engine::general_purpose::STANDARD)
    }

    fn url_encode(value: &SmeltPyBytes) -> SmeltPyBytes {
        Self::encode(value, &::base64::engine::general_purpose::URL_SAFE)
    }

    fn encode(value: &SmeltPyBytes, engine: &::base64::engine::GeneralPurpose) -> SmeltPyBytes {
        use ::base64::Engine as _;
        SmeltPyBytes(engine.encode(&value.0).into_bytes().into())
    }

    fn url_text(value: &str) -> Result<SmeltPyBytes, Box<dyn ::std::error::Error>> {
        Self::decode(Self::ascii(value)?, true)
    }

    fn standard_text(value: &str) -> Result<SmeltPyBytes, Box<dyn ::std::error::Error>> {
        Self::decode(Self::ascii(value)?, false)
    }

    fn ascii(value: &str) -> Result<&[u8], Box<dyn ::std::error::Error>> {
        if !value.is_ascii() {
            return Err(smelt_py_value_error(
                "string argument should contain only ASCII characters",
            ));
        }
        Ok(value.as_bytes())
    }

    fn url_bytes(value: &SmeltPyBytes) -> Result<SmeltPyBytes, Box<dyn ::std::error::Error>> {
        Self::decode(&value.0, true)
    }

    fn standard_bytes(value: &SmeltPyBytes) -> Result<SmeltPyBytes, Box<dyn ::std::error::Error>> {
        Self::decode(&value.0, false)
    }

    fn decode(value: &[u8], url: bool) -> Result<SmeltPyBytes, Box<dyn ::std::error::Error>> {
        use ::base64::Engine as _;
        const ENGINE: ::base64::engine::GeneralPurpose = ::base64::engine::GeneralPurpose::new(
            &::base64::alphabet::STANDARD,
            ::base64::engine::GeneralPurposeConfig::new().with_decode_allow_trailing_bits(true),
        );
        // Python discards non-alphabet bytes. URL-safe decoding also
        // accepts the ordinary alphabet. Only trailing padding counts.
        let mut data = Vec::with_capacity(value.len());
        let mut padding = 0_usize;
        for &byte in value {
            let digit = match byte {
                b'-' if url => b'+',
                b'_' if url => b'/',
                b'+' | b'/' | b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' => byte,
                b'=' => {
                    padding = padding.saturating_add(1);
                    continue;
                }
                _ => continue,
            };
            data.push(digit);
            padding = 0;
        }
        let count = data.len();
        let needed = match count % 4 {
            0 => 0,
            1 => {
                return Err(smelt_py_value_error(&format!(
                    "Invalid base64-encoded string: number of data characters ({count}) cannot be 1 more than a multiple of 4"
                )));
            }
            2 => 2,
            _ => 1,
        };
        if padding < needed {
            return Err(smelt_py_value_error("Incorrect padding"));
        }
        data.extend(::std::iter::repeat_n(b'=', needed));
        ENGINE
            .decode(data)
            .map(|bytes| SmeltPyBytes(bytes.into()))
            .map_err(|_decode_error| smelt_py_value_error("Incorrect padding"))
    }
}
// @smelt:item-end

// @smelt:item SmeltPyGzip when py_gzip
/// Python accepts empty input and zero padding after each gzip member.
struct SmeltPyGzip;

impl SmeltPyGzip {
    fn decompress(data: &SmeltPyBytes) -> Result<SmeltPyBytes, Box<dyn ::std::error::Error>> {
        use ::std::io::Read as _;
        let mut rest = data.0.as_ref();
        let mut output = Vec::new();
        while !rest.is_empty() {
            if !rest.starts_with(&[0x1f, 0x8b]) {
                let magic = SmeltPyBytes::new(rest.get(..2).unwrap_or(rest)).py_repr();
                return Err(Self::invalid(&format!("Not a gzipped file ({magic})")));
            }
            // The buffered decoder stops exactly at the member boundary.
            let mut member = ::flate2::bufread::GzDecoder::new(rest);
            member.read_to_end(&mut output).map_err(|error| {
                if error.kind() == ::std::io::ErrorKind::UnexpectedEof {
                    smelt_py_error(
                        &["EOFError", "Exception", "BaseException"],
                        "Compressed file ended before the end-of-stream marker was reached",
                    )
                } else {
                    Self::invalid(&error.to_string())
                }
            })?;
            rest = member.into_inner();
            while let Some(tail) = rest.strip_prefix(&[0]) {
                rest = tail;
            }
        }
        Ok(SmeltPyBytes(output.into()))
    }

    fn invalid(message: &str) -> Box<dyn ::std::error::Error> {
        smelt_py_error(&["BadGzipFile", "OSError", "Exception", "BaseException"], message)
    }
}
// @smelt:item-end
