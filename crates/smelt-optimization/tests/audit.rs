//! Independent audit of `smelt-optimization` (branch `splp/optimization-audit`).
//!
//! Nothing here shares code with the crate's solvers or its own tests. Four kinds of evidence:
//!
//! 1. **Checker attacks** (`checker_*`): certificates the trusted checkers must refuse, or inputs
//!    they must survive. Former audit findings (kind/objective mismatch,
//!    lambda range, arena validation, short vectors) are now ordinary tests asserting the rejection.
//! 2. **Differential tests** (`diff_*`): `PaperBackend::direct()` vs `ReferenceSimplex` vs the
//!    independent Python reference solver (answers precomputed into `testdata/audit/*.json` by
//!    `gen_audit_fixtures.py` / `gen_audit_games.py`), games vs a brute-force enumeration of
//!    positional strategy pairs written from scratch below, tropical systems vs an enumeration of
//!    supports with difference-constraint feasibility.
//! 3. **Robustness** (`robust_*`): malformed input must never panic, and `Internal` must never
//!    be the answer for a valid input.
//! 4. **README claims** (`readme_*`): measured, not asserted.

#![expect(
    clippy::expect_used,
    clippy::panic,
    clippy::cast_possible_truncation,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::many_single_char_names,
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::use_debug,
    clippy::too_many_lines,
    clippy::type_complexity,
    clippy::as_conversions,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::default_numeric_fallback,
    clippy::missing_const_for_fn,
    clippy::needless_range_loop,
    clippy::shadow_unrelated,
    clippy::shadow_reuse,
    clippy::cast_sign_loss,
    clippy::similar_names,
    reason = "audit tests: dense exact arithmetic, explicit expectations, progress output"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use smelt_optimization::arith::{Rat, measure};
use smelt_optimization::certificates::games::check_game;
use smelt_optimization::certificates::lp::{
    check_infeasible, check_lp, check_optimal, check_strictly_complementary, check_unbounded,
};
use smelt_optimization::certificates::tropical::check_tropical;
use smelt_optimization::interop::{
    lp_problem, solve_game_instance, solve_lp_instance, solve_tropical_instance,
};
use smelt_optimization::json::{
    GameInstance, GameResult, LpInstance, LpResult, TropEntry, TropicalInstance, TropicalResult,
};
use smelt_optimization::lp::{LpBackend, LpError, LpOutcome, LpProblem, ReferenceSimplex};
use smelt_optimization::paper::PaperBackend;
use smelt_optimization::prices::PriceSearchConfig;

// ------------------------------------------------------------------------------------ helpers

/// xorshift64*, deterministic.
struct Rng(u64);

impl Rng {
    /// Next raw value.
    const fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12_u32;
        self.0 ^= self.0 << 25_u32;
        self.0 ^= self.0 >> 27_u32;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Uniform integer in `[lo, hi]`.
    fn int(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % u64::try_from(hi - lo + 1).expect("hi >= lo")) as i64
    }

    /// Uniform index below `bound`.
    fn index(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }

    /// True with probability `num / den`.
    fn chance(&mut self, num: u64, den: u64) -> bool {
        self.next() % den < num
    }
}

/// Whether the slow, full-size variants run (`AUDIT_FULL=1`); the default keeps every test under ~30 s in debug.
fn full() -> bool {
    std::env::var_os("AUDIT_FULL").is_some()
}

/// `small` by default, `big` under `AUDIT_FULL=1`.
fn sized<T>(small: T, big: T) -> T {
    if full() { big } else { small }
}

/// Integer rational.
fn qi(v: i64) -> Rat {
    Rat::int(v)
}

/// Reads and deserializes `testdata/audit/<name>`.
fn fixture<T: DeserializeOwned>(name: &str) -> T {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("testdata/audit")
        .join(name);
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Removes the fixture-only `expect` (and `cat`) keys so the crate's typed structs parse the rest.
fn without_expect(mut v: Value) -> Value {
    if let Some(map) = v.as_object_mut() {
        map.remove("expect");
        map.remove("cat");
    }
    v
}

/// Silences the default panic hook while `f` runs and reports whether it panicked.
fn panics<T>(f: impl FnOnce() -> T) -> Option<String> {
    let outcome = catch_unwind(AssertUnwindSafe(f));
    outcome.err().map(|payload| {
        payload
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_else(|| "<non-string panic>".to_owned())
    })
}

/// Status word of an outcome.
const fn status(outcome: &LpOutcome) -> &'static str {
    match outcome {
        LpOutcome::Optimal { .. } => "optimal",
        LpOutcome::Infeasible { .. } => "infeasible",
        LpOutcome::Unbounded { .. } => "unbounded",
    }
}

/// Rank by Gauss elimination (own implementation, independent of the crate's `linalg`).
fn rank_of(rows: &[Vec<Rat>]) -> usize {
    let mut m = rows.to_vec();
    let ncols = m.first().map_or(0, Vec::len);
    let mut r = 0;
    for col in 0..ncols {
        let Some(p) = (r..m.len()).find(|&i| !m[i][col].is_zero()) else {
            continue;
        };
        m.swap(r, p);
        let pivot = m[r].clone();
        for i in r + 1..m.len() {
            if m[i][col].is_zero() {
                continue;
            }
            let f = &m[i][col] / &pivot[col];
            for j in col..ncols {
                let t = &f * &pivot[j];
                m[i][j] = &m[i][j] - &t;
            }
        }
        r += 1;
    }
    r
}

/// `|supp y| <= rank A + 1` (CONVENTIONS.md changelog 2): the description of a violation.
fn farkas_support_error(problem: &LpProblem, y: &[Rat]) -> Option<String> {
    let support = y.iter().filter(|v| !v.is_zero()).count();
    let bound = rank_of(problem.a().rows()) + 1;
    (support > bound).then(|| format!("|supp y| = {support} > rank A + 1 = {bound}"))
}

/// Runs the crate's own standalone checker on an outcome. `strict` also demands strict complementarity for optimal
/// pairs and the circuit support bound for Farkas vectors (both promised by the paper backend only).
fn certificate_error(problem: &LpProblem, outcome: &LpOutcome, strict: bool) -> Option<String> {
    let (a, b, c) = (problem.a().rows(), problem.b(), problem.c());
    match outcome {
        LpOutcome::Optimal { x, y, value } => check_optimal(a, b, c, (x, y, value))
            .and_then(|()| {
                if strict {
                    check_strictly_complementary(a, b, x, y)
                } else {
                    Ok(())
                }
            })
            .err(),
        LpOutcome::Infeasible { y } => check_infeasible(a, b, c, y).err().or_else(|| {
            if strict {
                farkas_support_error(problem, y)
            } else {
                None
            }
        }),
        LpOutcome::Unbounded { x, d } => check_unbounded(a, b, c, x, d).err(),
    }
}

// ------------------------------------------------------------------- 1. checker attacks (LP)

/// `A x <= b` instance from integer rows.
fn lp_instance(a: &[&[i64]], b: &[i64], c: &[i64]) -> LpInstance {
    let value = json!({
        "n": c.len(), "m": a.len(),
        "A": a.iter().map(|r| r.iter().map(ToString::to_string).collect::<Vec<_>>()).collect::<Vec<_>>(),
        "b": b.iter().map(ToString::to_string).collect::<Vec<_>>(),
        "c": c.iter().map(ToString::to_string).collect::<Vec<_>>(),
    });
    serde_json::from_value(value).expect("well-formed instance")
}

fn ints(v: &[i64]) -> Vec<Rat> {
    v.iter().map(|&x| qi(x)).collect()
}

#[test]
fn checker_lp_optimal_uses_problem_objective_and_rejects_every_single_defect() {
    // max x1 + x2, x1 <= 2, x2 <= 3, -x1 <= 0, -x2 <= 0. Optimum 5 at (2,3), y = (1,1,0,0).
    let inst = lp_instance(
        &[&[1, 0], &[0, 1], &[-1, 0], &[0, -1]],
        &[2, 3, 0, 0],
        &[1, 1],
    );
    let good = LpResult::Optimal {
        x: ints(&[2, 3]),
        y: ints(&[1, 1, 0, 0]),
        value: qi(5),
        strictly_complementary: false,
    };
    assert!(
        check_lp(&inst, &good).is_ok(),
        "the honest certificate must pass"
    );
    let bad: Vec<(&str, LpResult)> = vec![
        (
            "suboptimal x with matching value claim",
            LpResult::Optimal {
                x: ints(&[1, 3]),
                y: ints(&[1, 1, 0, 0]),
                value: qi(4),
                strictly_complementary: false,
            },
        ),
        (
            "infeasible x",
            LpResult::Optimal {
                x: ints(&[3, 3]),
                y: ints(&[1, 1, 0, 0]),
                value: qi(6),
                strictly_complementary: false,
            },
        ),
        (
            "value lies",
            LpResult::Optimal {
                x: ints(&[2, 3]),
                y: ints(&[1, 1, 0, 0]),
                value: qi(4),
                strictly_complementary: false,
            },
        ),
        (
            "negative dual",
            LpResult::Optimal {
                x: ints(&[2, 3]),
                y: ints(&[2, 2, -1, -1]),
                value: qi(5),
                strictly_complementary: false,
            },
        ),
        (
            "A^T y != c",
            LpResult::Optimal {
                x: ints(&[2, 3]),
                y: ints(&[1, 0, 0, 0]),
                value: qi(5),
                strictly_complementary: false,
            },
        ),
        (
            "dual value differs from primal",
            LpResult::Optimal {
                x: ints(&[2, 3]),
                y: ints(&[2, 2, 1, 1]),
                value: qi(5),
                strictly_complementary: false,
            },
        ),
        (
            "short y",
            LpResult::Optimal {
                x: ints(&[2, 3]),
                y: ints(&[1, 1, 0]),
                value: qi(5),
                strictly_complementary: false,
            },
        ),
        (
            "long x",
            LpResult::Optimal {
                x: ints(&[2, 3, 0]),
                y: ints(&[1, 1, 0, 0]),
                value: qi(5),
                strictly_complementary: false,
            },
        ),
        (
            "empty x",
            LpResult::Optimal {
                x: vec![],
                y: ints(&[1, 1, 0, 0]),
                value: qi(5),
                strictly_complementary: false,
            },
        ),
    ];
    for (what, result) in bad {
        assert!(
            check_lp(&inst, &result).is_err(),
            "checker accepted: {what}"
        );
    }
    // A redundant fifth row x1 + x2 <= 5 is tight at the optimum with multiplier 0: optimal but not strictly
    // complementary. Honest claim=false passes, a false claim=true is refused.
    let redundant = lp_instance(
        &[&[1, 0], &[0, 1], &[-1, 0], &[0, -1], &[1, 1]],
        &[2, 3, 0, 0, 5],
        &[1, 1],
    );
    let (x, y) = (ints(&[2, 3]), ints(&[1, 1, 0, 0, 0]));
    let claim = |strictly_complementary| LpResult::Optimal {
        x: x.clone(),
        y: y.clone(),
        value: qi(5),
        strictly_complementary,
    };
    assert!(
        check_lp(&redundant, &claim(false)).is_ok(),
        "an optimal pair need not be strictly complementary"
    );
    assert!(
        check_lp(&redundant, &claim(true)).is_err(),
        "false strict-complementarity claim accepted"
    );
}

#[test]
fn checker_lp_infeasible_and_unbounded_reject_defects() {
    // x <= 0 and -x <= -1.
    let inst = lp_instance(&[&[1], &[-1]], &[0, -1], &[1]);
    assert!(
        check_lp(&inst, &LpResult::Infeasible { y: ints(&[1, 1]) }).is_ok(),
        "honest Farkas vector"
    );
    for (what, y) in [
        ("b^T y = 0 (not < 0)", ints(&[0, 0])),
        ("A^T y != 0", ints(&[1, 0])),
        ("negative entry", ints(&[-1, -1])),
        ("wrong length", ints(&[1])),
    ] {
        assert!(
            check_lp(&inst, &LpResult::Infeasible { y }).is_err(),
            "accepted Farkas defect: {what}"
        );
    }
    // max x s.t. -x <= 0 : unbounded.
    let unb = lp_instance(&[&[-1]], &[0], &[1]);
    assert!(
        check_lp(
            &unb,
            &LpResult::Unbounded {
                x: ints(&[0]),
                d: ints(&[1])
            }
        )
        .is_ok(),
        "honest ray"
    );
    for (what, x, d) in [
        ("d = 0", ints(&[0]), ints(&[0])),
        ("d worsens c", ints(&[0]), ints(&[-1])),
        ("A d > 0", ints(&[0]), ints(&[-1])),
        ("x infeasible", ints(&[-1]), ints(&[1])),
        ("wrong length d", ints(&[0]), ints(&[1, 1])),
    ] {
        assert!(
            check_lp(&unb, &LpResult::Unbounded { x, d }).is_err(),
            "accepted ray defect: {what}"
        );
    }
}

#[test]
fn checker_lp_enforces_farkas_support_bound() {
    // 1-d, four rows: y = (1,1,1,1) is a valid Farkas vector but has support 4 > rank A + 1 = 2.
    let inst = lp_instance(&[&[1], &[1], &[-1], &[-1]], &[0, 0, -1, 0], &[0]);
    let long = LpResult::Infeasible {
        y: ints(&[1, 1, 1, 1]),
    };
    assert!(
        check_lp(&inst, &long).is_err(),
        "support bound |supp y| <= rank A + 1 not enforced"
    );
    let circuit = LpResult::Infeasible {
        y: ints(&[1, 0, 1, 0]),
    };
    assert!(
        check_lp(&inst, &circuit).is_ok(),
        "a circuit of size 2 is fine"
    );
}

#[test]
fn checker_lp_standalone_infeasible_does_not_check_support_but_documents_it() {
    // Observation, not a defect: the standalone `check_infeasible` has no rank, so the bound lives in `check_lp` only.
    let inst = lp_instance(&[&[1], &[1], &[-1], &[-1]], &[0, 0, -1, 0], &[0]);
    let a = inst.a.clone();
    assert!(
        check_infeasible(&a, &inst.b, &inst.c, &ints(&[1, 1, 1, 1])).is_ok(),
        "check_infeasible is a pure Farkas check (support bound is only in check_lp)"
    );
}

#[test]
fn checker_lp_ragged_and_mismatched_shapes_never_panic() {
    let ragged_a = vec![ints(&[1, 2]), ints(&[3])];
    let shapes: Vec<(Vec<Vec<Rat>>, Vec<Rat>, Vec<Rat>)> = vec![
        (ragged_a.clone(), ints(&[1, 1]), ints(&[1, 1])),
        (ragged_a, ints(&[1]), ints(&[1, 1])),
        (vec![], ints(&[]), ints(&[1, 2])),
        (vec![], ints(&[1]), ints(&[])),
        (vec![vec![]], ints(&[0]), ints(&[1])),
        (vec![ints(&[1])], ints(&[]), ints(&[1])),
    ];
    for (a, b, c) in &shapes {
        for x in [vec![], ints(&[0]), ints(&[0, 0, 0])] {
            let msg = panics(|| {
                drop(check_optimal(a, b, c, (&x, &ints(&[0, 0]), &Rat::zero())));
                drop(check_infeasible(a, b, c, &x));
                drop(check_unbounded(a, b, c, &x, &x));
                drop(check_strictly_complementary(a, b, &x, &x));
            });
            assert!(
                msg.is_none(),
                "checker panicked on a={a:?} b={b:?} c={c:?}: {msg:?}"
            );
        }
    }
    // The JSON-level entry point with declared sizes that lie.
    let mut inst = lp_instance(&[&[1, 2], &[3, 4]], &[1, 1], &[1, 1]);
    inst.a[1].pop();
    let out = LpResult::Infeasible { y: ints(&[1, 1]) };
    assert!(
        panics(|| check_lp(&inst, &out)).is_none(),
        "check_lp panicked on a ragged instance"
    );
    assert!(
        check_lp(&inst, &out).is_err(),
        "check_lp must reject a ragged instance"
    );
}

#[test]
fn checker_lp_strict_complementarity_truncates_instead_of_rejecting_short_vectors() {
    // `check_strictly_complementary` zips A x, b and y: a short y (or x) silently skips rows.
    let a = vec![ints(&[1]), ints(&[-1])];
    let (b, x) = (ints(&[0, 0]), ints(&[0]));
    let verdict = check_strictly_complementary(&a, &b, &x, &[]);
    assert!(
        verdict.is_err(),
        "slack 0 and missing multiplier at both rows: accepted as strictly complementary"
    );
}

// ------------------------------------------------------------------ 1b. checker attacks (games)

/// Builds a game instance from JSON.
fn game(v: &Value) -> GameInstance {
    serde_json::from_value(without_expect(v.clone())).expect("well-formed game")
}

/// Builds a result with values, optional strategies and a certificate kind (+ biases).
fn result(values: &[&str], kind: &str, biases: Option<(Vec<Rat>, Vec<Rat>)>) -> GameResult {
    let (lower, upper) = biases.unzip();
    serde_json::from_value(json!({
        "values": values.iter().enumerate().map(|(i, v)| (i.to_string(), (*v).to_owned())).collect::<BTreeMap<_, _>>(),
        "strategy_max": {}, "strategy_min": {},
        "certificate": {"kind": kind, "h_lower": lower.map(|v| v.iter().map(ToString::to_string).collect::<Vec<_>>()),
                        "h_upper": upper.map(|v| v.iter().map(ToString::to_string).collect::<Vec<_>>())},
    }))
    .expect("well-formed result")
}

#[test]
fn checker_game_baselines_pass_and_basic_wrong_values_fail() {
    // Two-cycle, both weights 1, lambda 1/2: value 2 at each vertex.
    let g = game(&json!({"objective": "discounted", "lambda": "1/2",
        "vertices": [{"id": 0, "owner": "max"}, {"id": 1, "owner": "min"}],
        "edges": [{"from": 0, "to": 1, "weight": "1"}, {"from": 1, "to": 0, "weight": "1"}]}));
    assert!(
        check_game(&g, &result(&["2", "2"], "bellman", None)).is_ok(),
        "true Bellman values"
    );
    assert!(
        check_game(&g, &result(&["1", "2"], "bellman", None)).is_err(),
        "wrong value rejected"
    );
    assert!(
        check_game(&g, &result(&["2"], "bellman", None)).is_err(),
        "missing vertex value rejected"
    );
}

#[test]
fn checker_game_certificate_kind_comes_from_the_solution_not_the_objective() {
    // A discounted game whose true values are 2. The "solution" claims a parity_regions certificate with
    // values 1: all priorities default to 0 (even), every cycle is even, so the parity check is satisfied.
    let g = game(&json!({"objective": "discounted", "lambda": "1/2",
        "vertices": [{"id": 0, "owner": "max"}, {"id": 1, "owner": "min"}],
        "edges": [{"from": 0, "to": 1, "weight": "1"}, {"from": 1, "to": 0, "weight": "1"}]}));
    let wrong = result(&["1", "1"], "parity_regions", None);
    assert!(
        check_game(&g, &wrong).is_err(),
        "objective/certificate mismatch accepted: discounted game certified by parity_regions"
    );
}

#[test]
fn checker_game_discounted_instance_certified_by_gain_bias_values() {
    let g = game(&json!({"objective": "discounted", "lambda": "1/2",
        "vertices": [{"id": 0, "owner": "max"}, {"id": 1, "owner": "min"}],
        "edges": [{"from": 0, "to": 1, "weight": "1"}, {"from": 1, "to": 0, "weight": "1"}]}));
    // The same game certified as a mean-payoff game (values = mean payoff 1, biases 0 are consistent).
    let zeros = Some((
        vec![Rat::zero(), Rat::zero()],
        vec![Rat::zero(), Rat::zero()],
    ));
    let meanpayoff_values = result(&["1", "1"], "gain_bias", zeros);
    assert!(
        check_game(&g, &meanpayoff_values).is_err(),
        "discounted game certified with gain_bias values"
    );
}

#[test]
fn checker_game_bellman_does_not_validate_lambda_range() {
    // lambda = 1: v = 0 + 1 * v holds for every v, so an arbitrary value is "certified".
    let g = game(&json!({"objective": "discounted", "lambda": "1",
        "vertices": [{"id": 0, "owner": "max"}], "edges": [{"from": 0, "to": 0, "weight": "0"}]}));
    assert!(
        check_game(&g, &result(&["7"], "bellman", None)).is_err(),
        "lambda = 1 accepted (not in (0,1))"
    );
}

#[test]
fn checker_game_bellman_does_not_validate_negative_lambda() {
    let g2 = game(&json!({"objective": "discounted", "lambda": "-1/2",
        "vertices": [{"id": 0, "owner": "max"}], "edges": [{"from": 0, "to": 0, "weight": "3"}]}));
    // v = 3 - v/2 -> v = 2 : consistent with the equation but lambda is out of range.
    assert!(
        check_game(&g2, &result(&["2"], "bellman", None)).is_err(),
        "negative lambda accepted"
    );
}

#[test]
fn checker_game_does_not_validate_random_probabilities() {
    // Random vertex 0 has probabilities 1/2 + 1/4 = 3/4 (invalid arena). Self-loops of weight 2 everywhere:
    // the true value is 2 at both vertices. With sub-stochastic P the certificate "value 1 at vertex 0" satisfies
    // every inequality (v0 = P v: 1 = 1/2 * 1 + 1/4 * 2 ; bias h = (1, 0) is exact).
    let g = game(&json!({"objective": "meanpayoff",
        "vertices": [{"id": 0, "owner": "random"}, {"id": 1, "owner": "max"}],
        "edges": [{"from": 0, "to": 0, "weight": "2", "prob": "1/2"}, {"from": 0, "to": 1, "weight": "2", "prob": "1/4"},
                  {"from": 1, "to": 1, "weight": "2"}]}));
    let bias = Some((vec![qi(1), qi(0)], vec![qi(1), qi(0)]));
    assert!(
        check_game(&g, &result(&["1", "2"], "gain_bias", bias)).is_err(),
        "arena with probabilities summing to 3/4 accepted"
    );
}

#[test]
fn checker_game_unknown_owner_is_fail_safe_not_a_hole() {
    // An unknown owner is treated as owned by both players, which only makes the certificate harder to satisfy:
    // a self-loop of weight 1 next to one of weight 5 cannot satisfy both one-player systems.
    let weird = game(&json!({"objective": "meanpayoff",
        "vertices": [{"id": 0, "owner": "banana"}],
        "edges": [{"from": 0, "to": 0, "weight": "1"}, {"from": 0, "to": 0, "weight": "5"}]}));
    let bias = Some((vec![qi(0)], vec![qi(0)]));
    assert!(
        check_game(&weird, &result(&["3"], "gain_bias", bias)).is_err(),
        "unknown owner certified a value strictly between two payoffs"
    );
}

#[test]
fn checker_game_rejects_player_dead_end() {
    // Observation (passes): a Max/Min vertex without edges is refused (by the strategy check, not by arena validation).
    let dead_end = game(
        &json!({"objective": "meanpayoff", "vertices": [{"id": 0, "owner": "max"}], "edges": []}),
    );
    let bias = Some((vec![qi(0)], vec![qi(0)]));
    assert!(
        check_game(&dead_end, &result(&["12345"], "gain_bias", bias)).is_err(),
        "player dead end accepted"
    );
}

#[test]
fn checker_game_random_dead_end_is_not_rejected() {
    // A random vertex without outgoing edges has an empty outcome list: every inequality degenerates to
    // `v <= 0`-style constraints and value 0 with zero biases is "certified" on an arena that violates
    // "every vertex has >= 1 outgoing edge".
    let dead_end = game(
        &json!({"objective": "meanpayoff", "vertices": [{"id": 0, "owner": "random"}], "edges": []}),
    );
    let bias = Some((vec![qi(0)], vec![qi(0)]));
    assert!(
        check_game(&dead_end, &result(&["0"], "gain_bias", bias)).is_err(),
        "random dead end accepted"
    );
}

#[test]
fn checker_game_duplicate_vertex_ids_are_not_rejected() {
    // ids [0, 0]: vertex 1 never defined (owner ""), vertex 0 defined twice.
    let dup = game(&json!({"objective": "meanpayoff",
        "vertices": [{"id": 0, "owner": "max"}, {"id": 0, "owner": "min"}],
        "edges": [{"from": 0, "to": 0, "weight": "1"}]}));
    let bias = Some((vec![qi(0), qi(0)], vec![qi(0), qi(0)]));
    assert!(
        check_game(&dup, &result(&["1", "1"], "gain_bias", bias)).is_err(),
        "duplicate vertex ids accepted"
    );
}

#[test]
fn checker_game_ragged_and_out_of_range_inputs_never_panic() {
    let cases = [
        json!({"objective": "meanpayoff", "vertices": [{"id": 5, "owner": "max"}], "edges": []}),
        json!({"objective": "meanpayoff", "vertices": [{"id": 0, "owner": "max"}], "edges": [{"from": 0, "to": 9, "weight": "1"}]}),
        json!({"objective": "meanpayoff", "vertices": [], "edges": []}),
        json!({"objective": "reachability", "vertices": [{"id": 0, "owner": "max"}], "edges": [{"from": 0, "to": 0}], "target": [4]}),
        json!({"objective": "discounted", "vertices": [{"id": 0, "owner": "max"}], "edges": [{"from": 0, "to": 0}]}),
    ];
    for case in &cases {
        for kind in ["bellman", "gain_bias", "parity_regions", "weird"] {
            let g = game(case);
            let res = result(&["0"], kind, Some((vec![qi(0)], vec![qi(0), qi(1)])));
            let msg = panics(|| check_game(&g, &res));
            assert!(
                msg.is_none(),
                "check_game panicked on {case} / {kind}: {msg:?}"
            );
        }
    }
}

/// A result with explicit positional strategies (`(vertex, successor)` pairs) and optional biases.
fn result_with_strategies(
    values: &[&str],
    kind: &str,
    biases: Option<(Vec<Rat>, Vec<Rat>)>,
    (strategy_max, strategy_min): (&[(usize, usize)], &[(usize, usize)]),
) -> GameResult {
    let mut base = serde_json::to_value(result(values, kind, biases)).expect("serializes");
    base["strategy_max"] = json!(
        strategy_max
            .iter()
            .map(|(v, s)| (v.to_string(), *s))
            .collect::<BTreeMap<_, _>>()
    );
    base["strategy_min"] = json!(
        strategy_min
            .iter()
            .map(|(v, s)| (v.to_string(), *s))
            .collect::<BTreeMap<_, _>>()
    );
    serde_json::from_value(base).expect("well-formed result")
}

#[test]
fn checker_lp_optimal_each_equation_is_checked_independently() {
    // max x1 + x2 with the box rows of the first test; optimum 5 at (2, 3), y = (1, 1, 0, 0).
    let inst = lp_instance(
        &[&[1, 0], &[0, 1], &[-1, 0], &[0, -1]],
        &[2, 3, 0, 0],
        &[1, 1],
    );
    let wrong = |x: &[i64], y: Vec<Rat>, value: i64| LpResult::Optimal {
        x: ints(x),
        y,
        value: qi(value),
        strictly_complementary: false,
    };
    // b^T y = 5 = value and x feasible with c^T x = 5, but A^T y = (0, 5/3) != c.
    let five_thirds = Rat::ratio(5, 3).expect("nonzero");
    assert!(
        check_lp(
            &inst,
            &wrong(
                &[2, 3],
                vec![Rat::zero(), five_thirds, Rat::zero(), Rat::zero()],
                5
            )
        )
        .is_err(),
        "A^T y != c accepted"
    );
    // dual side fine (b^T y = 5 = value, A^T y = c) but the claimed primal point has c^T x = 4.
    assert!(
        check_lp(&inst, &wrong(&[2, 2], ints(&[1, 1, 0, 0]), 5)).is_err(),
        "c^T x != value accepted"
    );
}

#[test]
fn checker_lp_farkas_vector_with_negative_image_is_rejected() {
    // x <= 0 and -x <= -1; y = (0, 2) has A^T y = -2 != 0 and b^T y = -2 < 0.
    let inst = lp_instance(&[&[1], &[-1]], &[0, -1], &[1]);
    assert!(
        check_lp(&inst, &LpResult::Infeasible { y: ints(&[0, 2]) }).is_err(),
        "A^T y < 0 accepted as a Farkas vector"
    );
}

#[test]
fn checker_lp_ray_must_satisfy_a_d_le_0_even_when_c_d_is_positive() {
    // max x1 + x2 s.t. x1 <= 0, -x2 <= 0 : d = (0, 1) is a ray; d = (1, 1) has c^T d = 2 > 0 but A d = (1, -1) has a positive entry.
    let inst = lp_instance(&[&[1, 0], &[0, -1]], &[0, 0], &[1, 1]);
    assert!(
        check_lp(
            &inst,
            &LpResult::Unbounded {
                x: ints(&[0, 0]),
                d: ints(&[0, 1])
            }
        )
        .is_ok(),
        "honest ray"
    );
    assert!(
        check_lp(
            &inst,
            &LpResult::Unbounded {
                x: ints(&[0, 0]),
                d: ints(&[1, 1])
            }
        )
        .is_err(),
        "A d > 0 accepted"
    );
    assert!(
        check_lp(
            &inst,
            &LpResult::Unbounded {
                x: ints(&[1, 0]),
                d: ints(&[0, 1])
            }
        )
        .is_err(),
        "infeasible base point accepted"
    );
}

#[test]
fn checker_lp_farkas_support_exactly_rank_plus_two_is_rejected() {
    // 1-d: x <= 0 (twice), -x <= -1 ... y = (1, 1, 2) has support 3 = rank + 2.
    let inst = lp_instance(&[&[1], &[1], &[-1]], &[0, 0, -1], &[0]);
    assert!(
        check_lp(
            &inst,
            &LpResult::Infeasible {
                y: ints(&[1, 1, 2])
            }
        )
        .is_err(),
        "support rank+2 accepted"
    );
    assert!(
        check_lp(
            &inst,
            &LpResult::Infeasible {
                y: ints(&[1, 0, 1])
            }
        )
        .is_ok(),
        "support rank+1 is a circuit"
    );
}

#[test]
fn checker_lp_declared_dimensions_must_match_the_data() {
    let mut inst = lp_instance(&[&[1], &[-1]], &[0, -1], &[1]);
    let good = LpResult::Infeasible { y: ints(&[1, 1]) };
    assert!(check_lp(&inst, &good).is_ok(), "baseline");
    inst.n = 5;
    assert!(
        check_lp(&inst, &good).is_err(),
        "declared n = 5 for a 1-column problem accepted"
    );
    inst.n = 1;
    inst.m = 7;
    assert!(
        check_lp(&inst, &good).is_err(),
        "declared m = 7 for a 2-row problem accepted"
    );
}

#[test]
fn checker_game_each_bellman_and_gain_bias_clause_is_necessary() {
    // Random vertex 0 -> 1 (prob 1), weight 1; vertex 1 Max self-loop weight 0; lambda 1/2.
    // True values: v1 = 0, v0 = 1 + 0 = 1. Nobody points to vertex 0, so a wrong v0 breaks only its own equation.
    let g = game(&json!({"objective": "discounted", "lambda": "1/2",
        "vertices": [{"id": 0, "owner": "random"}, {"id": 1, "owner": "max"}],
        "edges": [{"from": 0, "to": 1, "weight": "1", "prob": "1"}, {"from": 1, "to": 1, "weight": "0"}]}));
    assert!(
        check_game(&g, &result(&["1", "0"], "bellman", None)).is_ok(),
        "true values"
    );
    assert!(
        check_game(&g, &result(&["5", "0"], "bellman", None)).is_err(),
        "random-vertex expectation unchecked"
    );
    // Mean payoff, single Max vertex with a weight-1 self-loop: value 1. Too high fails the lower system only; too low the upper only.
    let mp = game(
        &json!({"objective": "meanpayoff", "vertices": [{"id": 0, "owner": "max"}], "edges": [{"from": 0, "to": 0, "weight": "1"}]}),
    );
    let zero = || Some((vec![qi(0)], vec![qi(0)]));
    assert!(
        check_game(&mp, &result(&["1"], "gain_bias", zero())).is_ok(),
        "true value"
    );
    assert!(
        check_game(&mp, &result(&["2"], "gain_bias", zero())).is_err(),
        "value above the guarantee accepted (lower system)"
    );
    assert!(
        check_game(&mp, &result(&["0"], "gain_bias", zero())).is_err(),
        "value below the guarantee accepted (upper system)"
    );
    // Same, but isolating the gain inequality from the bias inequality: a self-loop of weight 0 with biases chosen so
    // that the bias inequality holds and only the gain inequality fails is impossible for a single loop, so use two vertices.
    let two = game(&json!({"objective": "meanpayoff",
        "vertices": [{"id": 0, "owner": "max"}, {"id": 1, "owner": "max"}],
        "edges": [{"from": 0, "to": 1, "weight": "0"}, {"from": 1, "to": 1, "weight": "0"}]}));
    // values (1, 0): lower gain inequality v0 <= v1 fails (1 <= 0), bias with h = (-1, 0): v0 + h0 = 0 <= 0 + h1 = 0 holds.
    let bias = Some((vec![qi(-1), qi(0)], vec![qi(-1), qi(0)]));
    assert!(
        check_game(&two, &result(&["1", "0"], "gain_bias", bias)).is_err(),
        "gain inequality unchecked"
    );
    // values (0, 0), h = (1, 0): gain holds (0 <= 0), bias 0 + 1 <= 0 + 0 fails for the lower system.
    let bias2 = Some((vec![qi(1), qi(0)], vec![qi(1), qi(0)]));
    assert!(
        check_game(&two, &result(&["0", "0"], "gain_bias", bias2)).is_err(),
        "bias inequality unchecked"
    );
}

#[test]
fn checker_game_fixed_strategy_must_be_a_successor_and_binds() {
    // Max vertex 0 with edges to 0 (weight 1) and 1 (weight 5); vertex 1 self-loop weight 0. Value (1, 0): the loop.
    let g = game(&json!({"objective": "meanpayoff",
        "vertices": [{"id": 0, "owner": "max"}, {"id": 1, "owner": "max"}],
        "edges": [{"from": 0, "to": 0, "weight": "1"}, {"from": 0, "to": 1, "weight": "5"}, {"from": 1, "to": 1, "weight": "0"}]}));
    let bias = || Some((vec![qi(0), qi(0)], vec![qi(4), qi(0)]));
    let honest = result_with_strategies(&["1", "0"], "gain_bias", bias(), (&[(0, 0)], &[]));
    assert!(
        check_game(&g, &honest).is_ok(),
        "honest certificate (strategy = the loop; upper bias h = (4, 0))"
    );
    let wrong = result_with_strategies(&["1", "0"], "gain_bias", bias(), (&[(0, 1)], &[]));
    assert!(
        check_game(&g, &wrong).is_err(),
        "strategy 0 -> 1 guarantees 0, not 1"
    );
    // Value (5, 0) satisfies the upper system for Max free; with a strategy naming a non-successor the lower system is vacuous.
    let upper_ok = Some((vec![qi(0), qi(0)], vec![qi(0), qi(0)]));
    let nonsuccessor = result_with_strategies(&["5", "0"], "gain_bias", upper_ok, (&[(0, 7)], &[]));
    assert!(
        check_game(&g, &nonsuccessor).is_err(),
        "strategy naming a non-successor accepted"
    );
}

#[test]
fn checker_game_parity_value_and_cycle_clauses() {
    // One vertex, priority 1, self-loop: Min wins (odd cycle), the true value is 0.
    let g = game(
        &json!({"objective": "parity", "vertices": [{"id": 0, "owner": "max", "priority": 1}], "edges": [{"from": 0, "to": 0}]}),
    );
    assert!(
        check_game(&g, &result(&["0"], "parity_regions", None)).is_ok(),
        "true value 0"
    );
    assert!(
        check_game(&g, &result(&["1"], "parity_regions", None)).is_err(),
        "odd self-loop certified as a Max win"
    );
    assert!(
        check_game(&g, &result(&["2"], "parity_regions", None)).is_err(),
        "non 0/1 parity value accepted"
    );
}

#[test]
fn checker_lp_full_support_circuit_is_accepted() {
    // rank A = 2, y = (0, 1, 2, 2) is a Farkas circuit of size 3 = rank + 1; b^T y = 1 - 2 = -1 < 0.
    let inst = lp_instance(
        &[&[-2, 2], &[0, -2], &[0, 2], &[0, -1]],
        &[0, 1, 0, -1],
        &[0, 0],
    );
    assert!(
        check_lp(
            &inst,
            &LpResult::Infeasible {
                y: ints(&[0, 1, 2, 2])
            }
        )
        .is_ok(),
        "honest circuit rejected (rank under-counted?)"
    );
}

#[test]
fn checker_game_bellman_strategy_must_attain_the_extremum() {
    // Max vertex 0: -> 1 (weight 1), -> 2 (weight 0); vertices 1, 2 absorbing with weight 0; lambda 1/2.
    // Values (1, 0, 0). The strategy must pick 1 (score 1), not 2 (score 0), although the values satisfy the equation.
    let g = game(&json!({"objective": "discounted", "lambda": "1/2",
        "vertices": [{"id": 0, "owner": "max"}, {"id": 1, "owner": "max"}, {"id": 2, "owner": "max"}],
        "edges": [{"from": 0, "to": 1, "weight": "1"}, {"from": 0, "to": 2, "weight": "0"},
                  {"from": 1, "to": 1, "weight": "0"}, {"from": 2, "to": 2, "weight": "0"}]}));
    let good = result_with_strategies(&["1", "0", "0"], "bellman", None, (&[(0, 1)], &[]));
    let bad = result_with_strategies(&["1", "0", "0"], "bellman", None, (&[(0, 2)], &[]));
    assert!(check_game(&g, &good).is_ok(), "optimal strategy");
    assert!(
        check_game(&g, &bad).is_err(),
        "non-attaining strategy accepted"
    );
}

#[test]
fn checker_game_parity_region_must_be_closed_under_the_winners_strategy() {
    // Max 0 -> 1 where vertex 1 has no outgoing edge (so it lies on no cycle and cannot trip the cycle clause; its
    // unknown owner skips the strategy check). The region of the value-1 vertex 0 reaches the value-0 vertex 1: only
    // the closure clause can refuse the values (1, 0).
    let g = game(&json!({"objective": "parity",
        "vertices": [{"id": 0, "owner": "max", "priority": 0}, {"id": 1, "owner": "banana", "priority": 0}],
        "edges": [{"from": 0, "to": 1}]}));
    assert!(
        check_game(&g, &result(&["1", "0"], "parity_regions", None)).is_err(),
        "non-closed region accepted"
    );
}

// --------------------------------------------------------------- 1c. checker attacks (tropical)

/// Builds a tropical instance (`None` is `-inf`).
fn trop_instance(a: &[&[Option<i64>]], b: &[&[Option<i64>]]) -> TropicalInstance {
    let enc = |rows: &[&[Option<i64>]]| -> Vec<Vec<String>> {
        rows.iter()
            .map(|r| {
                r.iter()
                    .map(|e| e.map_or_else(|| "-inf".to_owned(), |v| v.to_string()))
                    .collect()
            })
            .collect()
    };
    serde_json::from_value(
        json!({"m": a.len(), "n": a.first().map_or(0, |r| r.len()), "A": enc(a), "B": enc(b)}),
    )
    .expect("well-formed tropical instance")
}

fn trop_result(x: &[Option<i64>], certs: &[(usize, &[(usize, usize)])]) -> TropicalResult {
    let xs: Vec<TropEntry> = x
        .iter()
        .map(|e| e.map_or(TropEntry::NegInf, |v| TropEntry::Finite(qi(v))))
        .collect();
    let certificates = certs
        .iter()
        .map(|(i, map)| {
            (
                i.to_string(),
                map.iter().map(|(k, r)| (k.to_string(), *r)).collect(),
            )
        })
        .collect();
    TropicalResult::new(xs, certificates)
}

#[test]
fn checker_tropical_rejects_every_single_defect() {
    // x0 + 1 <= x1 (row 0), x1 - 1 <= x0 + 0 -> x0 + 1 <= x1 <= x0 + 1... : A=[[0+1? ]]
    // Row 0: max(A00 + x0) = x0 + 1 <= B01 + x1 = x1.   Row 1: x1 - 1 <= x0 + 0 -> x1 <= x0 + 1. Feasible with x1 = x0 + 1.
    let inst = trop_instance(
        &[&[Some(1), None], &[None, Some(-1)]],
        &[&[None, Some(0)], &[Some(0), None]],
    );
    assert!(
        check_tropical(&inst, &trop_result(&[Some(0), Some(1)], &[])).is_ok(),
        "honest finite solution"
    );
    assert!(
        check_tropical(&inst, &trop_result(&[Some(0), Some(0)], &[])).is_err(),
        "row violated"
    );
    // All -inf with a cycle certificate of weight 0 (not negative): coordinate 0 -> row 0 (-1) -> coordinate 1 (0) -> row 1 (+1) -> coordinate 0 (0).
    let zero_cycle: &[(usize, &[(usize, usize)])] =
        &[(0, &[(0, 0), (1, 1)]), (1, &[(0, 0), (1, 1)])];
    assert!(
        check_tropical(&inst, &trop_result(&[None, None], zero_cycle)).is_err(),
        "zero-weight cycle accepted as proof of -inf"
    );
    assert!(
        check_tropical(&inst, &trop_result(&[None, None], &[])).is_err(),
        "-inf without certificates accepted"
    );
    let out_of_range: &[(usize, &[(usize, usize)])] = &[(0, &[(0, 9)]), (1, &[(1, 9)])];
    assert!(
        check_tropical(&inst, &trop_result(&[None, None], out_of_range)).is_err(),
        "row index out of range accepted"
    );
    let mut lying = trop_result(&[Some(0), Some(1)], &[]);
    lying.status = "infeasible".to_owned();
    assert!(
        check_tropical(&inst, &lying).is_err(),
        "status inconsistent with x accepted"
    );
    assert!(
        check_tropical(&inst, &trop_result(&[Some(0)], &[])).is_err(),
        "short x accepted"
    );
}

#[test]
fn checker_tropical_finite_left_side_against_empty_right_side_is_a_violation() {
    // x0 + 0 <= max over the empty set (-inf): only x0 = -inf solves it.
    let inst = trop_instance(&[&[Some(0)]], &[&[None]]);
    assert!(
        check_tropical(&inst, &trop_result(&[Some(0)], &[])).is_err(),
        "finite lhs vs -inf rhs accepted"
    );
}

#[test]
fn checker_tropical_nonnegative_cycle_found_through_the_best_of_two_paths() {
    // Certificate graph: c0 -> r0 (0), c1 -> r1 (0); r0 -> c0 (-1), r0 -> c1 (+1), r1 -> c0 (0).
    // Cycle c0 r0 c0 weighs -1 but c0 r0 c1 r1 c0 weighs +1: a certificate claiming both coordinates are -inf is invalid.
    let inst = trop_instance(
        &[&[Some(0), None], &[None, Some(0)]],
        &[&[Some(-1), Some(1)], &[Some(0), None]],
    );
    let both: &[(usize, &[(usize, usize)])] = &[(0, &[(0, 0), (1, 1)]), (1, &[(0, 0), (1, 1)])];
    assert!(
        check_tropical(&inst, &trop_result(&[None, None], both)).is_err(),
        "positive cycle through two path choices missed"
    );
}

#[test]
fn checker_tropical_positive_cycle_needs_the_maximum_over_parallel_walks() {
    // Found by searching small instances for a certificate graph on which a min-instead-of-max Floyd-Warshall misses
    // every nonnegative cycle: Min's choice tau = {0: 0, 1: 1, 2: 2} for all three coordinates, x all -inf. The cycle
    // c0 -> r0 -> c1 -> r1 -> c0 weighs (-0 + 3) + (3 + 0) = 6 >= 0, so the certificate is invalid.
    let inst = trop_instance(
        &[
            &[Some(0), None, Some(0)],
            &[Some(-2), Some(-3), None],
            &[None, None, Some(3)],
        ],
        &[
            &[Some(-1), Some(3), Some(-1)],
            &[Some(0), Some(-1), Some(-3)],
            &[Some(1), Some(-2), Some(-1)],
        ],
    );
    let tau: &[(usize, usize)] = &[(0, 0), (1, 1), (2, 2)];
    let all: &[(usize, &[(usize, usize)])] = &[(0, tau), (1, tau), (2, tau)];
    assert!(
        check_tropical(&inst, &trop_result(&[None, None, None], all)).is_err(),
        "nonnegative cycle missed"
    );
}

#[test]
fn checker_tropical_ragged_never_panics() {
    let mut inst = trop_instance(
        &[&[Some(0), Some(1)], &[Some(1), None]],
        &[&[Some(0), None], &[None, Some(2)]],
    );
    inst.a[1].pop();
    let out = trop_result(&[None, None], &[(0, &[(0, 1), (1, 0)])]);
    assert!(
        panics(|| check_tropical(&inst, &out)).is_none(),
        "ragged A panicked"
    );
    assert!(
        check_tropical(&inst, &out).is_err(),
        "ragged A must be rejected"
    );
}

// --------------------------------------------------------------------- 2. LP differential tests

/// One fixture of `testdata/audit/lp.json`.
#[derive(Deserialize)]
struct AuditLp {
    /// Category label.
    cat: String,
    /// Variables.
    n: usize,
    /// Rows.
    m: usize,
    /// Constraint matrix.
    #[serde(rename = "A")]
    a: Vec<Vec<Rat>>,
    /// Right-hand side.
    b: Vec<Rat>,
    /// Objective.
    c: Vec<Rat>,
    /// refsolve's answer.
    expect: AuditExpect,
}

/// refsolve's answer: status and (when optimal) value.
#[derive(Deserialize)]
struct AuditExpect {
    /// Status word.
    status: String,
    /// Optimal value.
    value: Option<Rat>,
}

impl AuditLp {
    /// The problem.
    fn problem(&self) -> LpProblem {
        assert_eq!(
            (self.a.len(), self.c.len()),
            (self.m, self.n),
            "fixture shape"
        );
        LpProblem::from_rows(self.a.clone(), self.b.clone(), self.c.clone())
            .expect("fixture is well-formed")
    }

    /// Largest bit length of any entry.
    fn max_bits(&self) -> u64 {
        self.a
            .iter()
            .flatten()
            .chain(&self.b)
            .chain(&self.c)
            .map(Rat::bits)
            .max()
            .unwrap_or(0)
    }
}

/// Compares one backend's answer with refsolve's and checks the certificate; returns failures.
fn lp_failures(
    label: &str,
    backend: &dyn LpBackend,
    case: &AuditLp,
    tally: &mut BTreeMap<String, usize>,
) -> Vec<String> {
    let problem = case.problem();
    let outcome = match backend.solve(&problem) {
        Ok(outcome) => outcome,
        Err(err) => {
            return vec![format!(
                "{label} {} m={} n={}: error {err}",
                case.cat, case.m, case.n
            )];
        }
    };
    *tally
        .entry(format!("{label}/{}", status(&outcome)))
        .or_default() += 1;
    if let LpOutcome::Infeasible { y } = &outcome
        && farkas_support_error(&problem, y).is_some()
    {
        *tally
            .entry(format!("{label}/farkas-support-above-rank+1"))
            .or_default() += 1;
    }
    let mut failures = Vec::new();
    if status(&outcome) != case.expect.status {
        failures.push(format!(
            "{label} {} m={} n={}: status {} vs refsolve {}",
            case.cat,
            case.m,
            case.n,
            status(&outcome),
            case.expect.status
        ));
    }
    if let (LpOutcome::Optimal { value, .. }, Some(want)) = (&outcome, &case.expect.value)
        && value != want
    {
        failures.push(format!(
            "{label} {}: value {value} vs refsolve {want}",
            case.cat
        ));
    }
    if let Some(err) = certificate_error(&problem, &outcome, backend.strictly_complementary()) {
        failures.push(format!(
            "{label} {} m={} n={}: certificate rejected: {err}",
            case.cat, case.m, case.n
        ));
    }
    failures
}

#[test]
fn diff_lp_reference_simplex_vs_refsolve_all_fixtures() {
    let cases: Vec<AuditLp> = fixture("lp.json");
    let mut tally = BTreeMap::new();
    let failures: Vec<String> = cases
        .iter()
        .flat_map(|c| lp_failures("simplex", &ReferenceSimplex::new(), c, &mut tally))
        .collect();
    println!(
        "reference simplex vs refsolve: {} instances, {tally:?}",
        cases.len()
    );
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn diff_lp_paper_backend_vs_refsolve_and_simplex() {
    let cases: Vec<AuditLp> = fixture("lp.json");
    let paper = PaperBackend::direct();
    let mut tally = BTreeMap::new();
    let (mut failures, mut ran, mut skipped) = (Vec::new(), 0_usize, 0_usize);
    for case in &cases {
        // Debug builds make the paper pipeline slow (README: 10^3-10^4 x the simplex): keep to small shapes.
        if case.m > sized(5, 12) || case.n > sized(2, 3) || case.max_bits() > sized(32, 80) {
            skipped += 1;
            continue;
        }
        ran += 1;
        failures.extend(lp_failures("paper", &paper, case, &mut tally));
        let problem = case.problem();
        if let (Ok(a), Ok(b)) = (
            paper.solve(&problem),
            ReferenceSimplex::new().solve(&problem),
        ) && status(&a) != status(&b)
        {
            failures.push(format!("paper vs simplex status differ on {}", case.cat));
        }
    }
    println!("paper vs refsolve: ran {ran}, skipped {skipped} (size), {tally:?}");
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn diff_lp_paper_backend_on_wide_coefficients_2pm200_and_growing_bits() {
    // The 2^+-200 scalings and the 128/256-bit instances at the fixed shape 4x2 (+ box rows): one by one.
    let cases: Vec<AuditLp> = fixture("lp.json");
    let paper = PaperBackend::direct();
    let mut tally = BTreeMap::new();
    let mut failures = Vec::new();
    let mut ran = 0_usize;
    for case in cases.iter().filter(|c| {
        (c.cat.starts_with("scaled") || c.cat.starts_with("bits_"))
            && c.max_bits() > 80
            && c.m <= sized(5, 8)
            && c.n <= sized(2, 3)
    }) {
        ran += 1;
        failures.extend(lp_failures("paper", &paper, case, &mut tally));
    }
    println!("paper on wide coefficients: ran {ran}, {tally:?}");
    assert!(
        ran >= sized(3, 25),
        "expected the wide-coefficient fixtures, got {ran}"
    );
    assert!(failures.is_empty(), "{failures:#?}");
}

/// A random LP of the named family, built here (not from fixtures).
fn random_family_lp(rng: &mut Rng, family: usize) -> (Vec<Vec<Rat>>, Vec<Rat>, Vec<Rat>) {
    let n = rng.int(1, 3) as usize;
    let mut m = rng.int(2, 6) as usize;
    let mut rows: Vec<Vec<i64>> = (0..m)
        .map(|_| (0..n).map(|_| rng.int(-3, 3)).collect())
        .collect();
    let mut b: Vec<i64> = (0..m).map(|_| rng.int(-2, 6)).collect();
    let mut c: Vec<i64> = (0..n).map(|_| rng.int(-3, 3)).collect();
    match family {
        // degenerate: every row tight at a common point
        0 => {
            let x0: Vec<i64> = (0..n).map(|_| rng.int(-2, 2)).collect();
            for (row, bi) in rows.iter().zip(b.iter_mut()) {
                *bi = row.iter().zip(&x0).map(|(a, x)| a * x).sum();
            }
        }
        // rank deficient: one column is a multiple of another
        1 if n >= 2 => {
            for row in &mut rows {
                row[1] = 2 * row[0];
            }
        }
        // redundant: duplicate every row, loosen one copy
        2 => {
            let copies: Vec<(Vec<i64>, i64)> =
                rows.iter().cloned().zip(b.iter().copied()).collect();
            for (r, bi) in copies {
                rows.push(r);
                b.push(bi + rng.int(0, 2));
            }
            m = rows.len();
        }
        // zero objective (feasibility), possibly with a zero row
        3 => {
            c = vec![0; n];
            rows[0] = vec![0; n];
        }
        _ => {}
    }
    let _ = m;
    (rows.iter().map(|r| ints(r)).collect(), ints(&b), ints(&c))
}

#[test]
fn diff_lp_random_inrust_paper_vs_simplex_with_certificates() {
    let mut rng = Rng(0xA0D1_7001);
    let paper = PaperBackend::direct();
    let simplex = ReferenceSimplex::new();
    let mut tally: BTreeMap<String, usize> = BTreeMap::new();
    let mut failures = Vec::new();
    let mut total = 0_usize;
    for round in 0..sized(40, 200) {
        let family = round % 5;
        let (rows, b, c) = random_family_lp(&mut rng, family);
        let problem = LpProblem::from_rows(rows, b, c).expect("shape");
        let (p, s) = (paper.solve(&problem), simplex.solve(&problem));
        total += 1;
        match (p, s) {
            (Ok(p), Ok(s)) => {
                *tally.entry(status(&p).to_owned()).or_default() += 1;
                if status(&p) != status(&s) {
                    failures.push(format!(
                        "round {round}: status {} vs {}",
                        status(&p),
                        status(&s)
                    ));
                }
                if let (LpOutcome::Optimal { value: v1, .. }, LpOutcome::Optimal { value: v2, .. }) =
                    (&p, &s)
                    && v1 != v2
                {
                    failures.push(format!("round {round}: value {v1} vs {v2}"));
                }
                for (label, outcome, strict) in [("paper", &p, true), ("simplex", &s, false)] {
                    if let Some(err) = certificate_error(&problem, outcome, strict) {
                        failures.push(format!("round {round} {label}: {err}"));
                    }
                }
            }
            (p, s) => failures.push(format!("round {round}: paper {p:?} simplex {s:?}")),
        }
    }
    println!("random in-Rust LPs: {total} paper-vs-simplex comparisons, statuses {tally:?}");
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn diff_lp_homogeneity_scaling_invariance_up_to_2pm200() {
    // Row scaling by 2^k_i and column scaling by 2^s_j (x = 2^s x') leave status and value unchanged.
    let mut rng = Rng(0x5CA1_0002);
    let simplex = ReferenceSimplex::new();
    let paper = PaperBackend::direct();
    let mut failures = Vec::new();
    for round in 0..sized(6, 40) {
        let (rows, b, c) = random_family_lp(&mut rng, round % 3);
        let base = LpProblem::from_rows(rows.clone(), b.clone(), c.clone()).expect("shape");
        let rs: Vec<i64> = (0..rows.len()).map(|_| rng.int(-200, 200)).collect();
        let cs: Vec<i64> = (0..c.len()).map(|_| rng.int(-200, 200)).collect();
        let scaled_rows: Vec<Vec<Rat>> = rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                r.iter()
                    .enumerate()
                    .map(|(j, v)| v * &Rat::pow2(rs[i] + cs[j]))
                    .collect()
            })
            .collect();
        let scaled_b: Vec<Rat> = b
            .iter()
            .enumerate()
            .map(|(i, v)| v * &Rat::pow2(rs[i]))
            .collect();
        let scaled_c: Vec<Rat> = c
            .iter()
            .enumerate()
            .map(|(j, v)| v * &Rat::pow2(cs[j]))
            .collect();
        let scaled = LpProblem::from_rows(scaled_rows, scaled_b, scaled_c).expect("shape");
        let pair: [(&str, &dyn LpBackend); 2] = [("simplex", &simplex), ("paper", &paper)];
        for (label, backend) in pair {
            let (o1, o2) = (
                backend.solve(&base).expect("base solves"),
                backend.solve(&scaled).expect("scaled solves"),
            );
            if status(&o1) != status(&o2) {
                failures.push(format!(
                    "{label} round {round}: status {} vs scaled {}",
                    status(&o1),
                    status(&o2)
                ));
            }
            if let (LpOutcome::Optimal { value: v1, .. }, LpOutcome::Optimal { value: v2, .. }) =
                (&o1, &o2)
                && v1 != v2
            {
                failures.push(format!("{label} round {round}: value {v1} vs scaled {v2}"));
            }
            if let Some(err) = certificate_error(&scaled, &o2, backend.strictly_complementary()) {
                failures.push(format!("{label} round {round}: scaled certificate: {err}"));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn diff_lp_degenerate_edge_shapes_both_backends() {
    // m = 0 / n = 0 / zero rows / zero objective.
    let (simplex, paper) = (ReferenceSimplex::new(), PaperBackend::direct());
    let backends: [(&str, &dyn LpBackend); 2] = [("simplex", &simplex), ("paper", &paper)];
    let cases: Vec<(&str, Vec<Vec<Rat>>, Vec<Rat>, Vec<Rat>, &str)> = vec![
        ("m=0 n=0", vec![], vec![], vec![], "optimal"),
        (
            "n=0 feasible",
            vec![vec![], vec![]],
            ints(&[0, 3]),
            vec![],
            "optimal",
        ),
        (
            "n=0 infeasible",
            vec![vec![], vec![]],
            ints(&[0, -1]),
            vec![],
            "infeasible",
        ),
        ("m=0 n=2 c=0", vec![], vec![], ints(&[0, 0]), "optimal"),
        ("m=0 n=2 c!=0", vec![], vec![], ints(&[1, 0]), "unbounded"),
        (
            "zero row b<0",
            vec![ints(&[0, 0])],
            ints(&[-1]),
            ints(&[1, 1]),
            "infeasible",
        ),
        (
            "zero row b=0 c=0",
            vec![ints(&[0, 0])],
            ints(&[0]),
            ints(&[0, 0]),
            "optimal",
        ),
        (
            "zero row b>0 c!=0",
            vec![ints(&[0, 0])],
            ints(&[2]),
            ints(&[1, 0]),
            "unbounded",
        ),
    ];
    let mut failures = Vec::new();
    for (name, rows, b, c, expect) in cases {
        let problem = LpProblem::from_rows(rows, b, c).expect("shape (n given by c)");
        for (label, backend) in backends {
            match catch_unwind(AssertUnwindSafe(|| backend.solve(&problem))) {
                Err(_) => failures.push(format!("{label} {name}: PANIC")),
                Ok(Err(e)) => failures.push(format!("{label} {name}: error {e}")),
                Ok(Ok(outcome)) => {
                    if status(&outcome) != expect {
                        failures.push(format!("{label} {name}: {} != {expect}", status(&outcome)));
                    }
                    if let Some(err) = certificate_error(&problem, &outcome, false) {
                        failures.push(format!("{label} {name}: certificate {err}"));
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

// -------------------------------------------------------------------------- 3. games differential

/// Plain arena used by the independent brute force.
struct Plain {
    /// `"max"`, `"min"` or `"random"`.
    owner: Vec<&'static str>,
    /// Priorities.
    prio: Vec<u64>,
    /// `(to, weight, prob)` per vertex.
    edges: Vec<Vec<(usize, Rat, Rat)>>,
}

/// A random arena as JSON plus the same arena in plain form.
fn random_game(rng: &mut Rng, objective: &str, stochastic: bool) -> (Value, Plain) {
    let n = rng.int(2, 5) as usize;
    let owner: Vec<&'static str> = (0..n)
        .map(|_| match rng.index(if stochastic { 3 } else { 2 }) {
            0 => "max",
            1 => "min",
            _ => "random",
        })
        .collect();
    let prio: Vec<u64> = (0..n).map(|_| rng.int(0, 4) as u64).collect();
    let mut edges: Vec<Vec<(usize, Rat, Rat)>> = vec![Vec::new(); n];
    for u in 0..n {
        let k = rng.int(1, 3.min(n as i64)) as usize;
        let mut succ: Vec<usize> = Vec::new();
        while succ.len() < k {
            let v = rng.index(n);
            if !succ.contains(&v) {
                succ.push(v);
            }
        }
        // probabilities in twelfths summing to 12
        let mut parts = vec![1_i64; k];
        for _ in 0..(12 - k as i64) {
            parts[rng.index(k)] += 1;
        }
        for (v, part) in succ.into_iter().zip(parts) {
            let p = if owner[u] == "random" {
                Rat::ratio(part, 12).expect("nonzero denominator")
            } else {
                Rat::one()
            };
            edges[u].push((v, qi(rng.int(-3, 4)), p));
        }
    }
    let mut edge_values: Vec<Value> = Vec::new();
    for (u, es) in edges.iter().enumerate() {
        for (v, w, p) in es {
            let mut e = json!({"from": u, "to": v, "weight": w.to_string()});
            if owner[u] == "random" {
                e["prob"] = json!(p.to_string());
            }
            edge_values.push(e);
        }
    }
    let mut value = json!({
        "objective": objective,
        "vertices": (0..n).map(|i| json!({"id": i, "owner": owner[i], "priority": prio[i]})).collect::<Vec<_>>(),
        "edges": edge_values,
    });
    if objective == "discounted" {
        value["lambda"] = json!(["1/2", "9/10", "1/3"][rng.index(3)]);
    }
    if matches!(objective, "reachability" | "stochastic_reach" | "safety") {
        let mut target: BTreeSet<usize> = BTreeSet::new();
        for _ in 0..rng.int(1, 2) {
            target.insert(rng.index(n));
        }
        value["target"] = json!(target);
    }
    (value, Plain { owner, prio, edges })
}

/// Solves `M v = r` exactly by Gauss–Jordan (own implementation).
fn gauss(mut m: Vec<Vec<Rat>>, mut r: Vec<Rat>) -> Vec<Rat> {
    let n = r.len();
    for col in 0..n {
        let p = (col..n)
            .find(|&i| !m[i][col].is_zero())
            .expect("nonsingular system");
        m.swap(col, p);
        r.swap(col, p);
        let inv = m[col][col].recip().expect("pivot nonzero");
        for j in 0..n {
            m[col][j] = &m[col][j] * &inv;
        }
        r[col] = &r[col] * &inv;
        for i in 0..n {
            if i != col && !m[i][col].is_zero() {
                let f = m[i][col].clone();
                for j in 0..n {
                    let t = &f * &m[col][j];
                    m[i][j] = &m[i][j] - &t;
                }
                let t = &f * &r[col];
                r[i] = &r[i] - &t;
            }
        }
    }
    r
}

/// Value of every vertex under a fixed pair of positional strategies (choice index per max/min vertex).
fn evaluate(
    arena: &Plain,
    objective: &str,
    lambda: &Rat,
    target: &BTreeSet<usize>,
    choice: &[usize],
) -> Vec<Rat> {
    let n = arena.owner.len();
    // transition rows P and expected reward per vertex under `choice`
    let moves = |u: usize| -> Vec<(usize, Rat)> {
        if arena.owner[u] == "random" {
            arena.edges[u]
                .iter()
                .map(|(v, _, p)| (*v, p.clone()))
                .collect()
        } else {
            vec![(arena.edges[u][choice[u]].0, Rat::one())]
        }
    };
    let reward = |u: usize| -> Rat {
        if arena.owner[u] == "random" {
            arena.edges[u]
                .iter()
                .fold(Rat::zero(), |acc, (_, w, p)| acc + p * w)
        } else {
            arena.edges[u][choice[u]].1.clone()
        }
    };
    match objective {
        "discounted" => {
            let mut m = vec![vec![Rat::zero(); n]; n];
            for u in 0..n {
                m[u][u] = Rat::one();
                for (v, p) in moves(u) {
                    let t = lambda * &p;
                    m[u][v] = &m[u][v] - &t;
                }
            }
            gauss(m, (0..n).map(reward).collect())
        }
        "meanpayoff" | "parity" => {
            // deterministic: follow the functional graph to its cycle
            (0..n)
                .map(|s| {
                    let mut seen: Vec<usize> = vec![];
                    let mut u = s;
                    while !seen.contains(&u) {
                        seen.push(u);
                        u = moves(u)[0].0;
                    }
                    let cycle = &seen[seen.iter().position(|&x| x == u).expect("u was seen")..];
                    if objective == "parity" {
                        let top = cycle
                            .iter()
                            .map(|&v| arena.prio[v])
                            .max()
                            .expect("nonempty cycle");
                        if top % 2 == 0 {
                            Rat::one()
                        } else {
                            Rat::zero()
                        }
                    } else {
                        let total = cycle.iter().fold(Rat::zero(), |acc, &v| acc + &reward(v));
                        total * Rat::ratio(1, cycle.len() as i64).expect("nonempty cycle")
                    }
                })
                .collect()
        }
        _ => {
            // reachability / stochastic_reach: probability to hit `target` (absorbing); safety: 1 - hit(complement of safe set)
            let safety = objective == "safety";
            let goal: BTreeSet<usize> = if safety {
                (0..n).filter(|v| !target.contains(v)).collect()
            } else {
                target.clone()
            };
            // vertices that can reach the goal with positive probability
            let mut can: BTreeSet<usize> = goal.clone();
            loop {
                let before = can.len();
                for u in 0..n {
                    if moves(u).iter().any(|(v, _)| can.contains(v)) {
                        can.insert(u);
                    }
                }
                if can.len() == before {
                    break;
                }
            }
            let mut m = vec![vec![Rat::zero(); n]; n];
            let mut r = vec![Rat::zero(); n];
            for u in 0..n {
                m[u][u] = Rat::one();
                if goal.contains(&u) {
                    r[u] = Rat::one();
                } else if can.contains(&u) {
                    for (v, p) in moves(u) {
                        m[u][v] = &m[u][v] - &p;
                    }
                }
            }
            let hit = gauss(m, r);
            if safety {
                hit.into_iter().map(|h| Rat::one() - h).collect()
            } else {
                hit
            }
        }
    }
}

/// `max_sigma min_tau` and `min_tau max_sigma` over all positional pairs; they must agree.
fn brute_values(
    arena: &Plain,
    objective: &str,
    lambda: &Rat,
    target: &BTreeSet<usize>,
) -> Result<Vec<Rat>, String> {
    let n = arena.owner.len();
    let decisions =
        |who: &str| -> Vec<usize> { (0..n).filter(|&u| arena.owner[u] == who).collect() };
    let combos = |vs: &[usize]| -> Vec<Vec<usize>> {
        let mut all: Vec<Vec<usize>> = vec![vec![0; n]];
        for &u in vs {
            let mut next = Vec::new();
            for base in &all {
                for k in 0..arena.edges[u].len() {
                    let mut c = base.clone();
                    c[u] = k;
                    next.push(c);
                }
            }
            all = next;
        }
        all
    };
    let (smax, smin) = (combos(&decisions("max")), combos(&decisions("min")));
    let table: Vec<Vec<Vec<Rat>>> = smax
        .iter()
        .map(|s| {
            smin.iter()
                .map(|t| {
                    let mut choice = s.clone();
                    for u in decisions("min") {
                        choice[u] = t[u];
                    }
                    evaluate(arena, objective, lambda, target, &choice)
                })
                .collect()
        })
        .collect();
    let low: Vec<Rat> = (0..n)
        .map(|v| {
            (0..smax.len())
                .map(|i| {
                    (0..smin.len())
                        .map(|j| table[i][j][v].clone())
                        .reduce(Rat::min_of)
                        .expect("a min strategy")
                })
                .reduce(Rat::max_of)
                .expect("a max strategy")
        })
        .collect();
    let up: Vec<Rat> = (0..n)
        .map(|v| {
            (0..smin.len())
                .map(|j| {
                    (0..smax.len())
                        .map(|i| table[i][j][v].clone())
                        .reduce(Rat::max_of)
                        .expect("a max strategy")
                })
                .reduce(Rat::min_of)
                .expect("a min strategy")
        })
        .collect();
    if low == up {
        Ok(low)
    } else {
        Err(format!("no positional saddle point: {low:?} vs {up:?}"))
    }
}

#[test]
fn diff_games_vs_independent_brute_force() {
    let mut rng = Rng(0x6A3E_0003);
    let backend = ReferenceSimplex::new();
    let plan: [(&str, bool, usize); 7] = [
        ("discounted", true, 25),
        ("meanpayoff", false, 25),
        ("parity", false, 25),
        ("reachability", false, 12),
        ("stochastic_reach", true, 20),
        ("safety", true, 10),
        ("safety", false, 8),
    ];
    let (mut failures, mut total) = (Vec::new(), 0_usize);
    let mut per_objective: BTreeMap<String, usize> = BTreeMap::new();
    for (objective, stochastic, count) in plan {
        for i in 0..count {
            let (value, plain) = random_game(&mut rng, objective, stochastic);
            let inst: GameInstance =
                serde_json::from_value(value.clone()).expect("generated game parses");
            let lambda = inst.lambda.clone().unwrap_or_else(Rat::zero);
            let target: BTreeSet<usize> = inst
                .target
                .clone()
                .unwrap_or_default()
                .into_iter()
                .collect();
            let want = match brute_values(&plain, objective, &lambda, &target) {
                Ok(v) => v,
                Err(e) => {
                    failures.push(format!("{objective} #{i}: brute force itself failed: {e}"));
                    continue;
                }
            };
            total += 1;
            *per_objective.entry(objective.to_owned()).or_default() += 1;
            match solve_game_instance(&inst, &backend) {
                Ok(res) => {
                    let got: Vec<Rat> = (0..plain.owner.len())
                        .map(|u| res.values[&u.to_string()].clone())
                        .collect();
                    if got != want {
                        failures.push(format!(
                            "{objective} #{i}: solver {got:?} vs brute force {want:?}\n{value}"
                        ));
                    }
                    if let Err(errors) = check_game(&inst, &res) {
                        failures.push(format!("{objective} #{i}: own checker rejects solver output {errors:?}\n{value}"));
                    }
                }
                Err(e) => failures.push(format!("{objective} #{i}: solver error {e}\n{value}")),
            }
        }
    }
    println!("games vs independent brute force: {total} arenas {per_objective:?}");
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn diff_games_vs_refsolve_fixtures_including_stochastic_meanpayoff() {
    let games: Vec<Value> = fixture("games.json");
    let (simplex, paper) = (ReferenceSimplex::new(), PaperBackend::direct());
    let backends: [(&str, &dyn LpBackend); 2] = [("simplex", &simplex), ("paper", &paper)];
    let mut failures = Vec::new();
    let mut per: BTreeMap<String, usize> = BTreeMap::new();
    for (idx, raw) in games.iter().enumerate() {
        let want: BTreeMap<String, Rat> =
            serde_json::from_value(raw["expect"]["values"].clone()).expect("expected values");
        let inst: GameInstance =
            serde_json::from_value(without_expect(raw.clone())).expect("fixture parses");
        // The paper backend is slow in debug builds: use it on the deterministic small arenas only.
        for (label, backend) in backends {
            if label == "paper"
                && (!full() || inst.vertices.len() > 4 || inst.objective == "meanpayoff")
            {
                continue;
            }
            match solve_game_instance(&inst, backend) {
                Ok(res) => {
                    *per.entry(format!("{label}/{}", inst.objective))
                        .or_default() += 1;
                    if res.values != want {
                        failures.push(format!(
                            "#{idx} {} [{label}]: {:?} vs refsolve {want:?}",
                            inst.objective, res.values
                        ));
                    }
                    if let Err(e) = check_game(&inst, &res) {
                        failures.push(format!(
                            "#{idx} {} [{label}]: checker {e:?}",
                            inst.objective
                        ));
                    }
                }
                Err(e) => failures.push(format!(
                    "#{idx} {} [{label}]: solver error {e}",
                    inst.objective
                )),
            }
        }
    }
    println!("games vs refsolve: {} arenas, runs {per:?}", games.len());
    assert!(failures.is_empty(), "{failures:#?}");
}

/// Max at vertex 0 chooses between a self-loop of weight 1 (mean payoff 1) and a one-shot reward `2^bits` before
/// an absorbing zero loop (mean payoff 0). Values: `[1, 0]` for every `bits`.
fn blackwell_arena(bits: i64) -> GameInstance {
    serde_json::from_value(json!({"objective": "meanpayoff",
        "vertices": [{"id": 0, "owner": "max"}, {"id": 1, "owner": "max"}],
        "edges": [{"from": 0, "to": 0, "weight": "1"}, {"from": 0, "to": 1, "weight": Rat::pow2(bits).to_string()},
                  {"from": 1, "to": 1, "weight": "0"}]}))
    .expect("well-formed arena")
}

#[test]
fn diff_games_meanpayoff_moderate_weight_ratio_is_solved() {
    let backend = ReferenceSimplex::new();
    for bits in [1_i64, 8, 40, 100] {
        let inst = blackwell_arena(bits);
        let res = solve_game_instance(&inst, &backend).unwrap_or_else(|e| panic!("2^{bits}: {e}"));
        assert_eq!(
            (res.values["0"].clone(), res.values["1"].clone()),
            (qi(1), qi(0)),
            "values for 2^{bits}"
        );
        assert!(check_game(&inst, &res).is_ok(), "certificate for 2^{bits}");
    }
}

#[test]
fn diff_games_meanpayoff_large_weight_ratio_is_not_refused() {
    let inst = blackwell_arena(300);
    let res = solve_game_instance(&inst, &ReferenceSimplex::new())
        .expect("a valid 2-vertex arena must be solved, not refused");
    assert_eq!(
        (res.values["0"].clone(), res.values["1"].clone()),
        (qi(1), qi(0)),
        "values"
    );
}

#[test]
#[ignore = "diagnostic: prints the first paper-backend outcome that check_optimal rejects"]
fn diag_paper_primal_violation() {
    let cases: Vec<AuditLp> = fixture("lp.json");
    let paper = PaperBackend::direct();
    for case in cases
        .iter()
        .filter(|c| c.m <= 5 && c.n <= 2 && c.max_bits() <= 32)
    {
        let problem = case.problem();
        let outcome = paper.solve(&problem).expect("solves");
        if let Some(err) = certificate_error(&problem, &outcome, true) {
            println!("CASE {} m={} n={} : {err}", case.cat, case.m, case.n);
            println!("A={:?} b={:?} c={:?}", case.a, case.b, case.c);
            let pair = match &outcome {
                LpOutcome::Optimal { x, y, .. } | LpOutcome::Unbounded { x, d: y } => Some((x, y)),
                LpOutcome::Infeasible { .. } => None,
            };
            if let Some((x, y)) = pair {
                println!(
                    "x raw = {:?}",
                    x.iter()
                        .map(|v| (v.numer().to_string(), v.denom().to_string()))
                        .collect::<Vec<_>>()
                );
                println!(
                    "y raw = {:?}",
                    y.iter()
                        .map(|v| (v.numer().to_string(), v.denom().to_string()))
                        .collect::<Vec<_>>()
                );
                for (i, row) in problem.a().rows().iter().enumerate() {
                    let lhs = row
                        .iter()
                        .zip(x)
                        .fold(Rat::zero(), |acc, (a, b)| acc + a * b);
                    println!(
                        "row {i}: lhs raw ({}, {}) rhs raw ({}, {}) lhs>rhs = {}",
                        lhs.numer(),
                        lhs.denom(),
                        problem.b()[i].numer(),
                        problem.b()[i].denom(),
                        lhs > problem.b()[i]
                    );
                }
            }
            return;
        }
    }
    println!("no violation among the small fixtures");
}

// ------------------------------------------------------------------------ 4. tropical differential

/// Finite coordinates by support enumeration: a support `S` is feasible iff, for every choice of the
/// attaining right-hand term of every (row, left-term) pair, the difference constraints
/// `x_j - x_k <= B_rk - A_rj` have no negative cycle. Solutions are closed under max, so the maximum
/// support is the union of feasible supports.
fn trop_brute_finite(a: &[Vec<Option<i64>>], b: &[Vec<Option<i64>>]) -> Vec<bool> {
    let (m, n) = (a.len(), a[0].len());
    let mut finite = vec![false; n];
    for mask in 1_u32..(1 << n) {
        let inside = move |j: usize| mask >> j & 1 == 1;
        let pairs: Vec<(usize, usize)> = (0..m)
            .flat_map(|r| {
                (0..n)
                    .filter(move |&j| inside(j) && a[r][j].is_some())
                    .map(move |j| (r, j))
            })
            .collect();
        let options: Vec<Vec<usize>> = pairs
            .iter()
            .map(|&(r, _)| (0..n).filter(|&k| inside(k) && b[r][k].is_some()).collect())
            .collect();
        if options.iter().any(Vec::is_empty) {
            continue;
        }
        let mut pick = vec![0_usize; pairs.len()];
        let feasible = loop {
            // difference constraints for this pick: x_j <= x_k + w
            let cons: Vec<(usize, usize, i64)> = pairs
                .iter()
                .zip(&pick)
                .zip(&options)
                .map(|((&(r, j), &p), opts)| {
                    let k = opts[p];
                    (k, j, b[r][k].expect("finite") - a[r][j].expect("finite"))
                })
                .collect();
            // Bellman-Ford from the virtual zero source
            let mut dist = vec![0_i64; n];
            let mut negative = false;
            for round in 0..=n {
                let mut changed = false;
                for &(k, j, w) in &cons {
                    if dist[k] + w < dist[j] {
                        dist[j] = dist[k] + w;
                        changed = true;
                    }
                }
                if !changed {
                    break;
                }
                if round == n {
                    negative = true;
                }
            }
            if !negative {
                break true;
            }
            // advance the odometer
            let mut i = 0;
            loop {
                if i == pick.len() {
                    break;
                }
                pick[i] += 1;
                if pick[i] < options[i].len() {
                    break;
                }
                pick[i] = 0;
                i += 1;
            }
            if i == pick.len() {
                break false;
            }
        };
        if feasible {
            for (j, f) in finite.iter_mut().enumerate() {
                *f |= inside(j);
            }
        }
    }
    finite
}

/// A random tropical system with small integer entries.
fn random_trop(rng: &mut Rng) -> (Vec<Vec<Option<i64>>>, Vec<Vec<Option<i64>>>) {
    let (m, n) = (rng.int(1, 3) as usize, rng.int(1, 3) as usize);
    let mut grid = || -> Vec<Vec<Option<i64>>> {
        let mut rows = Vec::new();
        for _ in 0..m {
            let mut row = Vec::new();
            for _ in 0..n {
                row.push(if rng.chance(1, 4) {
                    None
                } else {
                    Some(rng.int(-3, 3))
                });
            }
            rows.push(row);
        }
        rows
    };
    let a = grid();
    let b = grid();
    (a, b)
}

/// JSON form of a tropical system.
fn trop_json(a: &[Vec<Option<i64>>], b: &[Vec<Option<i64>>]) -> TropicalInstance {
    let enc = |rows: &[Vec<Option<i64>>]| -> Vec<Vec<String>> {
        rows.iter()
            .map(|r| {
                r.iter()
                    .map(|e| e.map_or_else(|| "-inf".to_owned(), |v| v.to_string()))
                    .collect()
            })
            .collect()
    };
    serde_json::from_value(json!({"m": a.len(), "n": a[0].len(), "A": enc(a), "B": enc(b)}))
        .expect("tropical instance")
}

/// Finite pattern of a solver result.
fn finite_pattern(res: &TropicalResult) -> Vec<bool> {
    res.x
        .iter()
        .map(|e| matches!(e, TropEntry::Finite(_)))
        .collect()
}

#[test]
fn diff_tropical_vs_support_enumeration_on_integer_grids() {
    let mut rng = Rng(0x7209_0004);
    let backend = ReferenceSimplex::new();
    let (mut failures, mut feasible_count, mut total) = (Vec::new(), 0_usize, 0_usize);
    for round in 0..sized(100, 300) {
        let (a, b) = random_trop(&mut rng);
        let want = trop_brute_finite(&a, &b);
        let inst = trop_json(&a, &b);
        total += 1;
        match solve_tropical_instance(&inst, &backend) {
            Ok(res) => {
                if finite_pattern(&res) != want {
                    failures.push(format!("round {round}: solver support {:?} vs enumeration {want:?}\nA={a:?}\nB={b:?}", finite_pattern(&res)));
                }
                if want.iter().all(|f| *f) {
                    feasible_count += 1;
                }
                if let Err(e) = check_tropical(&inst, &res) {
                    failures.push(format!(
                        "round {round}: checker rejects solver output {e:?}"
                    ));
                }
            }
            Err(e) => failures.push(format!("round {round}: solver error {e}")),
        }
    }
    println!("tropical vs enumeration: {total} systems, {feasible_count} fully feasible");
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn diff_tropical_vs_refsolve_fixtures() {
    let cases: Vec<Value> = fixture("trop.json");
    let backend = ReferenceSimplex::new();
    let mut failures = Vec::new();
    for (idx, raw) in cases.iter().enumerate() {
        let want: Vec<bool> =
            serde_json::from_value(raw["expect"]["finite"].clone()).expect("finite flags");
        let inst: TropicalInstance =
            serde_json::from_value(without_expect(raw.clone())).expect("fixture parses");
        match solve_tropical_instance(&inst, &backend) {
            Ok(res) => {
                if finite_pattern(&res) != want {
                    failures.push(format!(
                        "#{idx}: support {:?} vs refsolve {want:?}",
                        finite_pattern(&res)
                    ));
                }
                if let Err(e) = check_tropical(&inst, &res) {
                    failures.push(format!("#{idx}: checker {e:?}"));
                }
            }
            Err(e) => failures.push(format!("#{idx}: {e}")),
        }
    }
    println!("tropical vs refsolve: {} systems", cases.len());
    assert!(failures.is_empty(), "{failures:#?}");
}

// ------------------------------------------------------------------------------- 5. robustness

/// Replaces `value` at a JSON pointer.
fn set(root: &mut Value, pointer: &str, v: Value) {
    if let Some(slot) = root.pointer_mut(pointer) {
        *slot = v;
    }
}

/// Hostile scalar spellings.
fn hostile(rng: &mut Rng) -> Value {
    let pool: [Value; 14] = [
        json!("1/0"),
        json!("-inf"),
        json!("1.5"),
        json!(null),
        json!("abc"),
        json!("-0"),
        json!("00/3"),
        json!("1/-2"),
        json!("  3"),
        json!("0/0"),
        json!(7),
        json!("9".repeat(3000)),
        json!(""),
        json!("--1"),
    ];
    pool[rng.index(pool.len())].clone()
}

/// Mutates an LP fixture.
fn mutate_lp(rng: &mut Rng, base: &Value) -> Value {
    let mut v = base.clone();
    let m = v["A"].as_array().map_or(0, Vec::len);
    let n = v["c"].as_array().map_or(0, Vec::len);
    match rng.index(11) {
        0 if m > 0 => {
            if let Some(row) = v["A"][rng.index(m)].as_array_mut() {
                row.pop();
            }
        }
        1 if m > 0 => {
            if let Some(row) = v["A"][rng.index(m)].as_array_mut() {
                row.push(json!("1"));
            }
        }
        2 => {
            if let Some(rows) = v["A"].as_array_mut() {
                rows.pop();
            }
        }
        3 => v["m"] = json!(m + 1),
        4 => v["n"] = json!(n + 1),
        5 if m > 0 && n > 0 => set(
            &mut v,
            &format!("/A/{}/{}", rng.index(m), rng.index(n)),
            hostile(rng),
        ),
        6 if m > 0 => set(&mut v, &format!("/b/{}", rng.index(m)), hostile(rng)),
        7 if n > 0 => set(&mut v, &format!("/c/{}", rng.index(n)), hostile(rng)),
        8 => {
            if let Some(b) = v["b"].as_array_mut() {
                b.pop();
            }
        }
        9 => {
            if let Some(c) = v["c"].as_array_mut() {
                c.pop();
            }
        }
        _ => {
            v["A"] = json!([]);
            v["m"] = json!(0);
            v["b"] = json!([]);
        }
    }
    v
}

/// Mutates a game fixture.
fn mutate_game(rng: &mut Rng, base: &Value) -> Value {
    let mut v = base.clone();
    let nv = v["vertices"].as_array().map_or(0, Vec::len);
    let ne = v["edges"].as_array().map_or(0, Vec::len);
    match rng.index(12) {
        0 => {
            if let Some(vs) = v["vertices"].as_array_mut() {
                vs.pop();
            }
        }
        1 if nv > 0 => set(
            &mut v,
            &format!("/vertices/{}/owner", rng.index(nv)),
            json!(["banana", "", "MAX"][rng.index(3)]),
        ),
        2 if ne > 0 => set(
            &mut v,
            &format!("/edges/{}/to", rng.index(ne)),
            json!(rng.index(50)),
        ),
        3 if ne > 0 => set(
            &mut v,
            &format!("/edges/{}/from", rng.index(ne)),
            json!(rng.index(50)),
        ),
        4 if ne > 0 => {
            if let Some(es) = v["edges"].as_array_mut() {
                es.remove(rng.index(ne));
            }
        }
        5 if ne > 0 => set(
            &mut v,
            &format!("/edges/{}/prob", rng.index(ne)),
            hostile(rng),
        ),
        6 if ne > 0 => set(
            &mut v,
            &format!("/edges/{}/weight", rng.index(ne)),
            hostile(rng),
        ),
        7 => v["lambda"] = json!(["1", "0", "-1/2", "2", "1/0", "999/1000"][rng.index(6)]),
        8 => {
            v["objective"] = json!(
                [
                    "banana",
                    "parity",
                    "safety",
                    "reachability",
                    "discounted",
                    "meanpayoff"
                ][rng.index(6)]
            );
        }
        9 => v["target"] = json!([rng.index(50), 0]),
        10 if nv > 0 => set(
            &mut v,
            &format!("/vertices/{}/id", rng.index(nv)),
            json!(rng.index(50)),
        ),
        _ => v["edges"] = json!([]),
    }
    v
}

/// Mutates a tropical fixture.
fn mutate_trop(rng: &mut Rng, base: &Value) -> Value {
    let mut v = base.clone();
    let m = v["A"].as_array().map_or(0, Vec::len);
    let n = v["n"].as_u64().unwrap_or(0) as usize;
    match rng.index(6) {
        0 if m > 0 => {
            if let Some(row) = v["A"][rng.index(m)].as_array_mut() {
                row.pop();
            }
        }
        1 => {
            if let Some(rows) = v["B"].as_array_mut() {
                rows.pop();
            }
        }
        2 => v["m"] = json!(m + 2),
        3 => v["n"] = json!(n + 1),
        4 if m > 0 && n > 0 => set(
            &mut v,
            &format!("/B/{}/{}", rng.index(m), rng.index(n)),
            hostile(rng),
        ),
        _ => {
            v["A"] = json!([]);
            v["B"] = json!([]);
        }
    }
    v
}

#[test]
fn robust_malformed_input_never_panics_lp_game_tropical() {
    let mut rng = Rng(0xF022_0005);
    let lps: Vec<Value> = fixture::<Vec<Value>>("lp.json")
        .into_iter()
        .filter(|v| v["A"].as_array().is_some_and(|a| a.len() <= 6))
        .map(without_expect)
        .collect();
    let games: Vec<Value> = fixture::<Vec<Value>>("games.json")
        .into_iter()
        .map(without_expect)
        .collect();
    let trops: Vec<Value> = fixture::<Vec<Value>>("trop.json")
        .into_iter()
        .map(without_expect)
        .collect();
    let simplex = ReferenceSimplex::new();
    let paper = PaperBackend::direct();
    let (mut panics_found, mut internals, mut runs, mut parse_errors) =
        (Vec::new(), Vec::new(), 0_usize, 0_usize);

    // A well-formed foreign certificate to throw at mutated instances.
    let foreign_lp = LpResult::Infeasible {
        y: ints(&[1, 1, 1]),
    };
    let foreign_game = result(
        &["0", "0"],
        "gain_bias",
        Some((vec![qi(0)], vec![qi(0), qi(0), qi(0)])),
    );
    let foreign_trop = trop_result(&[None, None], &[(0, &[(0, 0), (1, 1)])]);

    for _ in 0..1500 {
        runs += 1;
        let lp_idx = rng.index(lps.len());
        let lp_json = mutate_lp(&mut rng, &lps[lp_idx]);
        let text = lp_json.to_string();
        trace("LP", &text);
        match serde_json::from_str::<LpInstance>(&text) {
            Err(_) => parse_errors += 1,
            Ok(inst) => {
                let small = inst.a.len() <= 5
                    && inst.c.len() <= 2
                    && inst
                        .a
                        .iter()
                        .flatten()
                        .chain(&inst.b)
                        .chain(&inst.c)
                        .all(|v| v.bits() <= 40);
                let tiny = inst.a.len() <= 6 && inst.c.len() <= 4;
                let both: [(&str, &dyn LpBackend, bool); 2] =
                    [("simplex", &simplex, tiny), ("paper", &paper, small)];
                for (label, backend, allowed) in both {
                    if !allowed {
                        continue;
                    }
                    match catch_unwind(AssertUnwindSafe(|| {
                        solve_lp_instance(&inst, backend).map(|res| check_lp(&inst, &res))
                    })) {
                        Err(_) => panics_found.push(format!(
                            "LP panic in {label} solve/check\n{}",
                            &text[..text.len().min(600)]
                        )),
                        Ok(Err(LpError::Internal(r))) => internals.push(format!(
                            "LP Internal [{label}]: {r}\n{}",
                            &text[..text.len().min(600)]
                        )),
                        Ok(_) => {}
                    }
                }
                if let Some(msg) = panics(|| {
                    drop(check_lp(&inst, &foreign_lp));
                    drop(lp_problem(&inst));
                }) {
                    panics_found.push(format!(
                        "LP checker panic: {msg}\n{}",
                        &text[..text.len().min(600)]
                    ));
                }
            }
        }

        let gi = rng.index(games.len());
        let game_json = mutate_game(&mut rng, &games[gi]);
        let text = game_json.to_string();
        trace("GAME", &text);
        match serde_json::from_str::<GameInstance>(&text) {
            Err(_) => parse_errors += 1,
            Ok(inst) => {
                if inst.vertices.len() <= 5 {
                    let mut internal = None;
                    if let Some(msg) = panics(|| {
                        match solve_game_instance(&inst, &simplex) {
                            Ok(res) => drop(check_game(&inst, &res)),
                            Err(e) => {
                                internal = format!("{e}")
                                    .starts_with("internal")
                                    .then(|| format!("{e}"));
                            }
                        }
                        drop(check_game(&inst, &foreign_game));
                    }) {
                        panics_found.push(format!(
                            "game panic: {msg}\n{}",
                            &text[..text.len().min(800)]
                        ));
                    }
                    if let Some(e) = internal {
                        internals.push(format!(
                            "game Internal: {e}\n{}",
                            &text[..text.len().min(800)]
                        ));
                    }
                }
            }
        }

        let ti = rng.index(trops.len());
        let trop_json = mutate_trop(&mut rng, &trops[ti]);
        let text = trop_json.to_string();
        trace("TROP", &text);
        match serde_json::from_str::<TropicalInstance>(&text) {
            Err(_) => parse_errors += 1,
            Ok(inst) => {
                let mut internal = None;
                if let Some(msg) = panics(|| {
                    match solve_tropical_instance(&inst, &simplex) {
                        Ok(res) => drop(check_tropical(&inst, &res)),
                        Err(e) => {
                            internal = format!("{e}")
                                .starts_with("internal")
                                .then(|| format!("{e}"));
                        }
                    }
                    drop(check_tropical(&inst, &foreign_trop));
                }) {
                    panics_found.push(format!(
                        "tropical panic: {msg}\n{}",
                        &text[..text.len().min(600)]
                    ));
                }
                if let Some(e) = internal {
                    internals.push(format!(
                        "tropical Internal: {e}\n{}",
                        &text[..text.len().min(600)]
                    ));
                }
            }
        }
    }
    println!(
        "robustness fuzz: {runs} rounds x 3 kinds, {parse_errors} rejected at parse, {} panics, {} Internal",
        panics_found.len(),
        internals.len()
    );
    assert!(
        panics_found.is_empty(),
        "panics on malformed input:\n{}",
        panics_found.join("\n---\n")
    );
    assert!(
        internals.is_empty(),
        "Internal errors on input a user can write (bug vs input):\n{}",
        internals.join("\n---\n")
    );
}

/// Prints the input about to be processed when `AUDIT_TRACE` is set (the last line identifies a hang).
fn trace(kind: &str, text: &str) {
    if std::env::var_os("AUDIT_TRACE").is_some() {
        eprintln!("TRACE {kind} {}", &text[..text.len().min(2000)]);
    }
}

#[test]
fn robust_zero_denominators_and_nonrational_text_are_rejected_at_parse() {
    for bad in [
        "1/0", "0/0", "-1/0", "1/-3", "1.0", "1e3", "0x10", "+1", " 1", "1 ", "1/", "/2", "", "-",
        "inf", "nan", "NaN", "-inf", "1/2/3", "١",
    ] {
        assert!(bad.parse::<Rat>().is_err(), "{bad:?} parsed as a rational");
    }
    for good in ["0", "-0", "7", "-3", "7/2", "6/4", "-6/4", "10/5"] {
        assert!(good.parse::<Rat>().is_ok(), "{good:?} rejected");
    }
    // -inf is a tropical-only token: an LP fixture must refuse it.
    assert!(
        serde_json::from_value::<LpInstance>(
            json!({"n": 1, "m": 1, "A": [["-inf"]], "b": ["0"], "c": ["1"]})
        )
        .is_err(),
        "-inf accepted in an LP"
    );
    assert!(
        serde_json::from_value::<LpInstance>(
            json!({"n": 1, "m": 1, "A": [["1/0"]], "b": ["0"], "c": ["1"]})
        )
        .is_err(),
        "1/0 accepted in an LP"
    );
}

#[test]
fn robust_game_inputs_outside_the_model_are_unsupported_or_malformed_not_internal() {
    let backend = ReferenceSimplex::new();
    let cases: Vec<(&str, Value)> = vec![
        (
            "lambda 1",
            json!({"objective": "discounted", "lambda": "1", "vertices": [{"id": 0, "owner": "max"}], "edges": [{"from": 0, "to": 0}]}),
        ),
        (
            "lambda 0",
            json!({"objective": "discounted", "lambda": "0", "vertices": [{"id": 0, "owner": "max"}], "edges": [{"from": 0, "to": 0}]}),
        ),
        (
            "lambda missing",
            json!({"objective": "discounted", "vertices": [{"id": 0, "owner": "max"}], "edges": [{"from": 0, "to": 0}]}),
        ),
        (
            "dead end",
            json!({"objective": "meanpayoff", "vertices": [{"id": 0, "owner": "max"}], "edges": []}),
        ),
        (
            "probabilities sum 3/4",
            json!({"objective": "meanpayoff", "vertices": [{"id": 0, "owner": "random"}], "edges": [{"from": 0, "to": 0, "prob": "3/4"}]}),
        ),
        (
            "prob on max edge",
            json!({"objective": "meanpayoff", "vertices": [{"id": 0, "owner": "max"}], "edges": [{"from": 0, "to": 0, "prob": "1"}]}),
        ),
        (
            "unknown objective",
            json!({"objective": "banana", "vertices": [{"id": 0, "owner": "max"}], "edges": [{"from": 0, "to": 0}]}),
        ),
        (
            "empty arena",
            json!({"objective": "meanpayoff", "vertices": [], "edges": []}),
        ),
        (
            "stochastic parity",
            json!({"objective": "parity", "vertices": [{"id": 0, "owner": "random", "priority": 1}], "edges": [{"from": 0, "to": 0, "prob": "1"}]}),
        ),
        (
            "parity without priorities",
            json!({"objective": "parity", "vertices": [{"id": 0, "owner": "max"}], "edges": [{"from": 0, "to": 0}]}),
        ),
        (
            "reachability without target",
            json!({"objective": "reachability", "vertices": [{"id": 0, "owner": "max"}], "edges": [{"from": 0, "to": 0}]}),
        ),
        (
            "target out of range",
            json!({"objective": "reachability", "target": [9], "vertices": [{"id": 0, "owner": "max"}], "edges": [{"from": 0, "to": 0}]}),
        ),
    ];
    let mut report = Vec::new();
    for (name, value) in cases {
        let inst: GameInstance = serde_json::from_value(value).expect("parses");
        match catch_unwind(AssertUnwindSafe(|| solve_game_instance(&inst, &backend))) {
            Err(_) => report.push(format!("{name}: PANIC")),
            Ok(Ok(_)) => {
                if !matches!(
                    name,
                    "empty arena" | "parity without priorities" | "target out of range"
                ) {
                    report.push(format!("{name}: accepted"));
                }
            }
            Ok(Err(e)) => {
                if format!("{e}").starts_with("internal") {
                    report.push(format!("{name}: Internal ({e})"));
                }
            }
        }
    }
    assert!(report.is_empty(), "{report:#?}");
}

#[test]
fn robust_extremal_price_oracle_refuses_with_unsupported_not_internal() {
    // README: the price-search oracle only handles tiny pools. Larger instances must say Unsupported.
    let rows = vec![
        ints(&[1, 0]),
        ints(&[0, 1]),
        ints(&[-1, 0]),
        ints(&[0, -1]),
        ints(&[1, 1]),
    ];
    let problem = LpProblem::from_rows(rows, ints(&[2, 2, 2, 2, 3]), ints(&[1, 1])).expect("shape");
    let backend = PaperBackend::extremal_prices(PriceSearchConfig::with_max_pool(2_000));
    match backend.solve(&problem) {
        Ok(outcome) => {
            assert!(
                certificate_error(&problem, &outcome, false).is_none(),
                "extremal-price backend returned an uncertified outcome"
            );
        }
        Err(LpError::Unsupported(reason)) => println!("extremal prices refuses honestly: {reason}"),
        Err(other) => panic!("extremal-price backend answered {other} instead of Unsupported"),
    }
}

// ----------------------------------------------------------------------------- 6. README claims

#[test]
fn readme_ops_at_fixed_dimension_are_flat_in_bit_length() {
    // README: "With dimension fixed, the paper pipeline's operation count is flat in the input bit length".
    // Same shape (n = 2, three random rows + four box rows, b > 0 so the LP is feasible and bounded) at growing
    // entry sizes 2^k; mean of the counted operations over several instances per size.
    let mut rng = Rng(0xB175_0006);
    let paper = PaperBackend::direct();
    let mut rows_out: Vec<(u32, f64, u64, u64)> = Vec::new();
    for k in [1_u32, 8, 32, 64, 128, 256] {
        let (mut total_ops, mut worst_bits, mut input_bits, samples) =
            (0_u64, 0_u64, 0_u64, sized(3_u64, 8));
        for _ in 0..samples {
            let top = 1_i64 << k.min(60);
            let big = |rng: &mut Rng| -> Rat {
                // entries of about k bits: a 60-bit random times a power of two for k > 60
                let mut v = qi(rng.int(-top, top));
                if k > 60 {
                    v = v * Rat::pow2(i64::from(k) - 60);
                }
                v
            };
            let mut rows: Vec<Vec<Rat>> =
                (0..3).map(|_| vec![big(&mut rng), big(&mut rng)]).collect();
            let mut b: Vec<Rat> = (0..3).map(|_| big(&mut rng).abs() + Rat::one()).collect();
            for j in 0..2 {
                let mut e = vec![Rat::zero(), Rat::zero()];
                e[j] = Rat::one();
                rows.push(e.clone());
                b.push(big(&mut rng).abs() + Rat::one());
                rows.push(e.iter().map(|v| -v).collect());
                b.push(big(&mut rng).abs() + Rat::one());
            }
            let c = vec![big(&mut rng), big(&mut rng)];
            let problem = LpProblem::from_rows(rows, b, c).expect("shape");
            input_bits = input_bits.max(
                problem
                    .a()
                    .rows()
                    .iter()
                    .flatten()
                    .chain(problem.b())
                    .chain(problem.c())
                    .map(Rat::bits)
                    .max()
                    .unwrap_or(0),
            );
            let (outcome, stats) = measure(|| paper.solve(&problem));
            let outcome = outcome.expect("solves");
            assert!(
                certificate_error(&problem, &outcome, true).is_none(),
                "certificate at k = {k}"
            );
            total_ops += stats.ops;
            worst_bits = worst_bits.max(stats.max_bits);
        }
        rows_out.push((k, total_ops as f64 / samples as f64, worst_bits, input_bits));
    }
    for (k, ops, max_bits, input_bits) in &rows_out {
        println!(
            "k = {k:>3}: mean ops {ops:>10.0}, largest intermediate {max_bits:>6} bits, largest input {input_bits} bits"
        );
    }
    let lo = rows_out.iter().map(|r| r.1).fold(f64::MAX, f64::min);
    let hi = rows_out.iter().map(|r| r.1).fold(0.0, f64::max);
    assert!(
        hi / lo < 3.0,
        "ops not flat in bit length: min {lo:.0} max {hi:.0} (README claims flat)"
    );
}

#[test]
fn readme_vector_counts_and_claimed_files_exist() {
    let readme = fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("README.md"))
        .expect("README");
    let count = |prefix: &str| {
        fs::read_dir(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("testdata/vectors"))
            .expect("vectors dir")
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|n| n.starts_with(prefix))
            .count()
    };
    assert!(
        readme.contains("87 shared vectors") && readme.contains("55 LP, 22 game, 10 tropical"),
        "README vector counts changed"
    );
    assert_eq!(
        (count("lp-"), count("game-"), count("trop-")),
        (55, 22, 10),
        "vendored vector counts disagree with README"
    );
    // Relative to this crate (`./`), not to the workspace root.
    for claim in [
        "./tests/vectors.rs",
        "./tests/differential.rs",
        "./examples/bench.rs",
    ] {
        assert!(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join(claim)
                .exists(),
            "README names missing file {claim}"
        );
    }
}

#[test]
fn readme_never_claims_strongly_polynomial_without_negation() {
    // Every mention of "strongly polynomial" in README / crate docs must sit next to a disclaimer.
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut offenders = Vec::new();
    let mut files = vec![root.join("README.md")];
    let mut stack = vec![root.join("src")];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).expect("src dir").flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                files.push(path);
            }
        }
    }
    for file in files {
        let text = fs::read_to_string(&file).expect("readable");
        let lines: Vec<&str> = text.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            if !line.to_lowercase().contains("strongly polynomial")
                && !line.to_lowercase().contains("strongly-polynomial")
            {
                continue;
            }
            let window = lines[i.saturating_sub(3)..(i + 4).min(lines.len())]
                .join(" ")
                .to_lowercase();
            let hedged = [
                "not ",
                "nothing",
                "no strongly",
                "neither",
                "loses",
                "paper",
                "galactic",
                "claims otherwise",
                "intended",
                "refuses",
            ]
            .iter()
            .any(|w| window.contains(w));
            if !hedged {
                offenders.push(format!("{}:{}: {line}", file.display(), i + 1));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "unhedged strong-polynomiality mentions: {offenders:#?}"
    );
}

// --------------------------------------------------------------- 7. python cross-check (ignored)

#[test]
#[ignore = "needs python3 and SPLP_SPEC_TOOLS=<dir with check_certificates.py>; run manually"]
fn python_checker_accepts_rust_outputs_on_every_fixture() {
    let tools = std::env::var("SPLP_SPEC_TOOLS").expect("SPLP_SPEC_TOOLS");
    let scratch = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("audit-python");
    fs::create_dir_all(&scratch).expect("scratch dir");
    let run = |name: &str, inst: &Value, out: &Value| -> Result<(), String> {
        let (ip, op) = (
            scratch.join(format!("{name}.inst.json")),
            scratch.join(format!("{name}.out.json")),
        );
        fs::write(&ip, inst.to_string()).expect("write");
        fs::write(&op, out.to_string()).expect("write");
        let res = std::process::Command::new("python3")
            .args(["-I", &format!("{tools}/check_certificates.py")])
            .arg(&ip)
            .arg(&op)
            .output()
            .expect("python3 runs");
        if res.status.success() {
            Ok(())
        } else {
            Err(format!("{name}: {}", String::from_utf8_lossy(&res.stdout)))
        }
    };
    let mut failures = Vec::new();
    for (i, raw) in fixture::<Vec<Value>>("lp.json").into_iter().enumerate() {
        let mut inst = without_expect(raw);
        inst["kind"] = json!("lp");
        let li: LpInstance = serde_json::from_value(inst.clone()).expect("lp");
        if li.a.len() > 8 {
            continue;
        }
        let res = solve_lp_instance(&li, &ReferenceSimplex::new()).expect("solves");
        if let Err(e) = run(
            &format!("lp{i}"),
            &inst,
            &serde_json::to_value(res).expect("json"),
        ) {
            failures.push(e);
        }
    }
    for (i, raw) in fixture::<Vec<Value>>("games.json").into_iter().enumerate() {
        let mut inst = without_expect(raw);
        inst["kind"] = json!("game");
        let gi: GameInstance = serde_json::from_value(inst.clone()).expect("game");
        let res = solve_game_instance(&gi, &ReferenceSimplex::new()).expect("solves");
        if let Err(e) = run(
            &format!("game{i}"),
            &inst,
            &serde_json::to_value(res).expect("json"),
        ) {
            failures.push(e);
        }
    }
    for (i, raw) in fixture::<Vec<Value>>("trop.json").into_iter().enumerate() {
        let inst = without_expect(raw);
        let ti: TropicalInstance = serde_json::from_value(inst.clone()).expect("trop");
        let res = solve_tropical_instance(&ti, &ReferenceSimplex::new()).expect("solves");
        if let Err(e) = run(
            &format!("trop{i}"),
            &inst,
            &serde_json::to_value(res).expect("json"),
        ) {
            failures.push(e);
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
