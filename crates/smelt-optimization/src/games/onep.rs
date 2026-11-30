//! One-player evaluation by linear programming (§9.2, "The one-player case").
//!
//! Fix one player's positional strategy; the other player faces a Markov decision
//! process. Its optimal values are an LP optimum:
//!
//! * discounted, free player Max: minimize `Σ x` subject to `x_v >= r_a + λ P_a x`
//!   for every available action (the paper's LP; Min is symmetric);
//! * mean payoff, free player Max: minimize `Σ g` subject to `g_v >= P_a g` and
//!   `g_v + h_v >= r_a + P_a h` (the multichain average-reward LP). Every feasible
//!   `g` bounds the optimal gain from above and the optimal gain is feasible, so the
//!   optimum is the gain vector; `h` is a bias certifying it.
//!
//! The LP is solved by any [`LpBackend`], so the same code runs on the reference
//! simplex and on the paper backend.

use crate::arith::Rat;
use crate::games::{Arena, GameError, Owner, Strategy};
use crate::lp::{LpBackend, LpOutcome, LpProblem};

/// An action of the free player's MDP: a distribution over targets and a reward.
struct Action {
    /// Source vertex.
    from: usize,
    /// `(target, probability)` outcomes.
    outcomes: Vec<(usize, Rat)>,
    /// Expected reward.
    reward: Rat,
}

/// The actions available once `fixed` is played at the other player's vertices.
fn actions(arena: &Arena, fixed: &Strategy, free: Owner) -> Result<Vec<Action>, GameError> {
    let mut out = Vec::new();
    for v in 0..arena.len() {
        let edges = arena.edges(v);
        match arena.owner(v) {
            Owner::Random => out.push(Action {
                from: v,
                outcomes: edges.iter().map(|e| (e.to, e.prob.clone())).collect(),
                reward: edges
                    .iter()
                    .fold(Rat::zero(), |acc, e| acc + &e.prob * &e.weight),
            }),
            owner if owner == free => {
                out.extend(edges.iter().map(|e| Action {
                    from: v,
                    outcomes: vec![(e.to, Rat::one())],
                    reward: e.weight.clone(),
                }));
            }
            Owner::Max | Owner::Min => {
                let k = fixed
                    .get(v)
                    .copied()
                    .flatten()
                    .filter(|&k| k < edges.len())
                    .ok_or_else(|| {
                        GameError::Malformed(format!("fixed strategy has no move at vertex {v}"))
                    })?;
                out.push(Action {
                    from: v,
                    outcomes: vec![(edges[k].to, Rat::one())],
                    reward: edges[k].weight.clone(),
                });
            }
        }
    }
    Ok(out)
}

/// `+1` when the free player maximizes, `-1` when it minimizes.
fn orientation(free: Owner) -> Result<Rat, GameError> {
    match free {
        Owner::Max => Ok(Rat::one()),
        Owner::Min => Ok(Rat::int(-1)),
        Owner::Random => Err(GameError::Internal(
            "nature is not a free player".to_owned(),
        )),
    }
}

/// Solves an LP that the theory makes feasible and bounded; returns its `x`.
fn optimum(
    backend: &dyn LpBackend,
    rows: Vec<Vec<Rat>>,
    b: Vec<Rat>,
    c: Vec<Rat>,
) -> Result<Vec<Rat>, GameError> {
    let problem = LpProblem::from_rows(rows, b, c)?;
    match backend.solve(&problem)? {
        LpOutcome::Optimal { x, .. } => Ok(x),
        LpOutcome::Infeasible { .. } | LpOutcome::Unbounded { .. } => Err(GameError::Internal(
            "one-player LP must have a finite optimum".to_owned(),
        )),
    }
}

/// Optimal discounted values of the free player's MDP.
///
/// # Errors
/// [`GameError::Malformed`] for an incomplete fixed strategy, LP errors otherwise.
pub fn discounted_values(
    arena: &Arena,
    fixed: &Strategy,
    free: Owner,
    lambda: &Rat,
    backend: &dyn LpBackend,
) -> Result<Vec<Rat>, GameError> {
    let s = orientation(free)?;
    let n = arena.len();
    let mut rows = Vec::new();
    let mut b = Vec::new();
    for action in actions(arena, fixed, free)? {
        // s (x_v - λ P_a x) >= s r_a  as  -s x_v + s λ P_a x <= -s r_a.
        let mut row = vec![Rat::zero(); n];
        row[action.from] = -&s;
        for (to, p) in &action.outcomes {
            row[*to] = &row[*to] + &(&s * &(lambda * p));
        }
        rows.push(row);
        b.push(-(&s * &action.reward));
    }
    optimum(backend, rows, b, vec![-&s; n])
}

/// Optimal mean-payoff gains of the free player's MDP and a bias certifying them.
///
/// # Errors
/// [`GameError::Malformed`] for an incomplete fixed strategy, LP errors otherwise.
pub fn mean_payoff_values(
    arena: &Arena,
    fixed: &Strategy,
    free: Owner,
    backend: &dyn LpBackend,
) -> Result<(Vec<Rat>, Vec<Rat>), GameError> {
    let s = orientation(free)?;
    let n = arena.len();
    let mut rows = Vec::new();
    let mut b = Vec::new();
    for action in actions(arena, fixed, free)? {
        // s (g_v - P_a g) >= 0.
        let mut gain_row = vec![Rat::zero(); 2 * n];
        gain_row[action.from] = -&s;
        // s (g_v + h_v - P_a h) >= s r_a.
        let mut bias_row = vec![Rat::zero(); 2 * n];
        bias_row[action.from] = -&s;
        bias_row[n + action.from] = -&s;
        for (to, p) in &action.outcomes {
            gain_row[*to] = &gain_row[*to] + &(&s * p);
            bias_row[n + *to] = &bias_row[n + *to] + &(&s * p);
        }
        rows.push(gain_row);
        b.push(Rat::zero());
        rows.push(bias_row);
        b.push(-(&s * &action.reward));
    }
    let mut c = vec![-&s; n];
    c.extend(vec![Rat::zero(); n]);
    let mut x = optimum(backend, rows, b, c)?;
    let bias = x.split_off(n);
    Ok((x, bias))
}
