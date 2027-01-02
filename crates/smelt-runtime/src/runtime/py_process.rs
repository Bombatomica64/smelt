// Python's `subprocess`: a child process, run to its end by `std::process`.

// @smelt:item SmeltPyProcess when py_process
/// The functions of `subprocess`.
#[allow(dead_code)]
struct SmeltPyProcess;

/// A text that a parameter may be given: one, or `None`.
#[allow(dead_code)]
trait SmeltPyMaybeText { fn maybe_text(&self) -> Option<&str>; }
impl SmeltPyMaybeText for str { fn maybe_text(&self) -> Option<&str> { Some(self) } }
impl SmeltPyMaybeText for String { fn maybe_text(&self) -> Option<&str> { Some(self) } }
impl SmeltPyMaybeText for Option<String> { fn maybe_text(&self) -> Option<&str> { self.as_deref() } }

/// One word of a command: a text or a path.
#[allow(dead_code)]
trait SmeltPyWord { fn word(&self) -> Result<::std::ffi::OsString, Box<dyn ::std::error::Error>>; }
impl SmeltPyWord for String { fn word(&self) -> Result<::std::ffi::OsString, Box<dyn ::std::error::Error>> { Ok(self.into()) } }
// @smelt:if py_path
impl SmeltPyWord for SmeltPyPath { fn word(&self) -> Result<::std::ffi::OsString, Box<dyn ::std::error::Error>> { Ok(self.0.as_os_str().to_owned()) } }
// @smelt:end
//~ A command that mixes the two.
impl SmeltPyWord for SmeltPyValue {
    fn word(&self) -> Result<::std::ffi::OsString, Box<dyn ::std::error::Error>> {
        if let Self::Str(text) = self { return Ok(text.into()); }
        // @smelt:if py_path
        if let Some(path) = SmeltPyPath::from_py_value(self) { return path.word(); }
        // @smelt:end
        Err(smelt_py_error(&["TypeError", "Exception", "BaseException"], &format!("expected str, bytes or os.PathLike object, not {}", self.type_name())))
    }
}

/// A command: a program with its arguments, or one text.
#[allow(dead_code)]
trait SmeltPyCommandLine {
    fn words(&self) -> Result<Vec<::std::ffi::OsString>, Box<dyn ::std::error::Error>>;
    //~ The command as the program gave it, for `args` and the exceptions' `cmd`.
    fn given(&self) -> SmeltPyValue;
}
impl<T: SmeltPyWord + SmeltPyTyped> SmeltPyCommandLine for SmeltList<T> {
    fn words(&self) -> Result<Vec<::std::ffi::OsString>, Box<dyn ::std::error::Error>> { self.to_vec().iter().map(SmeltPyWord::word).collect() }
    fn given(&self) -> SmeltPyValue { self.clone().into_py_value() }
}
impl SmeltPyCommandLine for str {
    fn words(&self) -> Result<Vec<::std::ffi::OsString>, Box<dyn ::std::error::Error>> { Ok(vec![self.into()]) }
    fn given(&self) -> SmeltPyValue { SmeltPyValue::Str(self.to_owned()) }
}
impl SmeltPyCommandLine for String {
    fn words(&self) -> Result<Vec<::std::ffi::OsString>, Box<dyn ::std::error::Error>> { self.as_str().words() }
    fn given(&self) -> SmeltPyValue { self.as_str().given() }
}

/// What one of the child's standard streams is connected to.
#[allow(dead_code)]
enum SmeltPyStreamEnd {
    /// The program's own.
    Inherited,
    /// `PIPE`.
    Piped,
    /// `STDOUT`: where its output goes.
    Joined,
    /// `DEVNULL`, or a file.
    Open(::std::process::Stdio),
}

/// The `stdin`, `stdout` or `stderr` of a call.
#[allow(dead_code)]
trait SmeltPyStream { fn end(&self) -> Result<SmeltPyStreamEnd, Box<dyn ::std::error::Error>>; }
//~ A call that names none passes `false`.
impl SmeltPyStream for bool { fn end(&self) -> Result<SmeltPyStreamEnd, Box<dyn ::std::error::Error>> { Ok(SmeltPyStreamEnd::Inherited) } }
impl<T: SmeltPyStream> SmeltPyStream for &T { fn end(&self) -> Result<SmeltPyStreamEnd, Box<dyn ::std::error::Error>> { (**self).end() } }
impl<T: SmeltPyStream> SmeltPyStream for Option<T> { fn end(&self) -> Result<SmeltPyStreamEnd, Box<dyn ::std::error::Error>> { self.as_ref().map_or(Ok(SmeltPyStreamEnd::Inherited), SmeltPyStream::end) } }
impl SmeltPyStream for SmeltPyInt {
    fn end(&self) -> Result<SmeltPyStreamEnd, Box<dyn ::std::error::Error>> {
        match self.to_i64_saturating() {
            -1 => Ok(SmeltPyStreamEnd::Piped),
            -2 => Ok(SmeltPyStreamEnd::Joined),
            -3 => Ok(SmeltPyStreamEnd::Open(::std::process::Stdio::null())),
            number => Err(smelt_py_value_error(&format!("a child process cannot be given the file number {number}"))),
        }
    }
}
// @smelt:if py_file
//~ What waits in the file's own buffer stays there, as `CPython` leaves it.
impl SmeltPyStream for SmeltPyTextFile { fn end(&self) -> Result<SmeltPyStreamEnd, Box<dyn ::std::error::Error>> { self.with(|open, _| open.file.end()) } }
impl SmeltPyStream for SmeltPyFile { fn end(&self) -> Result<SmeltPyStreamEnd, Box<dyn ::std::error::Error>> { self.file.try_clone().map(|file| SmeltPyStreamEnd::Open(file.into())).map_err(|error| smelt_py_os_error(&error, None, None)) } }
// @smelt:if py_bytes
impl SmeltPyStream for SmeltPyBinaryFile { fn end(&self) -> Result<SmeltPyStreamEnd, Box<dyn ::std::error::Error>> { self.with(|file, _| file.end()) } }
// @smelt:end
// @smelt:end

/// How long a call may wait: seconds, as the program wrote them.
#[allow(dead_code)]
trait SmeltPySeconds { fn seconds(&self) -> Option<(f64, SmeltPyValue)>; }
//~ A call that names none passes `false`.
impl SmeltPySeconds for bool { fn seconds(&self) -> Option<(f64, SmeltPyValue)> { None } }
impl SmeltPySeconds for f64 { fn seconds(&self) -> Option<(f64, SmeltPyValue)> { Some((*self, SmeltPyValue::Float(*self))) } }
impl SmeltPySeconds for SmeltPyInt { fn seconds(&self) -> Option<(f64, SmeltPyValue)> { Some((self.to_f64_lossy(), SmeltPyValue::Int(self.clone()))) } }
impl<T: SmeltPySeconds> SmeltPySeconds for &T { fn seconds(&self) -> Option<(f64, SmeltPyValue)> { (**self).seconds() } }
impl<T: SmeltPySeconds> SmeltPySeconds for Option<T> { fn seconds(&self) -> Option<(f64, SmeltPyValue)> { self.as_ref()?.seconds() } }

/// What a call to `subprocess` says besides the command and the streams' type.
#[allow(dead_code)]
struct SmeltPyProcessSetup {
    streams: [SmeltPyStreamEnd; 3],
    is_shell: bool,
    folder: Option<String>,
    environment: Option<SmeltRecord<String, String>>,
    limit: Option<(f64, SmeltPyValue)>,
    must_succeed: bool,
}

/// What a child process ended with.
#[allow(dead_code)]
struct SmeltPyProcessEnd { status: i32, output: Option<Vec<u8>>, errors: Option<Vec<u8>> }

/// What the exceptions of `subprocess` tell besides their arguments.
#[allow(dead_code)]
struct SmeltPyProcessError { command: SmeltPyValue, status: Option<i32>, limit: Option<(f64, SmeltPyValue)>, output: SmeltPyValue, errors: SmeltPyValue }

#[allow(dead_code)]
impl SmeltPyProcessError {
    //~ `str(e)`.
    fn text(&self) -> String {
        let command = self.command.to_string();
        if let Some((_, seconds)) = &self.limit { return format!("Command '{command}' timed out after {seconds} seconds"); }
        let status = self.status.unwrap_or(0);
        if status >= 0 { return format!("Command '{command}' returned non-zero exit status {status}."); }
        let signal = -status;
        match SmeltPyProcess::SIGNALS.iter().find(|(number, _)| *number == signal) {
            Some((_, name)) => format!("Command '{command}' died with <Signals.{name}: {signal}>."),
            None => format!("Command '{command}' died with unknown signal {signal}."),
        }
    }

    fn raised(self) -> Box<dyn ::std::error::Error> {
        let (classes, args): (&'static [&'static str], _) = match (&self.limit, self.status) {
            (Some((_, seconds)), _) => (&["TimeoutExpired", "SubprocessError", "Exception", "BaseException"], vec![SmeltPyException::typed_arg(&self.command), SmeltPyException::typed_arg(seconds)]),
            (None, status) => (&["CalledProcessError", "SubprocessError", "Exception", "BaseException"], vec![SmeltPyException::typed_arg(&SmeltPyInt::from(i64::from(status.unwrap_or(0)))), SmeltPyException::typed_arg(&self.command)]),
        };
        SmeltPyException { process: Some(::std::rc::Rc::new(self)), ..SmeltPyException::new(classes, args) }.into_error()
    }
}

#[allow(dead_code)]
impl SmeltPyException {
    fn process(&self, name: &str) -> Result<&SmeltPyProcessError, Box<dyn ::std::error::Error>> {
        self.process.as_deref().ok_or_else(|| smelt_py_error(&["AttributeError", "Exception", "BaseException"], &format!("'{}' object has no attribute '{name}'", smelt_py_exception_name(self.classes))))
    }
    fn process_status(&self) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> {
        self.process("returncode").and_then(|found| found.status.map(|status| i64::from(status).into()).ok_or_else(|| smelt_py_error(&["AttributeError", "Exception", "BaseException"], "'TimeoutExpired' object has no attribute 'returncode'")))
    }
    fn process_limit(&self) -> Result<f64, Box<dyn ::std::error::Error>> {
        self.process("timeout").and_then(|found| found.limit.as_ref().map(|(seconds, _)| *seconds).ok_or_else(|| smelt_py_error(&["AttributeError", "Exception", "BaseException"], "'CalledProcessError' object has no attribute 'timeout'")))
    }
    fn process_command(&self) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> { self.process("cmd").map(|found| found.command.clone()) }
    fn process_output(&self) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> { self.process("output").map(|found| found.output.clone()) }
    fn process_errors(&self) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> { self.process("stderr").map(|found| found.errors.clone()) }
}

/// A pipe to a child, read or written by a thread of its own: the child may
/// fill one while it waits for the other.
#[allow(dead_code)]
struct SmeltPyPump { bytes: ::std::sync::Arc<::std::sync::Mutex<Vec<u8>>>, ended: ::std::sync::mpsc::Receiver<()> }

#[allow(dead_code)]
impl SmeltPyPump {
    fn reading(mut pipe: impl ::std::io::Read + Send + 'static) -> Self {
        let bytes = ::std::sync::Arc::new(::std::sync::Mutex::new(Vec::new()));
        let (end, ended) = ::std::sync::mpsc::channel();
        let filled = ::std::sync::Arc::clone(&bytes);
        ::std::thread::spawn(move || {
            let mut chunk = [0_u8; 16_384];
            loop {
                match pipe.read(&mut chunk) {
                    Ok(count) if count > 0 => if let (Ok(mut filled), Some(read)) = (filled.lock(), chunk.get(..count)) { filled.extend_from_slice(read); },
                    Err(error) if error.kind() == ::std::io::ErrorKind::Interrupted => {}
                    _ => break,
                }
            }
            let _ = end.send(());
        });
        Self { bytes, ended }
    }
    //~ False when `until` comes before the pipe's end.
    fn ends_before(&self, until: Option<::std::time::Instant>) -> bool {
        match until {
            None => { let _ = self.ended.recv(); true }
            Some(until) => !matches!(self.ended.recv_timeout(until.saturating_duration_since(::std::time::Instant::now())), Err(::std::sync::mpsc::RecvTimeoutError::Timeout)),
        }
    }
    fn taken(&self) -> Vec<u8> { self.bytes.lock().map(|mut bytes| ::std::mem::take(&mut *bytes)).unwrap_or_default() }
}

#[allow(dead_code)]
impl SmeltPyProcess {
    const SIGNALS: [(i32, &'static str); 15] = [(1, "SIGHUP"), (2, "SIGINT"), (3, "SIGQUIT"), (4, "SIGILL"), (5, "SIGTRAP"), (6, "SIGABRT"), (8, "SIGFPE"), (9, "SIGKILL"), (11, "SIGSEGV"), (13, "SIGPIPE"), (14, "SIGALRM"), (15, "SIGTERM"), (24, "SIGXCPU"), (25, "SIGXFSZ"), (31, "SIGSYS")];

    #[allow(clippy::too_many_arguments)]
    fn setup(stdin: impl SmeltPyStream, stdout: impl SmeltPyStream, stderr: impl SmeltPyStream, shell: bool, folder: &Option<String>, environment: &Option<SmeltRecord<String, String>>, limit: impl SmeltPySeconds, check: bool) -> Result<SmeltPyProcessSetup, Box<dyn ::std::error::Error>> {
        Ok(SmeltPyProcessSetup { streams: [stdin.end()?, stdout.end()?, stderr.end()?], is_shell: shell, folder: folder.clone(), environment: environment.clone(), limit: limit.seconds(), must_succeed: check })
    }

    //~ Starts the command, feeds it `input`, and waits for its end.
    fn ended(line: &(impl SmeltPyCommandLine + ?Sized), setup: SmeltPyProcessSetup, input: Option<Vec<u8>>) -> Result<SmeltPyProcessEnd, Box<dyn ::std::error::Error>> {
        use ::std::process::Stdio;
        let mut words = line.words()?;
        if setup.is_shell { words.splice(0..0, ["/bin/sh".into(), "-c".into()]); }
        let mut words = words.into_iter();
        let Some(program) = words.next() else { return Err(smelt_py_error(&["IndexError", "LookupError", "Exception", "BaseException"], "list index out of range")); };
        let mut command = ::std::process::Command::new(&program);
        //~ The child has the program's `os.environ`, with what it changed there.
        command.args(words).env_clear().envs(setup.environment.unwrap_or_else(SmeltPyOs::environ).iter());
        if let Some(folder) = &setup.folder { command.current_dir(folder); }
        let [stdin, stdout, stderr] = setup.streams;
        let is_joined = matches!(stderr, SmeltPyStreamEnd::Joined);
        match stdin {
            _ if input.is_some() => { command.stdin(Stdio::piped()); }
            SmeltPyStreamEnd::Piped => { command.stdin(Stdio::piped()); }
            SmeltPyStreamEnd::Open(file) => { command.stdin(file); }
            _ => {}
        }
        let failed = |error: &::std::io::Error| {
            let is_folder_missing = setup.folder.as_ref().is_some_and(|folder| !::std::path::Path::new(folder).is_dir());
            let file = setup.folder.clone().filter(|_| is_folder_missing).unwrap_or_else(|| program.to_string_lossy().into_owned());
            smelt_py_os_error(error, Some(file), None)
        };
        //~ Two streams into one pipe share its writing end.
        let mut joined = None;
        match stdout {
            SmeltPyStreamEnd::Piped if is_joined => {
                let (reader, writer) = ::std::io::pipe().map_err(|error| failed(&error))?;
                command.stderr(writer.try_clone().map_err(|error| failed(&error))?).stdout(writer);
                joined = Some(reader);
            }
            SmeltPyStreamEnd::Piped => { command.stdout(Stdio::piped()); }
            SmeltPyStreamEnd::Open(file) => { command.stdout(file); }
            _ => {}
        }
        match stderr {
            SmeltPyStreamEnd::Piped => { command.stderr(Stdio::piped()); }
            SmeltPyStreamEnd::Open(file) => { command.stderr(file); }
            SmeltPyStreamEnd::Joined if joined.is_none() => { command.stderr(::std::io::stdout()); }
            _ => {}
        }
        let started = command.spawn();
        //~ The command holds the writing ends, which must close for a reader to end.
        drop(command);
        let mut child = started.map_err(|error| failed(&error))?;
        let until = setup.limit.as_ref().map(|(seconds, _)| ::std::time::Instant::now() + ::std::time::Duration::try_from_secs_f64(*seconds).unwrap_or_default());
        if let Some(mut pipe) = child.stdin.take() && let Some(input) = input {
            //~ A child that reads no more is no failure.
            ::std::thread::spawn(move || { let _ = ::std::io::Write::write_all(&mut pipe, &input); });
        }
        let output = joined.map(SmeltPyPump::reading).or_else(|| child.stdout.take().map(SmeltPyPump::reading));
        let errors = child.stderr.take().map(SmeltPyPump::reading);
        let is_read = [&output, &errors].into_iter().flatten().all(|pump| pump.ends_before(until));
        let status = if is_read { Self::waited(&mut child, until).map_err(|error| failed(&error))? } else { None };
        let taken = |pump: Option<SmeltPyPump>| pump.map(|pump| pump.taken());
        let Some(status) = status else {
            let _ = child.kill();
            let _ = child.wait();
            //~ What it had written so far, as bytes even where the call asks for text.
            let partial = |pump| taken(pump).filter(|bytes: &Vec<u8>| !bytes.is_empty()).map_or(SmeltPyValue::None, |bytes| SmeltPyBytes::new(&bytes).into_py_value());
            return Err(SmeltPyProcessError { command: line.given(), status: None, limit: setup.limit, output: partial(output), errors: partial(errors) }.raised());
        };
        let signal = ::std::os::unix::process::ExitStatusExt::signal(&status);
        Ok(SmeltPyProcessEnd { status: status.code().or_else(|| signal.map(|signal| -signal)).unwrap_or(0), output: taken(output), errors: taken(errors) })
    }

    //~ How the child ended, or `None` when `until` comes first.
    fn waited(child: &mut ::std::process::Child, until: Option<::std::time::Instant>) -> ::std::io::Result<Option<::std::process::ExitStatus>> {
        let Some(until) = until else { return child.wait().map(Some) };
        let mut pause = ::std::time::Duration::from_micros(500);
        loop {
            if let Some(status) = child.try_wait()? { return Ok(Some(status)); }
            let left = until.saturating_duration_since(::std::time::Instant::now());
            if left.is_zero() { return Ok(None); }
            pause = (pause * 2).min(left).min(::std::time::Duration::from_millis(50));
            ::std::thread::sleep(pause);
        }
    }

    fn completed<T: SmeltPyTyped + Clone>(line: &(impl SmeltPyCommandLine + ?Sized), setup: SmeltPyProcessSetup, input: Option<Vec<u8>>, read: impl Fn(Vec<u8>) -> Result<T, Box<dyn ::std::error::Error>>) -> Result<SmeltPyCompleted<T>, Box<dyn ::std::error::Error>> {
        let must_succeed = setup.must_succeed;
        let end = Self::ended(line, setup, input)?;
        let done = SmeltPyCompleted(::std::rc::Rc::new(SmeltPyCompletedState { command: line.given(), status: end.status, output: end.output.map(&read).transpose()?, errors: end.errors.map(&read).transpose()? }));
        if must_succeed { done.check()?; }
        Ok(done)
    }

    //~ A call that captures the output names no other place for it.
    fn captured(setup: SmeltPyProcessSetup, is_captured: bool) -> Result<SmeltPyProcessSetup, Box<dyn ::std::error::Error>> {
        if !is_captured { return Ok(setup); }
        let [stdin, SmeltPyStreamEnd::Inherited, SmeltPyStreamEnd::Inherited] = setup.streams else { return Err(smelt_py_value_error("stdout and stderr arguments may not be used with capture_output.")); };
        Ok(SmeltPyProcessSetup { streams: [stdin, SmeltPyStreamEnd::Piped, SmeltPyStreamEnd::Piped], ..setup })
    }
    fn fed<T>(setup: &SmeltPyProcessSetup, input: &Option<T>) -> Result<(), Box<dyn ::std::error::Error>> {
        if input.is_some() && !matches!(setup.streams, [SmeltPyStreamEnd::Inherited, ..]) { Err(smelt_py_value_error("stdin and input arguments may not both be used.")) } else { Ok(()) }
    }

    #[allow(clippy::too_many_arguments)]
    fn run_text(line: &(impl SmeltPyCommandLine + ?Sized), stdin: impl SmeltPyStream, stdout: impl SmeltPyStream, stderr: impl SmeltPyStream, capture_output: bool, shell: bool, cwd: &Option<String>, timeout: impl SmeltPySeconds, check: bool, env: &Option<SmeltRecord<String, String>>, input: &Option<String>, encoding: &(impl SmeltPyMaybeText + ?Sized), errors: &(impl SmeltPyMaybeText + ?Sized)) -> Result<SmeltPyCompleted<String>, Box<dyn ::std::error::Error>> {
        let setup = Self::captured(Self::setup(stdin, stdout, stderr, shell, cwd, env, timeout, check)?, capture_output)?;
        Self::fed(&setup, input)?;
        let encoding = SmeltPyEncoding::named(encoding.maybe_text().unwrap_or("utf-8"))?;
        let on_error = errors.maybe_text().unwrap_or("strict");
        let input = input.as_ref().map(|text| encoding.encode(text, SmeltPyOnError::named(on_error)?)).transpose()?;
        //~ The pipes read lines as a text file does.
        Self::completed(line, setup, input, |bytes| Ok(encoding.decode(&bytes, SmeltPyOnError::named(on_error)?)?.replace("\r\n", "\n").replace('\r', "\n")))
    }
    #[allow(clippy::too_many_arguments)]
    fn run_bytes(line: &(impl SmeltPyCommandLine + ?Sized), stdin: impl SmeltPyStream, stdout: impl SmeltPyStream, stderr: impl SmeltPyStream, capture_output: bool, shell: bool, cwd: &Option<String>, timeout: impl SmeltPySeconds, check: bool, env: &Option<SmeltRecord<String, String>>, input: &Option<SmeltPyBytes>) -> Result<SmeltPyCompleted<SmeltPyBytes>, Box<dyn ::std::error::Error>> {
        let setup = Self::captured(Self::setup(stdin, stdout, stderr, shell, cwd, env, timeout, check)?, capture_output)?;
        Self::fed(&setup, input)?;
        Self::completed(line, setup, input.as_ref().map(|bytes| bytes.0.to_vec()), |bytes| Ok(SmeltPyBytes::new(&bytes)))
    }

    #[allow(clippy::too_many_arguments)]
    fn output_text(line: &(impl SmeltPyCommandLine + ?Sized), stdin: impl SmeltPyStream, stderr: impl SmeltPyStream, shell: bool, cwd: &Option<String>, timeout: impl SmeltPySeconds, env: &Option<SmeltRecord<String, String>>, input: &Option<String>, encoding: &(impl SmeltPyMaybeText + ?Sized), errors: &(impl SmeltPyMaybeText + ?Sized)) -> Result<String, Box<dyn ::std::error::Error>> {
        Self::run_text(line, stdin, SmeltPyInt::from(-1_i64), stderr, false, shell, cwd, timeout, true, env, input, encoding, errors)?.output()
    }
    #[allow(clippy::too_many_arguments)]
    fn output_bytes(line: &(impl SmeltPyCommandLine + ?Sized), stdin: impl SmeltPyStream, stderr: impl SmeltPyStream, shell: bool, cwd: &Option<String>, timeout: impl SmeltPySeconds, env: &Option<SmeltRecord<String, String>>, input: &Option<SmeltPyBytes>) -> Result<SmeltPyBytes, Box<dyn ::std::error::Error>> {
        Self::run_bytes(line, stdin, SmeltPyInt::from(-1_i64), stderr, false, shell, cwd, timeout, true, env, input)?.output()
    }

    #[allow(clippy::too_many_arguments)]
    fn call(line: &(impl SmeltPyCommandLine + ?Sized), stdin: impl SmeltPyStream, stdout: impl SmeltPyStream, stderr: impl SmeltPyStream, shell: bool, cwd: &Option<String>, timeout: impl SmeltPySeconds, env: &Option<SmeltRecord<String, String>>) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> {
        Ok(Self::ended(line, Self::setup(stdin, stdout, stderr, shell, cwd, env, timeout, false)?, None)?.status.into())
    }
    #[allow(clippy::too_many_arguments)]
    fn check_call(line: &(impl SmeltPyCommandLine + ?Sized), stdin: impl SmeltPyStream, stdout: impl SmeltPyStream, stderr: impl SmeltPyStream, shell: bool, cwd: &Option<String>, timeout: impl SmeltPySeconds, env: &Option<SmeltRecord<String, String>>) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> {
        let setup = Self::setup(stdin, stdout, stderr, shell, cwd, env, timeout, true)?;
        Self::completed(line, setup, None, |bytes| Ok(SmeltPyBytes::new(&bytes))).map(|done| i64::from(done.0.status).into())
    }
}

/// A `subprocess.CompletedProcess`, whose streams are texts or `bytes`.
#[derive(Clone)]
#[allow(dead_code)]
struct SmeltPyCompleted<T>(::std::rc::Rc<SmeltPyCompletedState<T>>);

/// What the names bound to one finished process share.
#[allow(dead_code)]
struct SmeltPyCompletedState<T> { command: SmeltPyValue, status: i32, output: Option<T>, errors: Option<T> }

#[allow(dead_code)]
impl<T: SmeltPyTyped + Clone> SmeltPyCompleted<T> {
    fn args(&self) -> SmeltPyValue { self.0.command.clone() }
    fn status(&self) -> SmeltPyInt { i64::from(self.0.status).into() }
    //~ `None` for a stream the call did not capture, which the type of the
    //~ attribute leaves out: a reader of one takes it for a text.
    fn stream(stream: &Option<T>, name: &str) -> Result<T, Box<dyn ::std::error::Error>> {
        stream.clone().ok_or_else(|| smelt_py_error(&["TypeError", "Exception", "BaseException"], &format!("the call did not capture `{name}`, which is None")))
    }
    fn output(&self) -> Result<T, Box<dyn ::std::error::Error>> { Self::stream(&self.0.output, "stdout") }
    fn errors(&self) -> Result<T, Box<dyn ::std::error::Error>> { Self::stream(&self.0.errors, "stderr") }
    fn check(&self) -> Result<(), Box<dyn ::std::error::Error>> {
        if self.0.status == 0 { return Ok(()); }
        let held = |stream: &Option<T>| stream.clone().map_or(SmeltPyValue::None, SmeltPyTyped::into_py_value);
        Err(SmeltPyProcessError { command: self.args(), status: Some(self.0.status), limit: None, output: held(&self.0.output), errors: held(&self.0.errors) }.raised())
    }
}
impl<T: SmeltPyRepr> SmeltPyRepr for SmeltPyCompleted<T> {
    fn py_repr(&self) -> String {
        let shown = |name: &str, stream: &Option<T>| stream.as_ref().map_or_else(String::new, |stream| format!(", {name}={}", stream.py_repr()));
        format!("CompletedProcess(args={}, returncode={}{}{})", self.0.command.py_repr(), self.0.status, shown("stdout", &self.0.output), shown("stderr", &self.0.errors))
    }
}
impl<T: SmeltPyRepr> ::std::fmt::Display for SmeltPyCompleted<T> { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.write_str(&self.py_repr()) } }
impl<T: SmeltPyRepr> ::std::fmt::Debug for SmeltPyCompleted<T> { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.write_str(&self.py_repr()) } }
impl<T> PartialEq for SmeltPyCompleted<T> { fn eq(&self, other: &Self) -> bool { ::std::rc::Rc::ptr_eq(&self.0, &other.0) } }
// @smelt:item-end
