// The files Python's `open` answers. A file is one object under every name
// bound to it: it closes when `close` says so, when its `with` ends, or when
// the last name lets it go, and what waits to be written is written then.

// @smelt:item smelt_py_handle when py_handle
macro_rules! smelt_py_handle {
    ($file:ident, $empty:expr) => {
        //~ One object is equal to itself only.
        impl PartialEq for $file { fn eq(&self, other: &Self) -> bool { ::std::rc::Rc::ptr_eq(&self.0, &other.0) } }
        impl Eq for $file {}
        // @smelt:if js_keyed
        impl SmeltJsKeyEq for $file { fn same_js_key(&self, other: &Self) -> bool { self == other } fn js_key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(self)) } }
        // @smelt:end
        impl ::std::hash::Hash for $file { fn hash<H: ::std::hash::Hasher>(&self, state: &mut H) { ::std::rc::Rc::as_ptr(&self.0).hash(state); } }
        impl ::std::fmt::Debug for $file { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.write_str(&self.py_repr()) } }
        impl ::std::fmt::Display for $file { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.write_str(&self.py_repr()) } }
        //~ What a variable holds before its first store: a closed one.
        impl Default for $file { fn default() -> Self { Self(::std::rc::Rc::new($empty)) } }
        // @smelt:if unknown
        // @smelt:if py_value
        impl IntoSmeltUnknown for $file { fn into_smelt_unknown(self) -> SmeltUnknown { smelt_py_value_into_erased(self.into_py_value()) } }
        impl SmeltFromUnknown for $file { fn smelt_from_unknown(value: SmeltUnknown) -> Self { smelt_py_carried(value).unwrap_or_default() } }
        // @smelt:else
//=         impl IntoSmeltUnknown for $file { fn into_smelt_unknown(self) -> SmeltUnknown { SmeltUnknown::String(self.py_repr().into()) } }
//=         impl SmeltFromUnknown for $file { fn smelt_from_unknown(_value: SmeltUnknown) -> Self { Self::default() } }
        // @smelt:end
        // @smelt:end
    };
}
// @smelt:item-end

// @smelt:item SmeltPyFile when py_file
/// The system's side of an open file.
#[allow(dead_code)]
struct SmeltPyFile {
    file: ::std::fs::File,
    name: String,
    //~ Written, and still to be handed to the system.
    waiting: Vec<u8>,
    //~ How much may wait.
    limit: usize,
    can_read: bool,
    can_write: bool,
    // @smelt:if py_standard_files
    //~ The program's standard output or error, whose text joins what `print`
    //~ writes; none for any other file.
    printed: Option<SmeltPyPrinted>,
    // @smelt:end
}

// @smelt:if py_standard_files
/// Where `print` writes.
#[derive(Clone, Copy)]
#[allow(dead_code)]
enum SmeltPyPrinted { Output, Error }
// @smelt:end

#[allow(dead_code)]
impl SmeltPyFile {
    //~ What `CPython` lets wait, `io.DEFAULT_BUFFER_SIZE`.
    const LIMIT: usize = 131_072;
    const CHUNK: usize = 8192;

    //~ `open(name, mode)` for a mode `open` has checked the letters of.
    fn open(path: &::std::path::Path, mode: &str, buffering: i64) -> Result<Self, Box<dyn ::std::error::Error>> {
        let name = path.to_string_lossy().into_owned();
        let failed = |error: ::std::io::Error| smelt_py_os_error(&error, Some(name.clone()), None);
        let has = |letter| mode.contains(letter);
        let (can_read, can_write) = (has('r') || has('+'), !has('r') || has('+'));
        let mut options = ::std::fs::OpenOptions::new();
        options.read(can_read).write(can_write && !has('a')).append(has('a')).create(has('w') || has('a')).truncate(has('w')).create_new(has('x'));
        let mut file = options.open(path).map_err(failed)?;
        if file.metadata().is_ok_and(|found| found.is_dir()) { return Err(failed(::std::io::Error::from_raw_os_error(21))); }
        if has('a') { let _ = ::std::io::Seek::seek(&mut file, ::std::io::SeekFrom::End(0)); }
        let limit = match buffering { 0 | 1 => 0, 2.. => usize::try_from(buffering).unwrap_or(Self::LIMIT), _ => Self::LIMIT };
        Ok(Self { file, name, waiting: Vec::new(), limit, can_read, can_write, /*@if py_standard_files*/printed: None, /*@end*/})
    }

    // @smelt:if py_standard_files
    //~ The program's standard input, or where it prints.
    fn standard(name: &str, stream: &impl ::std::os::fd::AsFd, printed: Option<SmeltPyPrinted>) -> Self {
        //~ A stream that is closed reads nothing, and takes everything.
        let file = stream.as_fd().try_clone_to_owned().map(::std::fs::File::from).or_else(|_| ::std::fs::File::options().read(true).write(true).open("/dev/null"));
        let file = file.expect("the program has a standard stream");
        Self { file, name: name.to_owned(), waiting: Vec::new(), limit: 0, can_read: printed.is_none(), can_write: printed.is_some(), printed }
    }
    // @smelt:end

    fn write(&mut self, bytes: &[u8]) -> Result<(), Box<dyn ::std::error::Error>> {
        // @smelt:if py_standard_files
        match self.printed {
            Some(SmeltPyPrinted::Output) => { smelt_print(format_args!("{}", String::from_utf8_lossy(bytes))); return Ok(()); }
            Some(SmeltPyPrinted::Error) => { smelt_print_error(format_args!("{}", String::from_utf8_lossy(bytes))); return Ok(()); }
            None => {}
        }
        // @smelt:end
        self.waiting.extend_from_slice(bytes);
        if self.waiting.len() > self.limit { self.flush() } else { Ok(()) }
    }

    fn flush(&mut self) -> Result<(), Box<dyn ::std::error::Error>> {
        /*@if py_standard_files*/ if self.printed.is_some() { smelt_flush_print(); } /*@end*/
        while !self.waiting.is_empty() {
            match ::std::io::Write::write(&mut self.file, &self.waiting) {
                //~ No space left on the device.
                Ok(0) => return Err(smelt_py_os_error(&::std::io::Error::from_raw_os_error(28), None, None)),
                Ok(count) => { self.waiting.drain(..count); }
                Err(error) if error.kind() == ::std::io::ErrorKind::Interrupted => {}
                //~ What was not written still waits, so `close` raises too.
                Err(error) => return Err(smelt_py_os_error(&error, None, None)),
            }
        }
        Ok(())
    }

    //~ Reads up to `limit` bytes more onto `bytes`, all there are for `None`;
    //~ false at the end of the file.
    fn read_onto(&mut self, bytes: &mut Vec<u8>, limit: Option<usize>) -> Result<bool, Box<dyn ::std::error::Error>> {
        self.flush()?;
        let read = match limit {
            Some(limit) => ::std::io::Read::read_to_end(&mut ::std::io::Read::take(&self.file, limit as u64), bytes),
            None => ::std::io::Read::read_to_end(&mut self.file, bytes),
        };
        read.map(|count| count > 0).map_err(|error| smelt_py_os_error(&error, None, None))
    }

    //~ Reads what one call to the system gives, at most a chunk.
    fn read_chunk(&mut self, bytes: &mut Vec<u8>) -> Result<bool, Box<dyn ::std::error::Error>> {
        self.flush()?;
        let start = bytes.len();
        bytes.resize(start + Self::CHUNK, 0);
        let count = loop {
            match ::std::io::Read::read(&mut self.file, &mut bytes[start..]) {
                Err(error) if error.kind() == ::std::io::ErrorKind::Interrupted => {}
                read => break read,
            }
        };
        bytes.truncate(start + count.as_ref().map_or(0, |count| *count));
        count.map(|count| count > 0).map_err(|error| smelt_py_os_error(&error, None, None))
    }

    //~ The number the system knows the file by.
    fn number(&self) -> i32 {
        // @smelt:if py_standard_files
        if let Some(number) = ["<stdin>", "<stdout>", "<stderr>"].iter().position(|name| *name == self.name) { return i32::try_from(number).unwrap_or(0); }
        // @smelt:end
        ::std::os::fd::AsRawFd::as_raw_fd(&self.file)
    }

    //~ Moves to `target` from where `whence` says; `unread` bytes were read
    //~ ahead of the program.
    fn seek(&mut self, target: i64, whence: i64, unread: usize) -> Result<u64, Box<dyn ::std::error::Error>> {
        self.flush()?;
        let to = match whence {
            0 => ::std::io::SeekFrom::Start(u64::try_from(target).ok().ok_or_else(|| smelt_py_value_error(&format!("negative seek position {target}")))?),
            1 => ::std::io::SeekFrom::Current(target.saturating_sub_unsigned(unread as u64)),
            2 => ::std::io::SeekFrom::End(target),
            _ => return Err(smelt_py_value_error(&format!("invalid whence ({whence}, should be 0, 1 or 2)"))),
        };
        ::std::io::Seek::seek(&mut self.file, to).map_err(|error| smelt_py_os_error(&error, None, None))
    }
}

impl Drop for SmeltPyFile { fn drop(&mut self) { let _ = self.flush(); } }

/// Raises the `ValueError` of a use of a closed file.
#[allow(dead_code)]
fn smelt_py_closed_file() -> Box<dyn ::std::error::Error> { smelt_py_value_error("I/O operation on closed file.") }

/// Raises `io.UnsupportedOperation`: the file is open for something else.
#[allow(dead_code)]
fn smelt_py_unsupported_use(what: &str) -> Box<dyn ::std::error::Error> {
    smelt_py_error(&["UnsupportedOperation", "OSError", "ValueError", "Exception", "BaseException"], what)
}

/// The size a read is given: `None` and a negative one mean everything.
#[allow(dead_code)]
fn smelt_py_read_size(size: &Option<SmeltPyInt>) -> Option<usize> { size.as_ref().and_then(|size| usize::try_from(size.to_i64_saturating()).ok()) }

/// A Python `io.TextIOWrapper`.
#[derive(Clone)]
#[allow(dead_code)]
struct SmeltPyTextFile(::std::rc::Rc<SmeltPyTextState>);

// @smelt:if py_standard_files
thread_local! {
    static SMELT_PY_STDIN: SmeltPyTextFile = SmeltPyTextFile::standard(SmeltPyFile::standard("<stdin>", &::std::io::stdin(), None), "r");
    static SMELT_PY_STDOUT: SmeltPyTextFile = SmeltPyTextFile::standard(SmeltPyFile::standard("<stdout>", &::std::io::stdout(), Some(SmeltPyPrinted::Output)), "w");
    static SMELT_PY_STDERR: SmeltPyTextFile = SmeltPyTextFile::standard(SmeltPyFile::standard("<stderr>", &::std::io::stderr(), Some(SmeltPyPrinted::Error)), "w");
}
// @smelt:end

/// What the names bound to one text file share.
#[allow(dead_code)]
struct SmeltPyTextState {
    name: String,
    mode: String,
    encoding: String,
    format: SmeltPyTextFormat,
    //~ Whether a line end written writes what waits.
    by_lines: bool,
    //~ `None` once it is closed.
    open: ::std::cell::RefCell<Option<SmeltPyOpenText>>,
}

/// An open text file, and the text read ahead of the program.
#[allow(dead_code)]
struct SmeltPyOpenText {
    file: SmeltPyFile,
    //~ Read, and not text yet: the last character's bytes are not all there.
    bytes: Vec<u8>,
    //~ Text the program has not read, as the file holds it, from `at` on.
    text: String,
    at: usize,
    is_at_end: bool,
    //~ Whether a `for` loop has begun to read lines: `tell` is off until the
    //~ end.
    is_looping: bool,
}

#[allow(dead_code)]
impl SmeltPyOpenText {
    fn unread(&self) -> &str { &self.text[self.at..] }

    //~ Reads another chunk of text; false at the end of the file.
    fn fill(&mut self, format: SmeltPyTextFormat) -> Result<bool, Box<dyn ::std::error::Error>> {
        if self.is_at_end { return Ok(false); }
        self.is_at_end = !self.file.read_chunk(&mut self.bytes)?;
        let kept = if self.is_at_end { 0 } else { format.encoding.unfinished(&self.bytes) };
        let rest = self.bytes.split_off(self.bytes.len() - kept);
        let bytes = ::std::mem::replace(&mut self.bytes, rest);
        let text = format.encoding.decode(&bytes, format.on_error)?;
        self.text.drain(..self.at);
        self.at = 0;
        self.text.push_str(&text);
        Ok(!self.is_at_end)
    }

    //~ The next line with its end; empty at the end of the file.
    fn line(&mut self, format: SmeltPyTextFormat) -> Result<String, Box<dyn ::std::error::Error>> {
        if !self.file.can_read { return Err(smelt_py_unsupported_use("not readable")); }
        loop {
            if let Some(length) = format.line_end(self.unread(), self.is_at_end) {
                let line = self.unread()[..length].to_owned();
                self.at += length;
                return Ok(format.read(line));
            }
            if self.is_at_end { self.is_at_end = false; return Ok(String::new()); }
            self.fill(format)?;
        }
    }

    //~ The next `size` characters, or the rest.
    fn read(&mut self, format: SmeltPyTextFormat, size: Option<usize>) -> Result<String, Box<dyn ::std::error::Error>> {
        if !self.file.can_read { return Err(smelt_py_unsupported_use("not readable")); }
        let Some(size) = size else {
            if !self.is_at_end { self.file.read_onto(&mut self.bytes, None)?; }
            let mut text = self.text.split_off(self.at);
            text.push_str(&format.encoding.decode(&::std::mem::take(&mut self.bytes), format.on_error)?);
            self.forget();
            return Ok(format.read(text));
        };
        let mut read = String::new();
        let mut left = size;
        while left > 0 {
            let unread = self.unread();
            let Some(letter) = unread.chars().next() else { if self.fill(format)? { continue; } break };
            //~ What follows a `\r` tells whether the two are one line end.
            if letter == '\r' && unread.len() == 1 && format.newline.is_none() && !self.is_at_end { self.fill(format)?; continue; }
            let is_pair = format.newline.is_none() && unread.starts_with("\r\n");
            self.at += if is_pair { 2 } else { letter.len_utf8() };
            read.push(if letter == '\r' && format.newline.is_none() { '\n' } else { letter });
            left -= 1;
        }
        self.is_at_end = self.is_at_end && !self.unread().is_empty();
        Ok(read)
    }

    //~ Drops what was read ahead: the file's own place is the program's.
    fn forget(&mut self) { self.bytes.clear(); self.text.clear(); self.at = 0; self.is_at_end = false; self.is_looping = false; }

    //~ How many bytes were read ahead of the program.
    fn ahead(&self, format: SmeltPyTextFormat) -> usize { self.bytes.len() + format.encoding.encode(self.unread(), format.on_error).map_or(0, |bytes| bytes.len()) }
}

#[allow(dead_code)]
impl SmeltPyTextFile {
    fn open(file: impl AsRef<::std::path::Path>, mode: &str, encoding: &str) -> Result<Self, Box<dyn ::std::error::Error>> { Self::opened(file.as_ref(), mode, -1, SmeltPyTextFormat::PLAIN, encoding) }
    fn open_with(file: impl AsRef<::std::path::Path>, mode: &str, buffering: &SmeltPyInt, encoding: &Option<String>, errors: &Option<String>, newline: &Option<String>) -> Result<Self, Box<dyn ::std::error::Error>> {
        let buffering = buffering.to_i64_saturating();
        if buffering == 0 { return Err(smelt_py_value_error("can't have unbuffered text I/O")); }
        let format = SmeltPyTextFormat::new(encoding.as_deref(), errors.as_deref(), newline.as_deref())?;
        Self::opened(file.as_ref(), mode, buffering, format, encoding.as_deref().unwrap_or("UTF-8"))
    }

    fn opened(path: &::std::path::Path, mode: &str, buffering: i64, format: SmeltPyTextFormat, encoding: &str) -> Result<Self, Box<dyn ::std::error::Error>> {
        let file = SmeltPyFile::open(path, mode, if buffering == 1 { -1 } else { buffering })?;
        let by_lines = buffering == 1 || (buffering < 0 && ::std::io::IsTerminal::is_terminal(&file.file));
        let name = file.name.clone();
        let open = SmeltPyOpenText { file, bytes: Vec::new(), text: String::new(), at: 0, is_at_end: false, is_looping: false };
        let state = ::std::rc::Rc::new(SmeltPyTextState { name, mode: mode.to_owned(), encoding: encoding.to_owned(), format, by_lines, open: ::std::cell::RefCell::new(Some(open)) });
        Ok(Self(state))
    }

    // @smelt:if py_standard_files
    fn standard(file: SmeltPyFile, mode: &str) -> Self {
        let name = file.name.clone();
        let open = SmeltPyOpenText { file, bytes: Vec::new(), text: String::new(), at: 0, is_at_end: false, is_looping: false };
        Self(::std::rc::Rc::new(SmeltPyTextState { name, mode: mode.to_owned(), encoding: "utf-8".to_owned(), format: SmeltPyTextFormat::PLAIN, by_lines: false, open: ::std::cell::RefCell::new(Some(open)) }))
    }
    fn stdin() -> Self { SMELT_PY_STDIN.with(Clone::clone) }
    fn stdout() -> Self { SMELT_PY_STDOUT.with(Clone::clone) }
    fn stderr() -> Self { SMELT_PY_STDERR.with(Clone::clone) }
    // @smelt:end

    //~ What `run` answers for the open file.
    fn with<T>(&self, run: impl FnOnce(&mut SmeltPyOpenText, SmeltPyTextFormat) -> Result<T, Box<dyn ::std::error::Error>>) -> Result<T, Box<dyn ::std::error::Error>> {
        run(self.0.open.borrow_mut().as_mut().ok_or_else(smelt_py_closed_file)?, self.0.format)
    }

    fn read(&self, size: &Option<SmeltPyInt>) -> Result<String, Box<dyn ::std::error::Error>> { self.with(|open, format| open.read(format, smelt_py_read_size(size))) }
    fn readline(&self, size: &SmeltPyInt) -> Result<String, Box<dyn ::std::error::Error>> {
        self.with(|open, format| {
            let line = open.line(format)?;
            let Ok(size) = usize::try_from(size.to_i64_saturating()) else { return Ok(line) };
            let Some((end, _)) = line.char_indices().nth(size) else { return Ok(line) };
            open.at -= line.len() - end;
            Ok(line[..end].to_owned())
        })
    }
    fn next(&self) -> Result<Option<String>, Box<dyn ::std::error::Error>> {
        self.with(|open, format| {
            let line = open.line(format)?;
            open.is_looping = !line.is_empty();
            Ok(Some(line).filter(|line| !line.is_empty()))
        })
    }
    fn next_line(&self) -> Result<String, Box<dyn ::std::error::Error>> { self.next()?.ok_or_else(|| SmeltPyException::new(&["StopIteration", "Exception", "BaseException"], Vec::new()).into_error()) }
    fn readlines(&self, hint: &Option<SmeltPyInt>) -> Result<SmeltList<String>, Box<dyn ::std::error::Error>> {
        let hint = smelt_py_read_size(hint).filter(|hint| *hint > 0);
        let (mut lines, mut length) = (Vec::new(), 0);
        while hint.is_none_or(|hint| length < hint) && let Some(line) = self.next()? { length += line.chars().count(); lines.push(line); }
        self.with(|open, _| { open.is_looping = false; Ok(()) })?;
        Ok(SmeltList::new(lines))
    }
    // @smelt:if iterator_result
    fn lines(&self) -> Result<SmeltGenerator<String, (), ()>, Box<dyn ::std::error::Error>> {
        self.with(|_, _| Ok(()))?;
        let file = self.clone();
        Ok(SmeltGenerator::new(move |_| Ok(file.next()?.map_or(SmeltGeneratorResult::Complete(()), SmeltGeneratorResult::Yielded))))
    }
    // @smelt:end

    fn write(&self, text: &str) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> {
        self.with(|open, format| {
            if !open.file.can_write { return Err(smelt_py_unsupported_use("not writable")); }
            open.forget();
            open.file.write(&format.encode(text)?)?;
            if self.0.by_lines && text.contains(['\n', '\r']) { open.file.flush()?; }
            Ok(text.chars().count().into())
        })
    }
    fn writelines(&self, lines: &SmeltList<String>) -> Result<(), Box<dyn ::std::error::Error>> { lines.to_vec().iter().try_for_each(|line| self.write(line).map(drop)) }
    fn flush(&self) -> Result<(), Box<dyn ::std::error::Error>> { self.with(|open, _| open.file.flush()) }
    //~ A file that is closed stays so.
    fn close(&self) -> Result<(), Box<dyn ::std::error::Error>> { let closed = self.0.open.take(); closed.map_or(Ok(()), |mut open| open.file.flush()) }
    fn seek(&self, target: &SmeltPyInt, whence: &SmeltPyInt) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> {
        let (target, whence) = (target.to_i64_saturating(), whence.to_i64_saturating());
        self.with(|open, format| {
            if target != 0 && whence == 1 { return Err(smelt_py_unsupported_use("can't do nonzero cur-relative seeks")); }
            if target != 0 && whence == 2 { return Err(smelt_py_unsupported_use("can't do nonzero end-relative seeks")); }
            let ahead = open.ahead(format);
            let place = open.file.seek(target, whence, ahead)?;
            open.forget();
            Ok(place.into())
        })
    }
    fn tell(&self) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> {
        self.with(|open, format| {
            if open.is_looping { return Err(smelt_py_error(&["OSError", "Exception", "BaseException"], "telling position disabled by next() call")); }
            let ahead = open.ahead(format);
            open.file.flush()?;
            let place = ::std::io::Seek::stream_position(&mut open.file.file).map_err(|error| smelt_py_os_error(&error, None, None))?;
            Ok(place.saturating_sub(ahead as u64).into())
        })
    }
    fn truncate(&self, size: &Option<SmeltPyInt>) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> {
        let size = match size { Some(size) => size.clone(), None => self.tell()? };
        self.with(|open, _| {
            open.file.flush()?;
            if !open.file.can_write { return Err(smelt_py_unsupported_use("truncate")); }
            let length = u64::try_from(size.to_i64_saturating()).ok().ok_or_else(|| smelt_py_os_error(&::std::io::Error::from_raw_os_error(22), None, None))?;
            open.file.file.set_len(length).map_err(|error| smelt_py_os_error(&error, None, None))
        })?;
        Ok(size)
    }
    fn readable(&self) -> Result<bool, Box<dyn ::std::error::Error>> { self.with(|open, _| Ok(open.file.can_read)) }
    fn writable(&self) -> Result<bool, Box<dyn ::std::error::Error>> { self.with(|open, _| Ok(open.file.can_write)) }
    fn seekable(&self) -> Result<bool, Box<dyn ::std::error::Error>> { self.with(|open, _| Ok(::std::io::Seek::stream_position(&mut open.file.file).is_ok())) }
    fn isatty(&self) -> Result<bool, Box<dyn ::std::error::Error>> { self.with(|open, _| Ok(::std::io::IsTerminal::is_terminal(&open.file.file))) }
    fn fileno(&self) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> { self.with(|open, _| Ok(open.file.number().into())) }
    fn enter(&self) -> Result<Self, Box<dyn ::std::error::Error>> { self.with(|_, _| Ok(()))?; Ok(self.clone()) }
    fn exit(&self) -> Result<(), Box<dyn ::std::error::Error>> { self.close() }
    /// What the end of one name of the file does: nothing while another is left.
    fn let_go(&self) { if ::std::rc::Rc::strong_count(&self.0) == 1 { let _ = self.close(); } }
    fn closed(&self) -> bool { self.0.open.borrow().is_none() }
    fn name(&self) -> String { self.0.name.clone() }
    fn mode(&self) -> String { self.0.mode.clone() }
    fn encoding(&self) -> String { self.0.encoding.clone() }
}

impl SmeltPyRepr for SmeltPyTextFile { fn py_repr(&self) -> String { format!("<_io.TextIOWrapper name={} mode={} encoding={}>", self.0.name.py_repr(), self.0.mode.py_repr(), self.0.encoding.py_repr()) } }

/// A Python binary file: `io.BufferedReader`, `BufferedWriter` or
/// `BufferedRandom`, by what it is open for.
#[derive(Clone)]
#[allow(dead_code)]
struct SmeltPyBinaryFile(::std::rc::Rc<SmeltPyBinaryState>);

/// What the names bound to one binary file share.
#[allow(dead_code)]
struct SmeltPyBinaryState {
    name: String,
    mode: String,
    class_name: &'static str,
    //~ The open file and the bytes read ahead of the program.
    open: ::std::cell::RefCell<Option<(SmeltPyFile, Vec<u8>)>>,
}

// @smelt:if py_bytes
#[allow(dead_code)]
impl SmeltPyBinaryFile {
    fn open(file: impl AsRef<::std::path::Path>, mode: &str) -> Result<Self, Box<dyn ::std::error::Error>> { Self::open_with(file, mode, &(-1_i64).into()) }
    fn open_with(path: impl AsRef<::std::path::Path>, mode: &str, buffering: &SmeltPyInt) -> Result<Self, Box<dyn ::std::error::Error>> {
        let file = SmeltPyFile::open(path.as_ref(), mode, buffering.to_i64_saturating())?;
        let class_name = match (file.can_read, file.can_write) { (true, true) => "BufferedRandom", (true, false) => "BufferedReader", _ => "BufferedWriter" };
        //~ The mode as the system's file tells it: `rb+` for `w+b`.
        let first = mode.chars().find(|letter| "rwxa".contains(*letter)).unwrap_or('r');
        let mode = match (first, mode.contains('+')) { ('r' | 'w', true) => "rb+".to_owned(), (first, true) => format!("{first}b+"), (first, false) => format!("{first}b") };
        let state = ::std::rc::Rc::new(SmeltPyBinaryState { name: file.name.clone(), mode, class_name, open: ::std::cell::RefCell::new(Some((file, Vec::new()))) });
        Ok(Self(state))
    }

    fn with<T>(&self, run: impl FnOnce(&mut SmeltPyFile, &mut Vec<u8>) -> Result<T, Box<dyn ::std::error::Error>>) -> Result<T, Box<dyn ::std::error::Error>> {
        let mut open = self.0.open.borrow_mut();
        let (file, ahead) = open.as_mut().ok_or_else(|| smelt_py_value_error("I/O operation on closed file."))?;
        run(file, ahead)
    }

    fn reading<T>(&self, run: impl FnOnce(&mut SmeltPyFile, &mut Vec<u8>) -> Result<T, Box<dyn ::std::error::Error>>) -> Result<T, Box<dyn ::std::error::Error>> {
        self.with(|file, ahead| if file.can_read { run(file, ahead) } else { Err(smelt_py_unsupported_use("read")) })
    }

    fn read(&self, size: &Option<SmeltPyInt>) -> Result<SmeltPyBytes, Box<dyn ::std::error::Error>> {
        self.reading(|file, ahead| {
            let size = smelt_py_read_size(size);
            let missing = size.map(|size| size.saturating_sub(ahead.len()));
            if missing != Some(0) { file.read_onto(ahead, missing)?; }
            let rest = ahead.split_off(size.unwrap_or(usize::MAX).min(ahead.len()));
            Ok(SmeltPyBytes::new(&::std::mem::replace(ahead, rest)))
        })
    }
    fn readline(&self, size: &SmeltPyInt) -> Result<SmeltPyBytes, Box<dyn ::std::error::Error>> {
        let limit = usize::try_from(size.to_i64_saturating()).unwrap_or(usize::MAX);
        self.reading(|file, ahead| {
            let end = loop {
                if let Some(at) = ahead.iter().position(|byte| *byte == b'\n') { break at + 1; }
                if ahead.len() >= limit || !file.read_chunk(ahead)? { break ahead.len(); }
            };
            let rest = ahead.split_off(end.min(limit));
            Ok(SmeltPyBytes::new(&::std::mem::replace(ahead, rest)))
        })
    }
    fn next(&self) -> Result<Option<SmeltPyBytes>, Box<dyn ::std::error::Error>> { Ok(Some(self.readline(&(-1_i64).into())?).filter(|line| !line.0.is_empty())) }
    fn next_line(&self) -> Result<SmeltPyBytes, Box<dyn ::std::error::Error>> { self.next()?.ok_or_else(|| SmeltPyException::new(&["StopIteration", "Exception", "BaseException"], Vec::new()).into_error()) }
    fn readlines(&self, hint: &Option<SmeltPyInt>) -> Result<SmeltList<SmeltPyBytes>, Box<dyn ::std::error::Error>> {
        let hint = smelt_py_read_size(hint).filter(|hint| *hint > 0);
        let (mut lines, mut length) = (Vec::new(), 0);
        while hint.is_none_or(|hint| length < hint) && let Some(line) = self.next()? { length += line.0.len(); lines.push(line); }
        Ok(SmeltList::new(lines))
    }
    // @smelt:if iterator_result
    fn lines(&self) -> Result<SmeltGenerator<SmeltPyBytes, (), ()>, Box<dyn ::std::error::Error>> {
        self.with(|_, _| Ok(()))?;
        let file = self.clone();
        Ok(SmeltGenerator::new(move |_| Ok(file.next()?.map_or(SmeltGeneratorResult::Complete(()), SmeltGeneratorResult::Yielded))))
    }
    // @smelt:end
    fn write(&self, bytes: &SmeltPyBytes) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> {
        self.with(|file, ahead| {
            if !file.can_write { return Err(smelt_py_unsupported_use("write")); }
            if !ahead.is_empty() { file.seek(0, 1, ahead.len())?; ahead.clear(); }
            file.write(&bytes.0)?;
            Ok(bytes.len())
        })
    }
    fn writelines(&self, lines: &SmeltList<SmeltPyBytes>) -> Result<(), Box<dyn ::std::error::Error>> { lines.to_vec().iter().try_for_each(|line| self.write(line).map(drop)) }
    fn flush(&self) -> Result<(), Box<dyn ::std::error::Error>> { self.with(|file, _| file.flush()) }
    fn close(&self) -> Result<(), Box<dyn ::std::error::Error>> { let closed = self.0.open.take(); closed.map_or(Ok(()), |(mut file, _)| file.flush()) }
    fn seek(&self, target: &SmeltPyInt, whence: &SmeltPyInt) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> {
        self.with(|file, ahead| { let place = file.seek(target.to_i64_saturating(), whence.to_i64_saturating(), ahead.len())?; ahead.clear(); Ok(place.into()) })
    }
    fn tell(&self) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> {
        self.with(|file, ahead| {
            file.flush()?;
            let place = ::std::io::Seek::stream_position(&mut file.file).map_err(|error| smelt_py_os_error(&error, None, None))?;
            Ok(place.saturating_sub(ahead.len() as u64).into())
        })
    }
    fn enter(&self) -> Result<Self, Box<dyn ::std::error::Error>> { self.with(|_, _| Ok(()))?; Ok(self.clone()) }
    fn exit(&self) -> Result<(), Box<dyn ::std::error::Error>> { self.close() }
    /// What the end of one name of the file does: nothing while another is left.
    fn let_go(&self) { if ::std::rc::Rc::strong_count(&self.0) == 1 { let _ = self.close(); } }
    fn closed(&self) -> bool { self.0.open.borrow().is_none() }
    fn name(&self) -> String { self.0.name.clone() }
    fn mode(&self) -> String { self.0.mode.clone() }
}
// @smelt:end

impl SmeltPyRepr for SmeltPyBinaryFile { fn py_repr(&self) -> String { format!("<_io.{} name={}>", self.0.class_name, self.0.name.py_repr()) } }

smelt_py_handle!(SmeltPyTextFile, SmeltPyTextState { name: String::new(), mode: String::new(), encoding: String::new(), format: SmeltPyTextFormat::PLAIN, by_lines: false, open: ::std::cell::RefCell::new(None) });
smelt_py_handle!(SmeltPyBinaryFile, SmeltPyBinaryState { name: String::new(), mode: String::new(), class_name: "BufferedReader", open: ::std::cell::RefCell::new(None) });
// @smelt:item-end
