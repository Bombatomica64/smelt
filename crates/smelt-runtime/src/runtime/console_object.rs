// The global `console` and Node's `process.stdout` and `process.stderr`.
//
// A call written `console.log(..)` or `process.stdout.write(text)` is emitted
// in place, with typed arguments. These objects are what the same names are as
// values: `.catch(console.error)`, `const out = process.stdout`.

// @smelt:item SmeltOutputErrors when output_errors
/// The failed writes to one of the two output streams (its reader is gone).
///
/// Node reports a failed write when the current turn of the event loop ends,
/// as an error that stops the program. `console` absorbs it, but only in the
/// first turn in which the stream fails.
#[derive(Default)]
struct SmeltOutputErrors {
    /// The last failed write of this turn.
    failure: ::std::cell::Cell<Option<::std::io::Error>>,
    /// Whether `console` absorbs this turn's failures.
    absorbed: ::std::cell::Cell<bool>,
    /// Whether an earlier turn had a failure.
    failed_before: ::std::cell::Cell<bool>,
}

thread_local! { static SMELT_OUTPUT_ERRORS: [SmeltOutputErrors; 2] = ::std::default::Default::default(); }

fn smelt_note_output_error(error: ::std::io::Error, stderr: bool, console: bool) {
    SMELT_OUTPUT_ERRORS.with(|streams| {
        let stream = &streams[usize::from(stderr)];
        if console && !stream.failed_before.get() { stream.absorbed.set(true); }
        stream.failure.set(Some(error));
    });
}

/// Ends a turn of the event loop: a failed write nothing absorbed stops the
/// program with exit code 1.
fn smelt_check_output() {
    SMELT_OUTPUT_ERRORS.with(|streams| for stream in streams {
        let Some(error) = stream.failure.take() else { continue };
        if !stream.absorbed.take() {
// @smelt:if py_print
            smelt_flush_print();
// @smelt:end
            let _ = ::std::io::Write::write_fmt(&mut ::std::io::stderr(), format_args!("Error: write {error}\n"));
            ::std::process::exit(1);
        }
        stream.failed_before.set(true);
    });
}

/// Checks the output when a `main` without an event loop returns.
struct SmeltOutputCheck;
impl Drop for SmeltOutputCheck { fn drop(&mut self) { smelt_check_output(); } }

// @smelt:item-end

// @smelt:item smelt_console_log when console_line
/// `console.log`: one line to standard output.
#[allow(dead_code)]
fn smelt_console_log(line: ::std::fmt::Arguments<'_>) { smelt_write_output(format_args!("{line}\n"), false, true); }

/// `console.error`: one line to standard error.
#[allow(dead_code)]
fn smelt_console_error(line: ::std::fmt::Arguments<'_>) { smelt_write_output(format_args!("{line}\n"), true, true); }

/// Writes `text` at once and answers whether it was written. Unlike
/// `println!`, it does not panic when the reader is gone.
//~ A test harness captures `print!` only.
fn smelt_write_output(text: ::std::fmt::Arguments<'_>, stderr: bool, console: bool) -> bool {
    use ::std::io::Write;
    if cfg!(test) {
        if stderr { eprint!("{text}"); } else { print!("{text}"); }
        return true;
    }
// @smelt:if py_print
    smelt_flush_print();
// @smelt:end
    let written = if stderr {
        ::std::io::stderr().write_fmt(text)
    } else {
        let mut stdout = ::std::io::stdout().lock();
        stdout.write_fmt(text).and_then(|()| stdout.flush())
    };
    smelt_output_written(written, stderr, console)
}

/// Whether a write succeeded; a failed one is noted for the end of the turn.
fn smelt_output_written(written: ::std::io::Result<()>, stderr: bool, console: bool) -> bool {
    let done = written.is_ok();
// @smelt:if output_errors
    if let Err(error) = written { smelt_note_output_error(error, stderr, console); }
// @smelt:end
// @smelt:if !output_errors
    let _ = (stderr, console);
// @smelt:end
    done
}

// @smelt:item-end

// @smelt:item smelt_stream_write when stream_write
/// `process.stdout.write(text)`, or `process.stderr` with `stderr`.
fn smelt_stream_write(text: impl ::std::fmt::Display, stderr: bool) -> bool { smelt_write_output(format_args!("{text}"), stderr, false) }

// @smelt:item-end

// @smelt:item smelt_process_stream when process_stream
/// `process.stdout`, or `process.stderr` with `stderr`, as a value.
fn smelt_process_stream(stderr: bool) -> SmeltUnknown {
    thread_local! { static SMELT_PROCESS_STREAMS: [SmeltUnknown; 2] = [smelt_new_process_stream(false), smelt_new_process_stream(true)]; }
    SMELT_PROCESS_STREAMS.with(|streams| streams[usize::from(stderr)].clone())
}

/// The object behind [`smelt_process_stream`]; `isTTY` is there on a terminal only, as in Node.
fn smelt_new_process_stream(stderr: bool) -> SmeltUnknown {
    let write = SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| smelt_process_stream_write(&args, stderr)));
    let mut fields = Vec::from([("fd".to_owned(), SmeltUnknown::Number(if stderr { 2.0 } else { 1.0 })), ("write".to_owned(), write)]);
    let terminal = if stderr { ::std::io::IsTerminal::is_terminal(&::std::io::stderr()) } else { ::std::io::IsTerminal::is_terminal(&::std::io::stdout()) };
    if terminal { fields.push(("isTTY".to_owned(), SmeltUnknown::Bool(true))); }
    SmeltUnknown::Object(SmeltObject::new(fields))
}

/// `stream.write(chunk, encoding?, callback?)` of a string or of bytes.
fn smelt_process_stream_write(args: &[SmeltUnknown], stderr: bool) -> Result<SmeltUnknown, Box<dyn ::std::error::Error>> {
    let encoding = match args.get(1) { Some(SmeltUnknown::String(name)) => name.to_string(), _ => "utf8".to_owned() };
    let bytes: Vec<u8> = match args.first() {
        Some(SmeltUnknown::String(text)) => smelt_encoded_text_bytes(&text.to_string_lossy(), &encoding).unwrap_or_default(),
        Some(value) if smelt_host_buffer_marker_of(value) => smelt_host_buffer_raw_bytes(value).unwrap_or_default().iter().map(|byte| if let SmeltUnknown::Number(byte) = byte { *byte as u8 } else { 0 }).collect(),
        other => return Err(smelt_stream_chunk_error(other.unwrap_or(&SmeltUnknown::Undefined))),
    };
    let text = String::from_utf8_lossy(&bytes);
    let written = if matches!(text, ::std::borrow::Cow::Borrowed(_)) {
        smelt_stream_write(text, stderr)
    } else {
        //~ Bytes that are no text are written as they are.
        use ::std::io::Write;
// @smelt:if py_print
        smelt_flush_print();
// @smelt:end
        let result = if stderr { ::std::io::stderr().write_all(&bytes) } else { let mut stdout = ::std::io::stdout().lock(); stdout.write_all(&bytes).and_then(|()| stdout.flush()) };
        smelt_output_written(result, stderr, false)
    };
    if let Some(SmeltUnknown::Function(callback)) = args.iter().skip(1).find(|argument| matches!(argument, SmeltUnknown::Function(_))) {
        let callback = callback.clone();
        smelt_spawn_promise_task(Box::pin(async move { if let Err(error) = callback(Vec::new()) { smelt_report_unhandled_rejection(&*error); } }));
    }
    Ok(SmeltUnknown::Bool(written))
}

/// Whether `value` is a typed array, an `ArrayBuffer` or a `DataView`.
fn smelt_host_buffer_marker_of(value: &SmeltUnknown) -> bool { matches!(value, SmeltUnknown::Object(map) if smelt_host_buffer_marker(map).is_some()) }

/// The `TypeError` Node throws for a chunk that is neither text nor bytes.
fn smelt_stream_chunk_error(chunk: &SmeltUnknown) -> Box<dyn ::std::error::Error> {
    let received = match chunk {
        SmeltUnknown::Undefined | SmeltUnknown::Null => format!("{chunk}"),
        SmeltUnknown::Number(_) => format!("type number ({chunk})"),
        SmeltUnknown::Bool(_) => format!("type boolean ({chunk})"),
        SmeltUnknown::Array(_) => "an instance of Array".to_owned(),
        SmeltUnknown::Function(_) => "function ".to_owned(),
        _ => "an instance of Object".to_owned(),
    };
    let message = if matches!(chunk, SmeltUnknown::Null) { "May not write null values to stream".to_owned() } else { format!("The \"chunk\" argument must be of type string or an instance of Buffer, TypedArray, or DataView. Received {received}") };
    smelt_throw(SmeltUnknown::Object(SmeltObject::new(Vec::from([("__smelt_error".to_owned(), SmeltUnknown::String("TypeError".into())), ("message".to_owned(), SmeltUnknown::String(message.into())), ("stack".to_owned(), SmeltUnknown::Undefined), ("cause".to_owned(), SmeltUnknown::Undefined)]))))
}

// @smelt:item-end

// @smelt:item smelt_py_argv when py_argv
/// Reads and imports of sys.argv share one mutable list.
fn smelt_py_argv() -> SmeltList<String> {
    thread_local! {
        static ARGV: SmeltList<String> = ::std::env::args_os().map(|arg| arg.to_string_lossy().into_owned()).collect::<Vec<_>>().into();
    }
    ARGV.with(Clone::clone)
}

// @smelt:item-end

// @smelt:item smelt_py_process_run when py_process_run
/// Direct argv execution. Capturing output leaves the child's stdin inherited.
fn smelt_py_process_run(argv: &[&str], check: bool, stderr: Option<bool>) -> Result<String, Box<dyn ::std::error::Error>> {
    use ::std::process::{Command, Stdio};
    let (program, arguments) = argv.split_first().ok_or("empty command")?;
    let mut command = Command::new(program);
    command.args(arguments);
    let (status, text) = if let Some(errors) = stderr {
        let captured = command.stdin(Stdio::inherit()).output()?;
        let decode = |bytes| String::from_utf8(bytes).map(|s| s.replace("\r\n", "\n").replace('\r', "\n"));
        let stdout = decode(captured.stdout)?;
        let stderr = decode(captured.stderr)?;
        (captured.status, if errors { stderr } else { stdout })
    } else {
        (command.status()?, String::new())
    };
    if check && !status.success() {
        return Err(format!("Command {argv:?} failed with {status}").into());
    }
    Ok(text)
}

// @smelt:item-end

// @smelt:item smelt_py_stdin_read when py_stdin_read
/// A second unbounded read resumes at EOF.
fn smelt_py_stdin_read() -> Result<String, Box<dyn ::std::error::Error>> {
    let text = ::std::io::read_to_string(::std::io::stdin().lock())?;
    Ok(text.replace("\r\n", "\n").replace('\r', "\n"))
}

// @smelt:item-end

// @smelt:item smelt_py_environ when py_environ
/// Python's module mapping keeps writes visible through aliases. Never mutate
/// the host environment, which other threads may be reading.
fn smelt_py_environ() -> SmeltRecord<String, String> {
    thread_local! {
        static ENVIRON: SmeltRecord<String, String> = ::std::env::vars_os()
            .map(|(key, value)| (key.to_string_lossy().into_owned(), value.to_string_lossy().into_owned()))
            .collect();
    }
    ENVIRON.with(Clone::clone)
}

// @smelt:item-end

// @smelt:item smelt_process_env when process_env
/// `process.env` as a value: the variables the program was started with, and what it wrote since.
//~ The date runtime computes in the zone of the profile whatever the host's `TZ` says.
fn smelt_process_env() -> SmeltRecord<JsString, Option<JsString>> {
    thread_local! { static SMELT_PROCESS_ENV: SmeltRecord<JsString, Option<JsString>> = ::std::env::vars_os().map(|(name, value)| (name.to_string_lossy().into_owned(), value.to_string_lossy().into_owned())).filter(|(name, _)| name != "TZ").chain([("TZ".to_owned(), "America/Santiago".to_owned())]).map(|(name, value)| (JsString::from(name), Some(JsString::from(value)))).collect(); }
    SMELT_PROCESS_ENV.with(Clone::clone)
}

// @smelt:item-end

// @smelt:item smelt_console when console_object
/// The global `console` as a value.
fn smelt_console() -> SmeltUnknown {
    thread_local! { static SMELT_CONSOLE: SmeltUnknown = SmeltUnknown::Object(SmeltObject::new([("log", false), ("info", false), ("debug", false), ("warn", true), ("error", true)].map(|(name, stderr)| (name.to_owned(), smelt_console_method(stderr))).into())); }
    SMELT_CONSOLE.with(Clone::clone)
}

/// A `console` method.
fn smelt_console_method(stderr: bool) -> SmeltUnknown {
    SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| {
        smelt_console_format(stderr, &args.iter().map(SmeltFormatArg::of).collect::<Vec<_>>());
        Ok(SmeltUnknown::Undefined)
    }))
}

// @smelt:item-end
