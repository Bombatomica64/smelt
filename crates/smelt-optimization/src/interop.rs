//! Glue between the shared JSON fixtures ([`crate::json`]) and the solvers.

use std::collections::BTreeMap;

use crate::arith::Rat;
use crate::games::solve::{
    parity_to_mean_payoff, reachability_to_mean_payoff, solve_discounted, solve_mean_payoff,
};
use crate::games::{Arena, GameCertificate, GameError, GameSolution, Owner, RawEdge, Strategy};
use crate::json::{
    GameCertificateJson, GameInstance, GameResult, LpInstance, LpResult, TropEntry,
    TropicalInstance, TropicalResult,
};
use crate::lp::{LpBackend, LpError, LpOutcome, LpProblem};
use crate::tropical::{TropicalSystem, solve as solve_tropical};

/// The problem of an LP fixture.
///
/// # Errors
/// [`LpError::Malformed`] when the declared sizes disagree with the data.
pub fn lp_problem(inst: &LpInstance) -> Result<LpProblem, LpError> {
    if inst.a.len() != inst.m || inst.c.len() != inst.n {
        return Err(LpError::Malformed(
            "declared m, n do not match A, c".to_owned(),
        ));
    }
    LpProblem::from_rows(inst.a.clone(), inst.b.clone(), inst.c.clone())
}

/// The JSON form of an outcome; `strictly_complementary` is claimed only when the
/// backend promises it.
#[must_use]
pub fn lp_result(outcome: LpOutcome, strictly_complementary: bool) -> LpResult {
    match outcome {
        LpOutcome::Optimal { x, y, value } => LpResult::Optimal {
            x,
            y,
            value,
            strictly_complementary,
        },
        LpOutcome::Infeasible { y } => LpResult::Infeasible { y },
        LpOutcome::Unbounded { x, d } => LpResult::Unbounded { x, d },
    }
}

/// Solves an LP fixture.
///
/// # Errors
/// Errors of the backend or of the fixture shape.
pub fn solve_lp_instance(inst: &LpInstance, backend: &dyn LpBackend) -> Result<LpResult, LpError> {
    let problem = lp_problem(inst)?;
    let outcome = backend.solve(&problem)?;
    Ok(lp_result(outcome, backend.strictly_complementary()))
}

/// The validated arena of a game fixture.
///
/// # Errors
/// [`GameError::Malformed`] for unknown owners, duplicate or missing vertex ids and
/// invalid edges.
pub fn arena(inst: &GameInstance) -> Result<Arena, GameError> {
    let n = inst.vertices.len();
    let mut slots: Vec<Option<Owner>> = vec![None; n];
    let mut priorities = vec![None; n];
    for vertex in &inst.vertices {
        let owner = match vertex.owner.as_str() {
            "max" => Owner::Max,
            "min" => Owner::Min,
            "random" => Owner::Random,
            other => return Err(GameError::Malformed(format!("unknown owner {other}"))),
        };
        let slot = slots
            .get_mut(vertex.id)
            .ok_or_else(|| GameError::Malformed("vertex id out of range".to_owned()))?;
        if slot.replace(owner).is_some() {
            return Err(GameError::Malformed(format!(
                "duplicate vertex id {}",
                vertex.id
            )));
        }
        priorities[vertex.id] = vertex.priority;
    }
    let owners = slots
        .into_iter()
        .collect::<Option<Vec<Owner>>>()
        .ok_or_else(|| GameError::Malformed("missing vertex id".to_owned()))?;
    let raw: Vec<RawEdge> = inst
        .edges
        .iter()
        .map(|e| {
            (
                e.from,
                e.to,
                e.weight.clone().unwrap_or_else(Rat::zero),
                e.prob.clone(),
            )
        })
        .collect();
    Arena::new(owners, priorities, raw)
}

/// Successor ids chosen by a strategy at the vertices of `owner`.
fn successors(arena: &Arena, strategy: &Strategy, owner: Owner) -> BTreeMap<String, usize> {
    (0..arena.len())
        .filter(|&v| arena.owner(v) == owner)
        .filter_map(|v| strategy[v].map(|k| (v.to_string(), arena.edges(v)[k].to)))
        .collect()
}

/// The JSON result of a solution whose strategies index `arena`'s edges.
fn game_result(
    arena: &Arena,
    solution: GameSolution,
    certificate: GameCertificateJson,
) -> GameResult {
    let values = solution
        .values
        .into_iter()
        .enumerate()
        .map(|(v, value)| (v.to_string(), value))
        .collect();
    GameResult::new(
        values,
        successors(arena, &solution.strategy_max, Owner::Max),
        successors(arena, &solution.strategy_min, Owner::Min),
        certificate,
    )
}

/// The `gain_bias` record of a mean-payoff certificate.
fn gain_bias(certificate: &GameCertificate) -> Result<GameCertificateJson, GameError> {
    match certificate {
        GameCertificate::MeanPayoff {
            lower_bias,
            upper_bias,
        } => Ok(GameCertificateJson::new(
            "gain_bias".to_owned(),
            Some(lower_bias.clone()),
            Some(upper_bias.clone()),
        )),
        GameCertificate::Discounted | GameCertificate::Reduced { .. } => Err(GameError::Internal(
            "expected a mean-payoff certificate".to_owned(),
        )),
    }
}

/// Solves a game fixture and emits the shared certificate format.
///
/// # Errors
/// [`GameError::Malformed`] / [`GameError::Unsupported`] for inputs outside the
/// model, LP errors.
pub fn solve_game_instance(
    inst: &GameInstance,
    backend: &dyn LpBackend,
) -> Result<GameResult, GameError> {
    let base = arena(inst)?;
    let targets = || {
        inst.target
            .clone()
            .ok_or_else(|| GameError::Malformed("objective needs a target".to_owned()))
    };
    match inst.objective.as_str() {
        "discounted" => {
            let lambda = inst
                .lambda
                .clone()
                .ok_or_else(|| GameError::Malformed("discounted needs lambda".to_owned()))?;
            let solution = solve_discounted(&base, &lambda)?;
            Ok(game_result(
                &base,
                solution,
                GameCertificateJson::new("bellman".to_owned(), None, None),
            ))
        }
        "meanpayoff" => {
            let solution = solve_mean_payoff(&base, backend)?;
            let certificate = gain_bias(&solution.certificate)?;
            Ok(game_result(&base, solution, certificate))
        }
        "parity" => {
            let reduced = parity_to_mean_payoff(&base)?;
            let mut solution = solve_mean_payoff(&reduced, backend)?;
            solution.values = solution
                .values
                .iter()
                .map(|g| {
                    if g.is_positive() {
                        Rat::one()
                    } else {
                        Rat::zero()
                    }
                })
                .collect();
            Ok(game_result(
                &base,
                solution,
                GameCertificateJson::new("parity_regions".to_owned(), None, None),
            ))
        }
        "reachability" | "stochastic_reach" | "safety" => {
            let reduced =
                reachability_to_mean_payoff(&base, &targets()?, inst.objective == "safety")?;
            let solution = solve_mean_payoff(&reduced, backend)?;
            let certificate = gain_bias(&solution.certificate)?;
            Ok(game_result(&reduced, solution, certificate))
        }
        other => Err(GameError::Unsupported(format!("objective {other}"))),
    }
}

/// The system of a tropical fixture.
///
/// # Errors
/// [`GameError::Malformed`] when the declared sizes disagree with the data.
pub fn tropical_system(inst: &TropicalInstance) -> Result<TropicalSystem, GameError> {
    let to_trop = |rows: &[Vec<TropEntry>]| {
        rows.iter()
            .map(|r| r.iter().map(TropEntry::finite).collect())
            .collect()
    };
    let system = TropicalSystem::new(to_trop(&inst.a), to_trop(&inst.b))?;
    if system.m() != inst.m || system.n() != inst.n {
        return Err(GameError::Malformed(
            "declared m, n do not match A, B".to_owned(),
        ));
    }
    Ok(system)
}

/// Solves a tropical fixture: a maximum-support solution and, for each `-inf`
/// coordinate, Min's row choices on the coordinates reachable from it.
///
/// # Errors
/// Errors of the game solver.
pub fn solve_tropical_instance(
    inst: &TropicalInstance,
    backend: &dyn LpBackend,
) -> Result<TropicalResult, GameError> {
    let system = tropical_system(inst)?;
    let solution = solve_tropical(&system, backend)?;
    let n = system.n();
    let game = system.game()?;
    let row_of = |k: usize| {
        solution.strategy_min[k]
            .map(|e| game.edges(k)[e].to)
            .filter(|&r| r >= n)
            .map(|r| r - n)
    };
    let mut certificates = BTreeMap::new();
    for i in (0..n).filter(|&i| solution.x[i].is_none()) {
        let mut seen = vec![i];
        let mut stack = vec![i];
        let mut map = BTreeMap::new();
        while let Some(k) = stack.pop() {
            let Some(r) = row_of(k) else { continue };
            map.insert(k.to_string(), r);
            for j in (0..n).filter(|&j| system.b()[r][j].is_some()) {
                if !seen.contains(&j) {
                    seen.push(j);
                    stack.push(j);
                }
            }
        }
        certificates.insert(i.to_string(), map);
    }
    let x = solution.x.into_iter().map(TropEntry::from).collect();
    Ok(TropicalResult::new(x, certificates))
}
