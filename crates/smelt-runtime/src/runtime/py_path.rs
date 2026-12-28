// @smelt:item SmeltPyPath when py_path
/// A Python path retains parent components until resolution touches the filesystem.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
struct SmeltPyPath(::std::path::PathBuf);

#[allow(dead_code)]
impl SmeltPyPath {
    fn new(text: &str) -> Self {
        Self::normalized(::std::path::Path::new(text))
    }

    fn normalized(path: &::std::path::Path) -> Self {
        Self(path.components().filter(|part| *part != ::std::path::Component::CurDir).collect())
    }

    fn text(&self) -> String {
        if self.0.as_os_str().is_empty() { ".".to_owned() } else { self.0.to_string_lossy().replace(::std::path::MAIN_SEPARATOR, "/") }
    }

    fn join(&self, other: &Self) -> Self {
        Self(self.0.join(&other.0))
    }

    fn parent(&self) -> Self {
        self.0.parent().map_or_else(|| self.clone(), |parent| Self(parent.to_owned()))
    }

    fn name(&self) -> String {
        match self.0.components().next_back() {
            Some(::std::path::Component::Normal(name)) => name.to_string_lossy().into_owned(),
            Some(::std::path::Component::ParentDir) => "..".to_owned(),
            _ => String::new(),
        }
    }

    fn relative(&self, root: &Self) -> Result<Self, Box<dyn ::std::error::Error>> {
        self.0.strip_prefix(&root.0).map(Self::normalized).map_err(|_| smelt_py_value_error(&format!("'{}' is not in the subpath of '{}'", self.text(), root.text())))
    }

    fn path(&self) -> &::std::path::Path {
        if self.0.as_os_str().is_empty() { ::std::path::Path::new(".") } else { &self.0 }
    }

    fn is_dir(&self) -> bool { self.path().is_dir() }
    fn is_file(&self) -> bool { self.path().is_file() }
    fn exists(&self) -> bool { self.path().exists() }

    fn resolve(&self) -> Result<Self, Box<dyn ::std::error::Error>> {
        let mut path = ::std::env::current_dir()?;
        for component in self.0.components() {
            if component == ::std::path::Component::ParentDir {
                path.pop();
            } else {
                path.push(component);
                if let Ok(actual) = path.canonicalize() { path = actual; }
            }
        }
        Ok(Self(path))
    }

    fn entries(&self) -> Result<SmeltList<Self>, Box<dyn ::std::error::Error>> {
        let entries = ::std::fs::read_dir(self.path())?.map(|entry| entry.map(|file| Self(self.0.join(file.file_name())))).collect::<::std::io::Result<Vec<_>>>()?;
        Ok(entries.into())
    }

    fn read(&self) -> Result<String, Box<dyn ::std::error::Error>> {
        Ok(Self::newlines(&::std::fs::read_to_string(self.path())?))
    }

    fn read_lossy(&self) -> Result<String, Box<dyn ::std::error::Error>> {
        Ok(Self::newlines(&String::from_utf8_lossy(&::std::fs::read(self.path())?)))
    }

    fn newlines(text: &str) -> String {
        text.replace("\r\n", "\n").replace('\r', "\n")
    }
}

// @smelt:item-end
