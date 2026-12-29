// Python's `pathlib.Path` over the standard library's paths and file system.
//
// A path is kept in the form `str` shows: `Path("a/./b//")` is `a/b`, two
// leading slashes stay two, and `..` stays. What it is made of, how it compares
// and how `glob` walks follow CPython's `pathlib`, whose rules are not those of
// `std::path`.

// @smelt:item SmeltPyPath when py_path
/// A Python `pathlib.Path`.
#[derive(Clone)]
#[allow(dead_code)]
struct SmeltPyPath(::std::rc::Rc<::std::path::Path>);

#[allow(dead_code)]
impl SmeltPyPath {
    //~ `Path(path)`.
    fn new(path: impl AsRef<::std::path::Path>) -> Self {
        let raw = path.as_ref().as_os_str().as_encoded_bytes();
        let root = Self::root_of(raw);
        let mut plain = root.as_bytes().to_vec();
        for part in raw.split(|byte| *byte == b'/').filter(|part| !matches!(*part, b"" | b".")) {
            if plain.len() > root.len() { plain.push(b'/'); }
            plain.extend_from_slice(part);
        }
        if plain.is_empty() { plain.push(b'.'); }
        Self::from_bytes(plain)
    }

    //~ The path these bytes spell, which are in the form a path is kept in.
    fn from_bytes(bytes: Vec<u8>) -> Self {
        let path = <::std::ffi::OsString as ::std::os::unix::ffi::OsStringExt>::from_vec(bytes);
        Self(::std::path::PathBuf::from(path).into())
    }

    fn root_of(raw: &[u8]) -> &'static str {
        if raw.starts_with(b"//") && !raw.starts_with(b"///") { "//" } else if raw.starts_with(b"/") { "/" } else { "" }
    }

    fn bytes(&self) -> &[u8] { self.0.as_os_str().as_encoded_bytes() }

    //~ The parts below the root: none for `/` and for `.`.
    fn tail(&self) -> Vec<&[u8]> {
        let below = &self.bytes()[self.root_text().len()..];
        if matches!(below, b"" | b".") { Vec::new() } else { below.split(|byte| *byte == b'/').collect() }
    }

    fn root_text(&self) -> &'static str { Self::root_of(self.bytes()) }

    //~ The path of `root` and `tail`.
    fn from_tail(root: &str, tail: &[&[u8]]) -> Self {
        let bytes = [root.as_bytes(), &tail.join(&b'/')].concat();
        Self::from_bytes(if bytes.is_empty() { b".".to_vec() } else { bytes })
    }

    //~ `Path(*paths)`.
    fn of(paths: &[&dyn AsRef<::std::path::Path>]) -> Self {
        let mut whole = ::std::path::PathBuf::new();
        for path in paths { whole.push(path); }
        Self::new(whole)
    }

    fn join(&self, other: impl AsRef<::std::path::Path>) -> Self { Self::new(self.0.join(other)) }
    fn join_onto(&self, other: impl AsRef<::std::path::Path>) -> Self { Self::new(other.as_ref().join(&self.0)) }
    fn join_all(&self, others: &[&dyn AsRef<::std::path::Path>]) -> Self {
        let mut whole = self.0.to_path_buf();
        for other in others { whole.push(other); }
        Self::new(whole)
    }

    //~ `Path(*parts)` and `path.joinpath(*parts)`.
    fn of_list<P: AsRef<::std::path::Path> + Clone>(paths: &SmeltList<P>) -> Self { Self::new(paths.to_vec().into_iter().collect::<::std::path::PathBuf>()) }
    fn join_list<P: AsRef<::std::path::Path> + Clone>(&self, others: &SmeltList<P>) -> Self {
        let mut whole = self.0.to_path_buf();
        whole.extend(others.to_vec());
        Self::new(whole)
    }

    fn text(&self) -> String { self.0.to_string_lossy().into_owned() }
    fn name(&self) -> String { self.tail().last().map_or_else(String::new, |name| String::from_utf8_lossy(name).into_owned()) }

    //~ The name up to its last dot and from there on. The dots a name starts
    //~ with are part of its stem.
    fn split_name(&self) -> (String, String) {
        let name = self.name();
        match name.rfind('.') {
            Some(dot) if name[..dot].contains(|letter| letter != '.') => (name[..dot].to_owned(), name[dot..].to_owned()),
            _ => (name, String::new()),
        }
    }

    fn stem(&self) -> String { self.split_name().0 }
    fn suffix(&self) -> String { self.split_name().1 }
    fn suffixes(&self) -> SmeltList<String> { SmeltList::new(self.name().trim_start_matches('.').split('.').skip(1).map(|suffix| format!(".{suffix}")).collect()) }
    fn root(&self) -> String { self.root_text().to_owned() }
    fn drive(_: &Self) -> String { String::new() }
    fn parent(&self) -> Self {
        let mut tail = self.tail();
        if tail.pop().is_none() { return self.clone(); }
        Self::from_tail(self.root_text(), &tail)
    }

    //~ The paths this one is below, nearest first.
    fn ancestors(&self) -> impl Iterator<Item = Self> {
        let depth = self.tail().len();
        ::std::iter::successors(Some(self.clone()), |path| Some(path.parent())).skip(1).take(depth)
    }

    // @smelt:if py_tuple
    fn parents(&self) -> SmeltPyTuple<Self> { SmeltPyTuple::new(SmeltList::new(self.ancestors().collect())) }
    fn parts(&self) -> SmeltPyTuple<String> {
        let root = Some(self.root()).filter(|root| !root.is_empty());
        SmeltPyTuple::new(SmeltList::new(root.into_iter().chain(self.tail().into_iter().map(|part| String::from_utf8_lossy(part).into_owned())).collect()))
    }
    // @smelt:end

    fn is_absolute(&self) -> bool { !self.root_text().is_empty() }
    fn is_relative_to(&self, other: impl AsRef<::std::path::Path>) -> bool {
        let other = Self::new(other);
        *self == other || self.ancestors().any(|path| path == other)
    }

    fn relative_to(&self, other: impl AsRef<::std::path::Path>, walk_up: bool) -> Result<Self, Box<dyn ::std::error::Error>> {
        let other = Self::new(other);
        for (up, path) in ::std::iter::once(other.clone()).chain(other.ancestors()).enumerate() {
            if self.is_relative_to(&path) {
                let tail = self.tail();
                return Ok(Self::from_tail("", &[&vec![b"..".as_slice(); up][..], &tail[path.tail().len()..]].concat()));
            }
            if !walk_up { return Err(smelt_py_value_error(&format!("{} is not in the subpath of {}", self.text().py_repr(), other.text().py_repr()))); }
            if path.name() == ".." { return Err(smelt_py_value_error(&format!("'..' segment in {} cannot be walked", other.text().py_repr()))); }
        }
        Err(smelt_py_value_error(&format!("{} and {} have different anchors", self.text().py_repr(), other.text().py_repr())))
    }

    fn with_name(&self, name: &str) -> Result<Self, Box<dyn ::std::error::Error>> {
        if name.is_empty() || name == "." || name.contains('/') { return Err(smelt_py_value_error(&format!("Invalid name {}", name.to_owned().py_repr()))); }
        let mut tail = self.tail();
        let Some(last) = tail.last_mut() else { return Err(self.has_no_name()) };
        *last = name.as_bytes();
        Ok(Self::from_tail(self.root_text(), &tail))
    }

    fn has_no_name(&self) -> Box<dyn ::std::error::Error> { smelt_py_value_error(&format!("{} has an empty name", self.py_repr())) }

    fn with_stem(&self, stem: &str) -> Result<Self, Box<dyn ::std::error::Error>> {
        let suffix = self.suffix();
        if stem.is_empty() && !suffix.is_empty() { return Err(smelt_py_value_error(&format!("{} has a non-empty suffix", self.py_repr()))); }
        self.with_name(&format!("{stem}{suffix}"))
    }

    fn with_suffix(&self, suffix: &str) -> Result<Self, Box<dyn ::std::error::Error>> {
        let stem = self.stem();
        if stem.is_empty() { return Err(self.has_no_name()); }
        if !suffix.is_empty() && !suffix.starts_with('.') { return Err(smelt_py_value_error(&format!("Invalid suffix {}", suffix.to_owned().py_repr()))); }
        self.with_name(&format!("{stem}{suffix}"))
    }

    fn matches(&self, pattern: impl AsRef<::std::path::Path>) -> Result<bool, Box<dyn ::std::error::Error>> {
        let pattern = Self::new(pattern);
        let whole = |path: &Self| -> Vec<String> { Some(path.root()).filter(|root| !root.is_empty()).into_iter().chain(path.tail().into_iter().map(|part| String::from_utf8_lossy(part).into_owned())).collect() };
        let (parts, wanted) = (whole(self), whole(&pattern));
        if wanted.is_empty() { return Err(smelt_py_value_error("empty pattern")); }
        if parts.len() < wanted.len() || (parts.len() > wanted.len() && pattern.is_absolute()) { return Ok(false); }
        Ok(parts.iter().rev().zip(wanted.iter().rev()).all(|(part, wanted)| SmeltPyGlobPart::new(wanted).matches(part)))
    }

    fn matches_whole(&self, pattern: impl AsRef<::std::path::Path>) -> bool {
        let pattern = Self::new(pattern);
        let whole = |path: &Self| if path.tail().is_empty() && !path.is_absolute() { String::new() } else { path.text() };
        let (path, wanted) = (whole(self), whole(&pattern));
        let wanted: Vec<&str> = wanted.split('/').collect();
        let parts: Vec<&str> = path.split('/').collect();
        smelt_py_glob_whole(&wanted, &parts)
    }

    fn as_uri(&self) -> Result<String, Box<dyn ::std::error::Error>> {
        if !self.is_absolute() { return Err(smelt_py_value_error("relative paths can't be expressed as file URIs")); }
        let quoted: String = self.bytes().iter().map(|&byte| if byte.is_ascii_alphanumeric() || b"_.-~/".contains(&byte) { char::from(byte).to_string() } else { format!("%{byte:02X}") }).collect();
        Ok(format!("file://{}{quoted}", if quoted.starts_with("//") { "//" } else { "" }))
    }

    fn stat(&self) -> Result<SmeltPyStat, Box<dyn ::std::error::Error>> { self.stat_at(true) }
    fn lstat(&self) -> Result<SmeltPyStat, Box<dyn ::std::error::Error>> { self.stat_at(false) }
    fn stat_at(&self, follow: bool) -> Result<SmeltPyStat, Box<dyn ::std::error::Error>> {
        self.metadata(follow).map(|found| SmeltPyStat::of(&found)).map_err(|error| self.failed(&error))
    }
    fn exists(&self) -> bool { self.0.exists() }
    fn is_file(&self) -> bool { self.0.is_file() }
    fn is_dir(&self) -> bool { self.0.is_dir() }
    fn is_symlink(&self) -> bool { self.0.is_symlink() }
    fn metadata(&self, follow: bool) -> ::std::io::Result<::std::fs::Metadata> { if follow { self.0.metadata() } else { self.0.symlink_metadata() } }
    fn exists_at(&self, follow: bool) -> bool { self.metadata(follow).is_ok() }
    fn is_file_at(&self, follow: bool) -> bool { self.metadata(follow).is_ok_and(|found| found.is_file()) }
    fn is_dir_at(&self, follow: bool) -> bool { self.metadata(follow).is_ok_and(|found| found.is_dir()) }

    //~ The exception of a call on this path that failed.
    fn failed(&self, error: &::std::io::Error) -> Box<dyn ::std::error::Error> { smelt_py_os_error(error, Some(self.text()), None) }

    //~ The names in the directory, in the order the system gives them.
    fn names(&self) -> ::std::io::Result<Vec<::std::fs::DirEntry>> { self.0.read_dir()?.collect() }

    // @smelt:if iterator_result
    fn iterdir(&self) -> Result<SmeltGenerator<Self, (), ()>, Box<dyn ::std::error::Error>> {
        let path = self.clone();
        let children = self.names().map_err(|error| self.failed(&error))?;
        Ok(smelt_py_iterator(children.into_iter().map(move |child| path.join(child.file_name()))))
    }

    fn glob(&self, pattern: impl AsRef<::std::path::Path>) -> Result<SmeltGenerator<Self, (), ()>, Box<dyn ::std::error::Error>> {
        self.globbed(&pattern.as_ref().to_string_lossy())
    }

    fn rglob(&self, pattern: impl AsRef<::std::path::Path>) -> Result<SmeltGenerator<Self, (), ()>, Box<dyn ::std::error::Error>> {
        self.globbed(&::std::path::Path::new("**").join(pattern).to_string_lossy())
    }

    //~ The paths below this one that `pattern` matches, found as they are asked
    //~ for.
    fn globbed(&self, pattern: &str) -> Result<SmeltGenerator<Self, (), ()>, Box<dyn ::std::error::Error>> {
        if !Self::root_of(pattern.as_bytes()).is_empty() {
            return Err(smelt_py_error(&["NotImplementedError", "RuntimeError", "Exception", "BaseException"], "Non-relative patterns are unsupported"));
        }
        let mut parts: Vec<&str> = pattern.split('/').filter(|part| !matches!(*part, "" | ".")).collect();
        if parts.is_empty() { return Err(smelt_py_value_error(&format!("Unacceptable pattern: {}", pattern.to_owned().py_repr()))); }
        //~ A pattern that ends in a slash matches directories only.
        if pattern.ends_with('/') { parts.push(""); }
        let steps: ::std::rc::Rc<[SmeltPyGlobStep]> = parts.into_iter().map(SmeltPyGlobStep::new).collect();
        let mut waiting = vec![SmeltPyGlobTask { path: self.clone(), step: 0, is_known: false, is_walk: false }];
        let mut found = ::std::collections::VecDeque::new();
        Ok(smelt_py_iterator(::std::iter::from_fn(move || {
            while found.is_empty() { waiting.pop()?.run(&steps, &mut waiting, &mut found); }
            found.pop_front()
        })))
    }
    // @smelt:end

    fn cwd() -> Result<Self, Box<dyn ::std::error::Error>> { ::std::env::current_dir().map(Self::new).map_err(|error| smelt_py_os_error(&error, None, None)) }
    fn home() -> Result<Self, Box<dyn ::std::error::Error>> {
        ::std::env::home_dir().filter(|home| !home.as_os_str().is_empty()).map(Self::new).ok_or_else(|| smelt_py_error(&["RuntimeError", "Exception", "BaseException"], "Could not determine home directory."))
    }
    fn absolute(&self) -> Result<Self, Box<dyn ::std::error::Error>> { if self.is_absolute() { Ok(self.clone()) } else { Ok(Self::cwd()?.join(self)) } }
    fn expanduser(&self) -> Result<Self, Box<dyn ::std::error::Error>> {
        match self.tail().split_first() {
            Some((first, rest)) if !self.is_absolute() && first.starts_with(b"~") => match *first {
                b"~" => Ok(rest.iter().fold(Self::home()?, |path, part| path.join(&*String::from_utf8_lossy(part)))),
                _ => Err(smelt_py_error(&["RuntimeError", "Exception", "BaseException"], "Could not determine home directory.")),
            },
            _ => Ok(self.clone()),
        }
    }

    //~ `os.path.realpath`: each link is followed where it is met. What cannot
    //~ be read is kept as it is written, unless `strict`.
    fn resolve(&self, strict: bool) -> Result<Self, Box<dyn ::std::error::Error>> {
        enum Part { Name(::std::ffi::OsString), Resolved(::std::path::PathBuf) }
        let parts_of = |path: &::std::path::Path| path.components().rev().filter_map(|part| match part {
            ::std::path::Component::Normal(name) => Some(Part::Name(name.to_owned())),
            ::std::path::Component::ParentDir => Some(Part::Name("..".into())),
            _ => None,
        }).collect::<Vec<_>>();
        let mut rest = parts_of(&self.0);
        let mut path = if self.is_absolute() { ::std::path::PathBuf::from("/") } else { Self::cwd()?.0.to_path_buf() };
        let mut seen: ::std::collections::HashMap<::std::path::PathBuf, Option<::std::path::PathBuf>> = ::std::collections::HashMap::new();
        while let Some(part) = rest.pop() {
            let name = match part {
                Part::Resolved(link) => { seen.insert(link, Some(path.clone())); continue; }
                Part::Name(name) if name == ".." => { path.pop(); continue; }
                Part::Name(name) => name,
            };
            let next = path.join(name);
            let found = match next.symlink_metadata() {
                Ok(found) => found,
                Err(error) if strict => return Err(Self::new(&next).failed(&error)),
                Err(_) => { path = next; continue; }
            };
            if !found.is_symlink() {
                if strict && !found.is_dir() && rest.iter().any(|part| matches!(part, Part::Name(_))) { return Err(Self::new(&next).failed(&::std::io::Error::from_raw_os_error(20))); }
                path = next;
                continue;
            }
            match seen.get(&next) {
                Some(Some(resolved)) => { path.clone_from(resolved); continue; }
                Some(None) if strict => return Err(Self::new(&next).failed(&::std::io::Error::from_raw_os_error(40))),
                Some(None) => { path = next; continue; }
                None => {}
            }
            match next.read_link() {
                Ok(target) => {
                    if target.is_absolute() { path = "/".into(); }
                    seen.insert(next.clone(), None);
                    rest.push(Part::Resolved(next));
                    rest.extend(parts_of(&target));
                }
                Err(error) if strict => return Err(Self::new(&next).failed(&error)),
                Err(_) => path = next,
            }
        }
        Ok(Self::new(path))
    }

    fn readlink(&self) -> Result<Self, Box<dyn ::std::error::Error>> { self.0.read_link().map(Self::new).map_err(|error| self.failed(&error)) }
    fn samefile(&self, other: impl AsRef<::std::path::Path>) -> Result<bool, Box<dyn ::std::error::Error>> {
        use ::std::os::unix::fs::MetadataExt as _;
        let other = Self::new(other);
        let of = |path: &Self| path.0.metadata().map(|found| (found.dev(), found.ino())).map_err(|error| path.failed(&error));
        Ok(of(self)? == of(&other)?)
    }

    fn read_text(&self) -> Result<String, Box<dyn ::std::error::Error>> { SmeltPyTextFormat::PLAIN.decode(self.read()?) }
    fn read_text_with(&self, encoding: &Option<String>, errors: &Option<String>, newline: &Option<String>) -> Result<String, Box<dyn ::std::error::Error>> {
        let format = SmeltPyTextFormat::new(encoding.as_deref(), errors.as_deref(), newline.as_deref())?;
        format.decode(self.read()?)
    }
    fn read(&self) -> Result<Vec<u8>, Box<dyn ::std::error::Error>> { ::std::fs::read(&self.0).map_err(|error| self.failed(&error)) }
    fn write(&self, bytes: &[u8]) -> Result<(), Box<dyn ::std::error::Error>> { ::std::fs::write(&self.0, bytes).map_err(|error| self.failed(&error)) }
    fn write_text(&self, data: &str) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> {
        self.write(data.as_bytes())?;
        Ok(data.chars().count().into())
    }
    fn write_text_with(&self, data: &str, encoding: &Option<String>, errors: &Option<String>, newline: &Option<String>) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> {
        let format = SmeltPyTextFormat::new(encoding.as_deref(), errors.as_deref(), newline.as_deref())?;
        //~ The file is open, and empty, before the text turns out not to fit it.
        let mut file = ::std::fs::File::create(&self.0).map_err(|error| self.failed(&error))?;
        ::std::io::Write::write_all(&mut file, &format.encode(data)?).map_err(|error| smelt_py_os_error(&error, None, None))?;
        Ok(data.chars().count().into())
    }
    // @smelt:if py_bytes
    fn read_bytes(&self) -> Result<SmeltPyBytes, Box<dyn ::std::error::Error>> { self.read().map(|bytes| SmeltPyBytes::new(&bytes)) }
    fn write_bytes(&self, data: &SmeltPyBytes) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> { self.write(&data.0).map(|()| data.len()) }
    // @smelt:end

    fn unlink(&self, missing_ok: bool) -> Result<(), Box<dyn ::std::error::Error>> {
        match ::std::fs::remove_file(&self.0) {
            Err(error) if missing_ok && error.kind() == ::std::io::ErrorKind::NotFound => Ok(()),
            done => done.map_err(|error| self.failed(&error)),
        }
    }
    fn mkdir(&self, mode: &SmeltPyInt, parents: bool, exist_ok: bool) -> Result<(), Box<dyn ::std::error::Error>> {
        let mode = u32::try_from(mode.to_i64_saturating()).unwrap_or(0o777);
        match ::std::os::unix::fs::DirBuilderExt::mode(&mut ::std::fs::DirBuilder::new(), mode).create(&self.0) {
            Err(error) if error.kind() == ::std::io::ErrorKind::NotFound && parents && self.parent() != *self => {
                self.parent().mkdir(&0o777_i64.into(), true, true)?;
                self.mkdir(&i64::from(mode).into(), false, exist_ok)
            }
            Err(error) if error.kind() != ::std::io::ErrorKind::NotFound && exist_ok && self.is_dir() => Ok(()),
            done => done.map_err(|error| self.failed(&error)),
        }
    }
    fn rmdir(&self) -> Result<(), Box<dyn ::std::error::Error>> { ::std::fs::remove_dir(&self.0).map_err(|error| self.failed(&error)) }
    fn rename(&self, target: impl AsRef<::std::path::Path>) -> Result<Self, Box<dyn ::std::error::Error>> {
        let shown = target.as_ref().to_string_lossy().into_owned();
        ::std::fs::rename(&self.0, &target).map_err(|error| smelt_py_os_error(&error, Some(self.text()), Some(shown)))?;
        Ok(Self::new(target))
    }
    fn touch(&self, mode: &SmeltPyInt, exist_ok: bool) -> Result<(), Box<dyn ::std::error::Error>> {
        use ::std::os::unix::fs::OpenOptionsExt as _;
        let now = ::std::time::SystemTime::now();
        let times = ::std::fs::FileTimes::new().set_accessed(now).set_modified(now);
        if exist_ok && ::std::fs::File::open(&self.0).and_then(|file| file.set_times(times)).is_ok() { return Ok(()); }
        let mode = u32::try_from(mode.to_i64_saturating()).unwrap_or(0o666);
        let mut options = ::std::fs::OpenOptions::new();
        options.write(true).create(true).create_new(!exist_ok).mode(mode);
        options.open(&self.0).map(drop).map_err(|error| self.failed(&error))
    }
    fn chmod(&self, mode: &SmeltPyInt) -> Result<(), Box<dyn ::std::error::Error>> {
        let mode = ::std::os::unix::fs::PermissionsExt::from_mode(u32::try_from(mode.to_i64_saturating()).unwrap_or_default());
        ::std::fs::set_permissions(&self.0, mode).map_err(|error| self.failed(&error))
    }
    fn symlink_to(&self, target: impl AsRef<::std::path::Path>, _is_directory: bool) -> Result<(), Box<dyn ::std::error::Error>> {
        let shown = target.as_ref().to_string_lossy().into_owned();
        ::std::os::unix::fs::symlink(target, &self.0).map_err(|error| smelt_py_os_error(&error, Some(shown), Some(self.text())))
    }
    fn hardlink_to(&self, target: impl AsRef<::std::path::Path>) -> Result<(), Box<dyn ::std::error::Error>> {
        let shown = target.as_ref().to_string_lossy().into_owned();
        ::std::fs::hard_link(target, &self.0).map_err(|error| smelt_py_os_error(&error, Some(shown), Some(self.text())))
    }
}

/// What the system says of a file (`os.stat_result`). A time is its seconds
/// and the nanoseconds after them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
#[allow(dead_code)]
struct SmeltPyStat { mode: u32, ino: u64, dev: u64, nlink: u64, uid: u32, gid: u32, size: u64, atime: (i64, i64), mtime: (i64, i64), ctime: (i64, i64) }

#[allow(dead_code)]
impl SmeltPyStat {
    fn of(found: &::std::fs::Metadata) -> Self {
        use ::std::os::unix::fs::MetadataExt;
        Self {
            mode: found.mode(), ino: found.ino(), dev: found.dev(), nlink: found.nlink(), uid: found.uid(), gid: found.gid(), size: found.size(),
            atime: (found.atime(), found.atime_nsec()), mtime: (found.mtime(), found.mtime_nsec()), ctime: (found.ctime(), found.ctime_nsec()),
        }
    }
    fn seconds((whole, part): (i64, i64)) -> f64 {
        //~ Rounded twice, as CPython does.
        let fraction = 1e-9 * part as f64;
        whole as f64 + fraction
    }
    fn nanoseconds((whole, part): (i64, i64)) -> SmeltPyInt { whole.saturating_mul(1_000_000_000).saturating_add(part).into() }
    fn mode(&self) -> SmeltPyInt { i64::from(self.mode).into() }
    fn ino(&self) -> SmeltPyInt { u64::from(self.ino).into() }
    fn dev(&self) -> SmeltPyInt { u64::from(self.dev).into() }
    fn nlink(&self) -> SmeltPyInt { u64::from(self.nlink).into() }
    fn uid(&self) -> SmeltPyInt { i64::from(self.uid).into() }
    fn gid(&self) -> SmeltPyInt { i64::from(self.gid).into() }
    fn size(&self) -> SmeltPyInt { u64::from(self.size).into() }
    fn atime(&self) -> f64 { Self::seconds(self.atime) }
    fn atime_ns(&self) -> SmeltPyInt { Self::nanoseconds(self.atime) }
    fn mtime(&self) -> f64 { Self::seconds(self.mtime) }
    fn mtime_ns(&self) -> SmeltPyInt { Self::nanoseconds(self.mtime) }
    fn ctime(&self) -> f64 { Self::seconds(self.ctime) }
    fn ctime_ns(&self) -> SmeltPyInt { Self::nanoseconds(self.ctime) }
}
impl ::std::fmt::Display for SmeltPyStat { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.write_str(&self.py_repr()) } }
// @smelt:if js_keyed
impl SmeltJsKeyEq for SmeltPyStat { fn same_js_key(&self, other: &Self) -> bool { self == other } fn js_key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(self)) } }
// @smelt:end
// @smelt:if unknown
// @smelt:if py_value
impl IntoSmeltUnknown for SmeltPyStat { fn into_smelt_unknown(self) -> SmeltUnknown { smelt_py_value_into_erased(self.into_py_value()) } }
impl SmeltFromUnknown for SmeltPyStat { fn smelt_from_unknown(value: SmeltUnknown) -> Self { smelt_py_carried(value).unwrap_or_default() } }
// @smelt:else
//= impl IntoSmeltUnknown for SmeltPyStat { fn into_smelt_unknown(self) -> SmeltUnknown { SmeltUnknown::String(self.py_repr().into()) } }
//= impl SmeltFromUnknown for SmeltPyStat { fn smelt_from_unknown(_value: SmeltUnknown) -> Self { Self::default() } }
// @smelt:end
// @smelt:end
impl SmeltPyRepr for SmeltPyStat {
    fn py_repr(&self) -> String {
        let Self { mode, ino, dev, nlink, uid, gid, size, atime: (atime, _), mtime: (mtime, _), ctime: (ctime, _) } = self;
        format!("os.stat_result(st_mode={mode}, st_ino={ino}, st_dev={dev}, st_nlink={nlink}, st_uid={uid}, st_gid={gid}, st_size={size}, st_atime={atime}, st_mtime={mtime}, st_ctime={ctime})")
    }
}

impl AsRef<::std::path::Path> for SmeltPyPath { fn as_ref(&self) -> &::std::path::Path { &self.0 } }
impl Default for SmeltPyPath { fn default() -> Self { Self::from_bytes(b".".to_vec()) } }
impl ::std::fmt::Debug for SmeltPyPath { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { self.0.fmt(formatter) } }
impl PartialEq for SmeltPyPath { fn eq(&self, other: &Self) -> bool { self.bytes() == other.bytes() } }
impl Eq for SmeltPyPath {}
impl ::std::hash::Hash for SmeltPyPath { fn hash<H: ::std::hash::Hasher>(&self, state: &mut H) { self.bytes().hash(state); } }
impl PartialOrd for SmeltPyPath { fn partial_cmp(&self, other: &Self) -> Option<::std::cmp::Ordering> { Some(self.cmp(other)) } }
impl Ord for SmeltPyPath {
    //~ Part by part, so that `a/b` comes before `a-b`.
    fn cmp(&self, other: &Self) -> ::std::cmp::Ordering { self.bytes().split(|byte| *byte == b'/').cmp(other.bytes().split(|byte| *byte == b'/')) }
}
impl SmeltPyRepr for SmeltPyPath {
    fn py_repr(&self) -> String { format!("PosixPath({})", self.text().py_repr()) }
    fn py_str(&self) -> String { self.text() }
}
// @smelt:if js_keyed
impl SmeltJsKeyEq for SmeltPyPath { fn same_js_key(&self, other: &Self) -> bool { self == other } fn js_key_hash(&self) -> Option<u64> { Some(smelt_js_hash_one(self)) } }
// @smelt:end
impl ::std::fmt::Display for SmeltPyPath { fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.write_str(&self.0.to_string_lossy()) } }
// @smelt:if unknown
impl IntoSmeltUnknown for SmeltPyPath { fn into_smelt_unknown(self) -> SmeltUnknown { SmeltUnknown::String(self.text().into()) } }
impl SmeltFromUnknown for SmeltPyPath {
    fn smelt_from_unknown(value: SmeltUnknown) -> Self {
        /*@if py_value*/let value = match smelt_py_carried::<Self>(value) { Ok(carried) => return carried, Err(other) => other }; /*@end*/Self::new(String::smelt_from_unknown(value))
    }
}
// @smelt:end

/// One part of a `glob` pattern, matched against one name.
#[allow(dead_code)]
struct SmeltPyGlobPart(Vec<SmeltPyGlobToken>);

/// One piece of such a part.
#[allow(dead_code)]
enum SmeltPyGlobToken { Letter(char), Any, Many, OneOf { ranges: Vec<(char, char)>, is_negated: bool } }

#[allow(dead_code)]
impl SmeltPyGlobPart {
    fn new(pattern: &str) -> Self {
        let letters: Vec<char> = pattern.chars().collect();
        let mut tokens = Vec::new();
        let mut at = 0;
        while let Some(&letter) = letters.get(at) {
            at += 1;
            let token = match letter {
                '*' => { while letters.get(at) == Some(&'*') { at += 1; } SmeltPyGlobToken::Many }
                '?' => SmeltPyGlobToken::Any,
                '[' => {
                    let is_negated = letters.get(at) == Some(&'!');
                    let first = at + usize::from(is_negated);
                    //~ A `]` right after the bracket is one of the letters. A
                    //~ bracket nothing closes is a letter.
                    let Some(end) = (first + 1..letters.len()).find(|end| letters[*end] == ']') else { tokens.push(SmeltPyGlobToken::Letter('[')); continue };
                    let mut ranges = Vec::new();
                    let mut next = first;
                    while next < end {
                        if next + 2 < end && letters[next + 1] == '-' { ranges.push((letters[next], letters[next + 2])); next += 3; } else { ranges.push((letters[next], letters[next])); next += 1; }
                    }
                    at = end + 1;
                    SmeltPyGlobToken::OneOf { ranges, is_negated }
                }
                _ => SmeltPyGlobToken::Letter(letter),
            };
            tokens.push(token);
        }
        Self(tokens)
    }

    fn matches(&self, name: &str) -> bool {
        //~ `*` alone is a name of at least one letter.
        if matches!(*self.0, [SmeltPyGlobToken::Many]) { return !name.is_empty(); }
        let letters: Vec<char> = name.chars().collect();
        //~ Where the pattern and the name are, and where to go back to when
        //~ what follows the last `*` does not match: one letter further on.
        let (mut token, mut letter, mut back) = (0, 0, None);
        while letter < letters.len() {
            let is_match = match self.0.get(token) {
                Some(SmeltPyGlobToken::Many) => { back = Some((token + 1, letter)); token += 1; continue; }
                Some(SmeltPyGlobToken::Any) => true,
                Some(SmeltPyGlobToken::Letter(wanted)) => *wanted == letters[letter],
                Some(SmeltPyGlobToken::OneOf { ranges, is_negated }) => ranges.iter().any(|(low, high)| (low..=high).contains(&&letters[letter])) != *is_negated,
                None => false,
            };
            if is_match { token += 1; letter += 1; continue; }
            let Some((after, start)) = back else { return false };
            back = Some((after, start + 1));
            (token, letter) = (after, start + 1);
        }
        self.0[token..].iter().all(|token| matches!(token, SmeltPyGlobToken::Many))
    }
}

/// Whether the parts of a whole path match those of a pattern, where `**` is
/// any number of parts.
#[allow(dead_code)]
fn smelt_py_glob_whole(wanted: &[&str], parts: &[&str]) -> bool {
    match wanted.split_first() {
        None => parts.is_empty(),
        Some((&"**", [])) => !parts.is_empty(),
        Some((&"**", rest)) => (0..parts.len()).any(|skipped| smelt_py_glob_whole(rest, &parts[skipped..])),
        Some((first, rest)) => parts.split_first().is_some_and(|(part, left)| (if first.is_empty() { part.is_empty() } else { SmeltPyGlobPart::new(first).matches(part) }) && smelt_py_glob_whole(rest, left)),
    }
}

// @smelt:if iterator_result
/// One part of the pattern of a `glob`.
#[allow(dead_code)]
enum SmeltPyGlobStep { Down(String), Names(SmeltPyGlobPart), Everywhere }

#[allow(dead_code)]
impl SmeltPyGlobStep {
    fn new(part: &str) -> Self {
        match part {
            "**" => Self::Everywhere,
            _ if part.contains(['*', '?', '[']) => Self::Names(SmeltPyGlobPart::new(part)),
            _ => Self::Down(part.to_owned()),
        }
    }
}

/// A path a `glob` has still to look at.
#[allow(dead_code)]
struct SmeltPyGlobTask {
    path: SmeltPyPath,
    //~ The part of the pattern that comes next.
    step: usize,
    //~ Whether the path was read from its directory, and so exists.
    is_known: bool,
    //~ Whether `**` is walking this directory.
    is_walk: bool,
}

#[allow(dead_code)]
impl SmeltPyGlobTask {
    //~ Looks at the path: what is found goes to `found`, and what is to be
    //~ looked at next on top of `waiting`.
    fn run(self, steps: &[SmeltPyGlobStep], waiting: &mut Vec<Self>, found: &mut ::std::collections::VecDeque<SmeltPyPath>) {
        let is_last = self.step + 1 == steps.len();
        let Some(step) = steps.get(self.step) else {
            if self.is_known || self.path.exists_at(false) { found.push_back(self.path); }
            return;
        };
        match step {
            //~ The slash a pattern ends in: only a directory has it.
            SmeltPyGlobStep::Down(part) if part.is_empty() => { if self.path.is_dir() { found.push_back(self.path); } }
            SmeltPyGlobStep::Down(part) => waiting.push(Self { path: self.path.join(part), step: self.step + 1, is_known: false, is_walk: false }),
            SmeltPyGlobStep::Names(part) => {
                let mut matched = Vec::new();
                for child in self.path.names().unwrap_or_default() {
                    if !part.matches(&child.file_name().to_string_lossy()) { continue; }
                    let path = self.path.join(child.file_name());
                    if is_last || path.is_dir() { matched.push(path); }
                }
                if is_last { found.extend(matched); } else { waiting.extend(matched.into_iter().rev().map(|path| Self { path, step: self.step + 1, is_known: true, is_walk: false })); }
            }
            SmeltPyGlobStep::Everywhere if !self.is_walk => {
                //~ `**` is this directory too, then what is below it.
                let next = (self.step..steps.len()).find(|step| !matches!(steps[*step], SmeltPyGlobStep::Everywhere)).unwrap_or(steps.len());
                waiting.push(Self { path: self.path.clone(), step: next - 1, is_known: false, is_walk: true });
                waiting.push(Self { path: self.path, step: next, is_known: self.is_known, is_walk: false });
            }
            SmeltPyGlobStep::Everywhere => {
                let (mut below, mut deeper) = (Vec::new(), Vec::new());
                for child in self.path.names().unwrap_or_default() {
                    let path = self.path.join(child.file_name());
                    let is_dir = child.file_type().is_ok_and(|kind| kind.is_dir());
                    if is_dir || is_last { below.push(Self { path: path.clone(), step: self.step + 1, is_known: true, is_walk: false }); }
                    if is_dir { deeper.push(Self { path, step: self.step, is_known: true, is_walk: true }); }
                }
                waiting.extend(deeper);
                waiting.extend(below.into_iter().rev());
            }
        }
    }
}

/// A Python iterator over what a Rust one gives.
#[allow(dead_code)]
fn smelt_py_iterator<T: 'static>(mut items: impl Iterator<Item = T> + 'static) -> SmeltGenerator<T, (), ()> {
    SmeltGenerator::new(move |_| Ok(items.next().map_or(SmeltGeneratorResult::Complete(()), SmeltGeneratorResult::Yielded)))
}
// @smelt:end
// @smelt:item-end
