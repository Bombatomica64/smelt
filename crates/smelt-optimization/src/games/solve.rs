//! Game solvers: strategy iteration, the discount-to-mean-payoff route with LP
//! certification, reductions, and reference algorithms.

use std::collections::BTreeSet;

use crate::arith::Rat;
use crate::games::chain::Chain;
use crate::games::onep::mean_payoff_values;
use crate::games::{Arena, GameCertificate, GameError, GameSolution, Objective, Owner, Strategy};
use crate::lp::LpBackend;

/// Largest `k` tried for `λ = 1 - 2^{-k}` on arenas with random vertices, where no
/// Blackwell threshold is known to this crate (see [`discount_exponent_cap`]).
pub const MAX_DISCOUNT_EXPONENT: u32 = 256;

/// Largest `k` tried for `λ = 1 - 2^{-k}` on this arena.
///
/// Deterministic arenas. Source: U. Zwick, M. Paterson, "The complexity of mean payoff
/// games on graphs", Theoretical Computer Science 158 (1996) 343–359, Theorem 5.2: for
/// `n` vertices, integer weights in `[-W, W]` and `0 < λ < 1`, the discounted value
/// (normalised as `(1 - λ) Σ λ^i w_i`) and the mean-payoff value satisfy
/// `|v(λ) - v| <= 2 n (1 - λ) W`; the remark after it picks `λ = 1 - 1/(4 n^3 W)`.
/// The paper states a *value* bound (recover `v` by rounding), not that discounted-optimal
/// strategies are mean-payoff optimal. That follows from it: if `σ` is optimal for Max
/// at `λ`, apply Theorem 5.2 to the arena restricted to `σ`'s edges (same `n`, `W`):
/// `|v_σ - v| <= |v_σ - v_σ(λ)| + |v(λ) - v| <= 4 n (1 - λ) W`, because
/// `v_σ(λ) = v(λ)`. Both `v_σ` and `v` are cycle means with denominators at most `n`, so
/// they differ by `0` or by at least `1/n^2`; `4 n (1 - λ) W < 1/n^2` forces `v_σ = v`
/// (symmetrically for Min). The cap takes `2^{-k} <= 1/(64 n^3 W)`, a factor 16 below
/// `1/(4 n^3 W)`, which keeps that inequality strict for every `n >= 1`.
///
/// Rational weights scale by the common denominator without changing the optimal
/// strategies; `W` is over-estimated by `2^(Σ bits)` over all edge weights (numerators
/// and denominators), so the bound only ever errs towards trying more discounts. The
/// loop still stops at the first pair the LP evaluation certifies; the cap just bounds
/// it, and every returned answer is LP-certified whatever the cap.
///
/// Arenas with random vertices keep [`MAX_DISCOUNT_EXPONENT`]: no threshold is
/// claimed there and exhausting it returns [`GameError::Unsupported`].
fn discount_exponent_cap(arena: &Arena) -> u32 {
    if !arena.is_deterministic() {
        return MAX_DISCOUNT_EXPONENT;
    }
    let weight_bits: u64 = (0..arena.len())
        .flat_map(|v| arena.edges(v))
        .map(|e| e.weight.bits())
        .sum();
    // 4 n^3 W < 2^(2 + 3 bits(n) + weight_bits); the + 4 is the factor 16 above.
    let n_bits = u64::from(arena.len().bit_width());
    u32::try_from(2 + 3 * n_bits + weight_bits + 4).unwrap_or(u32::MAX)
}

/// Solves any supported objective.
///
/// # Errors
/// [`GameError::Unsupported`] for parity on stochastic arenas or missing priorities,
/// [`GameError::Malformed`] for out-of-range targets or `λ ∉ (0, 1)`, LP errors.
pub fn solve(
    arena: &Arena,
    objective: &Objective,
    backend: &dyn LpBackend,
) -> Result<GameSolution, GameError> {
    match objective {
        Objective::MeanPayoff => solve_mean_payoff(arena, backend),
        Objective::Discounted(lambda) => solve_discounted(arena, lambda),
        Objective::Parity => solve_parity(arena, backend),
        Objective::Reachability(targets) | Objective::StochasticReach(targets) => {
            solve_reachability(arena, targets, false, backend)
        }
        Objective::Safety(targets) => solve_reachability(arena, targets, true, backend),
    }
}

/// Edge 0 at every vertex of `owner`.
fn initial_strategy(arena: &Arena, owner: Owner) -> Strategy {
    (0..arena.len())
        .map(|v| (arena.owner(v) == owner).then_some(0))
        .collect()
}

/// `w_e + λ v_{to}` for edge `k` of vertex `u`.
fn score(arena: &Arena, u: usize, k: usize, values: &[Rat], lambda: &Rat) -> Rat {
    let edge = &arena.edges(u)[k];
    &edge.weight + &(lambda * &values[edge.to])
}

/// Switches every vertex of `player` to a strictly better edge; whether any switched.
fn improve(
    arena: &Arena,
    player: Owner,
    strategy: &mut Strategy,
    values: &[Rat],
    lambda: &Rat,
) -> bool {
    let mut changed = false;
    for u in (0..arena.len()).filter(|&u| arena.owner(u) == player) {
        let current = strategy[u].unwrap_or(0);
        let mut best = (current, score(arena, u, current, values, lambda));
        for k in 0..arena.edges(u).len() {
            let candidate = score(arena, u, k, values, lambda);
            let better = if player == Owner::Max {
                candidate > best.1
            } else {
                candidate < best.1
            };
            if better {
                best = (k, candidate);
            }
        }
        if best.0 != current {
            strategy[u] = Some(best.0);
            changed = true;
        }
    }
    changed
}

/// Min's optimal response to Max's `sigma` by policy iteration, warm-started.
fn best_response(
    arena: &Arena,
    sigma: &Strategy,
    lambda: &Rat,
    mut tau: Strategy,
) -> Result<(Strategy, Vec<Rat>), GameError> {
    loop {
        let values = Chain::of(arena, sigma, &tau)?.discounted(lambda)?;
        if !improve(arena, Owner::Min, &mut tau, &values, lambda) {
            return Ok((tau, values));
        }
    }
}

/// Hoffman–Karp strategy iteration for a discounted game (reference).
fn strategy_iteration(
    arena: &Arena,
    lambda: &Rat,
    (mut sigma, mut tau): (Strategy, Strategy),
) -> Result<(Strategy, Strategy, Vec<Rat>), GameError> {
    loop {
        let (response, values) = best_response(arena, &sigma, lambda, tau)?;
        tau = response;
        if !improve(arena, Owner::Max, &mut sigma, &values, lambda) {
            return Ok((sigma, tau, values));
        }
    }
}

/// Checks `0 < λ < 1`.
fn check_discount(lambda: &Rat) -> Result<(), GameError> {
    if lambda.is_positive() && *lambda < Rat::one() {
        Ok(())
    } else {
        Err(GameError::Malformed(format!(
            "discount factor {lambda} is not in (0, 1)"
        )))
    }
}

/// Discounted values and optimal strategies by strategy iteration.
///
/// # Errors
/// [`GameError::Malformed`] when `λ ∉ (0, 1)`.
pub fn solve_discounted(arena: &Arena, lambda: &Rat) -> Result<GameSolution, GameError> {
    check_discount(lambda)?;
    let start = (
        initial_strategy(arena, Owner::Max),
        initial_strategy(arena, Owner::Min),
    );
    let (strategy_max, strategy_min, values) = strategy_iteration(arena, lambda, start)?;
    Ok(GameSolution {
        values,
        strategy_max,
        strategy_min,
        certificate: GameCertificate::Discounted,
    })
}

/// Mean-payoff values through discounting towards one, certified by LP evaluation.
///
/// For `k = 1, 2, ...` solve the `λ = 1 - 2^{-k}` discounted game by strategy
/// iteration (warm-started), then evaluate both strategies by the one-player
/// mean-payoff LP. Equal guarantees certify the pair. Past the Blackwell
/// threshold every discounted-optimal pair is mean-payoff optimal (§9.1, via
/// Gimbert–Zielonka), so the loop ends.
///
/// # Errors
/// [`GameError::Unsupported`] if `k` passes [`discount_exponent_cap`] (only reachable
/// with random vertices, or if the bound above were wrong); LP errors.
pub fn solve_mean_payoff(
    arena: &Arena,
    backend: &dyn LpBackend,
) -> Result<GameSolution, GameError> {
    let mut pair = (
        initial_strategy(arena, Owner::Max),
        initial_strategy(arena, Owner::Min),
    );
    let cap = discount_exponent_cap(arena);
    for k in 1..=cap {
        let lambda = Rat::one() - Rat::pow2(-i64::from(k));
        let (sigma, tau, _) = strategy_iteration(arena, &lambda, pair)?;
        let (lower, lower_bias) = mean_payoff_values(arena, &sigma, Owner::Min, backend)?;
        let (upper, upper_bias) = mean_payoff_values(arena, &tau, Owner::Max, backend)?;
        if lower == upper {
            return Ok(GameSolution {
                values: lower,
                strategy_max: sigma,
                strategy_min: tau,
                certificate: GameCertificate::MeanPayoff {
                    lower_bias,
                    upper_bias,
                },
            });
        }
        pair = (sigma, tau);
    }
    Err(GameError::Unsupported(format!(
        "no certified pair up to discount 1 - 2^-{cap}"
    )))
}

/// Ranks of the priorities, preserving order and parity (smallest such values).
#[must_use]
pub fn compress_priorities(priorities: &[u64]) -> Vec<u64> {
    let distinct: BTreeSet<u64> = priorities.iter().copied().collect();
    let mut mapping = Vec::new();
    let mut next = 0_u64;
    for p in distinct {
        if next % 2 != p % 2 {
            next += 1;
        }
        mapping.push((p, next));
        next += 1;
    }
    priorities
        .iter()
        .map(|p| {
            mapping
                .iter()
                .find(|(orig, _)| orig == p)
                .map_or(0, |(_, rank)| *rank)
        })
        .collect()
}

/// The priorities of a deterministic parity arena, or why it is unsupported.
fn parity_priorities(arena: &Arena) -> Result<Vec<u64>, GameError> {
    if !arena.is_deterministic() {
        return Err(GameError::Unsupported(
            "parity on stochastic arenas needs priority mean payoff, which is not implemented"
                .to_owned(),
        ));
    }
    (0..arena.len())
        .map(|v| {
            arena
                .priority(v)
                .ok_or_else(|| GameError::Malformed(format!("vertex {v} has no priority")))
        })
        .collect()
}

/// Jurdziński's mean-payoff arena: every edge out of `v` weighs `(-n)^{rank(v)}`.
///
/// # Errors
/// As [`solve_parity`].
pub fn parity_to_mean_payoff(arena: &Arena) -> Result<Arena, GameError> {
    let ranks = compress_priorities(&parity_priorities(arena)?);
    let base = -Rat::from_bigint(arena.len().into());
    let powers: Vec<Rat> = ranks
        .iter()
        .map(|&r| (0..r).fold(Rat::one(), |acc, _| &acc * &base))
        .collect();
    Ok(arena.reweighted(|v, _| powers[v].clone()))
}

/// Deterministic parity games through Jurdziński's reduction to mean payoff.
///
/// On a lasso the largest rank dominates: `n^r` exceeds the sum of the at most
/// `n - 1` other weights, so the mean payoff is positive exactly when Max wins.
///
/// # Errors
/// [`GameError::Unsupported`] on stochastic arenas, [`GameError::Malformed`] when a
/// priority is missing, LP errors.
pub fn solve_parity(arena: &Arena, backend: &dyn LpBackend) -> Result<GameSolution, GameError> {
    let reduced = parity_to_mean_payoff(arena)?;
    let solution = solve_mean_payoff(&reduced, backend)?;
    let values = solution
        .values
        .iter()
        .map(|g| match g.sign() {
            std::cmp::Ordering::Greater => Ok(Rat::one()),
            std::cmp::Ordering::Less => Ok(Rat::zero()),
            std::cmp::Ordering::Equal => Err(GameError::Internal(
                "parity reduction gave value 0".to_owned(),
            )),
        })
        .collect::<Result<Vec<Rat>, GameError>>()?;
    Ok(GameSolution {
        values,
        strategy_max: solution.strategy_max,
        strategy_min: solution.strategy_min,
        certificate: GameCertificate::Reduced {
            values: solution.values,
            inner: Box::new(solution.certificate),
        },
    })
}

/// The absorbing-target arena of §9 ("Reachability and parity").
///
/// Reachability: target vertices loop on themselves with weight `1`, every other
/// edge weighs `0`, so a play's mean payoff is the indicator of reaching the
/// target. Safety (`targets` is the safe set): vertices outside it loop with weight
/// `0`, every other edge weighs `1`, so the mean payoff indicates never leaving it.
///
/// # Errors
/// [`GameError::Malformed`] for a target outside the arena.
pub fn reachability_to_mean_payoff(
    arena: &Arena,
    targets: &[usize],
    safety: bool,
) -> Result<Arena, GameError> {
    let mut inside = vec![false; arena.len()];
    for &t in targets {
        *inside
            .get_mut(t)
            .ok_or_else(|| GameError::Malformed(format!("target {t} outside the arena")))? = true;
    }
    let absorbing: Vec<bool> = inside.iter().map(|&t| t != safety).collect();
    let (loop_weight, edge_weight) = if safety {
        (Rat::zero(), Rat::one())
    } else {
        (Rat::one(), Rat::zero())
    };
    Ok(arena
        .reweighted(|_, _| edge_weight.clone())
        .with_absorbing(&absorbing, &loop_weight))
}

/// Reachability, safety and stochastic reachability through mean payoff.
///
/// # Errors
/// As [`reachability_to_mean_payoff`] and [`solve_mean_payoff`].
pub fn solve_reachability(
    arena: &Arena,
    targets: &[usize],
    safety: bool,
    backend: &dyn LpBackend,
) -> Result<GameSolution, GameError> {
    let reduced = reachability_to_mean_payoff(arena, targets, safety)?;
    let solution = solve_mean_payoff(&reduced, backend)?;
    Ok(GameSolution {
        values: solution.values.clone(),
        strategy_max: solution.strategy_max,
        strategy_min: solution.strategy_min,
        certificate: GameCertificate::Reduced {
            values: solution.values,
            inner: Box::new(solution.certificate),
        },
    })
}

/// Payoff used by [`brute_force`].
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Payoff {
    /// Discounted with this factor.
    Discounted(Rat),
    /// Mean payoff.
    MeanPayoff,
}

/// Every positional strategy of `owner`.
fn all_strategies(arena: &Arena, owner: Owner) -> Vec<Strategy> {
    let mut out: Vec<Strategy> = vec![vec![None; arena.len()]];
    for v in (0..arena.len()).filter(|&v| arena.owner(v) == owner) {
        out = out
            .into_iter()
            .flat_map(|s| {
                (0..arena.edges(v).len()).map(move |k| {
                    let mut next = s.clone();
                    next[v] = Some(k);
                    next
                })
            })
            .collect();
    }
    out
}

/// Componentwise extremum of vectors.
fn extremum<'a>(vectors: impl Iterator<Item = &'a Vec<Rat>>, take_max: bool) -> Vec<Rat> {
    vectors
        .cloned()
        .reduce(|acc, v| {
            acc.into_iter()
                .zip(v)
                .map(|(a, b)| if (b > a) == take_max && b != a { b } else { a })
                .collect()
        })
        .unwrap_or_default()
}

/// Reference: values and strategies by enumerating all positional strategy pairs.
///
/// Positional determinacy makes `v = max_σ min_τ payoff(σ, τ)` componentwise,
/// attained by uniform optimal strategies.
///
/// # Errors
/// [`GameError::Unsupported`] if there are more than `limit` pairs.
pub fn brute_force(
    arena: &Arena,
    payoff: &Payoff,
    limit: usize,
) -> Result<(Vec<Rat>, Strategy, Strategy), GameError> {
    let sigmas = all_strategies(arena, Owner::Max);
    let taus = all_strategies(arena, Owner::Min);
    if sigmas.len().saturating_mul(taus.len()) > limit {
        return Err(GameError::Unsupported(format!(
            "{} x {} strategy pairs exceed the limit {limit}",
            sigmas.len(),
            taus.len()
        )));
    }
    let table = sigmas
        .iter()
        .map(|s| {
            taus.iter()
                .map(|t| evaluate(arena, s, t, payoff))
                .collect::<Result<Vec<_>, _>>()
        })
        .collect::<Result<Vec<Vec<Vec<Rat>>>, GameError>>()?;
    let guarantees: Vec<Vec<Rat>> = table
        .iter()
        .map(|row| extremum(row.iter(), false))
        .collect();
    let values = extremum(guarantees.iter(), true);
    let best_sigma = guarantees.iter().position(|g| *g == values);
    let caps: Vec<Vec<Rat>> = (0..taus.len())
        .map(|j| extremum(table.iter().map(|row| &row[j]), true))
        .collect();
    let best_tau = caps.iter().position(|c| *c == values);
    match (best_sigma, best_tau) {
        (Some(i), Some(j)) => Ok((values, sigmas[i].clone(), taus[j].clone())),
        _ => Err(GameError::Internal(
            "no uniformly optimal positional pair".to_owned(),
        )),
    }
}

/// Payoff vector of a strategy pair.
fn evaluate(
    arena: &Arena,
    sigma: &Strategy,
    tau: &Strategy,
    payoff: &Payoff,
) -> Result<Vec<Rat>, GameError> {
    let chain = Chain::of(arena, sigma, tau)?;
    match payoff {
        Payoff::Discounted(lambda) => chain.discounted(lambda),
        Payoff::MeanPayoff => chain.mean_payoff(),
    }
}

/// The `player` attractor of `target` inside the subgame `domain`.
fn attractor(arena: &Arena, domain: &[bool], target: &[bool], player: Owner) -> Vec<bool> {
    let mut attr: Vec<bool> = target.iter().zip(domain).map(|(t, d)| *t && *d).collect();
    let mut changed = true;
    while changed {
        changed = false;
        let candidates: Vec<usize> = (0..arena.len())
            .filter(|&u| domain[u] && !attr[u])
            .collect();
        for u in candidates {
            let mut inside = arena.edges(u).iter().filter(|e| domain[e.to]);
            let pulled = if arena.owner(u) == player {
                inside.any(|e| attr[e.to])
            } else {
                inside.all(|e| attr[e.to])
            };
            if pulled {
                attr[u] = true;
                changed = true;
            }
        }
    }
    attr
}

/// Max's attractor of `targets` in a deterministic arena (reference for reachability).
#[must_use]
pub fn reach_attractor(arena: &Arena, targets: &[usize]) -> Vec<bool> {
    let mut mask = vec![false; arena.len()];
    for &t in targets {
        if let Some(slot) = mask.get_mut(t) {
            *slot = true;
        }
    }
    attractor(arena, &vec![true; arena.len()], &mask, Owner::Max)
}

/// Zielonka's recursive algorithm (max-parity, Max wins on even); returns Max's
/// winning region. Reference for deterministic parity games.
///
/// # Errors
/// As [`solve_parity`] for stochastic arenas or missing priorities.
pub fn zielonka(arena: &Arena) -> Result<Vec<bool>, GameError> {
    let priorities = parity_priorities(arena)?;
    Ok(zielonka_rec(arena, &priorities, &vec![true; arena.len()]).0)
}

/// Zielonka on the trap `domain`: `(Max's region, Min's region)`.
fn zielonka_rec(arena: &Arena, priorities: &[u64], domain: &[bool]) -> (Vec<bool>, Vec<bool>) {
    let n = arena.len();
    let Some(top) = (0..n).filter(|&v| domain[v]).map(|v| priorities[v]).max() else {
        return (vec![false; n], vec![false; n]);
    };
    let (player, opponent) = if top % 2 == 0 {
        (Owner::Max, Owner::Min)
    } else {
        (Owner::Min, Owner::Max)
    };
    let heads: Vec<bool> = (0..n).map(|v| domain[v] && priorities[v] == top).collect();
    let pulled = attractor(arena, domain, &heads, player);
    let rest = minus(domain, &pulled);
    let (sub_max, sub_min) = zielonka_rec(arena, priorities, &rest);
    let opponent_sub = if player == Owner::Max {
        sub_min
    } else {
        sub_max
    };
    if !opponent_sub.contains(&true) {
        let empty = vec![false; n];
        return order(player, domain.to_vec(), empty);
    }
    let lost = attractor(arena, domain, &opponent_sub, opponent);
    let (again_max, again_min) = zielonka_rec(arena, priorities, &minus(domain, &lost));
    let (player_win, opponent_win) = if player == Owner::Max {
        (again_max, again_min)
    } else {
        (again_min, again_max)
    };
    order(player, player_win, union(&opponent_win, &lost))
}

/// `(Max's region, Min's region)` from the regions of `player` and its opponent.
fn order(player: Owner, mine: Vec<bool>, theirs: Vec<bool>) -> (Vec<bool>, Vec<bool>) {
    if player == Owner::Max {
        (mine, theirs)
    } else {
        (theirs, mine)
    }
}

/// Set difference of masks.
fn minus(a: &[bool], b: &[bool]) -> Vec<bool> {
    a.iter().zip(b).map(|(x, y)| *x && !*y).collect()
}

/// Union of masks.
fn union(a: &[bool], b: &[bool]) -> Vec<bool> {
    a.iter().zip(b).map(|(x, y)| *x || *y).collect()
}

#[cfg(test)]
mod tests {
    //! The Zwick–Paterson discount cap.

    use super::*;
    use crate::games::RawEdge;

    /// A deterministic cycle `0 -> 1 -> ... -> n-1 -> 0` of Max vertices with a
    /// self-loop at each vertex, weights `±w` alternating.
    fn ring(n: usize, w: i64) -> Arena {
        let mut raw: Vec<RawEdge> = Vec::new();
        for v in 0..n {
            let sign = if v % 2 == 0 { 1 } else { -1 };
            raw.push((v, (v + 1) % n, Rat::int(sign * w), None));
            raw.push((v, v, Rat::int(-sign * w), None));
        }
        Arena::new(vec![Owner::Max; n], vec![None; n], raw).expect("valid ring")
    }

    /// `2^{-cap} <= 1/(64 n^3 W)`: the cap reaches past Zwick–Paterson's
    /// `1 - 1/(4 n^3 W)` with the factor-16 margin the strategy argument needs.
    #[test]
    fn deterministic_cap_reaches_the_zwick_paterson_discount() {
        for (n, w) in [
            (1_usize, 1_i64),
            (2, 1),
            (3, 7),
            (8, 1000),
            (17, 1_i64 << 40_u32),
        ] {
            let arena = ring(n, w);
            let cap = discount_exponent_cap(&arena);
            let n_rat = Rat::int(i64::try_from(n).expect("small n"));
            let bound = Rat::int(64) * &n_rat * &n_rat * &n_rat * &Rat::int(w);
            assert!(
                Rat::pow2(-i64::from(cap)) * &bound <= Rat::one(),
                "n={n} W={w}: cap {cap} stops short of 1 - 1/(64 n^3 W)"
            );
        }
    }

    /// Random vertices claim no threshold.
    #[test]
    fn stochastic_cap_is_the_constant() {
        let half = Rat::one() / Rat::int(2);
        let raw: Vec<RawEdge> = vec![
            (0, 0, Rat::zero(), Some(half.clone())),
            (0, 0, Rat::one(), Some(half)),
        ];
        let arena = Arena::new(vec![Owner::Random], vec![None], raw).expect("valid");
        assert_eq!(discount_exponent_cap(&arena), MAX_DISCOUNT_EXPONENT);
    }
}
