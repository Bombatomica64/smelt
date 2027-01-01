// Python's `shutil` and `tempfile`, over `std::fs`.

// @smelt:item SmeltPyShutil when py_shutil
/// The functions of `shutil` and `tempfile`.
#[allow(dead_code)]
struct SmeltPyShutil;

//~ A path given as a literal is a `str`.
impl SmeltPyRepr for str { fn py_repr(&self) -> String { smelt_py_str_repr(self) } fn py_str(&self) -> String { self.to_owned() } }

/// The names a call of `copytree` leaves out of a folder.
#[allow(dead_code)]
trait SmeltPyIgnored { fn ignored(self) -> Result<Vec<String>, Box<dyn ::std::error::Error>>; }
impl SmeltPyIgnored for SmeltPrimSet<String> { fn ignored(self) -> Result<Vec<String>, Box<dyn ::std::error::Error>> { Ok(self.into_iter().collect()) } }
impl<T: SmeltPyIgnored> SmeltPyIgnored for Result<T, Box<dyn ::std::error::Error>> { fn ignored(self) -> Result<Vec<String>, Box<dyn ::std::error::Error>> { self?.ignored() } }

/// How `copytree` treats what it finds.
#[allow(dead_code)]
#[derive(Clone, Copy)]
struct SmeltPyTreeCopy { keeps_links: bool, ignores_dangling: bool, dirs_exist_ok: bool }

/// What `copytree` asks for the names to leave out of a folder: its path and its names.
#[allow(dead_code)]
type SmeltPyIgnore<'a> = &'a dyn Fn(String, &SmeltList<String>) -> Result<Vec<String>, Box<dyn ::std::error::Error>>;

#[allow(dead_code)]
impl SmeltPyShutil {
    fn text(path: impl AsRef<::std::path::Path>) -> String { path.as_ref().to_string_lossy().into_owned() }
    fn done<T>(result: ::std::io::Result<T>, path: impl AsRef<::std::path::Path>) -> Result<T, Box<dyn ::std::error::Error>> {
        result.map_err(|error| smelt_py_os_error(&error, Some(Self::text(path)), None))
    }
    fn failed(message: &str) -> Box<dyn ::std::error::Error> { smelt_py_error(&["Error", "OSError", "Exception", "BaseException"], message) }
    fn is_same(one: &::std::path::Path, other: &::std::path::Path) -> bool {
        use ::std::os::unix::fs::MetadataExt;
        let of = |path: &::std::path::Path| path.metadata().ok().map(|found| (found.dev(), found.ino()));
        of(one).is_some_and(|found| of(other) == Some(found))
    }

    fn contents<S: AsRef<::std::path::Path> + SmeltPyRepr + ?Sized, D: AsRef<::std::path::Path> + SmeltPyRepr + ?Sized>(src: &S, dst: &D, follows: bool) -> Result<(), Box<dyn ::std::error::Error>> {
        let (from, to) = (src.as_ref(), dst.as_ref());
        if Self::is_same(from, to) { return Err(smelt_py_error(&["SameFileError", "Error", "OSError", "Exception", "BaseException"], &format!("{} and {} are the same file", src.py_repr(), dst.py_repr()))); }
        if !follows && from.is_symlink() { return Self::link_again(from, to); }
        let mut source = Self::done(::std::fs::File::open(from).and_then(|file| if file.metadata()?.is_dir() { Err(::std::io::Error::from_raw_os_error(21)) } else { Ok(file) }), from)?;
        let mut copy = Self::done(::std::fs::File::create(to), to)?;
        ::std::io::copy(&mut source, &mut copy).map(drop).map_err(|error| smelt_py_os_error(&error, Some(Self::text(from)), Some(Self::text(to))))
    }
    fn link_again(from: &::std::path::Path, to: &::std::path::Path) -> Result<(), Box<dyn ::std::error::Error>> {
        let target = Self::done(::std::fs::read_link(from), from)?;
        ::std::os::unix::fs::symlink(&target, to).map_err(|error| smelt_py_os_error(&error, Some(Self::text(&target)), Some(Self::text(to))))
    }
    //~ The mode of a file, and with `times` when it was read and changed.
    fn attributes(from: &::std::path::Path, to: &::std::path::Path, times: bool) -> Result<(), Box<dyn ::std::error::Error>> {
        let found = Self::done(from.metadata(), from)?;
        if times {
            let of = ::std::fs::FileTimes::new().set_accessed(Self::done(found.accessed(), from)?).set_modified(Self::done(found.modified(), from)?);
            Self::done(::std::fs::File::open(to).and_then(|file| file.set_times(of)), to)?;
        }
        Self::done(::std::fs::set_permissions(to, found.permissions()), to)
    }

    fn copyfile<D: AsRef<::std::path::Path> + SmeltPyRepr + ToOwned + ?Sized>(src: &(impl AsRef<::std::path::Path> + SmeltPyRepr + ?Sized), dst: &D, follow_symlinks: bool) -> Result<D::Owned, Box<dyn ::std::error::Error>> { Self::contents(src, dst, follow_symlinks)?; Ok(dst.to_owned()) }
    fn copymode(src: impl AsRef<::std::path::Path>, dst: impl AsRef<::std::path::Path>) -> Result<(), Box<dyn ::std::error::Error>> { Self::attributes(src.as_ref(), dst.as_ref(), false) }
    fn copystat(src: impl AsRef<::std::path::Path>, dst: impl AsRef<::std::path::Path>) -> Result<(), Box<dyn ::std::error::Error>> { Self::attributes(src.as_ref(), dst.as_ref(), true) }
    //~ Into a folder the copy has the file's own name, and the answer is a text.
    fn copied<D: AsRef<::std::path::Path> + SmeltPyRepr + ToOwned<Owned: SmeltPyTyped> + ?Sized>(src: &(impl AsRef<::std::path::Path> + SmeltPyRepr + ?Sized), dst: &D, follows: bool, times: bool) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> {
        let from = src.as_ref();
        let is_link = !follows && from.is_symlink();
        if dst.as_ref().is_dir() {
            let inside = Self::text(dst.as_ref().join(from.file_name().unwrap_or_default()));
            Self::contents(src, &inside, follows)?;
            if !is_link { Self::attributes(from, inside.as_ref(), times)?; }
            return Ok(SmeltPyValue::Str(inside));
        }
        Self::contents(src, dst, follows)?;
        if !is_link { Self::attributes(from, dst.as_ref(), times)?; }
        Ok(dst.to_owned().into_py_value())
    }
    fn copy<D: AsRef<::std::path::Path> + SmeltPyRepr + ToOwned<Owned: SmeltPyTyped> + ?Sized>(src: &(impl AsRef<::std::path::Path> + SmeltPyRepr + ?Sized), dst: &D, follow_symlinks: bool) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> { Self::copied(src, dst, follow_symlinks, false) }
    fn copy2<D: AsRef<::std::path::Path> + SmeltPyRepr + ToOwned<Owned: SmeltPyTyped> + ?Sized>(src: &(impl AsRef<::std::path::Path> + SmeltPyRepr + ?Sized), dst: &D, follow_symlinks: bool) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> { Self::copied(src, dst, follow_symlinks, true) }

    fn tree(src: &::std::path::Path, dst: &::std::path::Path, how: SmeltPyTreeCopy, ignore: Option<SmeltPyIgnore<'_>>, errors: &mut Vec<(String, String, String)>) -> Result<(), Box<dyn ::std::error::Error>> {
        let names = Self::done(::std::fs::read_dir(src).and_then(|entries| entries.map(|entry| Ok(Self::text(entry?.file_name()))).collect::<::std::io::Result<Vec<_>>>()), src)?;
        let ignored = match ignore { Some(ignore) => ignore(Self::text(src), &SmeltList::new(names.clone()))?, None => Vec::new() };
        match ::std::fs::create_dir_all(dst.parent().unwrap_or(dst)).and_then(|()| ::std::fs::create_dir(dst)) {
            Err(_) if how.dirs_exist_ok && dst.is_dir() => {}
            made => Self::done(made, dst)?,
        }
        for name in names.iter().filter(|name| !ignored.contains(name)) {
            let (from, to) = (src.join(name), dst.join(name));
            let copied = if from.is_symlink() && how.keeps_links { Self::link_again(&from, &to) }
                else if from.is_symlink() && how.ignores_dangling && !from.exists() { Ok(()) }
                else if from.is_dir() { Self::tree(&from, &to, how, ignore, errors) }
                else { Self::contents(&Self::text(&from), &Self::text(&to), true).and_then(|()| Self::attributes(&from, &to, true)) };
            let Err(error) = copied else { continue };
            let raised = SmeltPyException::from_error(&*error);
            if raised.caught_by(&["OSError"], false) { errors.push((Self::text(&from), Self::text(&to), raised.to_string())); }
            else { return Err(error); }
        }
        if let Err(error) = Self::attributes(src, dst, true) { errors.push((Self::text(src), Self::text(dst), error.to_string())); }
        Ok(())
    }
    //~ What cannot be copied is told once the rest has been.
    fn whole_tree(src: &::std::path::Path, dst: &::std::path::Path, how: SmeltPyTreeCopy, ignore: Option<SmeltPyIgnore<'_>>) -> Result<(), Box<dyn ::std::error::Error>> {
        let mut errors = Vec::new();
        Self::tree(src, dst, how, ignore, &mut errors)?;
        if errors.is_empty() { return Ok(()); }
        Err(SmeltPyException::new(&["Error", "OSError", "Exception", "BaseException"], vec![SmeltPyException::typed_arg(&SmeltList::new(errors))]).into_error())
    }
    fn copytree<D: AsRef<::std::path::Path> + ToOwned + ?Sized>(src: impl AsRef<::std::path::Path>, dst: &D, symlinks: bool, ignore_dangling_symlinks: bool, dirs_exist_ok: bool) -> Result<D::Owned, Box<dyn ::std::error::Error>> {
        Self::whole_tree(src.as_ref(), dst.as_ref(), SmeltPyTreeCopy { keeps_links: symlinks, ignores_dangling: ignore_dangling_symlinks, dirs_exist_ok }, None)?;
        Ok(dst.to_owned())
    }
    fn copytree_without<D: AsRef<::std::path::Path> + ToOwned + ?Sized, R: SmeltPyIgnored>(src: impl AsRef<::std::path::Path>, dst: &D, symlinks: bool, ignore: &dyn Fn(String, &SmeltList<String>) -> R, ignore_dangling_symlinks: bool, dirs_exist_ok: bool) -> Result<D::Owned, Box<dyn ::std::error::Error>> {
        Self::whole_tree(src.as_ref(), dst.as_ref(), SmeltPyTreeCopy { keeps_links: symlinks, ignores_dangling: ignore_dangling_symlinks, dirs_exist_ok }, Some(&|folder, names| ignore(folder, names).ignored()))?;
        Ok(dst.to_owned())
    }
    fn ignore_patterns(patterns: &[&dyn AsRef<str>]) -> ::std::rc::Rc<dyn Fn(String, &SmeltList<String>) -> SmeltPrimSet<String>> {
        let patterns: Vec<SmeltPyGlobPart> = patterns.iter().map(|pattern| SmeltPyGlobPart::new((*pattern).as_ref())).collect();
        ::std::rc::Rc::new(move |_folder, names| names.to_vec().into_iter().filter(|name| patterns.iter().any(|pattern| pattern.matches(name))).collect())
    }

    fn empty(folder: &::std::path::Path, ignores: bool) -> Result<(), Box<dyn ::std::error::Error>> {
        let entries = match ::std::fs::read_dir(folder).and_then(Iterator::collect::<::std::io::Result<Vec<_>>>) {
            Ok(entries) => entries,
            Err(_) if ignores => Vec::new(),
            Err(error) => return Err(smelt_py_os_error(&error, Some(Self::text(folder)), None)),
        };
        for entry in entries {
            let path = entry.path();
            let removed = if entry.file_type().is_ok_and(|kind| kind.is_dir()) { Self::empty(&path, ignores).and_then(|()| Self::done(::std::fs::remove_dir(&path), &path)) } else { Self::done(::std::fs::remove_file(&path), &path) };
            if let Err(error) = removed && !ignores { return Err(error); }
        }
        Ok(())
    }
    fn rmtree(path: &(impl AsRef<::std::path::Path> + SmeltPyRepr + ?Sized), ignore_errors: bool) -> Result<(), Box<dyn ::std::error::Error>> {
        let folder = path.as_ref();
        //~ The folder itself is told as the program gave it.
        let given = |error: &::std::io::Error| smelt_py_os_error_about(error, Some(Self::text(folder)), None, path.py_repr().starts_with("PosixPath("));
        let found = match folder.symlink_metadata() {
            Ok(found) => found,
            Err(_) if ignore_errors => return Ok(()),
            Err(error) => return Err(given(&error)),
        };
        if found.is_symlink() { return if ignore_errors { Ok(()) } else { Err(smelt_py_error(&["OSError", "Exception", "BaseException"], &format!("[Errno None] None: {}", path.py_repr()))) }; }
        if !found.is_dir() { return if ignore_errors { Ok(()) } else { Err(given(&::std::io::Error::from_raw_os_error(20))) }; }
        Self::empty(folder, ignore_errors)?;
        match ::std::fs::remove_dir(folder) { Err(error) if !ignore_errors => Err(given(&error)), _ => Ok(()) }
    }

    fn moved<D: AsRef<::std::path::Path> + ToOwned<Owned: SmeltPyTyped> + ?Sized>(src: impl AsRef<::std::path::Path>, dst: &D) -> Result<SmeltPyValue, Box<dyn ::std::error::Error>> {
        let (from, to) = (src.as_ref(), dst.as_ref());
        let (place, answer) = if to.is_dir() && (from.is_symlink() || !Self::is_same(from, to)) {
            let place = to.join(from.components().next_back().map(|last| last.as_os_str().to_owned()).unwrap_or_default());
            if place.symlink_metadata().is_ok() { return Err(Self::failed(&format!("Destination path '{}' already exists", place.display()))); }
            let answer = SmeltPyValue::Str(Self::text(&place));
            (place, Some(answer))
        } else {
            (to.to_owned(), None)
        };
        if ::std::fs::rename(from, &place).is_err() {
            if from.is_symlink() { Self::link_again(from, &place)?; Self::done(::std::fs::remove_file(from), from)?; }
            else if from.is_dir() {
                let whole = |path: &::std::path::Path| ::std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
                if whole(&place).starts_with(whole(from)) { return Err(Self::failed(&format!("Cannot move a directory '{}' into itself '{}'.", from.display(), to.display()))); }
                Self::whole_tree(from, &place, SmeltPyTreeCopy { keeps_links: true, ignores_dangling: false, dirs_exist_ok: false }, None)?;
                Self::rmtree(&Self::text(from), false)?;
            } else {
                Self::contents(&Self::text(from), &Self::text(&place), true).and_then(|()| Self::attributes(from, &place, true))?;
                Self::done(::std::fs::remove_file(from), from)?;
            }
        }
        Ok(answer.unwrap_or_else(|| dst.to_owned().into_py_value()))
    }

    fn which(cmd: &str) -> Option<String> { Self::which_in(cmd, &SmeltPyOs::getenv_or("PATH", "/bin:/usr/bin")) }
    fn which_in(cmd: &str, path: &str) -> Option<String> {
        use ::std::os::unix::fs::PermissionsExt;
        let runs = |file: &str| ::std::fs::metadata(file).is_ok_and(|found| !found.is_dir() && found.permissions().mode() & 0o111 != 0);
        if cmd.contains('/') { return runs(cmd).then(|| cmd.to_owned()); }
        if path.is_empty() { return None; }
        path.split(':').map(|folder| Self::text(::std::path::Path::new(folder).join(cmd))).find(|file| runs(file))
    }

    //~ Eight characters no other name in the folder has.
    fn random_name() -> String {
        use ::std::hash::BuildHasher;
        const LETTERS: &[u8; 37] = b"abcdefghijklmnopqrstuvwxyz0123456789_";
        let mut bits = ::std::collections::hash_map::RandomState::new().hash_one(::std::process::id());
        (0..8).map(|_| { let letter = LETTERS.get(usize::try_from(bits % 37).unwrap_or(0)).copied().unwrap_or(b'a'); bits /= 37; char::from(letter) }).collect()
    }
    fn gettempdir() -> Result<String, Box<dyn ::std::error::Error>> {
        thread_local! { static FOUND: ::std::cell::RefCell<Option<String>> = const { ::std::cell::RefCell::new(None) }; }
        if let Some(found) = FOUND.with_borrow(Clone::clone) { return Ok(found); }
        let named = ["TMPDIR", "TEMP", "TMP"].into_iter().filter_map(SmeltPyOs::getenv).filter(|folder| !folder.is_empty());
        let here = ::std::env::current_dir().map_or_else(|_| ".".to_owned(), Self::text);
        let tried: Vec<String> = named.chain(["/tmp", "/var/tmp", "/usr/tmp"].map(str::to_owned)).chain([here]).collect();
        for folder in &tried {
            let folder = ::std::path::absolute(folder).map_or_else(|_| folder.clone(), Self::text);
            let probe = ::std::path::Path::new(&folder).join(Self::random_name());
            if ::std::fs::File::create_new(&probe).is_ok() {
                let _ = ::std::fs::remove_file(&probe);
                FOUND.set(Some(folder.clone()));
                return Ok(folder);
            }
        }
        Err(smelt_py_os_error(&::std::io::Error::from_raw_os_error(2), None, None))
    }
    fn mkdtemp(suffix: &Option<String>, prefix: &Option<String>, dir: &Option<String>) -> Result<String, Box<dyn ::std::error::Error>> {
        use ::std::os::unix::fs::DirBuilderExt;
        let folder = match dir { Some(folder) => folder.clone(), None => Self::gettempdir()? };
        loop {
            let name = format!("{}{}{}", prefix.as_deref().unwrap_or("tmp"), Self::random_name(), suffix.as_deref().unwrap_or_default());
            let path = ::std::path::Path::new(&folder).join(name);
            match ::std::fs::DirBuilder::new().mode(0o700).create(&path) {
                Err(error) if error.kind() == ::std::io::ErrorKind::AlreadyExists => {}
                made => { Self::done(made, &path)?; return Self::done(::std::path::absolute(&path), &path).map(Self::text); }
            }
        }
    }
}
// @smelt:item-end

// @smelt:item SmeltPyTemporaryDirectory when py_temporary
/// `tempfile.TemporaryDirectory`: a folder that goes with the last name of it.
#[derive(Clone)]
#[allow(dead_code)]
struct SmeltPyTemporaryDirectory(::std::rc::Rc<SmeltPyTemporaryState>);

#[allow(dead_code)]
struct SmeltPyTemporaryState { name: String, ignores: bool, deletes: bool, is_kept: ::std::cell::Cell<bool> }

impl Drop for SmeltPyTemporaryState { fn drop(&mut self) { if self.is_kept.get() && self.deletes { let _ = ::std::fs::remove_dir_all(&self.name); } } }

#[allow(dead_code)]
impl SmeltPyTemporaryDirectory {
    fn create(suffix: &Option<String>, prefix: &Option<String>, dir: &Option<String>, ignore_cleanup_errors: bool, delete: bool) -> Result<Self, Box<dyn ::std::error::Error>> {
        let name = SmeltPyShutil::mkdtemp(suffix, prefix, dir)?;
        Ok(Self(::std::rc::Rc::new(SmeltPyTemporaryState { name, ignores: ignore_cleanup_errors, deletes: delete, is_kept: ::std::cell::Cell::new(true) })))
    }
    fn name(&self) -> String { self.0.name.clone() }
    fn exit(&self) -> Result<(), Box<dyn ::std::error::Error>> { if self.0.deletes { self.cleanup() } else { Ok(()) } }
    fn cleanup(&self) -> Result<(), Box<dyn ::std::error::Error>> {
        self.0.is_kept.set(false);
        if !::std::path::Path::new(&self.0.name).exists() { return Ok(()); }
        SmeltPyShutil::rmtree(&self.0.name, self.0.ignores)
    }
}
impl SmeltPyRepr for SmeltPyTemporaryDirectory { fn py_repr(&self) -> String { format!("<TemporaryDirectory {}>", self.0.name.py_repr()) } }
smelt_py_handle!(SmeltPyTemporaryDirectory, SmeltPyTemporaryState { name: String::new(), ignores: true, deletes: false, is_kept: ::std::cell::Cell::new(false) });
// @smelt:item-end
