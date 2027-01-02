//! Which parity tests an edit of the runtime concerns (`scripts/parity.sh changed`).
//!
//! `<old>` and `<new>` are checkouts, of which only the runtime and the suites are read.
//!
//! * `pick <records> <old> <new>` reads the names of all tests from standard input and
//!   prints those to run, each with a tab and why, in the order for a run that may have to
//!   stop early: first the tests edited themselves, last those without a record, each group
//!   shuffled, always in the same way.
//! * `checked <old> <new>` prints the functions that may not compile, for
//!   `scripts/check_runtime_needs.py --covering`.
//! * `holders <records> <left>` reads such functions and prints a test to build for each;
//!   it writes those that no program has to `<left>`.
//! * `renew <records> <records of the run> <asked> <old> <new>` reads the names of the
//!   tests that passed, of those in `<asked>`, and prints the records that hold for
//!   `<new>`.

use std::{
    fs,
    io::{self, Read as _, Write as _},
    path::Path,
};

use sha2::{Digest as _, Sha256};
use smelt_parity_tests::{
    edit::{self, Function, Reach, Source},
    records,
};

/// The runtime crate, in a checkout.
const RUNTIME: &str = "crates/smelt-runtime";

/// The suites, in a checkout.
const SUITES: &str = "crates/smelt-transpiler/tests/";

/// What the edit from the checkout `old` to `new` changes.
fn reach(old: &str, new: &str) -> io::Result<Reach> {
    let source =
        |checkout: &str| edit::read(&Path::new(checkout).join(RUNTIME).join("src/runtime"));
    Ok(edit::between(&source(old)?, &source(new)?))
}

/// The source of the suites in `checkout`.
fn suites(checkout: &str) -> io::Result<Source> {
    edit::read(&Path::new(checkout).join(SUITES))
}

/// Standard input.
fn input() -> io::Result<String> {
    let mut text = String::new();
    io::stdin().read_to_string(&mut text)?;
    Ok(text)
}

/// The tests to run of those on standard input.
fn pick(file: &str, old: &str, new: &str) -> io::Result<String> {
    let reach = reach(old, new)?;
    let (before, after) = (suites(old)?, suites(new)?);
    let written = edit::tests(&before, &after, &reach);
    // Not those that only quote what changed: they fail no more often than others.
    let edited = edit::tests(&before, &after, &Reach::default());
    let text = fs::read_to_string(file)?;
    let recorded = records::tests(&text, &reach);
    let names = input()?;
    let mut picked = Vec::new();
    for test in names.lines() {
        let name = test.rsplit("::").next().unwrap_or(test);
        let mut turn = u8::from(!edited.contains(name));
        let why = if recorded.concerned.contains(test) {
            "run or contain what changed"
        } else if written.contains(name) {
            "were edited, or quote what changed"
        } else if recorded.known.contains(test) {
            continue;
        } else {
            // Most of them build no program.
            turn = turn.saturating_mul(2);
            "have no record that still holds"
        };
        picked.push((turn, Sha256::digest(test), [test, "\t", why, "\n"].concat()));
    }
    picked.sort();
    for why in &reach.everything {
        writeln!(io::stderr(), "every program counts as changed: {why}")?;
    }
    Ok(picked.into_iter().map(|(_, _, line)| line).collect())
}

/// One function on each line.
fn lines<'a>(functions: impl IntoIterator<Item = &'a Function>) -> String {
    let all = functions.into_iter();
    all.flat_map(|one| [one.to_string(), "\n".to_owned()])
        .collect()
}

/// A test to build for each function on standard input; those with none go to `left`.
fn holders(file: &str, left: &str) -> io::Result<String> {
    let text = fs::read_to_string(file)?;
    let functions = input()?.lines().filter_map(Function::parse).collect();
    let found = records::holders(&text, &functions);
    let missing = functions.iter().filter(|one| !found.contains_key(one));
    fs::write(left, lines(missing))?;
    Ok(found.values().map(|test| [test, "\n"].concat()).collect())
}

fn main() -> io::Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let text = match *words {
        ["pick", file, old, new] => pick(file, old, new)?,
        ["checked", old, new] => lines(&reach(old, new)?.checked),
        ["holders", file, left] => holders(file, left)?,
        ["renew", file, run, asked, old, new] => records::renewed(
            &fs::read_to_string(file)?,
            &fs::read_to_string(run)?,
            &fs::read_to_string(asked)?.lines().collect(),
            &input()?.lines().collect(),
            &reach(old, new)?,
        ),
        _ => {
            return Err(io::Error::other(
                "usage: runtime-edit pick|checked|holders|renew ...; see its source",
            ));
        }
    };
    io::stdout().write_all(text.as_bytes())?;
    Ok(())
}
