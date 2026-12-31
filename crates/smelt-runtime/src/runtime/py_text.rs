// How Python turns the bytes of a file into text and back: the encodings, what
// to do with what one cannot hold, and the exceptions of both.

// @smelt:item SmeltPyEncoding when py_text
/// An encoding a Python program can name.
#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
enum SmeltPyEncoding { Utf8, Utf8Signed, Ascii, Latin1 }

/// What a codec does with what it cannot read or write.
#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
enum SmeltPyOnError { Strict, Ignore, Replace, Backslash, Reference }

#[allow(dead_code)]
impl SmeltPyEncoding {
    //~ `codecs.lookup(name)`: case, `-`, `_` and spaces do not count.
    fn named(name: &str) -> Result<Self, Box<dyn ::std::error::Error>> {
        let plain: String = name.chars().map(|letter| if matches!(letter, '-' | ' ') { '_' } else { letter.to_ascii_lowercase() }).collect();
        match plain.as_str() {
            "utf_8" | "utf8" | "u8" | "utf" | "utf8_ucs2" | "utf8_ucs4" => Ok(Self::Utf8),
            "utf_8_sig" | "utf8_sig" => Ok(Self::Utf8Signed),
            "ascii" | "us_ascii" | "646" | "ansi_x3.4_1968" => Ok(Self::Ascii),
            "latin_1" | "latin1" | "latin" | "iso_8859_1" | "iso8859_1" | "8859" | "cp819" | "l1" => Ok(Self::Latin1),
            _ => Err(smelt_py_error(&["LookupError", "Exception", "BaseException"], &format!("unknown encoding: {name}"))),
        }
    }

    //~ How many bytes the first byte of an unfinished character waits for, at
    //~ the end of `bytes`: they are read with what comes next.
    fn unfinished(self, bytes: &[u8]) -> usize {
        match self {
            Self::Ascii | Self::Latin1 => 0,
            Self::Utf8 | Self::Utf8Signed => {
                let tail = bytes.len().saturating_sub(3)..bytes.len();
                tail.rev().find(|at| bytes[*at] >= 0xC0).map_or(0, |at| {
                    let left = &bytes[at..];
                    match ::std::str::from_utf8(left) { Err(error) if error.valid_up_to() == 0 && error.error_len().is_none() => left.len(), _ => 0 }
                })
            }
        }
    }

    //~ `bytes.decode(encoding, errors)`.
    fn decode(self, bytes: &[u8], on_error: SmeltPyOnError) -> Result<String, Box<dyn ::std::error::Error>> {
        match self {
            Self::Latin1 => Ok(bytes.iter().copied().map(char::from).collect()),
            Self::Ascii => {
                let mut text = String::with_capacity(bytes.len());
                for (at, &byte) in bytes.iter().enumerate() {
                    if byte.is_ascii() { text.push(char::from(byte)); } else { on_error.unreadable(&mut text, "ascii", bytes, at..at + 1, "ordinal not in range(128)")?; }
                }
                Ok(text)
            }
            Self::Utf8Signed => Self::Utf8.decode(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes), on_error),
            Self::Utf8 => {
                let mut text = String::with_capacity(bytes.len());
                let mut start = 0;
                loop {
                    let error = match ::std::str::from_utf8(&bytes[start..]) {
                        Ok(rest) => { text.push_str(rest); return Ok(text); }
                        Err(error) => error,
                    };
                    let bad = start + error.valid_up_to();
                    text.push_str(&String::from_utf8_lossy(&bytes[start..bad]));
                    let end = error.error_len().map_or(bytes.len(), |length| bad + length);
                    let reason = match (error.error_len(), bytes[bad]) {
                        (None, _) => "unexpected end of data",
                        (Some(1), 0x80..=0xC1 | 0xF5..=0xFF) => "invalid start byte",
                        _ => "invalid continuation byte",
                    };
                    on_error.unreadable(&mut text, "utf-8", bytes, bad..end, reason)?;
                    start = end;
                }
            }
        }
    }

    //~ `str.encode(encoding, errors)`.
    fn encode(self, text: &str, on_error: SmeltPyOnError) -> Result<Vec<u8>, Box<dyn ::std::error::Error>> {
        let (limit, name) = match self {
            Self::Utf8 => return Ok(text.as_bytes().to_vec()),
            Self::Utf8Signed => return Ok([b"\xEF\xBB\xBF", text.as_bytes()].concat()),
            Self::Ascii => (0x80, "ascii"),
            Self::Latin1 => (0x100, "latin-1"),
        };
        let mut bytes = Vec::with_capacity(text.len());
        for (at, letter) in text.chars().enumerate() {
            match u8::try_from(u32::from(letter)) {
                Ok(byte) if u32::from(byte) < limit => bytes.push(byte),
                _ => match on_error {
                    SmeltPyOnError::Ignore => {}
                    SmeltPyOnError::Replace => bytes.push(b'?'),
                    SmeltPyOnError::Reference => bytes.extend(format!("&#{};", u32::from(letter)).bytes()),
                    SmeltPyOnError::Backslash => bytes.extend(smelt_py_backslashed(letter).bytes()),
                    SmeltPyOnError::Strict => {
                        let many = text.chars().skip(at).take_while(|next| u32::from(*next) >= limit).count();
                        let what = if many == 1 { format!("character '{}' in position {at}", smelt_py_backslashed(letter)) } else { format!("characters in position {at}-{}", at + many - 1) };
                        return Err(smelt_py_error(&["UnicodeEncodeError", "UnicodeError", "ValueError", "Exception", "BaseException"], &format!("'{name}' codec can't encode {what}: ordinal not in range({limit})")));
                    }
                },
            }
        }
        Ok(bytes)
    }
}

#[allow(dead_code)]
impl SmeltPyOnError {
    //~ `codecs.lookup_error(name)`.
    fn named(name: &str) -> Result<Self, Box<dyn ::std::error::Error>> {
        match name {
            "strict" => Ok(Self::Strict),
            "ignore" => Ok(Self::Ignore),
            "replace" => Ok(Self::Replace),
            "backslashreplace" => Ok(Self::Backslash),
            "xmlcharrefreplace" => Ok(Self::Reference),
            _ => Err(smelt_py_error(&["LookupError", "Exception", "BaseException"], &format!("unknown error handler name '{name}'"))),
        }
    }

    //~ Writes to `text` what stands for the unreadable bytes `at` of `bytes`.
    fn unreadable(self, text: &mut String, encoding: &str, bytes: &[u8], at: ::std::ops::Range<usize>, reason: &str) -> Result<(), Box<dyn ::std::error::Error>> {
        match self {
            Self::Ignore => {}
            Self::Replace => text.push('\u{FFFD}'),
            Self::Backslash => text.extend(bytes[at].iter().map(|byte| format!("\\x{byte:02x}"))),
            Self::Reference => return Err(smelt_py_error(&["TypeError", "Exception", "BaseException"], "don't know how to handle UnicodeDecodeError in error callback")),
            Self::Strict => return Err(smelt_py_decode_error(encoding, bytes, at, reason)),
        }
        Ok(())
    }
}

/// A decoding failure with offsets in the original byte sequence.
fn smelt_py_decode_error(encoding: &str, bytes: &[u8], at: ::std::ops::Range<usize>, reason: &str) -> Box<dyn ::std::error::Error> {
    let what = if at.len() == 1 { format!("byte 0x{:02x} in position {}", bytes[at.start], at.start) } else { format!("bytes in position {}-{}", at.start, at.end - 1) };
    smelt_py_error(&["UnicodeDecodeError", "UnicodeError", "ValueError", "Exception", "BaseException"], &format!("'{encoding}' codec can't decode {what}: {reason}"))
}

/// A character as a Python escape: `\xe9`, `\u20ac`, `\U0001f600`.
#[allow(dead_code)]
fn smelt_py_backslashed(letter: char) -> String {
    match u32::from(letter) {
        code @ 0..=0xFF => format!("\\x{code:02x}"),
        code @ 0x100..=0xFFFF => format!("\\u{code:04x}"),
        code => format!("\\U{code:08x}"),
    }
}

/// An exception of the class whose chain is `classes`, with one text.
#[allow(dead_code)]
fn smelt_py_error(classes: &'static [&'static str], message: &str) -> Box<dyn ::std::error::Error> {
    SmeltPyException::new(classes, vec![SmeltPyException::arg(&message.to_owned())]).into_error()
}

/// How a text file is read and written, as `open` is told.
#[derive(Clone, Copy)]
#[allow(dead_code)]
struct SmeltPyTextFormat {
    encoding: SmeltPyEncoding,
    on_error: SmeltPyOnError,
    //~ What ends a line. `None` reads every kind of end as `\n`; the empty
    //~ text splits at every kind and changes none.
    newline: Option<&'static str>,
}

#[allow(dead_code)]
impl SmeltPyTextFormat {
    const PLAIN: Self = Self { encoding: SmeltPyEncoding::Utf8, on_error: SmeltPyOnError::Strict, newline: None };

    fn new(encoding: Option<&str>, errors: Option<&str>, newline: Option<&str>) -> Result<Self, Box<dyn ::std::error::Error>> {
        let newline = match newline {
            None => None,
            Some("") => Some(""),
            Some("\n") => Some("\n"),
            Some("\r") => Some("\r"),
            Some("\r\n") => Some("\r\n"),
            Some(other) => return Err(smelt_py_value_error(&format!("illegal newline value: {other}"))),
        };
        Ok(Self {
            encoding: encoding.map_or(Ok(SmeltPyEncoding::Utf8), SmeltPyEncoding::named)?,
            on_error: errors.map_or(Ok(SmeltPyOnError::Strict), SmeltPyOnError::named)?,
            newline,
        })
    }

    //~ The text a read answers for `text` as the file holds it.
    fn read(self, text: String) -> String {
        if self.newline.is_none() && text.contains('\r') { text.replace("\r\n", "\n").replace('\r', "\n") } else { text }
    }

    fn decode(self, bytes: Vec<u8>) -> Result<String, Box<dyn ::std::error::Error>> {
        let text = if self.encoding == SmeltPyEncoding::Utf8 {
            String::from_utf8(bytes).or_else(|error| self.encoding.decode(error.as_bytes(), self.on_error))?
        } else {
            self.encoding.decode(&bytes, self.on_error)?
        };
        Ok(self.read(text))
    }

    fn encode(self, text: &str) -> Result<Vec<u8>, Box<dyn ::std::error::Error>> {
        match self.newline {
            Some(end @ ("\r" | "\r\n")) => self.encoding.encode(&text.replace('\n', end), self.on_error),
            _ => self.encoding.encode(text, self.on_error),
        }
    }

    //~ Where the first line of `text` ends, its end included; `None` when more
    //~ text could still belong to it.
    fn line_end(self, text: &str, is_last: bool) -> Option<usize> {
        let found = match self.newline {
            Some(end) if !end.is_empty() => text.find(end).map(|at| at + end.len()),
            _ => match text.find(['\n', '\r']) {
                Some(at) if text[at..].starts_with("\r\n") => Some(at + 2),
                Some(at) if text.len() == at + 1 && text.ends_with('\r') && !is_last => None,
                Some(at) => Some(at + 1),
                None => None,
            },
        };
        found.or_else(|| (is_last && !text.is_empty()).then_some(text.len()))
    }
}
// @smelt:if iterator_result
/// A Python iterator over what a Rust one gives.
#[allow(dead_code)]
fn smelt_py_iterator<T: 'static>(mut items: impl Iterator<Item = T> + 'static) -> SmeltGenerator<T, (), ()> {
    SmeltGenerator::new(move |_| Ok(items.next().map_or(SmeltGeneratorResult::Complete(()), SmeltGeneratorResult::Yielded)))
}
// @smelt:end
// @smelt:item-end
