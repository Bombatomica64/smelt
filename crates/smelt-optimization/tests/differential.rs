//! Differential and property tests on deterministically generated instances:
//! paper pipeline vs reference simplex, game solvers vs enumeration and Zielonka,
//! the tropical game route vs brute force, Theorem 8 vs the exact fixed point.

#![expect(
    clippy::expect_used,
    reason = "each expect names the invariant the generated instance guarantees"
)]
#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::many_single_char_names,
    reason = "same rationale as the library: exact rationals, dimension-bounded indices, paper notation"
)]

use smelt_optimization::arith::Rat;
use smelt_optimization::certificates::lp::{
    check_infeasible, check_optimal, check_strictly_complementary, check_unbounded,
};
use smelt_optimization::fixed_point::{
    AffineMap, accuracy, approximate_fixed_point, sup_distance, value_iteration,
};
use smelt_optimization::games::solve::{
    Payoff, brute_force, reach_attractor, solve_discounted, solve_mean_payoff, solve_parity,
    solve_reachability, zielonka,
};
use smelt_optimization::games::{Arena, GameError, Owner, RawEdge};
use smelt_optimization::linalg::{Matrix, rank, solve};
use smelt_optimization::lp::{
    Feasibility, LpBackend, LpError, LpOutcome, LpProblem, ReferenceSimplex,
};
use smelt_optimization::paper::PaperBackend;
use smelt_optimization::prices::PriceSearchConfig;
use smelt_optimization::tropical::{self, TropicalSystem};

/// xorshift64* — a small deterministic generator (no `rand` dependency).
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
        let span = u64::try_from(hi - lo + 1).unwrap_or(1);
        lo + i64::try_from(self.next() % span).unwrap_or(0)
    }

    /// Uniform index below `bound`.
    fn index(&mut self, bound: usize) -> usize {
        usize::try_from(self.next() % u64::try_from(bound).unwrap_or(1)).unwrap_or(0)
    }
}

/// A random LP with integer entries in `[-mag, mag]`.
fn random_lp(rng: &mut Rng, m: usize, n: usize, mag: i64) -> LpProblem {
    let rows: Vec<Vec<Rat>> = (0..m)
        .map(|_| (0..n).map(|_| Rat::int(rng.int(-mag, mag))).collect())
        .collect();
    let b = (0..m).map(|_| Rat::int(rng.int(-mag, mag))).collect();
    let c = (0..n).map(|_| Rat::int(rng.int(-mag, mag))).collect();
    LpProblem::from_rows(rows, b, c).expect("consistent shapes")
}

/// Checks an outcome's certificate; returns a description of any failure.
fn certificate_error(problem: &LpProblem, outcome: &LpOutcome) -> Option<String> {
    let (a, b, c) = (problem.a().rows(), problem.b(), problem.c());
    let result = match outcome {
        LpOutcome::Optimal { x, y, value } => check_optimal(a, b, c, (x, y, value)),
        LpOutcome::Infeasible { y } => check_infeasible(a, b, c, y),
        LpOutcome::Unbounded { x, d } => check_unbounded(a, b, c, x, d),
    };
    result.err()
}

/// A comparable summary: status and optimal value.
fn summary(outcome: &LpOutcome) -> (u8, Option<Rat>) {
    match outcome {
        LpOutcome::Optimal { value, .. } => (0, Some(value.clone())),
        LpOutcome::Infeasible { .. } => (1, None),
        LpOutcome::Unbounded { .. } => (2, None),
    }
}

#[test]
fn paper_pipeline_agrees_with_reference_simplex_on_random_lps() {
    let mut rng = Rng(0x5eed_0001);
    let mut failures = Vec::new();
    let mut statuses = [0_usize; 3];
    for case in 0_usize..60 {
        let problem = random_lp(&mut rng, 1 + case % 4, 1 + case % 3, 3);
        let reference = ReferenceSimplex::new()
            .solve(&problem)
            .expect("simplex never refuses");
        let paper = PaperBackend::direct()
            .solve(&problem)
            .expect("paper pipeline with reference sides");
        statuses[usize::from(summary(&paper).0)] += 1;
        for (label, outcome) in [("simplex", &reference), ("paper", &paper)] {
            if let Some(err) = certificate_error(&problem, outcome) {
                failures.push(format!("case {case} {label}: {err}"));
            }
        }
        if summary(&reference) != summary(&paper) {
            failures.push(format!(
                "case {case}: {:?} vs {:?}",
                summary(&reference),
                summary(&paper)
            ));
        }
        failures.extend(paper_promises(case, &problem, &paper));
    }
    assert!(failures.is_empty(), "{failures:#?}");
    assert!(
        statuses.iter().all(|&s| s > 0),
        "every outcome kind exercised: {statuses:?}"
    );
}

/// Theorem 1's extra promises: strict complementarity and small Farkas support.
fn paper_promises(case: usize, problem: &LpProblem, outcome: &LpOutcome) -> Vec<String> {
    let mut failures = Vec::new();
    match outcome {
        LpOutcome::Optimal { x, y, .. } => {
            if let Err(err) = check_strictly_complementary(problem.a().rows(), problem.b(), x, y) {
                failures.push(format!("case {case}: {err}"));
            }
        }
        LpOutcome::Infeasible { y } => {
            let support = y.iter().filter(|v| !v.is_zero()).count();
            if support > rank(problem.a()) + 1 {
                failures.push(format!("case {case}: Farkas support {support}"));
            }
        }
        LpOutcome::Unbounded { .. } => {}
    }
    failures
}

#[test]
fn reference_simplex_farkas_vectors_have_minimal_support() {
    let mut rng = Rng(0x5eed_0002);
    let mut infeasible = 0_usize;
    for case in 0_usize..80 {
        let problem = random_lp(&mut rng, 3 + case % 4, 1 + case % 2, 2);
        if let Ok(LpOutcome::Infeasible { y }) = ReferenceSimplex::new().solve(&problem) {
            infeasible += 1;
            let support = y.iter().filter(|v| !v.is_zero()).count();
            assert!(
                support <= rank(problem.a()) + 1,
                "case {case}: support {support}"
            );
        }
    }
    assert!(infeasible > 5, "enough infeasible cases: {infeasible}");
}

#[test]
fn extremal_price_side_decisions_match_reference_feasibility() {
    let mut rng = Rng(0x5eed_0003);
    let backend = PaperBackend::extremal_prices(PriceSearchConfig::with_max_pool(2000));
    let (mut decided, mut refused) = (0_usize, 0_usize);
    for case in 0_usize..8 {
        let problem = random_lp(&mut rng, 1 + case % 2, 1 + case % 2, 2);
        let reference = ReferenceSimplex::feasibility(&problem).expect("simplex");
        match backend.feasibility(problem.a(), problem.b()) {
            Ok(found) => {
                decided += 1;
                let same = matches!(
                    (&found, &reference),
                    (Feasibility::Feasible(_), Feasibility::Feasible(_))
                        | (Feasibility::Infeasible(_), Feasibility::Infeasible(_))
                );
                assert!(same, "case {case}: {found:?} vs {reference:?}");
                let outcome = match found {
                    Feasibility::Feasible(x) => LpOutcome::Optimal {
                        x,
                        y: vec![Rat::zero(); problem.num_constraints()],
                        value: Rat::zero(),
                    },
                    Feasibility::Infeasible(y) => LpOutcome::Infeasible { y },
                };
                let zero_objective = LpProblem::new(
                    problem.a().clone(),
                    problem.b().to_vec(),
                    vec![Rat::zero(); problem.num_variables()],
                )
                .expect("shape");
                assert!(
                    certificate_error(&zero_objective, &outcome).is_none(),
                    "case {case}: certificate"
                );
            }
            Err(err) => {
                assert!(matches!(err, LpError::Unsupported(_)), "case {case}: {err}");
                refused += 1;
            }
        }
    }
    assert!(
        decided >= 3,
        "extremal prices decided {decided} cases (refused {refused})"
    );
}

/// A random arena: owners cycle Max, Min, Random; out-degree 1–2; weights in [-3, 3].
fn random_arena(rng: &mut Rng, n: usize, random_vertices: bool) -> Arena {
    let owners: Vec<Owner> = (0..n)
        .map(|v| match v % 3 {
            0 => Owner::Max,
            1 => Owner::Min,
            _ if random_vertices => Owner::Random,
            _ => Owner::Max,
        })
        .collect();
    let mut raw: Vec<RawEdge> = Vec::new();
    for (v, owner) in owners.iter().enumerate() {
        let first = rng.index(n);
        let second = (first + 1 + rng.index(n - 1)) % n;
        let targets = if rng.index(3) == 0 {
            vec![first]
        } else {
            vec![first, second]
        };
        let half = Rat::ratio(1, targets.len().try_into().unwrap_or(1)).expect("nonzero");
        for to in targets {
            let prob = (*owner == Owner::Random).then(|| half.clone());
            raw.push((v, to, Rat::int(rng.int(-3, 3)), prob));
        }
    }
    let priorities = (0..n)
        .map(|_| Some(u64::try_from(rng.int(0, 4)).unwrap_or(0)))
        .collect();
    Arena::new(owners, priorities, raw).expect("valid random arena")
}

#[test]
fn discounted_strategy_iteration_matches_enumeration() {
    let mut rng = Rng(0x5eed_0004);
    let lambda = Rat::ratio(9, 10).expect("nonzero");
    for case in 0_usize..25 {
        let arena = random_arena(&mut rng, 3 + case % 4, case % 2 == 0);
        let solution = solve_discounted(&arena, &lambda).expect("solves");
        let (values, _, _) =
            brute_force(&arena, &Payoff::Discounted(lambda.clone()), 10_000).expect("small");
        assert_eq!(solution.values, values, "case {case}");
    }
}

#[test]
fn mean_payoff_route_matches_enumeration_with_both_backends() {
    let mut rng = Rng(0x5eed_0005);
    let paper = PaperBackend::direct();
    for case in 0_usize..20 {
        let arena = random_arena(&mut rng, 3 + case % 3, case % 2 == 0);
        let (values, _, _) = brute_force(&arena, &Payoff::MeanPayoff, 10_000).expect("small");
        let reference = solve_mean_payoff(&arena, &ReferenceSimplex::new()).expect("solves");
        assert_eq!(reference.values, values, "case {case} reference");
        if case % 4 == 0 {
            let through_paper = solve_mean_payoff(&arena, &paper).expect("solves");
            assert_eq!(through_paper.values, values, "case {case} paper backend");
        }
    }
}

#[test]
fn parity_reduction_matches_zielonka() {
    let mut rng = Rng(0x5eed_0006);
    for case in 0_usize..30 {
        let arena = random_arena(&mut rng, 3 + case % 5, false);
        let winning = zielonka(&arena).expect("deterministic");
        let solution = solve_parity(&arena, &ReferenceSimplex::new()).expect("solves");
        let from_reduction: Vec<bool> = solution.values.iter().map(|v| *v == Rat::one()).collect();
        assert_eq!(from_reduction, winning, "case {case}");
    }
}

#[test]
fn reachability_reduction_matches_attractor() {
    let mut rng = Rng(0x5eed_0007);
    for case in 0_usize..30 {
        let arena = random_arena(&mut rng, 3 + case % 5, false);
        let targets = vec![rng.index(arena.len())];
        let solution =
            solve_reachability(&arena, &targets, false, &ReferenceSimplex::new()).expect("solves");
        let attractor = reach_attractor(&arena, &targets);
        let from_reduction: Vec<bool> = solution.values.iter().map(|v| *v == Rat::one()).collect();
        assert_eq!(from_reduction, attractor, "case {case}");
    }
}

#[test]
fn parity_rejects_stochastic_arenas() {
    let mut rng = Rng(0x5eed_0008);
    let arena = random_arena(&mut rng, 3, true);
    let result = solve_parity(&arena, &ReferenceSimplex::new());
    assert!(
        matches!(result, Err(GameError::Unsupported(_))),
        "{result:?}"
    );
}

/// A random tropical system with entries in `[-3, 3]` or `-inf`.
fn random_tropical(rng: &mut Rng, m: usize, n: usize) -> TropicalSystem {
    let mut entry = || (rng.index(3) != 0).then(|| Rat::int(rng.int(-3, 3)));
    let a = (0..m).map(|_| (0..n).map(|_| entry()).collect()).collect();
    let b = (0..m).map(|_| (0..n).map(|_| entry()).collect()).collect();
    TropicalSystem::new(a, b).expect("shapes")
}

#[test]
fn tropical_game_route_matches_brute_force() {
    let mut rng = Rng(0x5eed_0009);
    for case in 0_usize..30 {
        let system = random_tropical(&mut rng, 1 + case % 3, 1 + case % 4);
        let via_game = tropical::solve(&system, &ReferenceSimplex::new()).expect("solves");
        let reference = tropical::brute_force(&system).expect("small");
        assert!(
            system.satisfied_by(&via_game.x),
            "case {case}: game solution"
        );
        assert!(
            system.satisfied_by(&reference),
            "case {case}: reference solution"
        );
        let support = |x: &[Option<Rat>]| x.iter().map(Option::is_some).collect::<Vec<_>>();
        assert_eq!(
            support(&via_game.x),
            support(&reference),
            "case {case}: maximal support"
        );
    }
}

/// `x -> M x + c` with exact fixed point `(I - M)^{-1} c`.
fn exact_fixed_point(map: &AffineMap) -> Vec<Rat> {
    let n = map.offset.len();
    let rows = (0..n)
        .map(|i| {
            (0..n)
                .map(|j| {
                    if i == j {
                        Rat::one() - &map.matrix[i][j]
                    } else {
                        -&map.matrix[i][j]
                    }
                })
                .collect()
        })
        .collect();
    solve(&Matrix::from_rows(rows, n).expect("square"), &map.offset).expect("I - M invertible")
}

#[test]
fn theorem_8_locates_fixed_points_of_small_contractions() {
    let half = Rat::ratio(1, 2).expect("nonzero");
    let one_dim = AffineMap {
        matrix: vec![vec![-&half]],
        offset: vec![Rat::ratio(1, 3).expect("nonzero")],
    };
    check_theorem_8("1-d", &one_dim, 1, 3);
}

#[test]
#[ignore = "16641-expert market: slow in debug builds; run with --release -- --ignored"]
fn theorem_8_in_two_dimensions() {
    // b = 0 allows only constant maps (Lipschitz 1 - 2^0 = 0); it keeps the 2-d pool
    // at 129^2 experts.
    let two_dim = AffineMap {
        matrix: vec![vec![Rat::zero(); 2]; 2],
        offset: vec![
            Rat::ratio(1, 5).expect("nz"),
            Rat::ratio(-2, 5).expect("nz"),
        ],
    };
    check_theorem_8("2-d", &two_dim, 0, 1);
}

/// Theorem 8 and value iteration both land within `2^{-k}` of the exact fixed point.
fn check_theorem_8(label: &str, map: &AffineMap, b: u32, k: u32) {
    let truth = exact_fixed_point(map);
    let run = approximate_fixed_point(map, b, k, &PriceSearchConfig::with_max_pool(20_000))
        .expect("small pool");
    assert!(
        sup_distance(&run.point, &truth) <= accuracy(k),
        "{label}: {:?} vs {truth:?}",
        run.point
    );
    let reference = value_iteration(map, b, k);
    assert!(
        sup_distance(&reference.point, &truth) <= accuracy(k),
        "{label}: value iteration"
    );
}

#[test]
fn theorem_8_refuses_oversized_pools() {
    let map = AffineMap {
        matrix: vec![vec![Rat::zero(); 3]; 3],
        offset: vec![Rat::zero(); 3],
    };
    let result = approximate_fixed_point(&map, 2, 4, &PriceSearchConfig::default());
    assert!(matches!(result, Err(LpError::Unsupported(_))), "{result:?}");
}
