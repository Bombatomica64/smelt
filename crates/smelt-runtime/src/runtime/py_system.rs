// Python's `os`, `os.path` and the variables of `sys`.
//
// A path is text here, as Python's `os` has it: `os.path.join` keeps the `./` and
// the double slashes that `pathlib` drops.

// @smelt:item SmeltPyOs when py_system
/// The functions of `os` and `os.path`.
#[allow(dead_code)]
struct SmeltPyOs;

thread_local! {
    static SMELT_PY_ARGV: SmeltList<String> = SmeltList::new(::std::env::args_os().map(|word| word.to_string_lossy().into_owned()).collect());
    //~ `CPython` reads the environment once, at its start: `os.environ` is this
    //~ dictionary, which a child process is given.
    static SMELT_PY_ENVIRON: SmeltRecord<String, String> = ::std::env::vars_os().map(|(name, value)| (name.to_string_lossy().into_owned(), value.to_string_lossy().into_owned())).collect();
}

#[allow(dead_code)]
impl SmeltPyOs {
    fn argv() -> SmeltList<String> { SMELT_PY_ARGV.with(Clone::clone) }
    fn platform() -> String { if cfg!(target_os = "macos") { "darwin" } else { ::std::env::consts::OS }.to_owned() }
    fn environ() -> SmeltRecord<String, String> { SMELT_PY_ENVIRON.with(Clone::clone) }
    fn getenv(key: &str) -> Option<String> { SMELT_PY_ENVIRON.with(|environ| environ.get(key)) }
    fn getenv_or(key: &str, default: &str) -> String { Self::getenv(key).unwrap_or_else(|| default.to_owned()) }

    fn text(path: impl AsRef<::std::path::Path>) -> String { path.as_ref().to_string_lossy().into_owned() }
    fn done<T>(result: ::std::io::Result<T>, path: impl AsRef<::std::path::Path>) -> Result<T, Box<dyn ::std::error::Error>> {
        result.map_err(|error| smelt_py_os_error(&error, Some(Self::text(path)), None))
    }

    fn getcwd() -> Result<String, Box<dyn ::std::error::Error>> { ::std::env::current_dir().map(Self::text).map_err(|error| smelt_py_os_error(&error, None, None)) }
    fn chdir(path: impl AsRef<::std::path::Path>) -> Result<(), Box<dyn ::std::error::Error>> { Self::done(::std::env::set_current_dir(&path), path) }
    fn list_here() -> Result<SmeltList<String>, Box<dyn ::std::error::Error>> { Self::listdir(".") }
    fn listdir(path: impl AsRef<::std::path::Path>) -> Result<SmeltList<String>, Box<dyn ::std::error::Error>> {
        let names = ::std::fs::read_dir(&path).and_then(|entries| entries.map(|entry| Ok(Self::text(entry?.file_name()))).collect::<::std::io::Result<Vec<_>>>());
        Self::done(names, path).map(SmeltList::new)
    }
    fn mkdir(path: impl AsRef<::std::path::Path>, mode: &SmeltPyInt) -> Result<(), Box<dyn ::std::error::Error>> {
        let mode = u32::try_from(mode.to_i64_saturating()).unwrap_or(0o777);
        Self::done(::std::os::unix::fs::DirBuilderExt::mode(&mut ::std::fs::DirBuilder::new(), mode).create(&path), path)
    }
    fn makedirs(name: impl AsRef<::std::path::Path>, mode: &SmeltPyInt, exist_ok: bool) -> Result<(), Box<dyn ::std::error::Error>> {
        let name = Self::text(name);
        let (mut head, mut tail) = Self::split(&name);
        if tail.is_empty() { (head, tail) = Self::split(&head); }
        if !head.is_empty() && !tail.is_empty() && !Self::exists(&head) {
            //~ Another process may have made it in the meantime.
            if let Err(error) = Self::makedirs(&head, &0o777_i64.into(), exist_ok) && !Self::exists(&head) { return Err(error); }
            if tail == "." { return Ok(()); }
        }
        match Self::mkdir(&name, mode) { Err(_) if exist_ok && Self::isdir(&name) => Ok(()), result => result }
    }
    fn chmod(path: impl AsRef<::std::path::Path>, mode: &SmeltPyInt) -> Result<(), Box<dyn ::std::error::Error>> {
        let mode = ::std::os::unix::fs::PermissionsExt::from_mode(u32::try_from(mode.to_i64_saturating()).unwrap_or(0));
        Self::done(::std::fs::set_permissions(&path, mode), path)
    }
    fn remove(path: impl AsRef<::std::path::Path>) -> Result<(), Box<dyn ::std::error::Error>> { Self::done(::std::fs::remove_file(&path), path) }
    fn rmdir(path: impl AsRef<::std::path::Path>) -> Result<(), Box<dyn ::std::error::Error>> { Self::done(::std::fs::remove_dir(&path), path) }
    fn rename(src: impl AsRef<::std::path::Path>, dst: impl AsRef<::std::path::Path>) -> Result<(), Box<dyn ::std::error::Error>> {
        ::std::fs::rename(&src, &dst).map_err(|error| smelt_py_os_error(&error, Some(Self::text(src)), Some(Self::text(dst))))
    }
    fn symlink(src: impl AsRef<::std::path::Path>, dst: impl AsRef<::std::path::Path>) -> Result<(), Box<dyn ::std::error::Error>> {
        ::std::os::unix::fs::symlink(&src, &dst).map_err(|error| smelt_py_os_error(&error, Some(Self::text(src)), Some(Self::text(dst))))
    }
    fn readlink(path: impl AsRef<::std::path::Path>) -> Result<String, Box<dyn ::std::error::Error>> { Self::done(::std::fs::read_link(&path), path).map(Self::text) }
    fn fspath(path: impl AsRef<::std::path::Path>) -> String { Self::text(path) }

    fn getsize(path: impl AsRef<::std::path::Path>) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> { Self::done(::std::fs::metadata(&path), path).map(|found| found.len().into()) }
    fn exists(path: impl AsRef<::std::path::Path>) -> bool { path.as_ref().exists() }
    fn lexists(path: impl AsRef<::std::path::Path>) -> bool { path.as_ref().symlink_metadata().is_ok() }
    fn isfile(path: impl AsRef<::std::path::Path>) -> bool { path.as_ref().is_file() }
    fn isdir(path: impl AsRef<::std::path::Path>) -> bool { path.as_ref().is_dir() }
    fn islink(path: impl AsRef<::std::path::Path>) -> bool { path.as_ref().is_symlink() }
    fn isabs(path: impl AsRef<::std::path::Path>) -> bool { path.as_ref().is_absolute() }

    fn join(first: impl AsRef<::std::path::Path>, others: &[&dyn AsRef<::std::path::Path>]) -> String {
        let mut path = Self::text(first);
        for other in others {
            let other = Self::text(other);
            if other.starts_with('/') || path.is_empty() { path = other; continue; }
            if !path.ends_with('/') { path.push('/'); }
            path.push_str(&other);
        }
        path
    }
    fn join_list<P: AsRef<::std::path::Path> + Clone>(first: impl AsRef<::std::path::Path>, others: &SmeltList<P>) -> String {
        others.to_vec().iter().fold(Self::text(first), |path, other| Self::join(path, &[other]))
    }
    fn split(path: impl AsRef<::std::path::Path>) -> (String, String) {
        let path = Self::text(path);
        let (head, tail) = path.split_at(path.rfind('/').map_or(0, |slash| slash + 1));
        //~ `/` and `//` keep their slashes.
        let short = head.trim_end_matches('/');
        ((if short.is_empty() { head } else { short }).to_owned(), tail.to_owned())
    }
    fn dirname(path: impl AsRef<::std::path::Path>) -> String { Self::split(path).0 }
    fn basename(path: impl AsRef<::std::path::Path>) -> String { Self::split(path).1 }
    fn splitext(path: impl AsRef<::std::path::Path>) -> (String, String) {
        let path = Self::text(path);
        let name = path.rfind('/').map_or(0, |slash| slash + 1);
        //~ The dots a name begins with are no suffix.
        let dot = path.rfind('.').filter(|&dot| path.get(name..dot).is_some_and(|stem| stem.contains(|letter| letter != '.')));
        let (stem, suffix) = path.split_at(dot.unwrap_or(path.len()));
        (stem.to_owned(), suffix.to_owned())
    }
    fn normpath(path: impl AsRef<::std::path::Path>) -> String {
        let path = Self::text(path);
        let root = if path.starts_with("//") && !path.starts_with("///") { "//" } else if path.starts_with('/') { "/" } else { "" };
        let mut parts: Vec<&str> = Vec::new();
        for part in path.split('/').filter(|part| !matches!(*part, "" | ".")) {
            if part != ".." || (root.is_empty() && parts.last().is_none_or(|last| *last == "..")) { parts.push(part); } else { parts.pop(); }
        }
        let normal = format!("{root}{}", parts.join("/"));
        if normal.is_empty() { ".".to_owned() } else { normal }
    }
    fn abspath(path: impl AsRef<::std::path::Path>) -> Result<String, Box<dyn ::std::error::Error>> {
        if Self::isabs(&path) { return Ok(Self::normpath(path)); }
        Ok(Self::normpath(Self::join(Self::getcwd()?, &[&path.as_ref()])))
    }
    fn relpath(path: impl AsRef<::std::path::Path>) -> Result<String, Box<dyn ::std::error::Error>> { Self::relpath_from(path, ".") }
    fn relpath_from(path: impl AsRef<::std::path::Path>, start: impl AsRef<::std::path::Path>) -> Result<String, Box<dyn ::std::error::Error>> {
        if path.as_ref().as_os_str().is_empty() { return Err(smelt_py_value_error("no path specified")); }
        let (path, start) = (Self::abspath(path)?, Self::abspath(start)?);
        let parts = |path: &str| path.split('/').filter(|part| !part.is_empty()).map(str::to_owned).collect::<Vec<_>>();
        let (path, start) = (parts(&path), parts(&start));
        let shared = path.iter().zip(&start).take_while(|(one, two)| one == two).count();
        let up = start.iter().skip(shared).map(|_| "..");
        let found = up.chain(path.iter().skip(shared).map(String::as_str)).collect::<Vec<_>>().join("/");
        Ok(if found.is_empty() { ".".to_owned() } else { found })
    }
}
// @smelt:item-end

// @smelt:item SmeltPyExpandUser when py_expand_user
/// Replace only the leading account component, preserving the rest verbatim.
struct SmeltPyExpandUser;

impl SmeltPyExpandUser {
    fn expand(path: impl AsRef<::std::path::Path>) -> String {
        use ::nix::unistd::{Uid, User};
        let text = SmeltPyOs::text(path);
        let Some(after) = text.strip_prefix('~') else { return text; };
        let (account, suffix) = after.split_at(after.find('/').unwrap_or(after.len()));
        let directory = if account.is_empty() {
            SmeltPyOs::getenv("HOME").or_else(|| User::from_uid(Uid::current()).ok().flatten().map(|user| SmeltPyOs::text(user.dir)))
        } else {
            User::from_name(account).ok().flatten().map(|user| SmeltPyOs::text(user.dir))
        };
        let Some(home) = directory else { return text; };
        let expanded = format!("{}{suffix}", home.trim_end_matches('/'));
        if expanded.is_empty() { "/".to_owned() } else { expanded }
    }
}
// @smelt:item-end

// @smelt:item smelt_py_exit when py_exit
/// The argument of a `SystemExit`.
#[allow(dead_code)]
enum SmeltPyExitStatus {
    /// `None`, or no argument.
    Success,
    Flag(bool),
    Number(SmeltPyInt),
    /// Any other value, as `str` shows it.
    Text(String),
}

/// Runs the program, which ends by the status of a `SystemExit` nothing caught.
#[allow(dead_code)]
fn smelt_py_exit(program: impl FnOnce() -> Result<(), Box<dyn ::std::error::Error>>) -> ::std::process::ExitCode {
    // @smelt:if panic_route
    //~ A function in a slot that cannot answer an error raises by a panic.
    smelt_panic_catch_enter();
    let caught = ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(program));
    smelt_panic_catch_leave();
    let ended = match caught {
        Ok(ended) => ended,
        Err(panic) if panic.is::<SmeltPanic>() => Err(SmeltPyException::from_panic(&*panic).into_error()),
        Err(panic) => ::std::panic::resume_unwind(panic),
    };
    // @smelt:else
    //= let ended = program();
    // @smelt:end
    ended.map_or_else(|error| smelt_py_exit_status(&*error).into(), |()| ::std::process::ExitCode::SUCCESS)
}

/// The status `error` ends the program with. What says no status goes to
/// standard error.
#[allow(dead_code)]
fn smelt_py_exit_status(error: &(dyn ::std::error::Error + 'static)) -> u8 {
    let exception = SmeltPyException::from_error(error);
    if !exception.caught_by(&["SystemExit"], false) {
        eprintln!("Error: {error:?}");
        return 1;
    }
    match exception.exit_status() {
        SmeltPyExitStatus::Success => 0,
        SmeltPyExitStatus::Flag(flag) => u8::from(flag),
        //~ The system keeps the lowest byte; a number C's `long` cannot hold
        //~ becomes -1.
        SmeltPyExitStatus::Number(number) => number.as_small().unwrap_or(-1).to_le_bytes()[0],
        SmeltPyExitStatus::Text(text) => { eprintln!("{text}"); 1 }
    }
}
// @smelt:item-end
