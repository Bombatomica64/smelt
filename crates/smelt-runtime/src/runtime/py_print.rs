// Python's `print`.
//
// CPython keeps printed text until its buffer is full or the program ends.
// Here text waits only while a program prints in a burst, and then for about
// `SMELT_PRINT_DELAY`: a killed program loses that much and no more.
// What Python prints and what goes to standard error, or what TypeScript
// prints, comes out in program order: each of those writes flushes first.

// @smelt:item smelt_print when py_print
/// `print(..)` to standard output.
#[allow(dead_code)]
fn smelt_print(text: ::std::fmt::Arguments<'_>) { smelt_buffer_print(&::std::fmt::format(text), false); }

/// `print(.., flush=True)`.
#[allow(dead_code)]
fn smelt_print_now(text: ::std::fmt::Arguments<'_>) { smelt_buffer_print(&::std::fmt::format(text), true); }

/// `print(.., file=sys.stderr)`.
#[allow(dead_code)]
fn smelt_print_error(text: ::std::fmt::Arguments<'_>) {
    if cfg!(test) { eprint!("{text}"); return; }
    smelt_flush_print();
    if let Err(error) = ::std::io::Write::write_fmt(&mut ::std::io::stderr(), text) { smelt_print_failed(&error); }
}

/// How long printed text may wait, and how close two prints of a burst are.
const SMELT_PRINT_DELAY: ::std::time::Duration = ::std::time::Duration::from_millis(1);
/// The prints of a burst that are written one by one before text waits.
const SMELT_PRINT_BURST: usize = 64;
/// The bytes that are written without waiting any longer.
const SMELT_PRINT_FULL: usize = 8 * 1024;

/// When printed text is written.
#[derive(Clone, Copy)]
enum SmeltPrintMode {
    /// At every print: `PYTHONUNBUFFERED` is set, or no `main` of this crate
    /// runs that would write what is left.
    Unbuffered,
    /// At every end of a line, on a terminal.
    Lines,
    /// When a burst pauses or fills the buffer.
    Bursts,
}

/// Printed text that is not written yet.
struct SmeltPrintBuffer {
    text: Vec<u8>,
    mode: SmeltPrintMode,
    /// When the last print was, and how many the burst it belongs to has had.
    last: Option<::std::time::Instant>,
    burst: usize,
    /// Whether the thread that writes text after `SMELT_PRINT_DELAY` runs.
    flusher: bool,
    /// Why the last write failed. Its text is still in the buffer.
    failure: Option<::std::io::Error>,
}

static SMELT_PRINT_BUFFER: ::std::sync::Mutex<SmeltPrintBuffer> = ::std::sync::Mutex::new(SmeltPrintBuffer { text: Vec::new(), mode: SmeltPrintMode::Unbuffered, last: None, burst: 0, flusher: false, failure: None });
static SMELT_PRINT_WAITING: ::std::sync::Condvar = ::std::sync::Condvar::new();

fn smelt_print_buffer() -> ::std::sync::MutexGuard<'static, SmeltPrintBuffer> { SMELT_PRINT_BUFFER.lock().unwrap_or_else(::std::sync::PoisonError::into_inner) }

impl SmeltPrintBuffer {
    /// Whether `text`, just printed, may not wait even in a burst.
    fn must_write(&self, text: &str) -> bool {
        self.text.len() >= SMELT_PRINT_FULL || match self.mode {
            SmeltPrintMode::Unbuffered => true,
            SmeltPrintMode::Lines => text.contains('\n'),
            SmeltPrintMode::Bursts => false,
        }
    }

    /// Writes the text. After a failure the rest stays for the next write.
    fn write(&mut self) {
        use ::std::io::Write;
        let mut stdout = ::std::io::stdout().lock();
        self.failure = loop {
            if self.text.is_empty() { break stdout.flush().err(); }
            match stdout.write(&self.text) {
                Ok(written) => { self.text.drain(..written); }
                Err(error) if error.kind() == ::std::io::ErrorKind::Interrupted => {}
                Err(error) => break Some(error),
            }
        };
    }

    /// Starts the flusher thread once, and answers whether there is one.
    fn has_flusher(&mut self) -> bool {
        if !self.flusher { self.flusher = ::std::thread::Builder::new().spawn(smelt_flush_waiting_prints).is_ok(); }
        self.flusher
    }
}

fn smelt_buffer_print(text: &str, now: bool) {
    //~ A test harness captures `print!` only.
    if cfg!(test) { print!("{text}"); return; }
    let mut buffer = smelt_print_buffer();
    buffer.text.extend_from_slice(text.as_bytes());
    let time = ::std::time::Instant::now();
    let in_burst = buffer.last.is_some_and(|last| time.duration_since(last) < SMELT_PRINT_DELAY);
    buffer.burst = if in_burst { buffer.burst.saturating_add(1) } else { 1 };
    buffer.last = Some(time);
    let due = now || buffer.must_write(text);
    if due || buffer.burst <= SMELT_PRINT_BURST || !buffer.has_flusher() {
        buffer.write();
    } else if buffer.text.len() == text.len() {
        SMELT_PRINT_WAITING.notify_one();
    }
    //~ As in CPython, a failed write is an error of the `print` that had to
    //~ write, or else of the end of the program.
    let failure = if due { buffer.failure.take() } else { None };
    drop(buffer);
    if let Some(error) = failure { smelt_print_failed(&error); }
}

/// The flusher thread: text that no later print writes does not wait longer
/// than `SMELT_PRINT_DELAY`, whatever the program is doing.
fn smelt_flush_waiting_prints() {
    let mut buffer = smelt_print_buffer();
    loop {
        while buffer.text.is_empty() || buffer.failure.is_some() {
            buffer = SMELT_PRINT_WAITING.wait(buffer).unwrap_or_else(::std::sync::PoisonError::into_inner);
        }
        drop(buffer);
        ::std::thread::sleep(SMELT_PRINT_DELAY);
        buffer = smelt_print_buffer();
        buffer.write();
    }
}

/// Writes what Python has printed so far.
fn smelt_flush_print() { smelt_print_buffer().write(); }

/// Raises the `OSError` of a failed write. Uncaught, it ends the program with
/// `CPython`'s exit code for output that could not be written.
fn smelt_print_failed(error: &::std::io::Error) -> ! {
    let text = error.to_string();
    let reason = text.split(" (os error").next().unwrap_or_default();
    let message = format!("[Errno {}] {reason}", error.raw_os_error().unwrap_or_default());
    let classes: &'static [&'static str] = if error.kind() == ::std::io::ErrorKind::BrokenPipe { &["BrokenPipeError", "ConnectionError", "OSError", "Exception", "BaseException"] } else { &["OSError", "Exception", "BaseException"] };
// @smelt:if panic_route & py_exception
    if SMELT_PANIC_CATCH_DEPTH.with(::std::cell::Cell::get) > 0 { smelt_panic_throw(SmeltPyException::new(classes, vec![SmeltPyException::arg(&message)]).into_error()); }
// @smelt:end
// @smelt:if panic_route & !py_exception
//=     if SMELT_PANIC_CATCH_DEPTH.with(::std::cell::Cell::get) > 0 { smelt_panic_throw(message.into()); }
// @smelt:end
    let _ = ::std::io::Write::write_fmt(&mut ::std::io::stderr(), format_args!("{}: {message}\n", classes[0]));
    ::std::process::exit(120)
}

/// Lets printed text wait while `main` runs, and writes it when `main` ends
/// with an error or a panic, before that is reported.
struct SmeltPrintScope;

impl SmeltPrintScope {
    fn start() -> Self {
        let unbuffered = ::std::env::var_os("PYTHONUNBUFFERED").is_some_and(|value| !value.is_empty());
        let terminal = ::std::io::IsTerminal::is_terminal(&::std::io::stdout());
        smelt_print_buffer().mode = if unbuffered { SmeltPrintMode::Unbuffered } else if terminal { SmeltPrintMode::Lines } else { SmeltPrintMode::Bursts };
        let report = ::std::panic::take_hook();
        ::std::panic::set_hook(Box::new(move |panic| { smelt_flush_print(); report(panic); }));
        Self
    }
}

impl Drop for SmeltPrintScope { fn drop(&mut self) { smelt_flush_print(); } }

/// The end of a program that ran through: writes what is left, or reports that
/// it cannot.
fn smelt_end_print() {
    let mut buffer = smelt_print_buffer();
    buffer.write();
    let failure = buffer.failure.take();
    drop(buffer);
    if let Some(error) = failure { smelt_print_failed(&error); }
}

// @smelt:item-end
