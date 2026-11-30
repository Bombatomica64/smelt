//! Turn-based games on finite arenas with exact rational data (Theorem 9 of the paper).
//!
//! An arena has vertices owned by `Max`, `Min` or `Random`; every vertex has at least
//! one outgoing edge, each edge a rational weight, and the edges of a random vertex
//! rational probabilities summing to one. Strategies are positional: one chosen
//! out-edge per owned vertex.
//!
//! Objectives (`CONVENTIONS.md`):
//!
//! * **mean payoff**: Max maximizes the liminf average edge weight;
//! * **discounted** with `λ ∈ (0, 1)`: payoff `Σ_k λ^k w_{e_k}` (first edge undiscounted);
//! * **parity** (deterministic arenas): Max wins when the largest priority seen
//!   infinitely often is even; value `1` (Max wins) or `0`;
//! * **reachability / stochastic reach**: Max's optimal probability of reaching the
//!   target set; **safety**: of never leaving the given safe set.
//!
//! # Route
//!
//! * [`solve::solve_discounted`]: strategy iteration (reference), certified by the
//!   fixed-point inequalities of both one-player operators.
//! * [`solve::solve_mean_payoff`]: the paper's route through discounting and
//!   Blackwell optimality (§9.1) combined with LP policy evaluation (§9.2): strategy
//!   iteration on discounted games with `λ = 1 - 2^{-k}`, `k = 1, 2, ...`, until the
//!   two LP-evaluated one-player guarantees coincide. Every positional pair is
//!   checked exactly, so the result is certified; only the stopping index depends on
//!   a Blackwell threshold that is not computed in advance. The clipped two-player
//!   update of §9.3 needs Theorem 8's fixed-point machinery and is not implemented.
//! * parity, reachability and safety reduce to mean payoff (Jurdziński's weights
//!   `(-n)^p` for deterministic parity; absorbing targets for reachability, the
//!   reduction the paper uses for simple stochastic games).
//! * reference backends: [`solve::brute_force`] enumerates positional strategy
//!   pairs on small arenas, [`solve::zielonka`] solves parity games directly.

pub mod chain;
pub mod onep;
pub mod solve;

use std::fmt;

use crate::arith::Rat;
use crate::lp::LpError;

/// Who chooses at a vertex.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[expect(
    clippy::exhaustive_enums,
    reason = "turn-based stochastic games have exactly these owners"
)]
pub enum Owner {
    /// The maximizer.
    Max,
    /// The minimizer.
    Min,
    /// Nature, drawing an edge by its probability.
    Random,
}

/// An outgoing edge.
#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_structs,
    reason = "an edge is exactly target, weight and probability"
)]
pub struct Edge {
    /// Target vertex.
    pub to: usize,
    /// Weight (reward to Max).
    pub weight: Rat,
    /// Probability (random vertices only; `1` elsewhere).
    pub prob: Rat,
}

/// A validated arena.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arena {
    /// Owner of each vertex.
    owners: Vec<Owner>,
    /// Priority of each vertex (parity objectives only).
    priorities: Vec<Option<u64>>,
    /// Outgoing edges of each vertex.
    edges: Vec<Vec<Edge>>,
}

/// Why a game input or solve failed.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum GameError {
    /// Outside the supported model (with the reason).
    Unsupported(String),
    /// Not a well-formed arena or objective.
    Malformed(String),
    /// An LP subroutine failed.
    Lp(LpError),
    /// A violated internal invariant (a bug).
    Internal(String),
}

impl fmt::Display for GameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported(reason) => write!(f, "unsupported: {reason}"),
            Self::Malformed(reason) => write!(f, "malformed: {reason}"),
            Self::Lp(err) => write!(f, "LP subroutine: {err}"),
            Self::Internal(reason) => write!(f, "internal error: {reason}"),
        }
    }
}

impl std::error::Error for GameError {}

impl From<LpError> for GameError {
    fn from(err: LpError) -> Self {
        Self::Lp(err)
    }
}

/// One raw edge `(from, to, weight, prob)` for [`Arena::new`].
pub type RawEdge = (usize, usize, Rat, Option<Rat>);

impl Arena {
    /// Validates and builds an arena.
    ///
    /// Parallel edges of a Max (Min) vertex to the same target are merged, keeping
    /// the largest (smallest) weight: they are the same move with a dominated
    /// payoff. Random vertices keep parallel edges as separate outcomes.
    ///
    /// # Errors
    /// [`GameError::Malformed`] for out-of-range endpoints, a vertex without
    /// outgoing edges, a probability on a non-random edge, or random probabilities
    /// that are not positive or do not sum to one.
    pub fn new(
        owners: Vec<Owner>,
        priorities: Vec<Option<u64>>,
        raw: Vec<RawEdge>,
    ) -> Result<Self, GameError> {
        let n = owners.len();
        if priorities.len() != n {
            return Err(GameError::Malformed(
                "one priority entry per vertex".to_owned(),
            ));
        }
        let mut edges: Vec<Vec<Edge>> = vec![Vec::new(); n];
        for (from, to, weight, prob) in raw {
            if from >= n || to >= n {
                return Err(GameError::Malformed(format!(
                    "edge {from} -> {to} leaves the arena"
                )));
            }
            let edge = build_edge(owners[from], to, weight, prob)?;
            insert_edge(&mut edges[from], owners[from], edge);
        }
        for (v, out) in edges.iter().enumerate() {
            validate_vertex(v, owners[v], out)?;
        }
        Ok(Self {
            owners,
            priorities,
            edges,
        })
    }

    /// Number of vertices.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.owners.len()
    }

    /// Whether the arena has no vertices.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.owners.is_empty()
    }

    /// Owner of `v`.
    #[must_use]
    pub fn owner(&self, v: usize) -> Owner {
        self.owners[v]
    }

    /// Priority of `v`, if given.
    #[must_use]
    pub fn priority(&self, v: usize) -> Option<u64> {
        self.priorities[v]
    }

    /// Outgoing edges of `v`.
    #[must_use]
    pub fn edges(&self, v: usize) -> &[Edge] {
        &self.edges[v]
    }

    /// Whether no vertex is random.
    #[must_use]
    pub fn is_deterministic(&self) -> bool {
        !self.owners.contains(&Owner::Random)
    }

    /// The same arena with every edge weight replaced by `weight(from, edge)`.
    #[must_use]
    pub fn reweighted(&self, weight: impl Fn(usize, &Edge) -> Rat) -> Self {
        let edges = self
            .edges
            .iter()
            .enumerate()
            .map(|(v, out)| {
                out.iter()
                    .map(|e| Edge {
                        weight: weight(v, e),
                        ..e.clone()
                    })
                    .collect()
            })
            .collect();
        Self {
            owners: self.owners.clone(),
            priorities: self.priorities.clone(),
            edges,
        }
    }

    /// The same arena with the out-edges of each vertex in `absorbing` replaced by a
    /// single self-loop of the given weight.
    #[must_use]
    pub fn with_absorbing(&self, absorbing: &[bool], loop_weight: &Rat) -> Self {
        let mut out = self.clone();
        for (v, edges) in out.edges.iter_mut().enumerate() {
            if absorbing[v] {
                *edges = vec![Edge {
                    to: v,
                    weight: loop_weight.clone(),
                    prob: Rat::one(),
                }];
            }
        }
        out
    }
}

/// Builds one edge, checking the probability field against the owner.
fn build_edge(owner: Owner, to: usize, weight: Rat, prob: Option<Rat>) -> Result<Edge, GameError> {
    match (owner, prob) {
        (Owner::Random, Some(p)) if p.is_positive() => Ok(Edge {
            to,
            weight,
            prob: p,
        }),
        (Owner::Random, _) => Err(GameError::Malformed(
            "random edges need a positive probability".to_owned(),
        )),
        (Owner::Max | Owner::Min, None) => Ok(Edge {
            to,
            weight,
            prob: Rat::one(),
        }),
        (Owner::Max | Owner::Min, Some(_)) => Err(GameError::Malformed(
            "only random vertices carry probabilities".to_owned(),
        )),
    }
}

/// Adds an edge, merging dominated parallel moves of a player vertex.
fn insert_edge(out: &mut Vec<Edge>, owner: Owner, edge: Edge) {
    if owner != Owner::Random
        && let Some(existing) = out.iter_mut().find(|e| e.to == edge.to)
    {
        let better = match owner {
            Owner::Max => edge.weight > existing.weight,
            Owner::Min | Owner::Random => edge.weight < existing.weight,
        };
        if better {
            *existing = edge;
        }
        return;
    }
    out.push(edge);
}

/// Checks that a vertex has moves and, if random, a probability distribution.
fn validate_vertex(v: usize, owner: Owner, out: &[Edge]) -> Result<(), GameError> {
    if out.is_empty() {
        return Err(GameError::Malformed(format!(
            "vertex {v} has no outgoing edge"
        )));
    }
    if owner == Owner::Random {
        let total = out.iter().fold(Rat::zero(), |acc, e| acc + &e.prob);
        if total != Rat::one() {
            return Err(GameError::Malformed(format!(
                "probabilities at vertex {v} sum to {total}"
            )));
        }
    }
    Ok(())
}

/// A positional strategy: the chosen out-edge index at each vertex of its owner
/// (`None` at the other vertices).
pub type Strategy = Vec<Option<usize>>;

/// A game objective.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Objective {
    /// Liminf average weight.
    MeanPayoff,
    /// Discounted sum with factor `λ ∈ (0, 1)`.
    Discounted(Rat),
    /// Max wins iff the largest priority seen infinitely often is even.
    Parity,
    /// Max reaches the target set (deterministic arena).
    Reachability(Vec<usize>),
    /// Max stays inside this safe set forever.
    Safety(Vec<usize>),
    /// Max maximizes the probability of reaching the target set.
    StochasticReach(Vec<usize>),
}

/// The certificate attached to a solution.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum GameCertificate {
    /// Discounted: the values are a fixed point of both one-player operators.
    Discounted,
    /// Mean payoff: bias vectors for the two one-player inequality systems.
    MeanPayoff {
        /// `h` with `v_i + h_i <= w + h_j` (and `v_i <= v_j`) for every Min move and
        /// Max's chosen move: Max's strategy guarantees at least `v`.
        lower_bias: Vec<Rat>,
        /// `h` with `v_i + h_i >= w + h_j` (and `v_i >= v_j`) for every Max move and
        /// Min's chosen move: Min's strategy guarantees at most `v`.
        upper_bias: Vec<Rat>,
    },
    /// The objective was reduced to mean payoff on a derived arena; the inner
    /// certificate and values refer to that arena.
    Reduced {
        /// Mean-payoff values on the derived arena.
        values: Vec<Rat>,
        /// Its certificate.
        inner: Box<Self>,
    },
}

/// Values, optimal positional strategies and a certificate.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct GameSolution {
    /// Value of each vertex.
    pub values: Vec<Rat>,
    /// Max's strategy (edge index per Max vertex).
    pub strategy_max: Strategy,
    /// Min's strategy (edge index per Min vertex).
    pub strategy_min: Strategy,
    /// Certificate.
    pub certificate: GameCertificate,
}
