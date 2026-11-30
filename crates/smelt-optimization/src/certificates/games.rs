//! Game certificate checks: a port of Agent A's `tools/check_certificates.py`
//! (`check_game`), the trusted component shared with the Go implementation.
//!
//! * `bellman` (discounted): at every vertex `v_u` equals the extremum of
//!   `w + λ v_to` over its edges and the chosen edge attains it (random vertices:
//!   the expectation). The operator is a contraction, so this pins the value and
//!   both strategies are optimal.
//! * `gain_bias` (mean payoff): with Max's strategy fixed, `v_u <= P v` and
//!   `v_u + h_u <= r + P h` for every remaining move (lower bias); with Min's fixed,
//!   the reversed inequalities (upper bias). Telescoping gives both guarantees.
//! * `parity_regions` (deterministic parity): each claimed region is closed under
//!   its winner's strategy and contains no cycle whose largest priority has the
//!   loser's parity.
//!
//! Reachability, stochastic reachability and safety are checked on the
//! absorbing-target mean-payoff arena (for safety the `target` is the safe set).

use std::collections::BTreeMap;

use crate::arith::Rat;
use crate::json::{GameInstance, GameResult};

/// Plain arena: owner, priority and `(to, weight, prob)` edges per vertex.
struct Plain {
    /// `"max"`, `"min"`, `"random"` per vertex.
    owner: Vec<String>,
    /// Priority per vertex (default 0).
    priority: Vec<u64>,
    /// Edges per vertex.
    edges: Vec<Vec<(usize, Rat, Rat)>>,
}

/// The certificate kind the instance's objective is certified by.
///
/// Reachability, stochastic reachability and safety are mean-payoff games on the
/// absorbing-target arena, so they use `gain_bias`.
fn expected_kind(objective: &str) -> Option<&'static str> {
    match objective {
        "discounted" => Some("bellman"),
        "meanpayoff" | "reachability" | "stochastic_reach" | "safety" => Some("gain_bias"),
        "parity" => Some("parity_regions"),
        _ => None,
    }
}

/// Validates the arena of an instance: ids `0..n` each defined once, known owners,
/// every vertex with an outgoing edge, edges between existing vertices, positive
/// probabilities summing to exactly 1 at random vertices, and a target set in range
/// when the objective needs one.
fn validate(inst: &GameInstance) -> Result<(), String> {
    let n = inst.vertices.len();
    let mut seen = vec![false; n];
    for vertex in &inst.vertices {
        let slot = seen.get_mut(vertex.id).ok_or("vertex id out of range")?;
        if std::mem::replace(slot, true) {
            return Err(format!("duplicate vertex id {}", vertex.id));
        }
        if !matches!(vertex.owner.as_str(), "max" | "min" | "random") {
            return Err(format!(
                "unknown owner {:?} at vertex {}",
                vertex.owner, vertex.id
            ));
        }
    }
    let mut outgoing: Vec<Vec<&crate::json::EdgeJson>> = vec![Vec::new(); n];
    for e in &inst.edges {
        if e.from >= n || e.to >= n {
            return Err("edge out of range".to_owned());
        }
        outgoing[e.from].push(e);
    }
    for vertex in &inst.vertices {
        let edges = &outgoing[vertex.id];
        if edges.is_empty() {
            return Err(format!("vertex {} has no outgoing edge", vertex.id));
        }
        if vertex.owner == "random" {
            let mut total = Rat::zero();
            for e in edges {
                let p = e.prob.clone().unwrap_or_else(Rat::one);
                if !p.is_positive() {
                    return Err(format!(
                        "random vertex {} has a non-positive probability",
                        vertex.id
                    ));
                }
                total = total + p;
            }
            if total != Rat::one() {
                return Err(format!(
                    "probabilities at random vertex {} sum to {total}, not 1",
                    vertex.id
                ));
            }
        }
    }
    if matches!(
        inst.objective.as_str(),
        "reachability" | "stochastic_reach" | "safety"
    ) {
        let target = inst.target.as_ref().ok_or("objective needs a target set")?;
        if target.iter().any(|&t| t >= n) {
            return Err("target vertex out of range".to_owned());
        }
    }
    Ok(())
}

/// Builds the arena, applying the absorbing-target encoding for reachability.
fn plain(inst: &GameInstance) -> Result<Plain, String> {
    validate(inst)?;
    let n = inst.vertices.len();
    let mut owner = vec![String::new(); n];
    let mut priority = vec![0; n];
    for vertex in &inst.vertices {
        owner[vertex.id].clone_from(&vertex.owner);
        priority[vertex.id] = vertex.priority.unwrap_or(0);
    }
    let mut edges: Vec<Vec<(usize, Rat, Rat)>> = vec![Vec::new(); n];
    for e in &inst.edges {
        let weight = e.weight.clone().unwrap_or_else(Rat::zero);
        edges[e.from].push((e.to, weight, e.prob.clone().unwrap_or_else(Rat::one)));
    }
    let objective = inst.objective.as_str();
    if matches!(objective, "reachability" | "stochastic_reach" | "safety") {
        let safety = objective == "safety";
        let target = inst.target.clone().unwrap_or_default();
        for u in 0..n {
            if target.contains(&u) ^ safety {
                edges[u] = vec![(u, if safety { Rat::zero() } else { Rat::one() }, Rat::one())];
                "max".clone_into(&mut owner[u]);
            } else {
                let w = if safety { Rat::one() } else { Rat::zero() };
                edges[u] = edges[u]
                    .iter()
                    .map(|(to, _, p)| (*to, w.clone(), p.clone()))
                    .collect();
            }
        }
    }
    Ok(Plain {
        owner,
        priority,
        edges,
    })
}

/// Moves at `u` as `(outcomes, expected reward)`; `fixed` keeps only the chosen
/// edge at the vertices of the named owner.
fn moves(
    arena: &Plain,
    u: usize,
    fixed: Option<(&str, &[Option<usize>])>,
) -> Vec<(Vec<(usize, Rat)>, Rat)> {
    let edges = &arena.edges[u];
    if arena.owner[u] == "random" {
        let mut reward = Rat::zero();
        for (_, w, p) in edges {
            reward = reward + p * w;
        }
        return vec![(
            edges.iter().map(|(to, _, p)| (*to, p.clone())).collect(),
            reward,
        )];
    }
    let keep = |to: usize| match fixed {
        Some((who, strategy)) if arena.owner[u] == who => strategy[u] == Some(to),
        _ => true,
    };
    edges
        .iter()
        .filter(|(to, _, _)| keep(*to))
        .map(|(to, w, _)| (vec![(*to, Rat::one())], w.clone()))
        .collect()
}

/// `Σ p h_j`.
fn expectation(outcomes: &[(usize, Rat)], h: &[Rat]) -> Rat {
    let mut acc = Rat::zero();
    for (j, p) in outcomes {
        acc = acc + p * &h[*j];
    }
    acc
}

/// Reads the strategies, filling single-edge vertices, and validates them.
fn strategies(
    arena: &Plain,
    out: &GameResult,
) -> Result<(Vec<Option<usize>>, Vec<Option<usize>>), String> {
    let n = arena.owner.len();
    let mut sigma = vec![None; n];
    let mut tau = vec![None; n];
    for u in 0..n {
        let (map, target): (&BTreeMap<String, usize>, &mut Vec<Option<usize>>) =
            match arena.owner[u].as_str() {
                "max" => (&out.strategy_max, &mut sigma),
                "min" => (&out.strategy_min, &mut tau),
                _ => continue,
            };
        let chosen = map.get(&u.to_string()).copied();
        let edges = &arena.edges[u];
        if edges.len() == 1 {
            target[u] = Some(edges[0].0);
        } else if chosen.is_some_and(|s| edges.iter().any(|(to, _, _)| *to == s)) {
            target[u] = chosen;
        } else {
            return Err(format!("bad strategy at {u}"));
        }
    }
    Ok((sigma, tau))
}

/// Checks a game outcome; returns every violated condition.
///
/// # Errors
/// The list of violations (empty lists are never returned as errors).
pub fn check_game(inst: &GameInstance, out: &GameResult) -> Result<(), Vec<String>> {
    let arena = plain(inst).map_err(|e| vec![e])?;
    let Some(kind) = expected_kind(&inst.objective) else {
        return Err(vec![format!("unknown objective {}", inst.objective)]);
    };
    if out.certificate.kind != kind {
        return Err(vec![format!(
            "certificate kind {} does not fit objective {} (needs {kind})",
            out.certificate.kind, inst.objective
        )]);
    }
    let n = arena.owner.len();
    let values: Vec<Rat> = (0..n)
        .map(|u| {
            out.values
                .get(&u.to_string())
                .cloned()
                .ok_or_else(|| vec![format!("no value at {u}")])
        })
        .collect::<Result<_, _>>()?;
    let (sigma, tau) = strategies(&arena, out).map_err(|e| vec![e])?;
    let errors = match kind {
        "bellman" => bellman(inst, &arena, &values, (&sigma, &tau)),
        "gain_bias" => gain_bias(&arena, &values, (&sigma, &tau), out),
        _ => parity_regions(&arena, &values, (&sigma, &tau)),
    };
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// The `bellman` certificate.
fn bellman(
    inst: &GameInstance,
    arena: &Plain,
    values: &[Rat],
    (sigma, tau): (&[Option<usize>], &[Option<usize>]),
) -> Vec<String> {
    let Some(lambda) = &inst.lambda else {
        return vec!["bellman certificate needs lambda".to_owned()];
    };
    if !lambda.is_positive() || *lambda >= Rat::one() {
        return vec![format!("lambda {lambda} is not in (0, 1)")];
    }
    let mut errors = Vec::new();
    for u in 0..arena.owner.len() {
        let scores: Vec<(usize, Rat)> = arena.edges[u]
            .iter()
            .map(|(to, w, _)| (*to, w + &(lambda * &values[*to])))
            .collect();
        let ok = match arena.owner[u].as_str() {
            "random" => {
                let mut expected = Rat::zero();
                for ((_, _, p), (_, q)) in arena.edges[u].iter().zip(&scores) {
                    expected = expected + p * q;
                }
                values[u] == expected
            }
            owner => {
                let take_max = owner == "max";
                let chosen = if take_max { sigma[u] } else { tau[u] };
                let ext = scores
                    .iter()
                    .map(|(_, q)| q.clone())
                    .reduce(|a, b| if (b > a) == take_max { b } else { a });
                let attained = scores
                    .iter()
                    .any(|(to, q)| Some(*to) == chosen && *q == values[u]);
                ext.as_ref() == Some(&values[u]) && attained
            }
        };
        if !ok {
            errors.push(format!("Bellman equation fails at {u}"));
        }
    }
    errors
}

/// The `gain_bias` certificate.
fn gain_bias(
    arena: &Plain,
    values: &[Rat],
    (sigma, tau): (&[Option<usize>], &[Option<usize>]),
    out: &GameResult,
) -> Vec<String> {
    let n = arena.owner.len();
    let (Some(lower), Some(upper)) = (&out.certificate.h_lower, &out.certificate.h_upper) else {
        return vec!["gain_bias needs h_lower and h_upper".to_owned()];
    };
    if lower.len() != n || upper.len() != n {
        return vec!["bias vectors have the wrong length".to_owned()];
    }
    let mut errors = Vec::new();
    for (name, h, fixed, is_lower) in [
        ("lower", lower, ("max", sigma), true),
        ("upper", upper, ("min", tau), false),
    ] {
        for u in 0..n {
            for (outcomes, reward) in moves(arena, u, Some(fixed)) {
                let gain_gap = expectation(&outcomes, values) - &values[u];
                let bias_gap = reward + expectation(&outcomes, h) - &values[u] - &h[u];
                let sign_ok = |gap: &Rat| {
                    if is_lower {
                        !gap.is_negative()
                    } else {
                        !gap.is_positive()
                    }
                };
                if !sign_ok(&gain_gap) {
                    errors.push(format!("{name}: gain inequality at {u}"));
                }
                if !sign_ok(&bias_gap) {
                    errors.push(format!("{name}: bias inequality at {u}"));
                }
            }
        }
    }
    errors
}

/// The `parity_regions` certificate.
fn parity_regions(
    arena: &Plain,
    values: &[Rat],
    (sigma, tau): (&[Option<usize>], &[Option<usize>]),
) -> Vec<String> {
    if arena.owner.iter().any(|o| o == "random") {
        return vec!["parity_regions needs a deterministic arena".to_owned()];
    }
    if values.iter().any(|v| *v != Rat::zero() && *v != Rat::one()) {
        return vec!["parity values must be 0/1".to_owned()];
    }
    let mut errors = Vec::new();
    for (win, fixed, bad) in [
        (Rat::one(), ("max", sigma), 1),
        (Rat::zero(), ("min", tau), 0),
    ] {
        let succ: Vec<Vec<usize>> = (0..arena.owner.len())
            .map(|u| {
                moves(arena, u, Some(fixed))
                    .iter()
                    .map(|(o, _)| o[0].0)
                    .collect()
            })
            .collect();
        for start in (0..arena.owner.len()).filter(|&s| values[s] == win) {
            errors.extend(region_errors(arena, values, &succ, (start, &win, bad)));
        }
    }
    errors
}

/// Closure and bad-cycle checks for the region reachable from `start`.
fn region_errors(
    arena: &Plain,
    values: &[Rat],
    succ: &[Vec<usize>],
    (start, win, bad): (usize, &Rat, u64),
) -> Vec<String> {
    let reach = reachable(succ, start, |_| true);
    let mut errors = Vec::new();
    if reach.iter().any(|&y| values[y] != *win) {
        errors.push(format!("region {win} not closed from {start}"));
    }
    for &u in &reach {
        if arena.priority[u] % 2 != bad {
            continue;
        }
        let allowed = |y: usize| reach.contains(&y) && arena.priority[y] <= arena.priority[u];
        let from_successors: Vec<usize> = succ[u].iter().copied().filter(|&y| allowed(y)).collect();
        let cycle = from_successors
            .iter()
            .any(|&y| y == u || reachable(succ, y, allowed).contains(&u));
        if cycle {
            errors.push(format!("losing cycle through {u} in region {win}"));
        }
    }
    errors
}

/// Vertices reachable from `start` (inclusive) through vertices passing `allowed`.
fn reachable(succ: &[Vec<usize>], start: usize, allowed: impl Fn(usize) -> bool) -> Vec<usize> {
    let mut seen = vec![start];
    let mut stack = vec![start];
    while let Some(u) = stack.pop() {
        for &y in &succ[u] {
            if allowed(y) && !seen.contains(&y) {
                seen.push(y);
                stack.push(y);
            }
        }
    }
    seen
}
