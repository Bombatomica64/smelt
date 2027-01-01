//! The JavaScript an installed package is published as.
//!
//! A package without a TypeScript source is compiled from the file Node runs, with
//! the types of the declarations beside it
//! (`smelt_frontend_ts::published_module_text`).

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    io::{self, Write as _},
    path::{Component, Path, PathBuf},
};

use smelt_frontend_ts::Reached;
use smelt_ts_types::UntypedPlace;

use crate::manifest::ManifestSource;

/// The extensions of JavaScript.
const JAVASCRIPT: [&str; 3] = ["js", "mjs", "cjs"];

/// Whether `path` is JavaScript of an installed package.
pub(crate) fn is_published(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| JAVASCRIPT.contains(&extension))
        && is_installed(path)
}

/// Whether `path` is in an installed package.
pub(crate) fn is_installed(path: &Path) -> bool {
    path.components()
        .any(|component| component == Component::Normal("node_modules".as_ref()))
}

/// Where the types of a published file are declared.
#[derive(Debug, Clone)]
pub(crate) struct Declarations {
    /// The declaration file, if there is one.
    file: Option<PathBuf>,
    /// Where the type checker sees the module: as the source of its declarations, so that
    /// what these import by a path, and who imports them, find each other.
    pub(crate) place: PathBuf,
}

impl Declarations {
    /// The types in the declaration file at `file`.
    pub(crate) fn in_file(file: PathBuf) -> Self {
        let name = file.display().to_string();
        let source = [(".d.ts", ".ts"), (".d.mts", ".mts"), (".d.cts", ".cts")]
            .iter()
            .find_map(|(declared, code)| Some(format!("{}{code}", name.strip_suffix(declared)?)));
        Self {
            place: source.map_or_else(|| file.clone(), PathBuf::from),
            file: Some(file),
        }
    }

    /// No types, for a module that would have had them at `place`.
    pub(crate) fn missing(place: &Path) -> Self {
        Self {
            file: None,
            place: place.with_extension("ts"),
        }
    }

    /// These types at a place none of `others` has: the same file can declare what a
    /// package has for `import` and for `require`.
    fn apart_from(mut self, others: &HashMap<PathBuf, Self>) -> Self {
        let is_taken = |place: &Path| others.values().any(|other| other.place == place);
        let alone = self.place.clone();
        let mut count = 2_usize;
        while is_taken(&self.place) {
            self.place = alone.with_extension(format!("{count}.ts"));
            count = count.saturating_add(1);
        }
        self
    }

    /// The module in the published file at `path`, with these types.
    pub(crate) fn module_text(&self, path: &Path) -> io::Result<String> {
        // A module that is all types has no code.
        let javascript = if path == self.place {
            String::new()
        } else {
            fs::read_to_string(path)?
        };
        let declared = self.file.as_ref().map(fs::read_to_string).transpose()?;
        Ok(smelt_frontend_ts::published_module_text(
            &javascript,
            declared.as_deref(),
        ))
    }
}

/// The published files found so far, each with where its types are declared.
#[derive(Debug, Default)]
pub(crate) struct Published(HashMap<PathBuf, Declarations>);

impl Published {
    /// Where the types of the file at `path` are declared, if it is a published one.
    pub(crate) fn declarations(&self, path: &Path) -> Option<Declarations> {
        self.0.get(path).cloned()
    }

    /// Note the file at `path`, if it is one not seen before, with what `find` says.
    pub(crate) fn note(&mut self, path: &Path, find: impl FnOnce() -> Declarations) {
        if is_published(path) && !self.0.contains_key(path) {
            let apart = find().apart_from(&self.0);
            self.0.insert(path.to_path_buf(), apart);
        }
    }

    /// Note the declaration file at `file`, which has no code. The path of its module.
    pub(crate) fn note_types(&mut self, file: PathBuf) -> PathBuf {
        let types = Declarations::in_file(file);
        let place = types.place.clone();
        self.0.entry(place.clone()).or_insert(types);
        place
    }
}

/// Say which packages of `sources` have code without declared types.
pub(crate) fn report_undeclared(sources: &[ManifestSource]) {
    let mut undeclared = BTreeMap::<String, Vec<String>>::new();
    for source in sources {
        if (source.published.as_ref()).is_some_and(|declared| declared.file.is_none())
            && let Some((package, file)) = package_file(&source.canonical)
        {
            undeclared.entry(package).or_default().push(file);
        }
    }
    for (package, files) in undeclared {
        let others = match files.len() {
            0 | 1 => String::new(),
            count => format!(" and {} more", count.saturating_sub(1)),
        };
        let first = files.first().map_or("", String::as_str);
        // A note that cannot be written is no reason to stop the build.
        let _ignored = writeln!(
            io::stderr().lock(),
            "note: \"{package}\" declares no types for {first}{others}: what it gives there is any"
        );
    }
}

/// The package that the file at `path` is installed in, and its path there.
fn package_file(path: &Path) -> Option<(String, String)> {
    let whole = path.display().to_string().replace('\\', "/");
    let (_, inside) = whole.rsplit_once("/node_modules/")?;
    let package = crate::sound::bare_package_name(inside);
    let file = inside.strip_prefix(&package)?.trim_start_matches('/');
    Some((package, file.to_owned()))
}

/// Leave out of `sources`, which are a whole program, the code of packages that nothing
/// reaches (`smelt_frontend_ts::reached_code`).
pub(crate) fn keep_reached(sources: &mut Vec<ManifestSource>) {
    let evaluated = evaluated_sources(sources);
    let modules: Vec<_> = sources
        .iter()
        .filter(|source| source.lang.is_typescript())
        .map(|source| smelt_frontend_ts::ProgramModule {
            path: source.path.display().to_string(),
            source: &source.source,
            published: source.published.is_some(),
            evaluated: evaluated.contains(&source.canonical),
            imports: source
                .resolved_imports
                .iter()
                .map(|import| {
                    let target = import.target.display().to_string();
                    (import.specifier.as_str(), import.by, target)
                })
                .collect(),
        })
        .collect();
    let mut reached = smelt_frontend_ts::reached_code(&modules).into_iter();
    drop(modules);
    sources.retain_mut(|source| {
        if !source.lang.is_typescript() {
            return true;
        }
        match reached.next() {
            Some(Reached::Nothing) => false,
            Some(Reached::Part(text)) => {
                source.source = text;
                true
            }
            Some(Reached::Whole) | None => true,
        }
    });
}

/// Write `any` at each of `places` in the one of `sources` it is in.
pub(crate) fn forget_types(sources: &mut [ManifestSource], mut places: Vec<UntypedPlace>) {
    // From the last one: a place stays where it is when one behind it is written.
    places.sort_by_key(|place| std::cmp::Reverse(place.start));
    for source in sources
        .iter_mut()
        .filter(|source| source.published.is_some())
    {
        let path = source.path.display().to_string();
        for place in places.iter().filter(|place| place.path == path) {
            let any = if place.start == place.end {
                ": any"
            } else {
                "any"
            };
            source.source.replace_range(place.range(), any);
        }
    }
}

/// The canonical paths of the modules that running `sources` can evaluate.
fn evaluated_sources(sources: &[ManifestSource]) -> HashSet<PathBuf> {
    let index = crate::manifest::source_index(sources);
    let own = sources.iter().filter(|source| source.published.is_none());
    let mut evaluated: HashSet<PathBuf> = own.map(|source| source.canonical.clone()).collect();
    let mut pending: Vec<PathBuf> = evaluated.iter().cloned().collect();
    while let Some(path) = pending.pop() {
        let Some(source) = index
            .get(path.as_path())
            .and_then(|place| sources.get(*place))
        else {
            continue;
        };
        for next in source
            .evaluated_imports
            .iter()
            .chain(&source.loaded_imports)
        {
            if evaluated.insert(next.clone()) {
                pending.push(next.clone());
            }
        }
    }
    evaluated
}
