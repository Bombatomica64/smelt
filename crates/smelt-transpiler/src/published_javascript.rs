//! The JavaScript an installed package is published as.
//!
//! A package without a TypeScript source is compiled from the file Node runs, with
//! the types of the declarations beside it
//! (`smelt_frontend_ts::published_module_text`).

use std::{
    collections::HashSet,
    fs, io,
    path::{Component, Path, PathBuf},
};

use smelt_frontend_ts::Reached;
use smelt_ts_types::UntypedPlace;

use crate::manifest::ManifestSource;

/// The extensions of JavaScript, each with that of the declarations of such a file.
const DECLARATIONS: [(&str, &str); 3] = [("js", "d.ts"), ("mjs", "d.mts"), ("cjs", "d.cts")];

/// Whether `path` is JavaScript of an installed package.
pub(crate) fn is_published(path: &Path) -> bool {
    declaration_extension(path).is_some() && is_installed(path)
}

/// Whether `path` is in an installed package.
pub(crate) fn is_installed(path: &Path) -> bool {
    path.components()
        .any(|component| component == Component::Normal("node_modules".as_ref()))
}

/// The module in the file at `path`, which [`is_published`].
pub(crate) fn module_text(path: &Path) -> io::Result<String> {
    let javascript = fs::read_to_string(path)?;
    let declarations = [declaration_extension(path), Some("d.ts")]
        .into_iter()
        .flatten()
        .find_map(|extension| fs::read_to_string(path.with_extension(extension)).ok());
    Ok(smelt_frontend_ts::published_module_text(
        &javascript,
        declarations.as_deref(),
    ))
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
            published: source.published,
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
    for source in sources.iter_mut().filter(|source| source.published) {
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
    let own = sources.iter().filter(|source| !source.published);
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

/// The extension of the declarations of the JavaScript at `path`, if it is that.
fn declaration_extension(path: &Path) -> Option<&'static str> {
    let written = path.extension()?.to_str()?;
    let found = DECLARATIONS.iter().find(|(code, _)| *code == written)?;
    Some(found.1)
}
