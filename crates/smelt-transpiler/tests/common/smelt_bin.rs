//! The `smelt` executable the tests run.
//!
//! Cargo builds it for the tests of `smelt-transpiler`. The same suites built by
//! `smelt-parity-tests` have no such binary: they run the one `SMELT_BIN` names,
//! and refuse it when a source it was built from has changed since.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use super::{TestResult, workspace_root};

/// The `smelt` executable to run, checked once per process.
pub(crate) fn smelt_bin() -> TestResult<&'static Path> {
    static GIVEN: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    if let Some(built) = option_env!("CARGO_BIN_EXE_smelt") {
        return Ok(Path::new(built));
    }
    GIVEN
        .get_or_init(|| {
            let given = std::env::var_os("SMELT_BIN")
                .ok_or("SMELT_BIN is not set; run these tests through scripts/parity.sh")?;
            let bin = fs::canonicalize(&given)
                .map_err(|error| format!("SMELT_BIN ({}): {error}", given.display()))?;
            workspace_root()
                .map_err(Into::into)
                .and_then(|root| ensure_current(&bin, root, live_runtime().as_deref()))
                .map_err(|error| error.to_string())?;
            Ok(bin)
        })
        .as_deref()
        .map_err(|message| io::Error::other(message.clone()).into())
}

/// The runtime sources `smelt` reads at each run instead of the text built into
/// it, when `SMELT_RUNTIME_DIR` names them.
fn live_runtime() -> Option<PathBuf> {
    let dir = std::env::var_os("SMELT_RUNTIME_DIR").filter(|dir| !dir.is_empty())?;
    fs::canonicalize(dir).ok()
}

/// Refuses `bin` unless it was built from the checkout `root` and no source of it
/// is newer. Sources in `live` may be: `bin` reads those when it runs.
///
/// The sources are those Cargo lists in the dep-info file it writes beside the
/// binary, and their modification times are what Cargo itself decides by.
fn ensure_current(bin: &Path, root: &Path, live: Option<&Path>) -> TestResult {
    let refuse = |reason: String| -> TestResult {
        Err(io::Error::other(format!("{} {reason}; rebuild it", bin.display())).into())
    };
    let built = fs::metadata(bin)?.modified()?;
    let dep_info = bin.with_extension("d");
    let Ok(listed) = fs::read_to_string(&dep_info) else {
        return refuse(format!("has no dep-info file ({})", dep_info.display()));
    };
    let sources = dep_info_sources(&listed);
    if !sources.contains(&root.join("crates/smelt-transpiler/src/main.rs")) {
        return refuse(format!("was not built from {}", root.display()));
    }
    for source in sources {
        if live.is_some_and(|dir| source.starts_with(dir)) {
            continue;
        }
        let current = fs::metadata(&source)
            .and_then(|metadata| metadata.modified())
            .is_ok_and(|changed| changed <= built);
        if !current {
            return refuse(format!("is older than {}", source.display()));
        }
    }
    Ok(())
}

/// The prerequisites of the one rule in a Cargo dep-info file, whose paths
/// escape a space as `\ `.
fn dep_info_sources(text: &str) -> Vec<PathBuf> {
    let Some((_, listed)) = text.trim_end().split_once(": ") else {
        return Vec::new();
    };
    listed
        .replace("\\ ", "\0")
        .split(' ')
        .filter(|path| !path.is_empty())
        .map(|path| PathBuf::from(path.replace('\0', " ")))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::super::{TempProject, ensure};
    use super::*;

    /// A binary is current until a source it lists changes or goes away, unless it
    /// reads that source live, and only for the checkout it was built from.
    #[test]
    fn a_stale_smelt_is_refused() -> TestResult {
        let project = TempProject::new()?;
        let root = project.path().join("a checkout");
        let main = root.join("crates/smelt-transpiler/src/main.rs");
        let library = root.join("crates/smelt-mir/src/lib.rs");
        let bin = root.join("smelt");
        for file in [&main, &library] {
            fs::create_dir_all(file.parent().ok_or("no parent")?)?;
            fs::write(file, "")?;
        }
        fs::write(&bin, "")?;
        ensure(
            ensure_current(&bin, &root, None).is_err(),
            "a binary without dep-info was accepted",
        )?;
        let escaped = |path: &Path| path.display().to_string().replace(' ', "\\ ");
        fs::write(
            bin.with_extension("d"),
            format!(
                "{}: {} {}\n",
                escaped(&bin),
                escaped(&library),
                escaped(&main)
            ),
        )?;
        ensure_current(&bin, &root, None)?;
        ensure(
            ensure_current(&bin, project.path(), None).is_err(),
            "a binary of another checkout was accepted",
        )?;
        let later = SystemTime::now()
            .checked_add(Duration::from_secs(60))
            .ok_or("clock overflow")?;
        fs::File::options()
            .write(true)
            .open(&library)?
            .set_modified(later)?;
        ensure(
            ensure_current(&bin, &root, None).is_err(),
            "a binary older than one of its sources was accepted",
        )?;
        ensure_current(&bin, &root, library.parent())?;
        fs::remove_file(&library)?;
        ensure(
            ensure_current(&bin, &root, None).is_err(),
            "a binary whose source is gone was accepted",
        )
    }
}
