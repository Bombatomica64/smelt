//! Fixed points of max-norm contractions of the cube `C = [-1, 1]^n` (Theorem 8).
//!
//! # Theorem 8 through Theorem 2 ([`approximate_fixed_point`], faithful reduction)
//!
//! For `γ = 2^{-b}`, `ε = 2^{-k}`: set `δ = γε/16`, `R = 2/δ`, and run the price
//! search with `N = n`. A price query `p` becomes the point `x = δ p`; its label is
//! the sign of `f(x') - x` where `x'` is `x` clipped to `C` and rounded to the
//! `δ`-grid, and `f` is read to `b + k + 4` bits. The fixed point `v` defines the
//! hypothesis with both slots at every coordinate and demands
//! `a_{i,h} = ⌊(h v_i - ε/2)/δ⌋`; the paper's proof shows it is consistent, so the
//! returned prices meet its demands and `δ p`, clipped and rounded, lies within `ε`
//! of `v`.
//!
//! The pool given to the flat market (see [`crate::prices`]) is the set of demand
//! pairs that *some* `v ∈ C` induces, per coordinate, and their products: `4/δ + 1`
//! pairs per coordinate, `(4/δ + 1)^n` experts. That is exponential in `n` and in the
//! bits of accuracy, so this runs only for tiny `n`, `b`, `k`; the polynomial bound
//! of Theorem 8 rests on the recursive market that is not implemented.
//!
//! # Reference ([`value_iteration`])
//!
//! Banach iteration from `0` with rounding to `k + b + 2` bits per step, run for the
//! least `t` with `2 (1 - γ)^t <= 2^{-k-1}`. The error is at most
//! `2(1-γ)^t + 2^{-(k+b+2)}/γ <= 2^{-k-1} + 2^{-k-2} < 2^{-k}`, an explicit bound.

use num_bigint::BigInt;
use num_traits::One;

use crate::arith::Rat;
use crate::lp::LpError;
use crate::prices::{Hypothesis, LabelOracle, PriceSearchConfig, Sign, Slot, extremal_prices};

/// A self-map of `[-1, 1]^n`, evaluated exactly.
pub trait CubeMap {
    /// Dimension `n`.
    fn dim(&self) -> usize;
    /// `f(x)` for `x ∈ [-1, 1]^n`.
    fn eval(&self, x: &[Rat]) -> Vec<Rat>;
}

/// An affine map `x -> M x + c`.
#[derive(Clone, Debug)]
#[expect(
    clippy::exhaustive_structs,
    reason = "an affine map is exactly its matrix and offset"
)]
pub struct AffineMap {
    /// Linear part (rows).
    pub matrix: Vec<Vec<Rat>>,
    /// Offset.
    pub offset: Vec<Rat>,
}

impl CubeMap for AffineMap {
    fn dim(&self) -> usize {
        self.offset.len()
    }

    fn eval(&self, x: &[Rat]) -> Vec<Rat> {
        self.matrix
            .iter()
            .zip(&self.offset)
            .map(|(row, c)| c + &crate::arith::dot(row, x))
            .collect()
    }
}

/// An approximate fixed point and what it cost.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct FixedPointRun {
    /// The returned dyadic point.
    pub point: Vec<Rat>,
    /// Oracle evaluations.
    pub evaluations: usize,
}

/// `x` rounded to the nearest multiple of `step` (ties upward).
#[must_use]
pub fn round_to_grid(x: &Rat, step: &Rat) -> Rat {
    let half = Rat::ratio(1, 2).unwrap_or_else(Rat::zero);
    let scaled = &(x / step) + &half;
    Rat::from_bigint(scaled.floor_int()) * step
}

/// Clips to `[-1, 1]`.
fn clip(x: &Rat) -> Rat {
    x.clone().max_of(Rat::int(-1)).min_of(Rat::one())
}

/// The label oracle of Theorem 8's proof.
struct ContractionLabels<'a> {
    /// The map.
    map: &'a dyn CubeMap,
    /// Grid step `δ`.
    delta: Rat,
    /// Bits requested from the oracle.
    bits: i64,
    /// Evaluations so far.
    evaluations: usize,
}

impl LabelOracle for ContractionLabels<'_> {
    fn labels(&mut self, prices: &[Rat]) -> Result<Vec<Sign>, LpError> {
        let x: Vec<Rat> = prices.iter().map(|p| p * &self.delta).collect();
        let query: Vec<Rat> = x
            .iter()
            .map(|xi| round_to_grid(&clip(xi), &self.delta))
            .collect();
        self.evaluations += 1;
        let step = Rat::pow2(-self.bits);
        let answer: Vec<Rat> = self
            .map
            .eval(&query)
            .iter()
            .map(|fi| round_to_grid(fi, &step))
            .collect();
        Ok(answer
            .iter()
            .zip(&x)
            .map(|(fi, xi)| if fi >= xi { Sign::Plus } else { Sign::Minus })
            .collect())
    }
}

/// The demand pairs `(a_{i,+}, a_{i,-})` induced by any `v_i ∈ [-1, 1]`.
fn demand_pairs(units: i64, shift: i64) -> Vec<(Rat, Rat)> {
    let mut pairs = Vec::new();
    for u in -units..=units {
        pairs.push((Rat::int(u - shift), Rat::int(-u - shift)));
        if u < units {
            pairs.push((Rat::int(u - shift), Rat::int(-u - 1 - shift)));
        }
    }
    pairs
}

/// Theorem 8 for a contraction with factor `1 - 2^{-b}`, target accuracy `2^{-k}`.
///
/// # Errors
/// [`LpError::Unsupported`] when the expert pool `(2^{b+k+6} + 1)^n` exceeds the
/// configured limit; errors of the price search.
pub fn approximate_fixed_point(
    map: &dyn CubeMap,
    b: u32,
    k: u32,
    config: &PriceSearchConfig,
) -> Result<FixedPointRun, LpError> {
    let n = map.dim();
    let exponent = i64::from(b) + i64::from(k) + 4;
    let units = 1_i64
        .checked_shl(u32::try_from(exponent).unwrap_or(u32::MAX))
        .unwrap_or(i64::MAX);
    let per_coord = units.saturating_mul(4).saturating_add(1);
    let pool_size = u32::try_from(n)
        .ok()
        .and_then(|e| u128::try_from(per_coord).ok()?.checked_pow(e));
    if pool_size.is_none_or(|s| s > u128::try_from(config.max_pool).unwrap_or(u128::MAX)) {
        return Err(LpError::Unsupported(format!(
            "Theorem 8 flat market needs ({per_coord})^{n} experts, above the limit {}",
            config.max_pool
        )));
    }
    let shift = 1_i64 << (b + 3);
    let pairs = demand_pairs(units, shift);
    let pool = product_pool(n, &pairs);
    let delta = Rat::pow2(-exponent);
    let mut oracle = ContractionLabels {
        map,
        delta: delta.clone(),
        bits: exponent,
        evaluations: 0,
    };
    let run = extremal_prices(n, &pool, &mut oracle, config)?;
    let point = run
        .prices
        .iter()
        .map(|p| round_to_grid(&clip(&(p * &delta)), &delta))
        .collect();
    Ok(FixedPointRun {
        point,
        evaluations: oracle.evaluations,
    })
}

/// Hypotheses: one demand pair per coordinate, all combinations.
fn product_pool(n: usize, pairs: &[(Rat, Rat)]) -> Vec<Hypothesis> {
    let mut pool = vec![Hypothesis {
        demands: Vec::new(),
    }];
    for coord in 0..n {
        pool = pool
            .into_iter()
            .flat_map(|h| {
                pairs.iter().map(move |(plus, minus)| {
                    let mut demands = h.demands.clone();
                    demands.push((
                        Slot {
                            coord,
                            sign: Sign::Plus,
                        },
                        plus.clone(),
                    ));
                    demands.push((
                        Slot {
                            coord,
                            sign: Sign::Minus,
                        },
                        minus.clone(),
                    ));
                    Hypothesis { demands }
                })
            })
            .collect();
    }
    pool
}

/// Reference: rounded Banach iteration with the explicit bound in the module docs.
#[must_use]
pub fn value_iteration(map: &dyn CubeMap, b: u32, k: u32) -> FixedPointRun {
    let gamma = Rat::pow2(-i64::from(b));
    let contraction = Rat::one() - &gamma;
    let target = Rat::pow2(-i64::from(k) - 1);
    let step = Rat::pow2(-(i64::from(k) + i64::from(b) + 2));
    let mut x = vec![Rat::zero(); map.dim()];
    let mut factor = Rat::int(2);
    let mut evaluations = 0;
    while factor > target {
        x = map
            .eval(&x)
            .iter()
            .map(|fi| round_to_grid(fi, &step))
            .collect();
        evaluations += 1;
        factor = &factor * &contraction;
    }
    FixedPointRun {
        point: x,
        evaluations,
    }
}

/// `max_i |x_i - y_i|`.
#[must_use]
pub fn sup_distance(x: &[Rat], y: &[Rat]) -> Rat {
    x.iter()
        .zip(y)
        .map(|(a, b)| (a - b).abs())
        .max()
        .unwrap_or_else(Rat::zero)
}

/// `2^{-k}` as a rational (convenience for tests and benchmarks).
#[must_use]
pub fn accuracy(k: u32) -> Rat {
    Rat::frac(BigInt::one(), BigInt::one() << k).unwrap_or_else(Rat::one)
}
