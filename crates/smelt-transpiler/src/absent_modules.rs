//! The modules an `import(..)` asks for that Node would not find either.
//!
//! `try { await import("./optional") } catch {}` is ordinary code: Node rejects
//! the promise, and so does the generated program, with Node's code and
//! message. That holds only where nothing is there to find. A module that
//! exists and that Smelt cannot read stays an error of the build, because
//! running on without it would be silently wrong.
//!
//! Node's message has the absolute paths of the importer and of what it looked
//! for; the generated one has them from the manifest's directory, so that a
//! build does not hold the path it was made at.

use std::path::{Component, Path, PathBuf};

use smelt_frontend_ts::AbsentModule;

use crate::sound::{bare_package_name, installed_package_dir};

/// What Node rejects `import(specifier)` in the module at `importer` with, when
/// it finds nothing by that name. `root` is the manifest's directory.
pub(crate) fn absent_module(importer: &Path, root: &Path, specifier: &str) -> Option<AbsentModule> {
    let from = importer.parent().unwrap_or(importer);
    let shown = |path: &Path| {
        path.strip_prefix(root)
            .unwrap_or(path)
            .display()
            .to_string()
    };
    let not_found = |what: &str, name: &str| AbsentModule {
        code: "ERR_MODULE_NOT_FOUND",
        message: format!(
            "Cannot find {what} '{name}' imported from {}",
            shown(importer)
        ),
    };
    if specifier.starts_with('/') || is_relative(specifier) {
        // A query or an escape is no part of the file's name.
        let path = plain_path(&from.join(specifier));
        return (!specifier.contains(['?', '#', '%']) && !path.exists())
            .then(|| not_found("module", &shown(&path)));
    }
    if smelt_stdlib::is_node_module(specifier) {
        return None;
    }
    if specifier.starts_with("node:") {
        return Some(AbsentModule {
            code: "ERR_UNKNOWN_BUILTIN_MODULE",
            message: format!("No such built-in module: {specifier}"),
        });
    }
    // Another scheme, an import map of the package, or no name at all.
    if specifier.is_empty() || specifier.starts_with('#') || specifier.contains([':', '%', '\\']) {
        return None;
    }
    let package = bare_package_name(specifier);
    installed_package_dir(from, &package)
        .is_none()
        .then(|| not_found("package", &package))
}

/// Whether `specifier` starts at the importer's directory.
fn is_relative(specifier: &str) -> bool {
    matches!(specifier, "." | "..") || specifier.starts_with("./") || specifier.starts_with("../")
}

/// `path` without its `.` and `..`, which need not exist.
fn plain_path(path: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                plain.pop();
            }
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => {
                plain.push(component);
            }
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::absent_module;

    /// A project with `src/main.ts`, `src/data.json` and an installed package,
    /// removed when the test ends.
    struct Project(PathBuf);

    impl Project {
        fn new() -> std::io::Result<Self> {
            let root = std::env::temp_dir().join(format!("smelt-absent-{}", std::process::id()));
            fs::create_dir_all(root.join("src/part"))?;
            fs::create_dir_all(root.join("node_modules/@scope/here"))?;
            fs::write(root.join("src/data.json"), "{}")?;
            fs::write(root.join("node_modules/@scope/here/package.json"), "{}")?;
            Ok(Self(root))
        }

        /// Check the error `import(specifier)` in `src/main.ts` is rejected with.
        fn expect(&self, specifier: &str, rejected: Option<(&str, &str)>) -> std::io::Result<()> {
            let absent = absent_module(&self.0.join("src/main.ts"), &self.0, specifier);
            let found = absent
                .as_ref()
                .map(|module| (module.code, module.message.as_str()));
            if found == rejected {
                return Ok(());
            }
            Err(std::io::Error::other(format!(
                "{specifier}: {found:?} in place of {rejected:?}"
            )))
        }
    }

    impl Drop for Project {
        fn drop(&mut self) {
            drop(fs::remove_dir_all(&self.0));
        }
    }

    #[test]
    fn only_what_is_nowhere_is_absent() -> std::io::Result<()> {
        let project = Project::new()?;
        for (specifier, code, message) in [
            (
                "./gone.ts",
                "ERR_MODULE_NOT_FOUND",
                "Cannot find module 'src/gone.ts' imported from src/main.ts",
            ),
            (
                "@scope/gone/part",
                "ERR_MODULE_NOT_FOUND",
                "Cannot find package '@scope/gone' imported from src/main.ts",
            ),
            (
                "node:gone",
                "ERR_UNKNOWN_BUILTIN_MODULE",
                "No such built-in module: node:gone",
            ),
        ] {
            project.expect(specifier, Some((code, message)))?;
        }
        // Node finds each of these, or looks for it by a rule of its own.
        for specifier in [
            "./data.json",
            "./part",
            "./gone.ts?query",
            "@scope/here",
            "@scope/here/part",
            "fs",
            "node:fs",
            "node:sqlite",
            "#internal",
            "data:text/javascript,1",
        ] {
            project.expect(specifier, None)?;
        }
        Ok(())
    }
}
