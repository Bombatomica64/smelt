//! Finding programs Smelt gets wrong, making them small, and naming the pass.

use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write as _,
    panic::{AssertUnwindSafe, catch_unwind},
    time::{Duration, Instant},
};

use proptest::{
    strategy::{Strategy, ValueTree},
    test_runner::{Config, RngAlgorithm, TestRng, TestRunner},
};
use smelt_mir::Mir;
use smelt_ts_types::TsTypeFacts;

use crate::{
    pipeline::{
        Built, RustError, Source, Transcript, check, lower, optimized, optimized_up_to, run_in_node,
    },
    program::Program,
    render::{Rendered, file, render},
    strategy::{Profile, programs},
};

/// How many programs share a binary. A binary repeats the runtime prelude, so
/// more binaries cost more; fewer leave cores idle.
const PROGRAMS_PER_BINARY: usize = 32;

/// How many threads lower programs.
const LOWERING_THREADS: usize = 4;

/// The stack of a lowering thread.
const LOWERING_STACK_BYTES: usize = 256 << 20;

/// How many failures one search shrinks and bisects; the others are listed.
const INVESTIGATED: usize = 3;

/// How long shrinking one failure may take.
const SHRINK_LIMIT: Duration = Duration::from_secs(180);

/// The entry function's name in a file that holds one program.
const ALONE: &str = "p0";

/// How Smelt got a program wrong.
#[derive(Debug, Clone)]
enum Failure {
    /// The generated Rust does not compile.
    DoesNotCompile(String),
    /// It printed something else than Node.
    Differs {
        /// What Node printed.
        node: String,
        /// What the generated program printed.
        smelt: String,
    },
}

/// One generated program of a search.
struct Case {
    /// What it was generated from.
    seed: u64,
    /// The name of its entry function.
    entry: String,
    /// Its text.
    rendered: Rendered,
}

/// What a search found.
#[derive(Default)]
pub(crate) struct Findings {
    /// Per profile: how many programs were generated, and how many matched.
    profiles: BTreeMap<String, (usize, usize)>,
    /// Per diagnostic: how many programs it rejected, and the first one's seed.
    rejected: BTreeMap<String, (usize, u64)>,
    /// The programs that failed.
    failures: Vec<(u64, Failure)>,
}

impl Findings {
    /// Whether every accepted program matched Node.
    pub(crate) const fn is_clean(&self) -> bool {
        self.failures.is_empty()
    }

    /// How many programs were generated.
    pub(crate) fn generated(&self) -> usize {
        self.profiles.values().map(|(generated, _)| generated).sum()
    }

    /// How many programs Smelt rejected.
    pub(crate) fn rejections(&self) -> usize {
        self.rejected.values().map(|(count, _)| count).sum()
    }

    /// Adds what another search found.
    pub(crate) fn absorb(&mut self, other: Self) {
        for (name, (generated, matched)) in other.profiles {
            let total = self.profiles.entry(name).or_default();
            total.0 = total.0.saturating_add(generated);
            total.1 = total.1.saturating_add(matched);
        }
        for (diagnostic, (count, seed)) in other.rejected {
            let total = self.rejected.entry(diagnostic).or_insert((0, seed));
            total.0 = total.0.saturating_add(count);
        }
        self.failures.extend(other.failures);
    }

    /// The counts, then every failure: the first ones shrunk and bisected.
    pub(crate) fn report(&self) -> String {
        let mut out = String::from("random programs, matched / generated:\n");
        for (name, (generated, matched)) in &self.profiles {
            drop(writeln!(out, "  {name}: {matched} / {generated}"));
        }
        drop(writeln!(out, "rejected by Smelt: {}", self.rejections()));
        for (diagnostic, (count, seed)) in &self.rejected {
            drop(writeln!(out, "  {count} x {diagnostic} (seed {seed})"));
        }
        let compile = |failure: &Failure| matches!(failure, Failure::DoesNotCompile(_));
        let uncompiled = self
            .failures
            .iter()
            .filter(|(_, failure)| compile(failure))
            .count();
        drop(writeln!(
            out,
            "generated Rust does not compile: {uncompiled}"
        ));
        let differing = self.failures.len().saturating_sub(uncompiled);
        drop(writeln!(out, "output differs from Node: {differing}"));
        for (seed, failure) in &self.failures {
            let summary = match failure {
                Failure::DoesNotCompile(error) => {
                    error.lines().next().unwrap_or_default().to_owned()
                }
                Failure::Differs { node, smelt } => first_difference(node, smelt),
            };
            drop(writeln!(out, "  seed {seed}: {summary}"));
        }
        for (seed, _) in self.failures.iter().take(INVESTIGATED) {
            out.push_str(&investigate(*seed));
        }
        out
    }
}

/// The first line two outputs disagree on.
fn first_difference(node: &str, smelt: &str) -> String {
    let mut expected = node.lines();
    let mut actual = smelt.lines();
    loop {
        match (expected.next(), actual.next()) {
            (None, None) => return "the outputs are equal".to_owned(),
            (left, right) if left == right => {}
            (left, right) => {
                let show = |line: Option<&str>| line.unwrap_or("<nothing>").to_owned();
                return format!("Node {}, Smelt {}", show(left), show(right));
            }
        }
    }
}

/// The tree `seed` generates.
fn tree(seed: u64) -> Box<dyn ValueTree<Value = Program>> {
    let mut bytes = [0_u8; 32];
    for (slot, byte) in bytes.iter_mut().zip(seed.to_le_bytes()) {
        *slot = byte;
    }
    let config = Config {
        failure_persistence: None,
        ..Config::default()
    };
    let rng = TestRng::from_seed(RngAlgorithm::ChaCha, &bytes);
    let mut runner = TestRunner::new_with_rng(config, rng);
    programs(Profile::of_seed(seed))
        .new_tree(&mut runner)
        .expect("no strategy filters")
}

/// The MIR of `source`, if Smelt accepts it all the way to Rust text. A panic
/// is a rejection too: the compiler gave no program.
fn accepted(source: &Source, facts: &TsTypeFacts) -> Result<Mir, String> {
    let attempt = catch_unwind(AssertUnwindSafe(|| {
        let mir = lower(source, facts)?;
        smelt_codegen_rust::emit_source(&optimized(&mir)?).map_err(|error| error.to_string())?;
        Ok(mir)
    }));
    attempt.unwrap_or_else(|panic| {
        let message = panic
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| panic.downcast_ref::<&str>().copied());
        Err(format!("panic: {}", message.unwrap_or("no message")))
    })
}

/// [`accepted`] for every source, on [`LOWERING_THREADS`] threads.
fn accept_all(sources: &[Source], facts: &TsTypeFacts) -> Vec<Result<(), String>> {
    let share = sources.len().div_ceil(LOWERING_THREADS).max(1);
    std::thread::scope(|scope| {
        let threads: Vec<_> = sources
            .chunks(share)
            .map(|chunk| {
                std::thread::Builder::new()
                    .stack_size(LOWERING_STACK_BYTES)
                    .spawn_scoped(scope, move || {
                        chunk
                            .iter()
                            .map(|source| accepted(source, facts).map(drop))
                            .collect::<Vec<_>>()
                    })
                    .expect("spawn a lowering thread")
            })
            .collect();
        threads
            .into_iter()
            .flat_map(|thread| thread.join().expect("a lowering thread ends"))
            .collect()
    })
}

/// Generates the programs of `seeds` and compares Smelt with Node on each.
pub(crate) fn search(seeds: std::ops::Range<u64>) -> Findings {
    let mut findings = Findings::default();
    let cases: Vec<Case> = seeds
        .enumerate()
        .map(|(index, seed)| {
            let entry = format!("p{index}");
            let rendered = render(&tree(seed).current(), &entry);
            Case {
                seed,
                entry,
                rendered,
            }
        })
        .collect();
    let sources: Vec<Source> = cases
        .iter()
        .map(|case| Source::new(&case.entry, file(&[&case.rendered])))
        .collect();
    let (facts, errors) = check(&sources);
    assert!(
        errors.is_empty(),
        "the generator wrote programs that do not type-check:\n{}",
        errors.join("\n")
    );
    let mut accepted = Vec::new();
    for (case, verdict) in cases.into_iter().zip(accept_all(&sources, &facts)) {
        let counts = findings
            .profiles
            .entry(Profile::of_seed(case.seed).name())
            .or_default();
        counts.0 = counts.0.saturating_add(1);
        match verdict {
            Ok(()) => accepted.push(case),
            Err(diagnostic) => {
                let count = findings
                    .rejected
                    .entry(diagnostic)
                    .or_insert((0, case.seed));
                count.0 = count.0.saturating_add(1);
            }
        }
    }
    let rendered: Vec<&Rendered> = accepted.iter().map(|case| &case.rendered).collect();
    let node = run_in_node(&file(&rendered));
    for (case, outcome) in run_together(accepted, &node) {
        match outcome {
            Ok(()) => {
                let name = Profile::of_seed(case.seed).name();
                let counts = findings.profiles.entry(name).or_default();
                counts.1 = counts.1.saturating_add(1);
            }
            Err(failure) => findings.failures.push((case.seed, failure)),
        }
    }
    findings.failures.sort_by_key(|(seed, _)| *seed);
    findings
}

/// Compiles and runs `cases`, many to a binary, and compares each with `node`.
///
/// A program that breaks its binary (rustc rejects it, or it ends the process)
/// is reported and left out, and what it kept from running goes again.
fn run_together(cases: Vec<Case>, node: &Transcript) -> Vec<(Case, Result<(), Failure>)> {
    let mut settled = Vec::new();
    let mut waiting = cases;
    while !waiting.is_empty() {
        let mut groups: Vec<Vec<Case>> = Vec::new();
        for case in waiting.drain(..) {
            match groups.last_mut() {
                Some(group) if group.len() < PROGRAMS_PER_BINARY => group.push(case),
                _ => groups.push(vec![case]),
            }
        }
        let sources: Vec<Source> = groups
            .iter()
            .enumerate()
            .map(|(index, group)| {
                let rendered: Vec<&Rendered> = group.iter().map(|case| &case.rendered).collect();
                Source::new(&format!("group{index}"), file(&rendered))
            })
            .collect();
        let (facts, _) = check(&sources);
        let programs: Vec<(String, Mir)> = sources
            .iter()
            .enumerate()
            .map(|(index, source)| {
                let mir = lower(source, &facts).and_then(|mir| optimized(&mir));
                let mir = mir.expect("programs accepted alone are accepted together");
                (format!("group{index}"), mir)
            })
            .collect();
        let built = Built::new(&programs).expect("programs emitted alone are emitted together");
        for ((name, _), group) in programs.iter().zip(groups) {
            let outcomes = if built.errors(name).is_empty() {
                outputs(&built.run(name), &group, node)
            } else {
                compile_failures(built.source(name), built.errors(name), &group)
            };
            assert!(
                outcomes.iter().any(Option::is_some),
                "no program of {name} explains why it failed:\n{:?}\n{:?}",
                built.errors(name).first(),
                built.run(name).stopped()
            );
            for (case, outcome) in group.into_iter().zip(outcomes) {
                match outcome {
                    Some(outcome) => settled.push((case, outcome)),
                    None => waiting.push(case),
                }
            }
        }
    }
    settled
}

/// Each program's outcome in a run; `None` for one the run never reached.
fn outputs(
    run: &Transcript,
    group: &[Case],
    node: &Transcript,
) -> Vec<Option<Result<(), Failure>>> {
    group
        .iter()
        .map(|case| {
            let smelt = run.section(&case.entry)?;
            let node = node.section(&case.entry).unwrap_or_default();
            Some(if node == smelt {
                Ok(())
            } else {
                Err(Failure::Differs { node, smelt })
            })
        })
        .collect()
}

/// The programs of a binary rustc rejects that hold an error; `None` for the
/// others. A generated line belongs to the last function of a program that
/// starts at or above it.
fn compile_failures(
    source: &str,
    errors: &[RustError],
    group: &[Case],
) -> Vec<Option<Result<(), Failure>>> {
    let owner = |line: usize| {
        let above: Vec<&str> = source.lines().take(line).collect();
        above.iter().rev().find_map(|text| {
            let (_, name) = text.trim_start().split_once("fn p")?;
            let digits: String = name.chars().take_while(char::is_ascii_digit).collect();
            (!digits.is_empty()).then(|| format!("p{digits}"))
        })
    };
    let mut guilty: HashMap<String, String> = HashMap::new();
    for error in errors {
        if let Some(entry) = owner(error.line) {
            guilty.entry(entry).or_insert_with(|| error.text.clone());
        }
    }
    group
        .iter()
        .map(|case| {
            let text = guilty.get(&case.entry)?;
            Some(Err(Failure::DoesNotCompile(text.clone())))
        })
        .collect()
}

/// What is wrong with one program, as far as shrinking must preserve it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Symptom {
    /// Whether the generated Rust compiles.
    compiles: bool,
    /// Whether the program is right when no optional pass runs.
    needs_a_pass: bool,
}

/// Compares the binary `name` with what Node printed; `None` when it is right.
fn judge(built: &Built, name: &str, node: &str) -> Option<Failure> {
    if let Some(error) = built.errors(name).first() {
        return Some(Failure::DoesNotCompile(error.text.clone()));
    }
    let smelt = built.run(name).section(ALONE).unwrap_or_default();
    (smelt != node).then(|| Failure::Differs {
        node: node.to_owned(),
        smelt,
    })
}

/// `text` as MIR no pass has run on, when it type-checks and Smelt accepts it.
fn lowered_alone(text: &str) -> Option<Mir> {
    let source = Source::new(ALONE, text.to_owned());
    let (facts, errors) = check(std::slice::from_ref(&source));
    errors
        .is_empty()
        .then(|| accepted(&source, &facts).ok())
        .flatten()
}

/// The symptom of the program in `text`; `None` when nothing is wrong with it.
fn symptom(text: &str) -> Option<Symptom> {
    let mir = lowered_alone(text)?;
    let (bare, _) = optimized_up_to(&mir, 0).ok()?;
    let programs = [
        ("full".to_owned(), optimized(&mir).ok()?),
        ("bare".to_owned(), bare),
    ];
    let built = Built::new(&programs).ok()?;
    let node = run_in_node(text).section(ALONE).unwrap_or_default();
    let failure = judge(&built, "full", &node)?;
    Some(Symptom {
        compiles: matches!(failure, Failure::Differs { .. }),
        needs_a_pass: judge(&built, "bare", &node).is_none(),
    })
}

/// Shrinks the program of `seed` while it keeps its symptom, then names the
/// pass that causes it.
fn investigate(seed: u64) -> String {
    let mut tree = tree(seed);
    let text_of = |program: &Program| file(&[&render(program, ALONE)]);
    let mut smallest = text_of(&tree.current());
    let Some(wanted) = symptom(&smallest) else {
        return format!("\nseed {seed} fails only beside other programs of its binary\n");
    };
    let started = Instant::now();
    let mut seen: HashMap<String, bool> = HashMap::new();
    let mut moved = tree.simplify();
    while moved && started.elapsed() < SHRINK_LIMIT {
        let text = text_of(&tree.current());
        // Many smaller trees render to a text already tried.
        let same = text == smallest
            || *seen
                .entry(text.clone())
                .or_insert_with_key(|text| symptom(text) == Some(wanted));
        moved = if same {
            smallest = text;
            tree.simplify()
        } else {
            tree.complicate()
        };
    }
    let cause = bisect(&smallest);
    format!(
        "\n==== seed {seed} ({} programs tried in {}s)\n\
         replay: SMELT_RANDOM_SEED={seed} SMELT_RANDOM_PROGRAMS=1\n{cause}\n{}",
        seen.len(),
        started.elapsed().as_secs(),
        without_unused_prelude(&smallest)
    )
}

/// The program itself, without the printers every file starts with.
fn without_unused_prelude(text: &str) -> &str {
    text.find(&format!("function {ALONE}"))
        .and_then(|start| text.get(start..))
        .unwrap_or(text)
}

/// Runs the program in `text` at every pass limit and names the pass that
/// breaks it.
fn bisect(text: &str) -> String {
    let mir = lowered_alone(text).expect("a failing program is accepted");
    let (_, applied) = optimized_up_to(&mir, usize::MAX).expect("the passes settle");
    let programs: Vec<(String, Mir)> = (0..=applied.len())
        .map(|limit| {
            let (mir, _) = optimized_up_to(&mir, limit).expect("the passes settle");
            (format!("limit{limit}"), mir)
        })
        .collect();
    let built = Built::new(&programs).expect("a failing program is emitted");
    let node = run_in_node(text).section(ALONE).unwrap_or_default();
    let failures: Vec<Option<Failure>> = programs
        .iter()
        .map(|(name, _)| judge(&built, name, &node))
        .collect();
    let right: Vec<bool> = failures.iter().map(Option::is_none).collect();
    let cause = guilty(&applied, &right).map_or_else(
        || "wrong with no optional pass: lowering, emission or a required pass".to_owned(),
        |change| {
            let pass = applied.get(change).copied().unwrap_or_default();
            let pass = pass.rsplit("::").next().unwrap_or_default();
            format!(
                "guilty pass: {pass} (change {} of {})",
                change.saturating_add(1),
                applied.len()
            )
        },
    );
    let detail = match failures.last() {
        Some(Some(Failure::DoesNotCompile(error))) => format!("does not compile: {error}"),
        Some(Some(Failure::Differs { node, smelt })) => {
            format!("-- Node\n{node}-- Smelt\n{smelt}--")
        }
        _ => "right with every pass".to_owned(),
    };
    format!("{cause}\n{detail}")
}

/// The index in `applied` of the change that broke a program, given whether it
/// is right after each number of changes: the one after the last right state.
/// `None` when it is wrong before any change, or right after them all.
pub(crate) fn guilty(applied: &[&str], right: &[bool]) -> Option<usize> {
    let last = right.iter().rposition(|right| *right)?;
    (last < applied.len()).then_some(last)
}
