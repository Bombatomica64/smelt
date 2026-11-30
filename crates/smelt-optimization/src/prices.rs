//! Theorem 2 (extremal prices), the one-expert-per-hypothesis market of §5.1.
//!
//! A *hypothesis* is a set of slots `s = (i, h)`, `h = ±1`, with integer demands
//! `a_s`. At prices `y` its surplus at `s` is `d_s(y) = a_s - h y_i`. A label oracle
//! answers a query `y` with signs `z ∈ {±1}^N`; a hypothesis is *consistent* if at
//! every query, every slot attaining a nonnegative maximum surplus has `z_i = h`.
//! The theorem returns prices meeting every demand (`h x_i >= a_s`) of every
//! consistent hypothesis.
//!
//! # What this implements, faithfully
//!
//! The market of §5.1 ("One expert per hypothesis"), whose proof the paper gives in
//! full: each hypothesis in an explicit pool is an expert with unit initial wealth
//! and options `a_s - y_s` plus an outside option `0`. Each round
//!
//! 1. chooses `y` minimizing `Φ(y) = Σ_e w_e U_e(y)` (exactly, see below),
//! 2. queries labels at `y` and pays each expert its *least* payoff among its
//!    maximizing options (`+1` for a slot whose label agrees, `-1` otherwise, `0`
//!    for the outside option),
//! 3. updates `w_e ← w_e (1 + η g_e)`.
//!
//! After an odd number `T > 2 log_{1+η} M` of rounds (`M` = pool size) it returns
//! the coordinatewise median of the queried prices. Minimality of `Φ` gives
//! `Σ_e w_e g_e <= 0` for every label vector (equation 5.1), so total wealth never
//! grows; a consistent expert never loses and gains a factor `1 + η` in each round
//! with an unmet demand, so a majority of rounds meet all its demands and so does
//! the median. The guarantee holds for every consistent hypothesis *in the pool*;
//! the proof never uses pool members other than the one being analysed, so a
//! caller may restrict the pool to the hypotheses it needs (the LP side decision
//! and Theorem 8 do).
//!
//! The minimizer of `Φ` is computed exactly by Kelley's cutting-plane method on its
//! epigraph, using the same separation oracle the paper hands to the ellipsoid
//! method in §5.6 ("Computing the market minimizer"): at a test point, the
//! maximizing option of every expert gives a supporting affine cut. Each restricted
//! master problem is a small exact LP solved by [`ReferenceSimplex`]. The proof needs
//! only *a* minimizer, so this substitution preserves the guarantee; it does not
//! preserve the bit-time bound.
//!
//! # What this does not implement
//!
//! The polynomial-size recursive amplification of §§5.2–5.6 (four-slot experts,
//! thresholds, child investment, cells of experts). Its constants are `r = 2^19 + 1`
//! probes per internal node and depth `D` with `(5/4)^D > 2N` (so `D >= 5`), i.e. at
//! least `r^{D-1} >= 2^76` probes for every `N >= 1`: no run of it can complete.
//! The flat market here has exponentially many experts in general; callers pass an
//! explicit pool and [`PriceSearchConfig::max_pool`] refuses oversized ones.

use std::cmp::Ordering;

use crate::arith::Rat;
use crate::lp::{LpBackend, LpError, LpOutcome, LpProblem, ReferenceSimplex};

/// The side `h` of a slot, or a label.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[expect(
    clippy::exhaustive_enums,
    reason = "a slot side is a sign: exactly two values"
)]
pub enum Sign {
    /// `h = +1` (the primal side `C`).
    Plus,
    /// `h = -1` (the dual side `C^⊥`).
    Minus,
}

impl Sign {
    /// `+1` or `-1` as a rational.
    #[must_use]
    pub fn value(self) -> Rat {
        match self {
            Self::Plus => Rat::one(),
            Self::Minus => Rat::int(-1),
        }
    }
}

/// A signed coordinate `(i, h)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[expect(
    clippy::exhaustive_structs,
    reason = "a slot is exactly a coordinate and a sign"
)]
pub struct Slot {
    /// Coordinate `i`.
    pub coord: usize,
    /// Side `h`.
    pub sign: Sign,
}

/// Integer demands on a nonempty set of slots.
#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_structs,
    reason = "a hypothesis is exactly its list of demands"
)]
pub struct Hypothesis {
    /// `(slot, a_s)` pairs, at most one per slot.
    pub demands: Vec<(Slot, Rat)>,
}

impl Hypothesis {
    /// Whether prices `x` meet every demand: `h x_i >= a_s`.
    #[must_use]
    pub fn met_by(&self, x: &[Rat]) -> bool {
        self.demands
            .iter()
            .all(|(slot, demand)| slot.sign.value() * &x[slot.coord] >= *demand)
    }
}

/// Answers price queries with labels.
pub trait LabelOracle {
    /// Labels `z ∈ {±1}^N` at `prices`.
    ///
    /// # Errors
    /// Whatever prevents the oracle from answering (propagated by the search).
    fn labels(&mut self, prices: &[Rat]) -> Result<Vec<Sign>, LpError>;
}

/// Parameters of the flat market.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct PriceSearchConfig {
    /// Learning rate `η ∈ (0, 1)`.
    pub eta: Rat,
    /// Largest pool accepted; larger pools are refused as unsupported.
    pub max_pool: usize,
    /// Cutting-plane iterations allowed per market minimization.
    pub max_cuts: usize,
}

impl Default for PriceSearchConfig {
    fn default() -> Self {
        Self {
            eta: Rat::ratio(1, 2).unwrap_or_else(Rat::one),
            max_pool: 20_000,
            max_cuts: 10_000,
        }
    }
}

impl PriceSearchConfig {
    /// A configuration with the given pool limit and the default `η = 1/2`.
    #[must_use]
    pub fn with_max_pool(max_pool: usize) -> Self {
        Self {
            max_pool,
            ..Self::default()
        }
    }
}

/// Result of a price search.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct PriceSearchRun {
    /// The returned prices `x`.
    pub prices: Vec<Rat>,
    /// Number of rounds (label queries).
    pub rounds: usize,
    /// Number of cutting-plane master LPs solved.
    pub master_lps: usize,
}

/// Runs the flat market of §5.1 over an explicit hypothesis pool on `n` coordinates.
///
/// # Errors
/// [`LpError::Unsupported`] if the pool is empty or larger than the configured
/// limit, [`LpError::Malformed`] if a hypothesis names a coordinate `>= n`, and any
/// error of the label oracle or of the master LPs.
pub fn extremal_prices(
    n: usize,
    pool: &[Hypothesis],
    oracle: &mut dyn LabelOracle,
    config: &PriceSearchConfig,
) -> Result<PriceSearchRun, LpError> {
    validate_pool(n, pool, config)?;
    let rounds = round_count(pool.len(), &config.eta);
    let mut market = Market {
        n,
        pool,
        wealth: vec![Rat::one(); pool.len()],
        master_lps: 0,
        remembered: Vec::new(),
    };
    let mut queried: Vec<Vec<Rat>> = Vec::with_capacity(rounds);
    for _ in 0..rounds {
        let y = market.minimize(config.max_cuts)?;
        let labels = oracle.labels(&y)?;
        if labels.len() != n {
            return Err(LpError::Internal(
                "label oracle returned the wrong length".to_owned(),
            ));
        }
        market.update(&y, &labels, &config.eta);
        queried.push(y);
    }
    Ok(PriceSearchRun {
        prices: median(&queried, n),
        rounds,
        master_lps: market.master_lps,
    })
}

/// Rejects empty, oversized or out-of-range pools.
fn validate_pool(n: usize, pool: &[Hypothesis], config: &PriceSearchConfig) -> Result<(), LpError> {
    if pool.is_empty() {
        return Err(LpError::Unsupported("empty hypothesis pool".to_owned()));
    }
    if pool.len() > config.max_pool {
        return Err(LpError::Unsupported(format!(
            "flat market needs {} experts, above the limit {}",
            pool.len(),
            config.max_pool
        )));
    }
    if pool
        .iter()
        .flat_map(|h| &h.demands)
        .any(|(slot, _)| slot.coord >= n)
    {
        return Err(LpError::Malformed(
            "hypothesis slot outside the coordinates".to_owned(),
        ));
    }
    Ok(())
}

/// The odd round count `2k + 1` with `k` least such that `(1 + η)^k >= M`.
///
/// Then `T = 2k + 1 > 2 log_{1+η} M`, as §5.1 requires.
#[must_use]
pub fn round_count(pool_size: usize, eta: &Rat) -> usize {
    let target = Rat::from_bigint(pool_size.into());
    let base = Rat::one() + eta;
    let mut power = Rat::one();
    let mut k = 0_usize;
    while power < target {
        power = &power * &base;
        k += 1;
    }
    2 * k + 1
}

/// Coordinatewise median of an odd number of price vectors.
fn median(points: &[Vec<Rat>], n: usize) -> Vec<Rat> {
    (0..n)
        .map(|i| {
            let mut column: Vec<&Rat> = points.iter().map(|p| &p[i]).collect();
            column.sort();
            column[column.len().div_euclid(2)].clone()
        })
        .collect()
}

/// An affine lower bound `z >= constant + coef · y` on `Φ`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Cut {
    /// Coefficients on `y`.
    coef: Vec<Rat>,
    /// Constant term.
    constant: Rat,
}

/// The experts' wealth and the market computations.
struct Market<'a> {
    /// Number of coordinates.
    n: usize,
    /// The experts.
    pool: &'a [Hypothesis],
    /// Current wealth per expert.
    wealth: Vec<Rat>,
    /// Master LPs solved so far.
    master_lps: usize,
    /// Selections whose cuts were tight at the previous minimizer; their cuts,
    /// recomputed with the current wealth, warm-start the next minimization.
    remembered: Vec<Selection>,
}

/// One option per expert: the index of a slot option, or `None` for the outside option.
type Selection = Vec<Option<usize>>;

/// One expert's utility at a price vector.
struct Utility {
    /// `U_e(y) = max(0, max_s (a_s - h y_i))`.
    value: Rat,
    /// Indices (into `demands`) of the maximizing slot options.
    maximizers: Vec<usize>,
    /// Whether the outside option is among the maximizers.
    outside: bool,
}

/// Evaluates one expert at `y`.
fn utility(hypothesis: &Hypothesis, y: &[Rat]) -> Utility {
    let mut best = Rat::zero();
    let mut maximizers = Vec::new();
    let mut outside = true;
    for (k, (slot, demand)) in hypothesis.demands.iter().enumerate() {
        let value = demand - &(slot.sign.value() * &y[slot.coord]);
        match value.cmp(&best) {
            Ordering::Greater => {
                best = value;
                maximizers.clear();
                maximizers.push(k);
                outside = false;
            }
            Ordering::Equal => maximizers.push(k),
            Ordering::Less => {}
        }
    }
    Utility {
        value: best,
        maximizers,
        outside,
    }
}

impl Market<'_> {
    /// `Φ(y)` and the supporting cut of the maximizing selection at `y`.
    fn evaluate(&self, y: &[Rat]) -> (Rat, Selection) {
        let mut total = Rat::zero();
        let mut selection = Vec::with_capacity(self.pool.len());
        for (hypothesis, wealth) in self.pool.iter().zip(&self.wealth) {
            let u = utility(hypothesis, y);
            total = total + wealth * &u.value;
            selection.push(if u.outside {
                None
            } else {
                u.maximizers.first().copied()
            });
        }
        (total, selection)
    }

    /// The affine function `Σ_e w_e u_e(selected option)` as a cut.
    fn cut_of(&self, selection: &[Option<usize>]) -> Cut {
        let mut cut = Cut {
            coef: vec![Rat::zero(); self.n],
            constant: Rat::zero(),
        };
        for ((hypothesis, wealth), chosen) in self.pool.iter().zip(&self.wealth).zip(selection) {
            if let Some(k) = chosen {
                let (slot, demand) = &hypothesis.demands[*k];
                cut.constant = &cut.constant + &(wealth * demand);
                let i = slot.coord;
                cut.coef[i] = &cut.coef[i] - &(wealth * &slot.sign.value());
            }
        }
        cut
    }

    /// Cuts valid everywhere that make the master problem bounded: `z >= 0` and, for
    /// each slot, the selection taking that slot in every expert that has it.
    fn initial_cuts(&self) -> Vec<Cut> {
        let mut cuts = vec![Cut {
            coef: vec![Rat::zero(); self.n],
            constant: Rat::zero(),
        }];
        let mut slots: Vec<Slot> = self
            .pool
            .iter()
            .flat_map(|h| h.demands.iter().map(|(s, _)| *s))
            .collect();
        slots.sort();
        slots.dedup();
        for slot in slots {
            let mut cut = Cut {
                coef: vec![Rat::zero(); self.n],
                constant: Rat::zero(),
            };
            for (hypothesis, wealth) in self.pool.iter().zip(&self.wealth) {
                if let Some((_, demand)) = hypothesis.demands.iter().find(|(s, _)| *s == slot) {
                    cut.constant = &cut.constant + &(wealth * demand);
                    cut.coef[slot.coord] = &cut.coef[slot.coord] - &(wealth * &slot.sign.value());
                }
            }
            cuts.push(cut);
        }
        cuts
    }

    /// An exact minimizer of `Φ` by Kelley's cutting planes.
    fn minimize(&mut self, max_cuts: usize) -> Result<Vec<Rat>, LpError> {
        let mut cuts = self.initial_cuts();
        let mut selections = std::mem::take(&mut self.remembered);
        cuts.extend(selections.iter().map(|s| self.cut_of(s)));
        for _ in 0..max_cuts {
            let (y, z) = self.solve_master(&cuts)?;
            let (phi, selection) = self.evaluate(&y);
            if phi <= z {
                let base = cuts.len() - selections.len();
                self.remembered = selections
                    .into_iter()
                    .zip(&cuts[base..])
                    .filter(|(_, cut)| &cut.constant + &crate::arith::dot(&cut.coef, &y) == z)
                    .map(|(s, _)| s)
                    .collect();
                return Ok(y);
            }
            cuts.push(self.cut_of(&selection));
            selections.push(selection);
        }
        Err(LpError::Internal(
            "cutting planes did not converge within the limit".to_owned(),
        ))
    }

    /// Minimizes `z` subject to the cuts, over `(y, z)`.
    fn solve_master(&mut self, cuts: &[Cut]) -> Result<(Vec<Rat>, Rat), LpError> {
        self.master_lps += 1;
        let rows = cuts
            .iter()
            .map(|cut| {
                let mut row = cut.coef.clone();
                row.push(Rat::int(-1));
                row
            })
            .collect();
        let b = cuts.iter().map(|cut| -&cut.constant).collect();
        let mut c = vec![Rat::zero(); self.n];
        c.push(Rat::int(-1));
        let problem = LpProblem::from_rows(rows, b, c)?;
        match ReferenceSimplex::new().solve(&problem)? {
            LpOutcome::Optimal { mut x, .. } => {
                let z = x.pop().unwrap_or_else(Rat::zero);
                Ok((x, z))
            }
            LpOutcome::Infeasible { .. } | LpOutcome::Unbounded { .. } => Err(LpError::Internal(
                "market master problem must be feasible and bounded".to_owned(),
            )),
        }
    }

    /// Pays every expert its least payoff among maximizing options and updates wealth.
    fn update(&mut self, y: &[Rat], labels: &[Sign], eta: &Rat) {
        for (hypothesis, wealth) in self.pool.iter().zip(self.wealth.iter_mut()) {
            let u = utility(hypothesis, y);
            let slot_payoffs = u.maximizers.iter().map(|&k| {
                let slot = hypothesis.demands[k].0;
                if labels[slot.coord] == slot.sign {
                    1_i8
                } else {
                    -1_i8
                }
            });
            let least = slot_payoffs
                .chain(u.outside.then_some(0_i8))
                .min()
                .unwrap_or(0);
            let gain = Rat::int(i64::from(least));
            *wealth = &*wealth * &(Rat::one() + eta * &gain);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Labels from a hidden point `v`: sign of `v_i - y_i` (ties `+`), the ideal
    /// contraction-style oracle for which point hypotheses are consistent.
    struct PointOracle {
        target: Vec<Rat>,
    }

    impl LabelOracle for PointOracle {
        fn labels(&mut self, prices: &[Rat]) -> Result<Vec<Sign>, LpError> {
            Ok(self
                .target
                .iter()
                .zip(prices)
                .map(|(v, y)| if v >= y { Sign::Plus } else { Sign::Minus })
                .collect())
        }
    }

    #[test]
    fn round_count_is_odd_and_large_enough() {
        let eta = Rat::ratio(1, 2).expect("nonzero");
        let t = round_count(100, &eta);
        assert_eq!(t % 2, 1, "odd");
        // (3/2)^12 = 129.7 >= 100 > (3/2)^11 = 86.5
        assert_eq!(t, 25, "2 * 12 + 1");
    }

    #[test]
    fn meets_demands_of_a_consistent_point_hypothesis() {
        // Hypotheses: integer points p in [-3,3]^2 with demands a_{i,+} = p_i - 1,
        // a_{i,-} = -p_i - 1 (met iff |x_i - p_i| <= 1). Labels come from v = (2, -1).
        let mut pool = Vec::new();
        for p0 in -3..=3 {
            for p1 in -3..=3 {
                let mut demands = Vec::new();
                for (coord, p) in [(0, p0), (1, p1)] {
                    demands.push((
                        Slot {
                            coord,
                            sign: Sign::Plus,
                        },
                        Rat::int(p - 1),
                    ));
                    demands.push((
                        Slot {
                            coord,
                            sign: Sign::Minus,
                        },
                        Rat::int(-p - 1),
                    ));
                }
                pool.push(Hypothesis { demands });
            }
        }
        let mut oracle = PointOracle {
            target: vec![Rat::int(2), Rat::int(-1)],
        };
        let run =
            extremal_prices(2, &pool, &mut oracle, &PriceSearchConfig::default()).expect("runs");
        let truth = pool
            .iter()
            .find(|h| h.demands[0].1 == Rat::int(1) && h.demands[2].1 == Rat::int(-2))
            .expect("the true point is in the pool");
        assert!(
            truth.met_by(&run.prices),
            "consistent hypothesis met: {:?}",
            run.prices
        );
    }
}
