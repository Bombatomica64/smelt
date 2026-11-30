//! Benchmark: arithmetic cost, intermediate bit length and wall time as CSV.
//!
//! Families vary dimension independently of coefficient bit length:
//!
//! * `lp-dim`: box-bounded random LPs (`-1 <= x_j <= 1` plus `m` random rows with
//!   `b >= 0`, so every instance is feasible and bounded), entries of 3 bits,
//!   growing `m`, `n`;
//! * `lp-bits`: the same shape at fixed `m = 4`, `n = 3`, entries of `B` bits;
//! * `lp-prices`: feasibility through Theorem 2's market (`m <= 2`);
//! * `fixed-point`: Theorem 8 versus value iteration in one dimension.
//!
//! Usage: `cargo run --release -p smelt-optimization --example bench [-- --max-m 12 --max-bits 128]`.

#![expect(
    clippy::print_stdout,
    reason = "the benchmark writes its CSV to stdout"
)]
#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::many_single_char_names,
    reason = "same rationale as the library: exact rationals and dimension-bounded indices, paper notation"
)]

use smelt_optimization::arith::{OpStats, Rat, measure};
use smelt_optimization::fixed_point::{AffineMap, approximate_fixed_point, value_iteration};
use smelt_optimization::lp::{
    Feasibility, LpBackend, LpError, LpOutcome, LpProblem, ReferenceSimplex,
};
use smelt_optimization::paper::PaperBackend;
use smelt_optimization::prices::PriceSearchConfig;

/// xorshift64* generator.
struct Rng(u64);

impl Rng {
    /// Next raw value.
    const fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12_u32;
        self.0 ^= self.0 << 25_u32;
        self.0 ^= self.0 >> 27_u32;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A signed integer with at most `bits` magnitude bits.
    fn signed(&mut self, bits: u32) -> Rat {
        let magnitude = (0..bits.div_ceil(60)).fold(Rat::zero(), |acc, _| {
            acc * Rat::pow2(60) + Rat::from_bigint((self.next() >> 4_u32).into())
        });
        let bound = Rat::pow2(i64::from(bits));
        let reduced =
            magnitude.clone() - Rat::from_bigint((magnitude / bound.clone()).floor_int()) * bound;
        if self.next().is_multiple_of(2) {
            reduced
        } else {
            -reduced
        }
    }
}

/// Box-bounded random LP: always feasible (`x = 0`) and bounded.
fn boxed_lp(rng: &mut Rng, m: usize, n: usize, bits: u32) -> Option<LpProblem> {
    let mut rows = Vec::new();
    let mut b = Vec::new();
    for _ in 0..m {
        rows.push((0..n).map(|_| rng.signed(bits)).collect());
        b.push(rng.signed(bits).abs());
    }
    for j in 0..n {
        for sign in [1_i64, -1] {
            let mut row = vec![Rat::zero(); n];
            row[j] = Rat::int(sign);
            rows.push(row);
            b.push(Rat::one());
        }
    }
    let c = (0..n).map(|_| rng.signed(bits)).collect();
    LpProblem::from_rows(rows, b, c).ok()
}

/// One CSV row.
fn emit(
    family: &str,
    backend: &str,
    (m, n, bits): (usize, usize, u32),
    status: &str,
    cost: OpStats,
) {
    println!(
        "{family},{backend},{m},{n},{bits},{status},{},{},{:.3}",
        cost.ops,
        cost.max_bits,
        cost.elapsed.as_secs_f64() * 1000.0_f64
    );
}

/// Status label of an LP result.
const fn label(result: &Result<LpOutcome, LpError>) -> &'static str {
    match result {
        Ok(LpOutcome::Optimal { .. }) => "optimal",
        Ok(LpOutcome::Infeasible { .. }) => "infeasible",
        Ok(LpOutcome::Unbounded { .. }) => "unbounded",
        Err(LpError::Unsupported(_)) => "unsupported",
        Err(_) => "error",
    }
}

/// Runs both LP backends on one instance.
fn lp_case(family: &str, problem: &LpProblem, bits: u32) {
    let backends: [&dyn LpBackend; 2] = [&ReferenceSimplex::new(), &PaperBackend::direct()];
    for backend in backends {
        let (result, cost) = measure(|| backend.solve(problem));
        emit(
            family,
            backend.name(),
            (problem.num_constraints(), problem.num_variables(), bits),
            label(&result),
            cost,
        );
    }
}

/// Parses `--name value` from the arguments.
fn arg(name: &str, default: u32) -> u32 {
    let args: Vec<String> = std::env::args().collect();
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn main() {
    let max_m = arg("--max-m", 10);
    let max_bits = arg("--max-bits", 128);
    println!("family,backend,m,n,bits,status,ops,max_bits,wall_ms");
    let mut rng = Rng(0xbe9c_0001);
    for m in (2..=max_m).step_by(2) {
        let n = usize::try_from(m.div_euclid(2) + 1).unwrap_or(1);
        if let Some(problem) = boxed_lp(&mut rng, usize::try_from(m).unwrap_or(0), n, 3) {
            lp_case("lp-dim", &problem, 3);
        }
    }
    let mut bits = 1;
    while bits <= max_bits {
        if let Some(problem) = boxed_lp(&mut rng, 4, 3, bits) {
            lp_case("lp-bits", &problem, bits);
        }
        bits *= 2;
    }
    price_search_family(&mut rng);
    fixed_point_family();
}

/// Feasibility through extremal prices on tiny systems.
fn price_search_family(rng: &mut Rng) {
    let backend = PaperBackend::extremal_prices(PriceSearchConfig::with_max_pool(50_000));
    for (m, n, bits) in [(1, 1, 1), (1, 2, 2), (2, 1, 1), (2, 2, 1), (2, 2, 2)] {
        let rows: Vec<Vec<Rat>> = (0..m)
            .map(|_| (0..n).map(|_| rng.signed(bits)).collect())
            .collect();
        let b: Vec<Rat> = (0..m).map(|_| rng.signed(bits)).collect();
        let Ok(problem) = LpProblem::from_rows(rows, b, vec![Rat::zero(); n]) else {
            continue;
        };
        let (result, cost) = measure(|| backend.feasibility(problem.a(), problem.b()));
        let status = match result {
            Ok(Feasibility::Feasible(_)) => "feasible",
            Ok(Feasibility::Infeasible(_)) => "infeasible",
            Err(LpError::Unsupported(_)) => "unsupported",
            Err(_) => "error",
        };
        emit("lp-prices", backend.name(), (m, n, bits), status, cost);
    }
}

/// Theorem 8 against value iteration on `x -> -x/2 + 1/3` (bits = k).
fn fixed_point_family() {
    let map = AffineMap {
        matrix: vec![vec![Rat::ratio(-1, 2).unwrap_or_else(Rat::zero)]],
        offset: vec![Rat::ratio(1, 3).unwrap_or_else(Rat::zero)],
    };
    for k in [2_u32, 4, 6] {
        let (result, cost) = measure(|| {
            approximate_fixed_point(&map, 1, k, &PriceSearchConfig::with_max_pool(50_000))
        });
        let status = result.map_or_else(
            |_| "unsupported".to_owned(),
            |run| format!("evaluations={}", run.evaluations),
        );
        emit(
            "fixed-point",
            "theorem-8-flat-market",
            (1, 1, k),
            &status,
            cost,
        );
        let (run, reference) = measure(|| value_iteration(&map, 1, k));
        emit(
            "fixed-point",
            "value-iteration",
            (1, 1, k),
            &format!("evaluations={}", run.evaluations),
            reference,
        );
    }
}
