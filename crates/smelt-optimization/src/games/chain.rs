//! Exact evaluation of the Markov chain a pair of positional strategies induces.
//!
//! * Discounted values solve `(I - λ P) v = r`.
//! * Mean-payoff gains use the recurrent classes (closed strongly connected
//!   components of the support graph): each class's gain is its stationary
//!   distribution's average reward, and transient states solve
//!   `(I - P_TT) g_T = P_TR g_R`.

use crate::arith::{Rat, dot};
use crate::games::{Arena, GameError, Owner, Strategy};
use crate::linalg::{Matrix, solve};

/// A finite Markov chain with expected one-step rewards.
#[derive(Clone, Debug)]
pub struct Chain {
    /// Sparse transition rows `(target, probability)`.
    rows: Vec<Vec<(usize, Rat)>>,
    /// Expected reward of the step from each state.
    reward: Vec<Rat>,
}

impl Chain {
    /// The chain of `arena` under `max` and `min`.
    ///
    /// # Errors
    /// [`GameError::Malformed`] when a strategy misses a vertex of its player or
    /// names a missing edge.
    pub fn of(arena: &Arena, max: &Strategy, min: &Strategy) -> Result<Self, GameError> {
        let mut rows = Vec::with_capacity(arena.len());
        let mut reward = Vec::with_capacity(arena.len());
        for v in 0..arena.len() {
            let chosen = match arena.owner(v) {
                Owner::Max => Some(choice(arena, max, v)?),
                Owner::Min => Some(choice(arena, min, v)?),
                Owner::Random => None,
            };
            let edges = arena.edges(v);
            let row: Vec<(usize, Rat)> = chosen.map_or_else(
                || edges.iter().map(|e| (e.to, e.prob.clone())).collect(),
                |k| vec![(edges[k].to, Rat::one())],
            );
            let expected = chosen.map_or_else(
                || {
                    edges
                        .iter()
                        .fold(Rat::zero(), |acc, e| acc + &e.prob * &e.weight)
                },
                |k| edges[k].weight.clone(),
            );
            rows.push(row);
            reward.push(expected);
        }
        Ok(Self { rows, reward })
    }

    /// Number of states.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether the chain has no states.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Discounted values `v = r + λ P v`.
    ///
    /// # Errors
    /// [`GameError::Internal`] if the system is singular (impossible for `λ < 1`).
    pub fn discounted(&self, lambda: &Rat) -> Result<Vec<Rat>, GameError> {
        let n = self.len();
        let mut matrix = Matrix::identity(n).into_rows();
        for (i, row) in self.rows.iter().enumerate() {
            for (j, p) in row {
                matrix[i][*j] = &matrix[i][*j] - &(lambda * p);
            }
        }
        let system =
            Matrix::from_rows(matrix, n).ok_or_else(|| GameError::Internal("shape".to_owned()))?;
        solve(&system, &self.reward)
            .ok_or_else(|| GameError::Internal("singular discounted system".to_owned()))
    }

    /// Mean-payoff gain of every state.
    ///
    /// # Errors
    /// [`GameError::Internal`] if a linear system that the theory makes uniquely
    /// solvable turns out inconsistent.
    pub fn mean_payoff(&self) -> Result<Vec<Rat>, GameError> {
        let n = self.len();
        let classes = recurrent_classes(&self.rows);
        let mut gain: Vec<Option<Rat>> = vec![None; n];
        for class in &classes {
            let value = self.class_gain(class)?;
            for &s in class {
                gain[s] = Some(value.clone());
            }
        }
        let transient: Vec<usize> = (0..n).filter(|&s| gain[s].is_none()).collect();
        let solved = self.transient_gains(&transient, &gain)?;
        for (s, value) in transient.into_iter().zip(solved) {
            gain[s] = Some(value);
        }
        Ok(gain
            .into_iter()
            .map(|g| g.unwrap_or_else(Rat::zero))
            .collect())
    }

    /// Stationary average reward of a closed class.
    fn class_gain(&self, class: &[usize]) -> Result<Rat, GameError> {
        let size = class.len();
        let position = |s: usize| class.iter().position(|&c| c == s);
        // Unknowns π_c; equations Σ_c π_c P[c][d] - π_d = 0 for each d, Σ π = 1.
        let mut rows = vec![vec![Rat::zero(); size]; size + 1];
        for (ci, &c) in class.iter().enumerate() {
            rows[ci][ci] = Rat::int(-1);
            for (target, p) in &self.rows[c] {
                if let Some(di) = position(*target) {
                    rows[di][ci] = &rows[di][ci] + p;
                }
            }
            rows[size][ci] = Rat::one();
        }
        let mut rhs = vec![Rat::zero(); size];
        rhs.push(Rat::one());
        let system =
            Matrix::from_rows(rows, size).ok_or_else(|| GameError::Internal("shape".to_owned()))?;
        let pi = solve(&system, &rhs)
            .ok_or_else(|| GameError::Internal("no stationary distribution".to_owned()))?;
        let rewards: Vec<Rat> = class.iter().map(|&c| self.reward[c].clone()).collect();
        Ok(dot(&pi, &rewards))
    }

    /// Solves `(I - P_TT) g_T = P_TR g_R` for the transient states.
    fn transient_gains(
        &self,
        transient: &[usize],
        gain: &[Option<Rat>],
    ) -> Result<Vec<Rat>, GameError> {
        let size = transient.len();
        let position = |s: usize| transient.iter().position(|&t| t == s);
        let mut rows = Matrix::identity(size).into_rows();
        let mut rhs = vec![Rat::zero(); size];
        for (ti, &t) in transient.iter().enumerate() {
            for (target, p) in &self.rows[t] {
                match (position(*target), &gain[*target]) {
                    (Some(tj), _) => rows[ti][tj] = &rows[ti][tj] - p,
                    (None, Some(g)) => rhs[ti] = &rhs[ti] + &(p * g),
                    (None, None) => {
                        return Err(GameError::Internal("unclassified state".to_owned()));
                    }
                }
            }
        }
        let system =
            Matrix::from_rows(rows, size).ok_or_else(|| GameError::Internal("shape".to_owned()))?;
        solve(&system, &rhs)
            .ok_or_else(|| GameError::Internal("singular transient system".to_owned()))
    }
}

/// The edge a strategy picks at `v`, validated.
fn choice(arena: &Arena, strategy: &Strategy, v: usize) -> Result<usize, GameError> {
    match strategy.get(v).copied().flatten() {
        Some(k) if k < arena.edges(v).len() => Ok(k),
        _ => Err(GameError::Malformed(format!(
            "strategy has no valid move at vertex {v}"
        ))),
    }
}

/// Closed strongly connected components of the support graph.
fn recurrent_classes(rows: &[Vec<(usize, Rat)>]) -> Vec<Vec<usize>> {
    let n = rows.len();
    let reach = reachability(rows);
    let mut seen = vec![false; n];
    let mut classes = Vec::new();
    for s in 0..n {
        if seen[s] {
            continue;
        }
        let class: Vec<usize> = (0..n).filter(|&t| reach[s][t] && reach[t][s]).collect();
        for &t in &class {
            seen[t] = true;
        }
        let closed = class
            .iter()
            .all(|&t| (0..n).all(|u| !reach[t][u] || class.contains(&u)));
        if closed {
            classes.push(class);
        }
    }
    classes
}

/// Reflexive-transitive reachability by repeated graph search from each state.
fn reachability(rows: &[Vec<(usize, Rat)>]) -> Vec<Vec<bool>> {
    let n = rows.len();
    (0..n)
        .map(|s| {
            let mut visited = vec![false; n];
            let mut stack = vec![s];
            visited[s] = true;
            while let Some(u) = stack.pop() {
                for (t, _) in &rows[u] {
                    if !visited[*t] {
                        visited[*t] = true;
                        stack.push(*t);
                    }
                }
            }
            visited
        })
        .collect()
}
