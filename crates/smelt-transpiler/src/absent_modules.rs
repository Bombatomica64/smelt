//! The modules an `import(..)` or a `require(..)` asks for that Node would not
//! find either.
//!
//! `try { await import("./optional") } catch {}` is ordinary code: Node rejects
//! the promise, or throws from the `require`, and so does the generated program,
//! with Node's code and message. That holds only where nothing is there to find. A module that
//! exists and that Smelt cannot read stays an error of the build, because
//! running on without it would be silently wrong.
//!
//! Node's message has the absolute paths of the importer and of what it looked
//! for; the generated one has them from the manifest's directory, so that a
//! build does not hold the path it was made at.

use std::path::{Component, Path, PathBuf};

use smelt_frontend_ts::{AbsentError, AbsentModule};

use crate::sound::{bare_package_name, installed_package_dir};

/// What Node says of `specifier` in the module at `importer`, when it finds
/// nothing by that name. `root` is the manifest's directory.
pub(crate) fn absent_module(importer: &Path, root: &Path, specifier: &str) -> Option<AbsentModule> {
    let from = importer.parent().unwrap_or(importer);
    let shown = |path: &Path| {
        path.strip_prefix(root)
            .unwrap_or(path)
            .display()
            .to_string()
    };
    let of_import = |what: &str, name: &str| AbsentError {
        code: "ERR_MODULE_NOT_FOUND",
        message: format!(
            "Cannot find {what} '{name}' imported from {}",
            shown(importer)
        ),
        required_by: None,
    };
    let required = || AbsentError {
        code: "MODULE_NOT_FOUND",
        message: format!(
            "Cannot find module '{specifier}'\nRequire stack:\n- {}",
            shown(importer)
        ),
        required_by: Some(shown(importer)),
    };
    if specifier.starts_with('/') || is_relative(specifier) {
        let path = plain_path(&from.join(specifier));
        // A query or an escape is no part of the file's name in a URL.
        let is_url = specifier.contains(['?', '#', '%']);
        return (!path.exists()).then(|| AbsentModule {
            imported: (!is_url).then(|| of_import("module", &shown(&path))),
            required: (!is_completed(&path)).then(required),
        });
    }
    if smelt_stdlib::is_node_module(specifier) {
        return None;
    }
    if specifier.starts_with("node:") {
        let unknown = AbsentError {
            code: "ERR_UNKNOWN_BUILTIN_MODULE",
            message: format!("No such built-in module: {specifier}"),
            required_by: None,
        };
        return Some(AbsentModule {
            imported: Some(unknown.clone()),
            required: Some(unknown),
        });
    }
    // Another scheme, an import map of the package, or no name at all.
    if specifier.is_empty() || specifier.starts_with('#') || specifier.contains([':', '%', '\\']) {
        return None;
    }
    let package = bare_package_name(specifier);
    installed_package_dir(from, &package)
        .is_none()
        .then(|| AbsentModule {
            imported: Some(of_import("package", &package)),
            required: Some(required()),
        })
}

/// Whether `path` names a file once `require` adds an extension.
fn is_completed(path: &Path) -> bool {
    ["js", "json", "node"].iter().any(|extension| {
        let mut name = path.as_os_str().to_owned();
        name.push(".");
        name.push(extension);
        Path::new(&name).exists()
    })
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
            let root = std::env::temp_dir().join(format!(
                "smelt-absent-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            fs::create_dir_all(root.join("src/part"))?;
            fs::create_dir_all(root.join("node_modules/@scope/here"))?;
            fs::write(root.join("src/data.json"), "{}")?;
            fs::write(root.join("node_modules/@scope/here/package.json"), "{}")?;
            Ok(Self(root))
        }

        /// Check the error `require(specifier)` in `src/main.ts` throws.
        fn expect_required(&self, specifier: &str, code: Option<&str>) -> std::io::Result<()> {
            let absent = absent_module(&self.0.join("src/main.ts"), &self.0, specifier);
            let found = absent.and_then(|module| module.required);
            if found.as_ref().map(|error| error.code) == code {
                return Ok(());
            }
            Err(std::io::Error::other(format!(
                "{specifier}: {found:?} in place of {code:?}"
            )))
        }

        /// Check the error `import(specifier)` in `src/main.ts` is rejected with.
        fn expect(&self, specifier: &str, rejected: Option<(&str, &str)>) -> std::io::Result<()> {
            let absent = absent_module(&self.0.join("src/main.ts"), &self.0, specifier);
            let found = absent
                .as_ref()
                .and_then(|module| module.imported.as_ref())
                .map(|error| (error.code, error.message.as_str()));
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

    #[test]
    fn a_require_adds_an_extension_and_an_import_does_not() -> std::io::Result<()> {
        let project = Project::new()?;
        project.expect_required("./gone", Some("MODULE_NOT_FOUND"))?;
        project.expect_required("@scope/gone", Some("MODULE_NOT_FOUND"))?;
        project.expect_required("node:gone", Some("ERR_UNKNOWN_BUILTIN_MODULE"))?;
        for found in ["./data", "./data.json", "@scope/here", "fs"] {
            project.expect_required(found, None)?;
        }
        project.expect(
            "./data",
            Some((
                "ERR_MODULE_NOT_FOUND",
                "Cannot find module 'src/data' imported from src/main.ts",
            )),
        )
    }
}
