//! Prerequisite probing for tests that need a real external tool.
//!
//! Sandbox-backed tests need a real hard-sandbox backend (`bwrap` plus
//! `prlimit`) and a real guest runtime (`node`, `tsc`, `python3`) present on the
//! host, and the end-to-end tests compare against real Node and `CPython`.
//! Developer machines routinely lack some of them, so these tests are written
//! to skip when a prerequisite is missing. Every such skip goes through
//! [`missing_prerequisite`], whatever crate the test lives in.
//!
//! The problem is that a skip spelled `return Ok(())` is indistinguishable from
//! a pass. That is how the sandbox — the fail-closed security boundary — came to
//! report green in CI while never executing a single guest process (see gap 3 of
//! `test-coverage-analysis.md` (in git history)).
//!
//! This module makes the skip *observable* and lets CI *forbid* it:
//!
//! - Every skip prints a `SKIP` notice naming the test and the missing
//!   prerequisite, so a local run says what it did not check.
//! - Setting [`REQUIRE_SANDBOX_ENV`] turns a missing prerequisite into a test
//!   failure. CI sets it, so the tier can never silently rot again.
//!
//! It also centralizes executable discovery. The previous per-test helpers only
//! probed hardcoded absolute paths such as `/usr/bin/node`, which never match a
//! runner that installs toolchains elsewhere (GitHub's `setup-node` puts Node
//! under the hosted tool cache). [`locate_executable`] searches `PATH` first.
//!
//! ## Testability
//!
//! The environment is read in exactly one place ([`sandbox_required`]) and every
//! decision below it is a pure function of that boolean. Tests therefore never
//! mutate process environment — which `unsafe_code = "deny"` forbids anyway, and
//! which would be racy under the threaded test runner.

use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
};

/// Environment variable that forbids skipping a test for a missing tool.
///
/// Set it to any value other than `0`, `false`, `no`, `off`, or the empty string
/// to make a missing prerequisite fail instead of skip. The value is matched
/// case-insensitively, ignoring surrounding whitespace.
pub const REQUIRE_SANDBOX_ENV: &str = "SMELT_REQUIRE_SANDBOX";

/// Reports whether tool-backed tests are forbidden from skipping.
///
/// This is the only reader of the process environment in this module.
#[must_use]
pub fn sandbox_required() -> bool {
    required_from(std::env::var_os(REQUIRE_SANDBOX_ENV).as_deref())
}

/// Decides strict mode from a raw environment value.
///
/// Split out from [`sandbox_required`] so the falsy-spelling table can be tested
/// without mutating the environment.
fn required_from(value: Option<&OsStr>) -> bool {
    value.is_some_and(|raw| {
        let text = raw.to_string_lossy().to_ascii_lowercase();
        !matches!(text.trim(), "" | "0" | "false" | "no" | "off")
    })
}

/// Records a missing test prerequisite, skipping or failing per environment.
///
/// Returns `Ok(())` so a caller can `return` it directly as a skip, unless
/// [`REQUIRE_SANDBOX_ENV`] is set, in which case it returns a descriptive error.
/// The error type is generic so one call site works both in tests returning
/// `Result<(), String>` and tests returning `Result<(), Box<dyn Error>>`.
///
/// # Errors
///
/// Returns an error naming the test and the missing prerequisite whenever
/// [`sandbox_required`] holds.
pub fn missing_prerequisite<E>(test: &str, requirement: &str) -> Result<(), E>
where
    E: From<String>,
{
    match prerequisite_outcome(sandbox_required(), test, requirement) {
        Ok(notice) => {
            report_skip(&notice);
            Ok(())
        }
        Err(failure) => Err(E::from(failure)),
    }
}

/// Builds the skip notice, or the failure message when skipping is forbidden.
///
/// Pure so both branches are directly testable.
fn prerequisite_outcome(required: bool, test: &str, requirement: &str) -> Result<String, String> {
    if required {
        return Err(format!(
            "{test}: required prerequisite is unavailable: {requirement}. \
             {REQUIRE_SANDBOX_ENV} is set, so skipping is not permitted — install \
             the prerequisite or unset {REQUIRE_SANDBOX_ENV}"
        ));
    }
    Ok(format!(
        "SKIP {test}: {requirement} (set {REQUIRE_SANDBOX_ENV}=1 to make this a failure)"
    ))
}

/// Writes a skip notice to the test log.
#[expect(
    clippy::print_stderr,
    reason = "a skip notice must reach the test log; an invisible skip is the defect this module exists to remove"
)]
pub(crate) fn report_skip(notice: &str) {
    eprintln!("{notice}");
}

/// Locates an executable on `PATH`, then at explicit fallback paths.
///
/// `PATH` is searched first so a runner-installed toolchain wins over a distro
/// package. `fallbacks` keeps absolute paths working on hosts with a trimmed
/// `PATH`.
#[must_use]
pub fn locate_executable(name: &str, fallbacks: &[&str]) -> Option<PathBuf> {
    search_path(name).or_else(|| {
        fallbacks
            .iter()
            .map(Path::new)
            .find(|candidate| candidate.is_file())
            .map(Path::to_path_buf)
    })
}

/// Returns the installation prefix to bind read-only so `executable` can run.
///
/// A sandbox policy that hardcodes `/usr` only works when the guest runtime is
/// distro-installed. It is not: `setup-node` installs under the hosted tool
/// cache, and this repo's dev container ships Node at `/opt/node22/bin/node`.
/// Binding the prefix instead keeps the fixture policies working wherever the
/// runtime actually lives, including any libraries it ships alongside itself.
///
/// `<prefix>/bin/<exe>` yields `<prefix>`; anything else yields the containing
/// directory. Never returns `/`, which would defeat the point of a policy.
#[must_use]
pub fn runtime_prefix(executable: &Path) -> Option<PathBuf> {
    let parent = executable.parent()?;
    let prefix = if parent.file_name().is_some_and(|name| name == "bin") {
        parent.parent().unwrap_or(parent)
    } else {
        parent
    };
    if prefix.parent().is_none() {
        // `prefix` is the filesystem root; fall back to the containing directory.
        return Some(parent.to_path_buf());
    }
    Some(prefix.to_path_buf())
}

/// Searches `PATH` for a named executable.
fn search_path(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|directory| directory.join(name))
            .find(|candidate| candidate.is_file())
    })
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::*;

    /// Falsy spellings must not accidentally arm strict mode.
    #[test]
    fn falsy_values_do_not_require_the_sandbox() {
        for falsy in ["0", "false", "FALSE", "no", "off", "", "   "] {
            let value = OsString::from(falsy);
            assert!(
                !required_from(Some(value.as_os_str())),
                "{falsy:?} must not enable strict sandbox mode"
            );
        }
    }

    /// An unset variable leaves the default skip behavior in place.
    #[test]
    fn unset_variable_does_not_require_the_sandbox() {
        assert!(
            !required_from(None),
            "an unset variable must leave skipping permitted"
        );
    }

    /// Truthy spellings arm strict mode.
    #[test]
    fn truthy_values_require_the_sandbox() {
        for truthy in ["1", "true", "yes", "on", "required"] {
            let value = OsString::from(truthy);
            assert!(
                required_from(Some(value.as_os_str())),
                "{truthy:?} must enable strict sandbox mode"
            );
        }
    }

    /// Default mode produces a notice that names what went unchecked.
    #[test]
    fn permissive_mode_yields_a_named_skip_notice() -> Result<(), String> {
        let notice = prerequisite_outcome(false, "guest_source_is_valid_javascript", "node")?;
        if !(notice.contains("SKIP")
            && notice.contains("guest_source_is_valid_javascript")
            && notice.contains("node"))
        {
            return Err(format!(
                "skip notice must name the test and the prerequisite, got: {notice}"
            ));
        }
        Ok(())
    }

    /// Strict mode is the whole point: the skip becomes a failure.
    #[test]
    fn strict_mode_turns_a_missing_prerequisite_into_a_failure() -> Result<(), String> {
        let Err(failure) = prerequisite_outcome(true, "sandboxed_guest_runs", "bwrap") else {
            return Err(format!("{REQUIRE_SANDBOX_ENV} must forbid skipping"));
        };
        if !(failure.contains("bwrap")
            && failure.contains("sandboxed_guest_runs")
            && failure.contains(REQUIRE_SANDBOX_ENV))
        {
            return Err(format!(
                "failure must name the test, the prerequisite, and the override, got: {failure}"
            ));
        }
        Ok(())
    }

    /// `PATH` lookup finds a binary every POSIX host has.
    #[test]
    fn locate_executable_searches_path() {
        assert!(
            locate_executable("sh", &[]).is_some(),
            "sh must be locatable via PATH on any POSIX host"
        );
    }

    /// Fallback paths still resolve when `PATH` misses.
    #[test]
    fn locate_executable_uses_fallback_paths() {
        assert!(
            locate_executable("smelt-not-on-path", &["/bin/sh"]).is_some(),
            "an absolute fallback must resolve when PATH lookup fails"
        );
    }

    /// `<prefix>/bin/<exe>` binds the prefix, so bundled libraries come along.
    #[test]
    fn runtime_prefix_strips_a_bin_directory() {
        assert_eq!(
            runtime_prefix(Path::new("/opt/node22/bin/node")),
            Some(PathBuf::from("/opt/node22")),
            "a bin/ layout must bind the install prefix, not just bin/"
        );
        assert_eq!(
            runtime_prefix(Path::new("/opt/hostedtoolcache/node/22.9.0/x64/bin/node")),
            Some(PathBuf::from("/opt/hostedtoolcache/node/22.9.0/x64")),
            "the hosted tool cache layout must resolve to its own prefix"
        );
    }

    /// A runtime not laid out under `bin/` binds its containing directory.
    #[test]
    fn runtime_prefix_falls_back_to_the_parent_directory() {
        assert_eq!(
            runtime_prefix(Path::new("/opt/custom/node")),
            Some(PathBuf::from("/opt/custom"))
        );
    }

    /// The root filesystem is never returned; that would defeat the policy.
    #[test]
    fn runtime_prefix_never_returns_the_filesystem_root() {
        assert_eq!(
            runtime_prefix(Path::new("/bin/node")),
            Some(PathBuf::from("/bin")),
            "a top-level bin/ must not widen the policy to all of /"
        );
    }

    /// A name that exists nowhere resolves to nothing rather than a bogus path.
    #[test]
    fn locate_executable_reports_absent_binaries() {
        assert!(
            locate_executable("smelt-definitely-not-a-real-binary", &[]).is_none(),
            "a nonexistent executable must not resolve"
        );
    }
}
