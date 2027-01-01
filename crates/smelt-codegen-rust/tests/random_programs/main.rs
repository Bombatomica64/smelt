//! Random TypeScript programs, held to Node.
//!
//! Each seed draws a well-typed, terminating, deterministic program
//! ([`strategy`], [`render`]). Smelt compiles it, Node runs the source, and the
//! outputs must be equal. Many programs share a binary, because compiling Rust
//! is most of the cost ([`pipeline`]). Three outcomes are kept apart
//! ([`search`]): Smelt rejects the program (counted by diagnostic), the
//! generated Rust does not compile, or it prints something else than Node.
//!
//! A failing program is made smaller ([`reduce`]), then compiled at every limit on how many
//! changes the optional MIR passes may make
//! ([`smelt_mir::opt::try_optimize_limited`]): the change after the last right
//! state names the guilty pass.
//!
//! ```sh
//! cargo test -p smelt-codegen-rust --test random_programs
//! # the large run, and one seed again
//! cargo test -p smelt-codegen-rust --test random_programs -- --ignored
//! SMELT_RANDOM_SEED=1234 SMELT_RANDOM_PROGRAMS=1 \
//!   cargo test -p smelt-codegen-rust --test random_programs
//! ```

#![expect(
    clippy::expect_used,
    clippy::panic,
    clippy::print_stderr,
    clippy::unwrap_in_result,
    reason = "test setup fails fast, and a run reports what it covered"
)]
#![expect(
    clippy::similar_names,
    clippy::too_many_lines,
    clippy::type_complexity,
    reason = "the generator is one long match per syntax category, over the names \
              TypeScript gives the parts"
)]
#![expect(
    clippy::shadow_reuse,
    clippy::shadow_same,
    clippy::shadow_unrelated,
    clippy::wildcard_enum_match_arm,
    reason = "a tree and the text it renders to go by one name, so the tree cannot be \
              used in place of the text; the trees are this binary's own"
)]
#![allow(
    clippy::redundant_pub_crate,
    reason = "pub(crate) is correct for the modules of a test binary; plain pub trips unreachable_pub"
)]

#[path = "../harness/mod.rs"]
mod harness;

mod facts;
mod known;
mod pipeline;
mod program;
mod reduce;
mod render;
mod search;
mod strategy;

use known::FAULTS;
use pipeline::optimized;
use search::{Findings, LOWERING_STACK_BYTES, fails, guilty, search};
use smelt_mir::Mir;
use smelt_specialize::prereq::missing_prerequisite;

/// How many programs one crate holds.
const BATCH: u64 = 128;

/// The number in the environment variable `name`.
fn setting(name: &str) -> Option<u64> {
    std::env::var(name).ok()?.trim().parse().ok()
}

/// Makes the MIR of a file ready for rendering.
type Passes = fn(&Mir) -> Result<Mir, String>;

/// The program in front of the first runs of the passes that read through copies.
const FORWARDING: [Passes; 3] = [
    |mir| facts::forwarding_checked_at(mir, 0),
    |mir| facts::forwarding_checked_at(mir, 1),
    |mir| facts::forwarding_checked_at(mir, 2),
];

/// Holds `programs` programs from seed `first` on to Node, unless the
/// environment asks for others.
fn run(test: &str, first: u64, programs: u64, passes: Passes) -> Result<(), String> {
    if !harness::node_runs_typescript() {
        return missing_prerequisite(test, "node >= 22.7");
    }
    let first = setting("SMELT_RANDOM_SEED").unwrap_or(first);
    let end = first.saturating_add(setting("SMELT_RANDOM_PROGRAMS").unwrap_or(programs));
    let mut findings = Findings::default();
    let mut start = first;
    while start < end {
        let stop = end.min(start.saturating_add(BATCH));
        findings.absorb(search(start..stop, passes));
        start = stop;
    }
    let report = findings.report();
    eprintln!("{report}");
    if !findings.is_clean() {
        return Err("Smelt gets some programs wrong; see the report above".to_owned());
    }
    // A generator Smelt mostly rejects tests nothing.
    if findings.rejections().saturating_mul(10) > findings.generated() {
        return Err(format!(
            "Smelt rejects {} of {} programs, more than a tenth",
            findings.rejections(),
            findings.generated()
        ));
    }
    Ok(())
}

/// The fixed seeds of every run.
#[test]
fn random_programs_match_node() -> Result<(), String> {
    run("random_programs_match_node", 0, BATCH, optimized)
}

/// The large run of the full regression mode.
#[test]
#[ignore = "slow: compiles thousands of generated programs"]
fn many_random_programs_match_node() -> Result<(), String> {
    run("many_random_programs_match_node", 1_000, 2_048, optimized)
}

/// The facts the optimizer proves hold where the programs reach them.
#[test]
fn proved_facts_hold() -> Result<(), String> {
    run("proved_facts_hold", 0, BATCH, facts::claims_checked)?;
    for passes in FORWARDING {
        run("proved_facts_hold", 0, BATCH, passes)?;
    }
    Ok(())
}

/// The same in every Node parity fixture of one file.
#[test]
#[ignore = "slow: compiles each fixture twice"]
fn proved_facts_hold_in_the_fixtures() -> Result<(), String> {
    let first = setting("SMELT_RANDOM_SEED").unwrap_or(0);
    let count = setting("SMELT_RANDOM_PROGRAMS").unwrap_or(u64::MAX);
    std::thread::Builder::new()
        .stack_size(LOWERING_STACK_BYTES)
        .spawn(move || facts::hold_in_fixtures(first, count))
        .and_then(|running| Ok(running.join()))
        .map_err(|error| error.to_string())?
        .map_err(|_| "a fixture cannot be checked".to_owned())?
}

/// Every fault the generator avoids is still there; see [`known`].
#[test]
fn known_faults_still_fail() -> Result<(), String> {
    if !harness::node_runs_typescript() {
        return missing_prerequisite("known_faults_still_fail", "node >= 22.7");
    }
    let programs: Vec<&str> = FAULTS.iter().map(|fault| fault.program).collect();
    let fixed: Vec<&str> = FAULTS
        .iter()
        .zip(fails(&programs))
        .filter(|(_, fails)| !fails)
        .map(|(fault, _)| fault.what)
        .collect();
    if fixed.is_empty() {
        return Ok(());
    }
    Err(format!(
        "fixed, so remove each from known.rs with the rule in render.rs that avoids it: {fixed:#?}"
    ))
}

/// The change after the last right state is the guilty one, and a program wrong
/// from the start has none.
#[test]
fn bisection_names_the_breaking_change() {
    let applied = ["A", "B", "C"];
    assert_eq!(guilty(&applied, &[true, true, false, false]), Some(1));
    assert_eq!(guilty(&applied, &[true, false, true, false]), Some(2));
    assert_eq!(guilty(&applied, &[false, false, false, false]), None);
    assert_eq!(guilty(&applied, &[true, true, true, true]), None);
}
