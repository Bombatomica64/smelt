//! Tropical linear feasibility (Corollary 12): `max_i (a_ri + x_i) <= max_j (b_rj + x_j)`.
//!
//! Entries are rationals or `-inf` (`None`); an empty maximum is `-inf`. The paper's
//! route (Akian–Gaubert–Guterman): a mean-payoff game where Min, at coordinate `i`,
//! picks a row `r` with `a_ri` finite (weight `-a_ri`) and Max, at row `r`, picks a
//! coordinate `j` with `b_rj` finite (weight `b_rj`). Dead ends get a self-loop of
//! weight `0` (Min) or `-1` (Max). A coordinate can be finite in some solution iff
//! its game value is nonnegative; with Max's optimal strategy fixed, `x_i` is the
//! least total weight of a walk from `i` (the empty walk allowed). The result is
//! finite exactly at the coordinates that can be finite in any solution.
//!
//! [`brute_force`] is the direct reference: it enumerates finite supports and, per
//! row, the attaining right-hand term, solving each case as difference constraints.

use crate::arith::Rat;
use crate::games::solve::solve_mean_payoff;
use crate::games::{Arena, GameCertificate, GameError, Owner, RawEdge, Strategy};
use crate::lp::LpBackend;

/// `None` is `-inf`.
pub type Trop = Option<Rat>;

/// A system `max_i (A_ri + x_i) <= max_j (B_rj + x_j)`, `m` rows, `n` coordinates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TropicalSystem {
    /// Left-hand matrix.
    a: Vec<Vec<Trop>>,
    /// Right-hand matrix.
    b: Vec<Vec<Trop>>,
    /// Number of coordinates.
    n: usize,
}

/// A solution and the evidence for its `-inf` coordinates.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TropicalSolution {
    /// The solution; `None` where no solution can be finite.
    pub x: Vec<Trop>,
    /// Mean-payoff values of the game (coordinates first, then rows).
    pub game_values: Vec<Rat>,
    /// Min's optimal strategy in the game.
    pub strategy_min: Strategy,
    /// Upper bias certifying that Min's strategy holds Max to `game_values`.
    pub upper_bias: Vec<Rat>,
}

impl TropicalSystem {
    /// Builds a system, checking shapes.
    ///
    /// # Errors
    /// [`GameError::Malformed`] when the matrices have different shapes or ragged rows.
    pub fn new(a: Vec<Vec<Trop>>, b: Vec<Vec<Trop>>) -> Result<Self, GameError> {
        let n = a.first().or_else(|| b.first()).map_or(0, Vec::len);
        let ragged = a.iter().chain(&b).any(|row| row.len() != n);
        if a.len() != b.len() || ragged {
            return Err(GameError::Malformed(
                "A and B must both be m x n".to_owned(),
            ));
        }
        Ok(Self { a, b, n })
    }

    /// Number of coordinates.
    #[must_use]
    pub const fn n(&self) -> usize {
        self.n
    }

    /// Number of rows.
    #[must_use]
    pub const fn m(&self) -> usize {
        self.a.len()
    }

    /// Left-hand matrix.
    #[must_use]
    pub fn a(&self) -> &[Vec<Trop>] {
        &self.a
    }

    /// Right-hand matrix.
    #[must_use]
    pub fn b(&self) -> &[Vec<Trop>] {
        &self.b
    }

    /// Whether `x` satisfies every row.
    #[must_use]
    pub fn satisfied_by(&self, x: &[Trop]) -> bool {
        self.a
            .iter()
            .zip(&self.b)
            .all(|(ar, br)| trop_max(ar, x) <= trop_max(br, x))
    }

    /// The Akian–Gaubert–Guterman game: coordinates `0..n` (Min), rows `n..n+m` (Max).
    ///
    /// # Errors
    /// Never for a validated system; arena construction errors are propagated.
    pub fn game(&self) -> Result<Arena, GameError> {
        let (n, m) = (self.n, self.m());
        let mut owners = vec![Owner::Min; n];
        owners.extend(vec![Owner::Max; m]);
        let mut raw: Vec<RawEdge> = Vec::new();
        for r in 0..m {
            for i in 0..n {
                if let Some(value) = &self.a[r][i] {
                    raw.push((i, n + r, -value, None));
                }
                if let Some(value) = &self.b[r][i] {
                    raw.push((n + r, i, value.clone(), None));
                }
            }
        }
        for v in 0..n + m {
            if !raw.iter().any(|(from, ..)| *from == v) {
                let weight = if v < n { Rat::zero() } else { Rat::int(-1) };
                raw.push((v, v, weight, None));
            }
        }
        Arena::new(owners, vec![None; n + m], raw)
    }
}

/// `max_i (row_i + x_i)` with `-inf` as `None` (and `None < Some` in this order).
fn trop_max(row: &[Trop], x: &[Trop]) -> Trop {
    row.iter()
        .zip(x)
        .filter_map(|pair| match pair {
            (Some(a), Some(xi)) => Some(a + xi),
            _ => None,
        })
        .max()
}

/// Solves the system through the mean-payoff game (Corollary 12).
///
/// # Errors
/// Errors of the game solver; [`GameError::Internal`] if the constructed point
/// fails the system (which the corollary's proof rules out).
pub fn solve(
    system: &TropicalSystem,
    backend: &dyn LpBackend,
) -> Result<TropicalSolution, GameError> {
    let arena = system.game()?;
    let solution = solve_mean_payoff(&arena, backend)?;
    let GameCertificate::MeanPayoff { upper_bias, .. } = solution.certificate else {
        return Err(GameError::Internal(
            "mean-payoff solver returned another certificate".to_owned(),
        ));
    };
    let x = least_walks(system, &arena, &solution.values, &solution.strategy_max);
    if !system.satisfied_by(&x) {
        return Err(GameError::Internal(
            "game-derived point violates the system".to_owned(),
        ));
    }
    Ok(TropicalSolution {
        x,
        game_values: solution.values,
        strategy_min: solution.strategy_min,
        upper_bias,
    })
}

/// `x_i` = least weight of a walk from `i` with Max's strategy fixed, for coordinates
/// of nonnegative value (Bellman–Ford; no negative cycle is reachable), else `-inf`.
fn least_walks(
    system: &TropicalSystem,
    arena: &Arena,
    values: &[Rat],
    sigma: &Strategy,
) -> Vec<Trop> {
    let n = system.n;
    let finite: Vec<bool> = (0..n).map(|i| !values[i].is_negative()).collect();
    let mut x: Vec<Rat> = vec![Rat::zero(); n];
    for _ in 0..=n {
        for i in (0..n).filter(|&i| finite[i]) {
            for (r, row) in system.a.iter().enumerate() {
                let (Some(a), Some(k)) = (&row[i], sigma[n + r]) else {
                    continue;
                };
                let j = arena.edges(n + r)[k].to;
                let Some(b) = (j < n).then(|| system.b[r][j].clone()).flatten() else {
                    continue;
                };
                let candidate = &(&b - a) + &x[j];
                if candidate < x[i] {
                    x[i] = candidate;
                }
            }
        }
    }
    x.into_iter()
        .zip(finite)
        .map(|(v, f)| f.then_some(v))
        .collect()
}

/// Reference: the largest finite support by enumeration, with a solution on it.
///
/// For a support `F` and a choice `j(r) ∈ F` of attaining right-hand term for each
/// row touching `F`, the system is `x_i - x_j(r) <= b_{r j(r)} - a_ri`, solved by
/// Bellman–Ford. Solutions are closed under coordinatewise max, so the union of
/// feasible supports is feasible and is the answer.
///
/// # Errors
/// [`GameError::Unsupported`] above 12 coordinates or 4096 choices per support.
pub fn brute_force(system: &TropicalSystem) -> Result<Vec<Trop>, GameError> {
    let n = system.n;
    if n > 12 {
        return Err(GameError::Unsupported(
            "brute-force tropical reference is limited to 12 coordinates".to_owned(),
        ));
    }
    let mut best: Vec<Trop> = vec![None; n];
    for mask in 1..(1_u32 << n) {
        let support: Vec<bool> = (0..n).map(|i| (mask >> i) & 1 == 1).collect();
        if let Some(point) = solve_on_support(system, &support)? {
            best = best.into_iter().zip(point).map(|(a, b)| a.max(b)).collect();
        }
    }
    Ok(best)
}

/// A solution finite exactly on `support`, if one exists.
fn solve_on_support(
    system: &TropicalSystem,
    support: &[bool],
) -> Result<Option<Vec<Trop>>, GameError> {
    let n = system.n;
    let mut choices: Vec<Vec<usize>> = Vec::new();
    for (ar, br) in system.a.iter().zip(&system.b) {
        if !(0..n).any(|i| support[i] && ar[i].is_some()) {
            choices.push(Vec::new());
            continue;
        }
        let options: Vec<usize> = (0..n).filter(|&j| support[j] && br[j].is_some()).collect();
        if options.is_empty() {
            return Ok(None);
        }
        choices.push(options);
    }
    let combos = choices
        .iter()
        .filter(|c| !c.is_empty())
        .try_fold(1_usize, |acc, c| acc.checked_mul(c.len()));
    if combos.is_none_or(|c| c > 4096) {
        return Err(GameError::Unsupported(
            "too many attaining-term choices".to_owned(),
        ));
    }
    Ok(enumerate_choices(
        system,
        support,
        &choices,
        &mut Vec::new(),
    ))
}

/// Depth-first enumeration of attaining terms; the first feasible case wins.
fn enumerate_choices(
    system: &TropicalSystem,
    support: &[bool],
    choices: &[Vec<usize>],
    picked: &mut Vec<Option<usize>>,
) -> Option<Vec<Trop>> {
    let r = picked.len();
    let Some(options) = choices.get(r) else {
        return difference_solution(system, support, picked);
    };
    if options.is_empty() {
        picked.push(None);
        let found = enumerate_choices(system, support, choices, picked);
        picked.pop();
        return found;
    }
    for &j in options {
        picked.push(Some(j));
        let found = enumerate_choices(system, support, choices, picked);
        picked.pop();
        if found.is_some() {
            return found;
        }
    }
    None
}

/// Bellman–Ford on `x_i - x_j <= c` constraints from the picked attaining terms.
fn difference_solution(
    system: &TropicalSystem,
    support: &[bool],
    picked: &[Option<usize>],
) -> Option<Vec<Trop>> {
    let n = system.n;
    let mut constraints: Vec<(usize, usize, Rat)> = Vec::new();
    for (r, choice) in picked.iter().enumerate() {
        let Some(j) = *choice else { continue };
        let Some(bj) = &system.b[r][j] else { continue };
        for i in (0..n).filter(|&i| support[i]) {
            if let Some(ai) = &system.a[r][i] {
                constraints.push((i, j, bj - ai));
            }
        }
    }
    let mut x = vec![Rat::zero(); n];
    for round in 0..=n {
        let mut changed = false;
        for (i, j, c) in &constraints {
            let bound = &x[*j] + c;
            if bound < x[*i] {
                x[*i] = bound;
                changed = true;
            }
        }
        if !changed {
            return Some(
                x.into_iter()
                    .zip(support)
                    .map(|(v, s)| s.then_some(v))
                    .collect(),
            );
        }
        if round == n {
            return None;
        }
    }
    None
}
