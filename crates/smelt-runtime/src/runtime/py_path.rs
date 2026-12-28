// @smelt:item smelt_py_path when py_path
/// `pathlib` conventions that differ from `std::path`.
#[allow(dead_code, clippy::wildcard_imports)]
mod smelt_py_path {
    use super::*;
    use ::std::path::{Component, Path, PathBuf};

    type Result<T> = ::std::result::Result<T, Box<dyn ::std::error::Error>>;

    pub(super) fn path(text: &str) -> PathBuf {
        let path: PathBuf = Path::new(text).components().filter(|part| *part != Component::CurDir).collect();
        if path.as_os_str().is_empty() { PathBuf::from(".") } else { path }
    }

    pub(super) fn join(base: &Path, part: &Path) -> PathBuf {
        if base == Path::new(".") { part.to_owned() } else if part == Path::new(".") { base.to_owned() } else { base.join(part) }
    }

    pub(super) fn parent(path: &Path) -> PathBuf {
        match path.parent() {
            None => path.to_owned(),
            Some(parent) if parent.as_os_str().is_empty() => PathBuf::from("."),
            Some(parent) => parent.to_owned(),
        }
    }

    pub(super) fn name(path: &Path) -> String {
        if path.ends_with("..") { return "..".to_owned(); }
        path.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }

    pub(super) fn text(path: &Path) -> String {
        path.to_string_lossy().replace(::std::path::MAIN_SEPARATOR, "/")
    }

    pub(super) fn relative(path: &Path, root: &Path) -> Result<PathBuf> {
        let prefix = if root == Path::new(".") && path.is_relative() { Path::new("") } else { root };
        let suffix = path.strip_prefix(prefix).map_err(|_outside_root| smelt_py_value_error(&format!("'{}' is not in the subpath of '{}'", text(path), text(root))))?;
        Ok(if suffix.as_os_str().is_empty() { PathBuf::from(".") } else { suffix.to_owned() })
    }

    pub(super) fn resolve(path: &Path) -> Result<PathBuf> {
        // resolve(strict=False) also accepts a missing suffix. Let the OS
        // resolve symlinks in the existing prefix before applying any '..'.
        match path.canonicalize() {
            Ok(actual) => Ok(actual),
            Err(error) if error.kind() == ::std::io::ErrorKind::NotFound && path != parent(path) => {
                let mut base = resolve(&parent(path))?;
                if let Some(name) = path.file_name() { base.push(name); } else { base.pop(); }
                Ok(base)
            }
            Err(error) => Err(error.into()),
        }
    }

    pub(super) fn entries(path: &Path) -> Result<SmeltList<PathBuf>> {
        let entries = path.read_dir()?.map(|entry| entry.map(|file| join(path, Path::new(&file.file_name())))).collect::<::std::io::Result<Vec<_>>>()?;
        Ok(entries.into())
    }

    pub(super) fn read(path: &Path) -> Result<String> {
        Ok(newlines(&::std::fs::read_to_string(path)?))
    }

    pub(super) fn read_lossy(path: &Path) -> Result<String> {
        Ok(newlines(&String::from_utf8_lossy(&::std::fs::read(path)?)))
    }

    /// All aliases share a stream position and observe the same close.
    #[derive(Clone, Debug)]
    pub(super) struct TextFile(::std::rc::Rc<::std::cell::RefCell<Option<::std::fs::File>>>);

    pub(super) fn open(path: &Path, mode: &str) -> Result<TextFile> {
        let mut options = ::std::fs::OpenOptions::new();
        match mode {
            "r" | "rt" => options.read(true),
            "w" | "wt" => options.write(true).create(true).truncate(true),
            "a" | "at" => options.append(true).create(true),
            "x" | "xt" => options.write(true).create_new(true),
            _ => return Err(smelt_py_value_error("invalid text file mode")),
        };
        Ok(TextFile(::std::rc::Rc::new(::std::cell::RefCell::new(Some(options.open(path)?)))))
    }

    pub(super) fn file_read(stream: &TextFile) -> Result<String> {
        use ::std::io::Read;
        let mut text = String::new();
        stream.0.borrow_mut().as_mut().ok_or_else(|| smelt_py_value_error("I/O operation on closed file."))?.read_to_string(&mut text)?;
        Ok(newlines(&text))
    }

    pub(super) fn file_write(stream: &TextFile, text: &str) -> Result<SmeltPyInt> {
        use ::std::io::Write;
        stream.0.borrow_mut().as_mut().ok_or_else(|| smelt_py_value_error("I/O operation on closed file."))?.write_all(text.as_bytes())?;
        Ok(text.chars().count().into())
    }

    pub(super) fn close(stream: &TextFile) {
        stream.0.borrow_mut().take();
    }

    pub(super) fn read_bytes(path: &Path) -> Result<Vec<u8>> {
        Ok(::std::fs::read(path)?)
    }

    pub(super) fn write_bytes(path: &Path, data: &[u8]) -> Result<SmeltPyInt> {
        ::std::fs::write(path, data)?;
        Ok(data.len().into())
    }

    pub(super) fn write(path: &Path, text: &str) -> Result<SmeltPyInt> {
        ::std::fs::write(path, text)?;
        Ok(text.chars().count().into())
    }

    pub(super) fn unlink(path: &Path) -> Result<()> {
        Ok(::std::fs::remove_file(path)?)
    }

    pub(super) fn mkdir(path: &Path, parents: bool, exist_ok: bool) -> Result<()> {
        if parents && exist_ok { return Ok(::std::fs::create_dir_all(path)?); }
        if parents && let Some(base) = path.parent() { ::std::fs::create_dir_all(base)?; }
        match ::std::fs::create_dir(path) {
            Err(error) if exist_ok && error.kind() == ::std::io::ErrorKind::AlreadyExists && path.is_dir() => Ok(()),
            result => Ok(result?),
        }
    }

    fn newlines(text: &str) -> String {
        text.replace("\r\n", "\n").replace('\r', "\n")
    }
}

// @smelt:item-end
