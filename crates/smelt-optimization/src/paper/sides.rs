//! Side decisions: which of `C`, `C^⊥` holds a nonnegative vector positive at `i`.
//!
//! Two oracles:
//!
//! * [`ExtremalPriceSides`]: the paper's route (§4, "Testing one side" and
//!   "Deciding all coordinates"): Theorem 2 driven by label tests on reciprocally
//!   scaled spaces. See the type's documentation for the one substitution
//!   (exact integer-power scaling in place of the Calibration theorem).
//! * [`DirectLpSides`]: a reference oracle that asks the question with one exact LP.

use num_traits::ToPrimitive;

use crate::arith::Rat;
use crate::linalg::{hadamard_log2_bound, row_basis};
use crate::lp::{Feasibility, LpError, LpProblem, ReferenceSimplex};
use crate::paper::subspace::SidePair;
use crate::prices::{Hypothesis, LabelOracle, PriceSearchConfig, Sign, Slot, extremal_prices};

/// Which side holds the witness at a coordinate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "Farkas: exactly one of the two sides"
)]
pub enum Side {
    /// A nonnegative vector of `C` is positive there.
    Primal,
    /// A nonnegative vector of `C^⊥` is positive there.
    Dual,
}

/// Decides sides.
pub trait SideOracle {
    /// The side of coordinate `coord` for `pair`.
    ///
    /// # Errors
    /// [`LpError::Unsupported`] when the instance is beyond this oracle, or an
    /// internal error.
    fn side(&self, pair: &SidePair, coord: usize) -> Result<Side, LpError>;
}

/// Whether some `v = ξ^T B` (`B` = `basis`) has `0 <= v_j <= upper_j` for all `j`
/// and `v_coord >= lower`. `upper = None` drops the upper bounds.
fn cone_test(
    basis: &[Vec<Rat>],
    coord: usize,
    lower: &Rat,
    upper: Option<&[Rat]>,
) -> Result<bool, LpError> {
    let k = basis.len();
    if k == 0 {
        return Ok(!lower.is_positive());
    }
    let dim = basis[0].len();
    let column = |j: usize| -> Vec<Rat> { basis.iter().map(|row| row[j].clone()).collect() };
    let mut rows = Vec::new();
    let mut rhs = Vec::new();
    for j in 0..dim {
        rows.push(column(j).iter().map(|v| -v).collect());
        rhs.push(Rat::zero());
        if let Some(bounds) = upper {
            rows.push(column(j));
            rhs.push(bounds[j].clone());
        }
    }
    rows.push(column(coord).iter().map(|v| -v).collect());
    rhs.push(-lower);
    let problem = LpProblem::from_rows(rows, rhs, vec![Rat::zero(); k])?;
    Ok(matches!(
        ReferenceSimplex::feasibility(&problem)?,
        Feasibility::Feasible(_)
    ))
}

/// Reference side oracle: one exact LP `v ∈ C, v >= 0, v_i >= 1`.
///
/// Correct by Farkas' lemma; it is *not* the paper's method (it asks the side
/// question directly instead of learning it from extremal labels).
#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct DirectLpSides;

impl SideOracle for DirectLpSides {
    fn side(&self, pair: &SidePair, coord: usize) -> Result<Side, LpError> {
        Ok(if cone_test(pair.primal(), coord, &Rat::one(), None)? {
            Side::Primal
        } else {
            Side::Dual
        })
    }
}

/// The paper's side decision: Theorem 2 with label tests on scaled spaces.
///
/// # Faithful parts
/// * The label test of §4 ("Testing one side"): label `+` at `i` iff some vector of
///   the scaled space `WD`, with entries in `[0, 1]`, has its `(i, +)` entry above a
///   fixed threshold; otherwise `-`. Lemma 4.1's midpoint argument makes the two
///   slots of a coordinate exclusive, so every slot maximizing a nonnegative
///   circuit's surplus is labelled with that circuit's side.
/// * The hypotheses are the circuits' demand patterns `a_s = ⌊log2 u_s⌋ + b_u ∈
///   [1, R]` and the side is read off as `sign(x_i)` of the returned prices.
///
/// # Substitution (not the paper's Calibration theorem)
/// The paper answers a price query `p` through Calibration (Theorem 3), which keeps
/// the scaled basis short by compressing logarithms of minors with lattice
/// reduction (§§6–7). On rational input we instead scale exactly by `2^{-q_i}` and
/// `2^{q_i}` with `q = ⌊p⌋`. Then `log2` of a circuit's scaled entry is within
/// `(-1, 2)` of `d_s(p) - b_u`, so every surplus-maximizing slot carries more than
/// `1/8` of the largest scaled entry, and the test uses threshold `1/16`. The
/// scaled space is exact, so the paper's slack `ε` and coefficient bound `H` are
/// not needed (`Q` vanishes identically). Bit lengths of the scaled data grow with
/// the prices, i.e. with `R`, which is polynomial in the input bits but not in `N`
/// alone: this oracle is not strongly polynomial.
///
/// # Size limit
/// The pool holds every one-sided hypothesis containing the queried coordinate:
/// `2 R (R + 1)^{N-1}` experts. Larger instances return [`LpError::Unsupported`].
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct ExtremalPriceSides {
    /// Market parameters (pool limit, `η`).
    pub config: PriceSearchConfig,
}

impl ExtremalPriceSides {
    /// An oracle with the given market configuration.
    #[must_use]
    pub const fn new(config: PriceSearchConfig) -> Self {
        Self { config }
    }
}

/// Demand bound `R`: every circuit's entries are `k x k` minors of an integer basis,
/// so their ratios are at most the Hadamard bound `2^L` and the demands
/// `⌊log2 u_s⌋ - min + 1` lie in `[1, L + 2]`.
#[must_use]
pub fn demand_bound(pair: &SidePair) -> u64 {
    let side_bound = |rows: &[Vec<Rat>]| {
        // Any basis drawn from the spanning rows, or the eliminated basis, bounds the
        // minors; take the smaller of the two Hadamard bounds.
        hadamard_log2_bound(rows).min(hadamard_log2_bound(&row_basis(rows, pair.dim())))
    };
    side_bound(pair.primal()).max(side_bound(pair.dual())) + 2
}

/// Number of one-sided hypotheses containing a fixed coordinate, saturating.
fn pool_size(dim: usize, bound: u64) -> u128 {
    let exponent = u32::try_from(dim.saturating_sub(1)).unwrap_or(u32::MAX);
    u128::from(bound + 1)
        .saturating_pow(exponent)
        .saturating_mul(2 * u128::from(bound))
}

/// Every one-sided hypothesis on `dim` coordinates whose support contains `coord`,
/// with demands in `[1, bound]`.
fn one_sided_pool(dim: usize, coord: usize, bound: i64) -> Vec<Hypothesis> {
    let others: Vec<usize> = (0..dim).filter(|&j| j != coord).collect();
    let mut pool = Vec::new();
    for sign in [Sign::Plus, Sign::Minus] {
        for mask in 0..(1_u64 << others.len()) {
            let mut support = vec![coord];
            support.extend(
                others
                    .iter()
                    .enumerate()
                    .filter(|(bit, _)| (mask >> bit) & 1 == 1)
                    .map(|(_, &j)| j),
            );
            for demands in demand_vectors(support.len(), bound) {
                let slots = support.iter().map(|&j| Slot { coord: j, sign });
                pool.push(Hypothesis {
                    demands: slots.zip(demands).collect(),
                });
            }
        }
    }
    pool
}

/// All vectors in `[1, bound]^len`, as rationals.
fn demand_vectors(len: usize, bound: i64) -> Vec<Vec<Rat>> {
    let mut out: Vec<Vec<Rat>> = vec![Vec::new()];
    for _ in 0..len {
        out = out
            .into_iter()
            .flat_map(|prefix| {
                (1..=bound).map(move |a| {
                    let mut next = prefix.clone();
                    next.push(Rat::int(a));
                    next
                })
            })
            .collect();
    }
    out
}

/// The label test of §4 on exactly scaled data.
struct ScaledLabelTest<'a> {
    /// The pair being decided.
    pair: &'a SidePair,
}

impl LabelOracle for ScaledLabelTest<'_> {
    fn labels(&mut self, prices: &[Rat]) -> Result<Vec<Sign>, LpError> {
        let exponents = prices
            .iter()
            .map(|p| {
                p.floor_int()
                    .to_i64()
                    .ok_or_else(|| LpError::Internal("price out of range".to_owned()))
            })
            .collect::<Result<Vec<i64>, LpError>>()?;
        let upper: Vec<Rat> = exponents.iter().map(|&q| Rat::pow2(q)).collect();
        (0..prices.len())
            .map(|i| {
                let threshold = Rat::pow2(exponents[i] - 4);
                let plus = cone_test(self.pair.primal(), i, &threshold, Some(upper.as_slice()))?;
                Ok(if plus { Sign::Plus } else { Sign::Minus })
            })
            .collect()
    }
}

impl SideOracle for ExtremalPriceSides {
    fn side(&self, pair: &SidePair, coord: usize) -> Result<Side, LpError> {
        if pair.primal().is_empty() {
            return Ok(Side::Dual);
        }
        if pair.dual().is_empty() {
            return Ok(Side::Primal);
        }
        let bound = demand_bound(pair);
        let size = pool_size(pair.dim(), bound);
        let limit = u128::try_from(self.config.max_pool).unwrap_or(u128::MAX);
        if size > limit {
            return Err(LpError::Unsupported(format!(
                "extremal-price side decision on N = {} with demand bound R = {bound} needs {size} experts \
                 (limit {limit})",
                pair.dim()
            )));
        }
        let signed_bound = i64::try_from(bound)
            .map_err(|err| LpError::Internal(format!("demand bound: {err}")))?;
        let pool = one_sided_pool(pair.dim(), coord, signed_bound);
        let mut oracle = ScaledLabelTest { pair };
        let run = extremal_prices(pair.dim(), &pool, &mut oracle, &self.config)?;
        let decided = &run.prices[coord];
        if decided.is_positive() {
            Ok(Side::Primal)
        } else if decided.is_negative() {
            Ok(Side::Dual)
        } else {
            Err(LpError::Internal(
                "price search left the side undecided".to_owned(),
            ))
        }
    }
}
