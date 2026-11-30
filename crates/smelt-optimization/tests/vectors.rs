//! Runs every shared vector (`testdata/vectors`, vendored from Agent A's
//! `~/scratch/splp/spec/vectors`) through the solvers and the ported checker.

use std::fs;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use smelt_optimization::certificates::games::check_game;
use smelt_optimization::certificates::lp::check_lp;
use smelt_optimization::certificates::tropical::check_tropical;
use smelt_optimization::interop::{
    solve_game_instance, solve_lp_instance, solve_tropical_instance,
};
use smelt_optimization::json::{GameInstance, LpInstance, LpResult, TropEntry, TropicalInstance};
use smelt_optimization::lp::{LpBackend, ReferenceSimplex};
use smelt_optimization::paper::PaperBackend;

/// A vector's file name and its parsed fixture (or the parse error).
type Loaded<T> = (String, Result<T, String>);

/// `(file name, parsed fixture)` for every vector whose name starts with `prefix`.
fn load<T: DeserializeOwned>(prefix: &str) -> Vec<Loaded<T>> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("testdata/vectors");
    let mut names: Vec<String> = fs::read_dir(&dir)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok()?.file_name().into_string().ok())
                .collect()
        })
        .unwrap_or_default();
    names.retain(|n| {
        n.starts_with(prefix)
            && Path::new(n)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
    });
    names.sort();
    names
        .into_iter()
        .map(|name| {
            let parsed = fs::read_to_string(dir.join(&name))
                .map_err(|e| e.to_string())
                .and_then(|text| serde_json::from_str(&text).map_err(|e| e.to_string()));
            (name, parsed)
        })
        .collect()
}

/// Status name of an LP result.
const fn status(result: &LpResult) -> &'static str {
    match result {
        LpResult::Optimal { .. } => "optimal",
        LpResult::Infeasible { .. } => "infeasible",
        LpResult::Unbounded { .. } => "unbounded",
    }
}

/// Solves, checks, and compares one LP vector; returns failures.
fn lp_failures(name: &str, inst: &LpInstance, backend: &dyn LpBackend) -> Vec<String> {
    let result = match solve_lp_instance(inst, backend) {
        Ok(result) => result,
        Err(err) => return vec![format!("{name} [{}]: {err}", backend.name())],
    };
    let mut failures = Vec::new();
    if let Err(errors) = check_lp(inst, &result) {
        failures.push(format!(
            "{name} [{}]: certificate rejected: {errors:?}",
            backend.name()
        ));
    }
    if let Some(expect) = &inst.expect {
        if status(expect) != status(&result) {
            failures.push(format!(
                "{name} [{}]: status {} != {}",
                backend.name(),
                status(&result),
                status(expect)
            ));
        }
        if let (LpResult::Optimal { value: want, .. }, LpResult::Optimal { value: got, .. }) =
            (expect, &result)
            && want != got
        {
            failures.push(format!(
                "{name} [{}]: value {got} != {want}",
                backend.name()
            ));
        }
    }
    failures
}

/// Every LP vector under one backend.
fn run_lp_vectors(backend: &dyn LpBackend) -> (usize, Vec<String>) {
    let vectors = load::<LpInstance>("lp-");
    let mut failures = Vec::new();
    for (name, parsed) in &vectors {
        match parsed {
            Ok(inst) => failures.extend(lp_failures(name, inst, backend)),
            Err(err) => failures.push(format!("{name}: parse error {err}")),
        }
    }
    (vectors.len(), failures)
}

#[test]
fn lp_vectors_reference_simplex() {
    let (count, failures) = run_lp_vectors(&ReferenceSimplex::new());
    assert_eq!(count, 55, "all LP vectors vendored");
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn lp_vectors_paper_pipeline_with_reference_sides() {
    let (count, failures) = run_lp_vectors(&PaperBackend::direct());
    assert_eq!(count, 55, "all LP vectors vendored");
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn game_vectors() {
    let vectors = load::<GameInstance>("game-");
    assert_eq!(vectors.len(), 22, "all game vectors vendored");
    let backend = ReferenceSimplex::new();
    let mut failures = Vec::new();
    for (name, parsed) in &vectors {
        let inst = match parsed {
            Ok(inst) => inst,
            Err(err) => {
                failures.push(format!("{name}: parse error {err}"));
                continue;
            }
        };
        match solve_game_instance(inst, &backend) {
            Ok(result) => {
                if let Err(errors) = check_game(inst, &result) {
                    failures.push(format!("{name}: certificate rejected: {errors:?}"));
                }
                if let Some(expect) = &inst.expect
                    && expect.values != result.values
                {
                    failures.push(format!(
                        "{name}: values {:?} != {:?}",
                        result.values, expect.values
                    ));
                }
            }
            Err(err) => failures.push(format!("{name}: {err}")),
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn expected_certificates_in_vectors_pass_the_ported_checker() {
    let mut failures = Vec::new();
    for (name, parsed) in load::<LpInstance>("lp-") {
        if let Ok(inst) = parsed
            && let Some(expect) = &inst.expect
            && let Err(errors) = check_lp(&inst, expect)
        {
            failures.push(format!("{name}: {errors:?}"));
        }
    }
    for (name, parsed) in load::<GameInstance>("game-") {
        if let Ok(inst) = parsed
            && let Some(expect) = &inst.expect
            && let Err(errors) = check_game(&inst, expect)
        {
            failures.push(format!("{name}: {errors:?}"));
        }
    }
    for (name, parsed) in load::<TropicalInstance>("trop-") {
        if let Ok(inst) = parsed
            && let Some(expect) = &inst.expect
            && let Err(errors) = check_tropical(&inst, expect)
        {
            failures.push(format!("{name}: {errors:?}"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn tropical_vectors() {
    let vectors = load::<TropicalInstance>("trop-");
    assert_eq!(vectors.len(), 10, "all tropical vectors vendored");
    let backend = ReferenceSimplex::new();
    let mut failures = Vec::new();
    for (name, parsed) in &vectors {
        let inst = match parsed {
            Ok(inst) => inst,
            Err(err) => {
                failures.push(format!("{name}: parse error {err}"));
                continue;
            }
        };
        match solve_tropical_instance(inst, &backend) {
            Ok(result) => {
                if let Err(errors) = check_tropical(inst, &result) {
                    failures.push(format!("{name}: certificate rejected: {errors:?}"));
                }
                if let Some(expect) = &inst.expect {
                    let support = |x: &[TropEntry]| {
                        x.iter()
                            .map(|v| *v == TropEntry::NegInf)
                            .collect::<Vec<_>>()
                    };
                    if support(&expect.x) != support(&result.x) || expect.status != result.status {
                        failures.push(format!(
                            "{name}: got {:?} {:?}, want {:?}",
                            result.status, result.x, expect.x
                        ));
                    }
                }
            }
            Err(err) => failures.push(format!("{name}: {err}")),
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
