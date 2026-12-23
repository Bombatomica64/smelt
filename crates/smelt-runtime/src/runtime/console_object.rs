// The global `console` and Node's `process.stdout` and `process.stderr`.
//
// A call written `console.log(..)` or `process.stdout.write(text)` is emitted
// in place, with typed arguments. These objects are what the same names are as
// values: `.catch(console.error)`, `const out = process.stdout`.

// @smelt:item smelt_stream_write when stream_write
/// `process.stdout.write(text)`, or `process.stderr` with `stderr`: `true`.
//~ Rust's standard output keeps what follows the last newline until the next
//~ one; Node writes it at once.
fn smelt_stream_write(text: impl ::std::fmt::Display, stderr: bool) -> bool {
    if stderr { eprint!("{text}"); } else { print!("{text}"); let _ = ::std::io::Write::flush(&mut ::std::io::stdout()); }
    true
}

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
    //~ Text goes through `print!`, which a test harness captures.
    match ::std::str::from_utf8(&bytes) {
        Ok(text) => { smelt_stream_write(text, stderr); }
        Err(_) => { let _ = if stderr { ::std::io::Write::write_all(&mut ::std::io::stderr(), &bytes) } else { let mut out = ::std::io::stdout(); ::std::io::Write::write_all(&mut out, &bytes).and_then(|()| ::std::io::Write::flush(&mut out)) }; }
    }
    if let Some(SmeltUnknown::Function(callback)) = args.iter().skip(1).find(|argument| matches!(argument, SmeltUnknown::Function(_))) {
        let callback = callback.clone();
        smelt_spawn_promise_task(Box::pin(async move { if let Err(error) = callback(Vec::new()) { smelt_report_unhandled_rejection(&*error); } }));
    }
    Ok(SmeltUnknown::Bool(true))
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

// @smelt:item smelt_console when console_object
/// The global `console` as a value.
fn smelt_console() -> SmeltUnknown {
    thread_local! { static SMELT_CONSOLE: SmeltUnknown = SmeltUnknown::Object(SmeltObject::new([("log", false), ("info", false), ("debug", false), ("warn", true), ("error", true)].map(|(name, stderr)| (name.to_owned(), smelt_console_method(stderr))).into())); }
    SMELT_CONSOLE.with(Clone::clone)
}

/// A `console` method: its arguments on one line, a space between them.
fn smelt_console_method(stderr: bool) -> SmeltUnknown {
    SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| {
        let line = args.iter().map(SmeltInspect::smelt_console_text).collect::<Vec<_>>().join(" ");
        if stderr { eprintln!("{line}"); } else { println!("{line}"); }
        Ok(SmeltUnknown::Undefined)
    }))
}

// @smelt:item-end
