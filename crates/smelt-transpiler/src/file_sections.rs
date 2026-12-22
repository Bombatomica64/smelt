//! Library files and test files, counted apart.
//!
//! Both type-preservation reports (`smelt-unknown-report`, `typedness-report`)
//! show their totals for a program's library files and for its test files: users
//! ship the first, so the project goal (`docs/zero-avoidable-erasure.md`) is
//! judged on them.
//!
//! # What a test file is
//!
//! The file the manifest's `[sources] test-globs` selected, which is how `smelt
//! build` found it. The build marks it (`ManifestSource::is_test`) and writes
//! the mark into both sidecars, so the reports never guess from a file name
//! (date-fns names every spec `test.ts`, which no `*.test.*` rule matches).
//! A helper only tests import is not selected by a glob, so it counts as a
//! library file.
//!
//! # Groups
//!
//! `--group NAME=GLOB` divides both kinds further (es-toolkit's `compat/` from
//! the rest). The globs are the manifest's, matched against manifest-relative
//! paths; a name given twice joins its globs. A file belongs to the first
//! group one of whose globs matches it, so the groups and `ungrouped` always
//! add up to the kind's total.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use serde::{Deserialize, Serialize};

use crate::{
    lowering::LoweredSources,
    source_files::{exclusion_base, manifest_relative_path, path_matches_glob},
};

/// Which kind of file a source is.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum FileKind {
    /// Everything the manifest's `test-globs` did not select.
    Library,
    /// A file the manifest's `test-globs` selected.
    Test,
}

impl FileKind {
    /// The kind's name in a report.
    const fn label(self) -> &'static str {
        match self {
            Self::Library => "library",
            Self::Test => "test",
        }
    }
}

/// The kind of every source of a build, by manifest-relative path (`/`
/// separators), as both sidecars name files.
pub(crate) type SourceFiles = BTreeMap<String, FileKind>;

/// The kind of every module `krate` was lowered from.
pub(crate) fn source_files(
    krate: &smelt_hir::Crate,
    sources: &LoweredSources,
    manifest_dir: &Path,
) -> SourceFiles {
    let base = exclusion_base(manifest_dir);
    krate
        .modules
        .iter()
        .map(|module| {
            let relative = manifest_relative_path(Path::new(&module.source.path), &base);
            (
                display_relative(&relative),
                sources.kind(module.source.file),
            )
        })
        .collect()
}

/// Render a relative path with `/` separators.
pub(crate) fn display_relative(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// The name of the rest of a kind once groups are taken out of it.
const UNGROUPED: &str = "ungrouped";

/// The `--group NAME=GLOB` flags of one report run.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Groups<'flags> {
    /// Each flag's name and glob, in command-line order.
    flags: &'flags [(String, String)],
}

impl<'flags> Groups<'flags> {
    /// The groups of `flags`, over the measured `files`.
    ///
    /// # Errors
    ///
    /// When a group takes the reserved name [`UNGROUPED`], or selects no
    /// measured file: its zero would read as a goal met, not as a mistyped glob.
    pub(crate) fn new<'file>(
        flags: &'flags [(String, String)],
        files: impl IntoIterator<Item = &'file str>,
    ) -> Result<Self, String> {
        let groups = Self { flags };
        let used = files
            .into_iter()
            .filter_map(|file| groups.of(file))
            .collect::<BTreeSet<_>>();
        for name in groups.names() {
            if name == UNGROUPED {
                return Err(format!(
                    "--group: `{UNGROUPED}` names the files in no group"
                ));
            }
            if !used.contains(name) {
                return Err(format!(
                    "--group `{name}` selects no measured file; its globs match paths relative \
                     to the manifest"
                ));
            }
        }
        Ok(groups)
    }

    /// The group `file` belongs to, if any.
    fn of(self, file: &str) -> Option<&'flags str> {
        self.flags
            .iter()
            .find(|(_, glob)| path_matches_glob(Path::new(file), glob))
            .map(|(name, _)| name.as_str())
    }

    /// The name of the group `file` is in, [`UNGROUPED`] for none.
    pub(crate) fn name_of(self, file: &str) -> &'flags str {
        self.of(file).unwrap_or(UNGROUPED)
    }

    /// Every group name once, in command-line order.
    fn names(self) -> Vec<&'flags str> {
        let mut names: Vec<&str> = Vec::new();
        for (name, _) in self.flags {
            if !names.contains(&name.as_str()) {
                names.push(name);
            }
        }
        names
    }

    /// The report's sections: each kind whole and, when there are groups, each
    /// kind's groups and what no group took.
    pub(crate) fn sections(self) -> Vec<Section<'flags>> {
        let mut sections = Vec::new();
        for kind in [FileKind::Library, FileKind::Test] {
            let section = |part| Section {
                groups: self,
                kind,
                part,
            };
            sections.push(section(Part::Whole));
            if !self.flags.is_empty() {
                sections.extend(
                    self.names()
                        .into_iter()
                        .map(|name| section(Part::Group(name))),
                );
                sections.push(section(Part::Ungrouped));
            }
        }
        sections
    }
}

/// How much of a kind a section covers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Part<'flags> {
    /// All of it.
    Whole,
    /// One group's files.
    Group(&'flags str),
    /// The files in no group.
    Ungrouped,
}

/// A set of files one report row covers.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Section<'flags> {
    /// The groups dividing the run's files.
    groups: Groups<'flags>,
    /// The kind of file covered.
    kind: FileKind,
    /// How much of the kind.
    part: Part<'flags>,
}

impl Section<'_> {
    /// Whether the section covers `file`, of kind `kind`.
    pub(crate) fn covers(&self, file: &str, kind: FileKind) -> bool {
        kind == self.kind
            && match self.part {
                Part::Whole => true,
                Part::Group(name) => self.groups.of(file) == Some(name),
                Part::Ungrouped => self.groups.of(file).is_none(),
            }
    }

    /// The row's name: `library`, `library: compat`, `library: ungrouped`.
    pub(crate) fn label(&self) -> String {
        let kind = self.kind.label();
        match self.part {
            Part::Whole => kind.to_owned(),
            Part::Group(name) => format!("{kind}: {name}"),
            Part::Ungrouped => format!("{kind}: {UNGROUPED}"),
        }
    }
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "a test fails fast on what it set up")]
mod tests {
    use super::*;

    /// `--group` flags from `(name, glob)` pairs.
    fn flags(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(name, glob)| ((*name).to_owned(), (*glob).to_owned()))
            .collect()
    }

    /// Groups partition a kind: an overlapping glob does not count a file
    /// twice, a name given twice joins its globs, and `ungrouped` is the rest.
    #[test]
    fn groups_partition_each_kind() {
        let files = [
            ("src/compat/a.ts", FileKind::Library),
            ("src/compat/a.spec.ts", FileKind::Test),
            ("src/legacy/b.ts", FileKind::Library),
            ("src/c.ts", FileKind::Library),
        ];
        let flags = flags(&[
            ("old", "src/compat/**"),
            ("all", "src/*/*"),
            ("old", "src/legacy/**"),
        ]);
        let covered = |label: &str| {
            let groups = Groups { flags: &flags };
            groups
                .sections()
                .into_iter()
                .filter(|section| section.label() == label)
                .flat_map(|section| {
                    files
                        .iter()
                        .filter(move |(file, kind)| section.covers(file, *kind))
                })
                .map(|(file, _)| *file)
                .collect::<Vec<_>>()
        };
        assert_eq!(covered("library").len(), 3);
        assert_eq!(covered("library: old"), ["src/compat/a.ts"]);
        assert_eq!(covered("library: all"), ["src/legacy/b.ts"]);
        assert_eq!(covered("library: ungrouped"), ["src/c.ts"]);
        assert_eq!(covered("test: old"), ["src/compat/a.spec.ts"]);
    }

    /// A glob that selects nothing is an error, never a section of zeros.
    #[test]
    fn a_group_of_no_file_is_refused() {
        let files = ["src/compat/a.ts"];
        let mistyped = flags(&[("compat", "compat/**")]);
        let empty = Groups::new(&mistyped, files).expect_err("selects nothing");
        assert!(
            empty.contains("`compat` selects no measured file"),
            "{empty}"
        );
        let reserved = flags(&[("ungrouped", "src/**")]);
        let refused = Groups::new(&reserved, files).expect_err("reserved name");
        assert!(refused.contains("names the files in no group"), "{refused}");
        assert!(Groups::new(&flags(&[("compat", "src/compat/**")]), files).is_ok());
    }
}
