//! The trust boundary: implication queries answered by an untrusted LP solver
//! and accepted only after the standalone certificate checker agrees.
//!
//! A query asks whether a conjunction `A x <= b` implies `c^T x <= d`. It is
//! posed as `maximize c^T x subject to A x <= b` (plus the per-variable
//! axioms). The solver's answer is never trusted:
//!
//! * `Optimal` with value `<= d`: the dual vector `y` must pass
//!   [`smelt_optimization::certificates::lp::check_implication`] (`y >= 0`,
//!   `A^T y = c`, `b^T y <= d`), which proves the implication by itself.
//! * `Infeasible`: the Farkas vector must pass `check_infeasible`; the point is
//!   then unreachable, and the implication holds vacuously. Callers decide
//!   whether a vacuous answer is acceptable (a site fact never uses one).
//! * anything else, or a rejected certificate: the implication is not used.
//!
//! The checker shares no code with either solver, so the trusted base of a fact
//! is the row translation, the kill rules and this check, not the solver.

use std::time::{Duration, Instant};

use smelt_optimization::arith::Rat;
use smelt_optimization::certificates::lp::{check_implication, check_infeasible};
use smelt_optimization::lp::{LpBackend, LpOutcome, LpProblem, ReferenceSimplex};
use smelt_optimization::paper::PaperBackend;

use super::rows::{Facts, Row, Var};

/// Which untrusted LP solver answers the queries.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LpSolver {
    /// Exact rational simplex with Bland's rule (fast; the default).
    #[default]
    Reference,
    /// The paper's Theorem 1 reductions over exact side decisions
    /// (10^3–10^4 times slower; for differential testing).
    Paper,
}

/// Counts and timings of the queries one run made.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueryStats {
    /// LPs handed to the solver.
    pub lps: usize,
    /// Most constraint rows in one LP.
    pub max_rows: usize,
    /// Most variables in one LP.
    pub max_columns: usize,
    /// Implications accepted after their certificate checked.
    pub certified: usize,
    /// Certificates the checker REFUSED: a solver bug, never a property of the
    /// input. Tests assert this stays zero.
    pub rejected: usize,
    /// Solver errors (unsupported or internal).
    pub solver_errors: usize,
    /// Time inside the solver.
    pub solve_time: Duration,
    /// Time inside the certificate checker.
    pub check_time: Duration,
}

/// One accepted implication, in the shared LP fixture form, for the
/// certificates sidecar: `A x <= b` implies `c^T x <= d` by `y`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Certificate {
    /// Constraint rows over the query's columns.
    pub a: Vec<Vec<String>>,
    /// Right-hand sides.
    pub b: Vec<String>,
    /// Objective.
    pub c: Vec<String>,
    /// Claimed bound on the objective.
    pub d: String,
    /// Multipliers (`y >= 0`, `A^T y = c`, `b^T y <= d`).
    pub y: Vec<String>,
}

/// Per-variable facts true by type, added to every query: a length is in
/// `[0, 2^32 - 1]`, a `usize` local is non-negative.
#[derive(Debug, Clone, Default)]
pub(super) struct Axioms {
    /// Rows to add for each variable that appears in a query.
    by_var: std::collections::HashMap<Var, Vec<Row>>,
}

impl Axioms {
    /// Records `row` as an axiom of `var`.
    pub(super) fn add(&mut self, var: Var, row: Row) {
        self.by_var.entry(var).or_default().push(row);
    }
}

/// The certified implication oracle.
pub(super) struct Oracle<'axioms> {
    /// The untrusted solver.
    solver: Box<dyn LpBackend>,
    /// Facts true by type.
    axioms: &'axioms Axioms,
    /// Accumulated counters.
    stats: QueryStats,
    /// Answers of [`Self::implies`] by (relevant rows, goal): the round-robin
    /// fixpoint asks the same merge implications again every round.
    memo: std::collections::HashMap<Query, bool>,
    /// Test hook: corrupt every solver answer before checking it.
    #[cfg(test)]
    corrupt: bool,
}

/// An implication query: the relevant rows and the goal row.
type Query = (Vec<Row>, Row);

/// How an accepted implication was proven.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Proof {
    /// A checked multiplier certificate (the point is reachable or unknown).
    Multipliers(Certificate),
    /// A checked Farkas certificate: no state reaches the point.
    Unreachable,
}

impl<'axioms> Oracle<'axioms> {
    /// An oracle answering with `solver`.
    pub(super) fn new(choice: LpSolver, axioms: &'axioms Axioms) -> Self {
        let solver: Box<dyn LpBackend> = match choice {
            LpSolver::Reference => Box::new(ReferenceSimplex::new()),
            LpSolver::Paper => Box::new(PaperBackend::direct()),
        };
        Self {
            solver,
            axioms,
            stats: QueryStats::default(),
            memo: std::collections::HashMap::new(),
            #[cfg(test)]
            corrupt: false,
        }
    }

    /// The counters of every query so far.
    pub(super) const fn stats(&self) -> &QueryStats {
        &self.stats
    }

    /// Test hook: corrupt (`true`) every later solver answer before checking it.
    #[cfg(test)]
    pub(super) const fn set_corrupt(&mut self, corrupt: bool) {
        self.corrupt = corrupt;
    }

    /// Whether `facts` implies `goal`, by a checked proof (a vacuous one
    /// included: a merge may drop an unreachable edge's constraint).
    ///
    /// A syntactically present (or stronger) row needs no LP: its certificate
    /// is a unit multiplier, as certain as any the checker accepts.
    pub(super) fn implies(&mut self, facts: &Facts, goal: &Row) -> bool {
        if facts.has_at_least(goal) {
            return true;
        }
        let key = (facts.component(goal).into_iter().cloned().collect(), goal.clone());
        if let Some(known) = self.memo.get(&key) {
            return *known;
        }
        let answer = self.solve_implication(facts, goal).is_some();
        self.memo.insert(key, answer);
        answer
    }

    /// Like [`Self::implies`], but always through an LP and its certificate,
    /// never accepting a vacuous (unreachable) answer: the form a site fact uses.
    pub(super) fn certified_fact(&mut self, facts: &Facts, goal: &Row) -> Option<Certificate> {
        match self.solve_implication(facts, goal)? {
            Proof::Multipliers(certificate) => Some(certificate),
            Proof::Unreachable => None,
        }
    }

    /// Builds and solves the query, then checks the answer.
    #[expect(
        clippy::many_single_char_names,
        reason = "A, b, c, d and y are the certificate's own names (A x <= b implies c^T x <= d by y)"
    )]
    fn solve_implication(&mut self, facts: &Facts, goal: &Row) -> Option<Proof> {
        let mut rows: Vec<Row> = facts.component(goal).into_iter().cloned().collect();
        let mut columns: Vec<Var> = rows
            .iter()
            .chain(std::iter::once(goal))
            .flat_map(|row| row.coeffs.keys().copied())
            .collect();
        columns.sort_unstable();
        columns.dedup();
        for var in &columns {
            if let Some(axioms) = self.axioms.by_var.get(var) {
                rows.extend(axioms.iter().cloned());
            }
        }
        let position = |var: &Var| columns.binary_search(var).ok();
        let dense = |row: &Row| -> Vec<Rat> {
            let mut out = vec![Rat::zero(); columns.len()];
            for (var, coeff) in &row.coeffs {
                if let Some(slot) = position(var).and_then(|at| out.get_mut(at)) {
                    *slot = Rat::int(*coeff);
                }
            }
            out
        };
        let a: Vec<Vec<Rat>> = rows.iter().map(dense).collect();
        let b: Vec<Rat> = rows.iter().map(|row| Rat::int(row.bound)).collect();
        let c: Vec<Rat> = dense(goal);
        let d = Rat::int(goal.bound);
        self.stats.lps = self.stats.lps.saturating_add(1);
        self.stats.max_rows = self.stats.max_rows.max(a.len());
        self.stats.max_columns = self.stats.max_columns.max(columns.len());
        let problem = LpProblem::from_rows(a.clone(), b.clone(), c.clone()).ok()?;
        let solve_started = Instant::now();
        let answer = self.solver.solve(&problem);
        self.stats.solve_time = self.stats.solve_time.saturating_add(solve_started.elapsed());
        let Ok(solved) = answer else {
            self.stats.solver_errors = self.stats.solver_errors.saturating_add(1);
            return None;
        };
        let outcome = self.maybe_corrupt(solved);
        let check_started = Instant::now();
        let verdict = match &outcome {
            LpOutcome::Optimal { y, value, .. } if *value <= d => Some(
                check_implication(&a, &b, &c, &d, y).map(|()| {
                    Proof::Multipliers(Certificate {
                        a: a.iter().map(|row| row.iter().map(ToString::to_string).collect()).collect(),
                        b: b.iter().map(ToString::to_string).collect(),
                        c: c.iter().map(ToString::to_string).collect(),
                        d: d.to_string(),
                        y: y.iter().map(ToString::to_string).collect(),
                    })
                }),
            ),
            LpOutcome::Infeasible { y } => {
                Some(check_infeasible(&a, &b, &c, y).map(|()| Proof::Unreachable))
            }
            LpOutcome::Optimal { .. } | LpOutcome::Unbounded { .. } => None,
        };
        self.stats.check_time = self.stats.check_time.saturating_add(check_started.elapsed());
        match verdict {
            Some(Ok(proof)) => {
                self.stats.certified = self.stats.certified.saturating_add(1);
                Some(proof)
            }
            Some(Err(_)) => {
                self.stats.rejected = self.stats.rejected.saturating_add(1);
                None
            }
            None => None,
        }
    }

    /// In tests with `corrupt` set, flips the sign of the first non-zero
    /// multiplier of every answer: a stand-in for a buggy solver.
    #[cfg(test)]
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "negating an exact rational cannot overflow"
    )]
    fn maybe_corrupt(&self, outcome: LpOutcome) -> LpOutcome {
        if !self.corrupt {
            return outcome;
        }
        let flip = |mut y: Vec<Rat>| {
            if let Some(entry) = y.iter_mut().find(|entry| !entry.is_zero()) {
                *entry = -entry.clone();
            }
            y
        };
        match outcome {
            LpOutcome::Optimal { x, y, value } => LpOutcome::Optimal { x, y: flip(y), value },
            LpOutcome::Infeasible { y } => LpOutcome::Infeasible { y: flip(y) },
            unbounded @ LpOutcome::Unbounded { .. } => unbounded,
        }
    }

    /// Outside tests the solver's answer passes through unchanged.
    #[cfg(not(test))]
    #[expect(clippy::unused_self, reason = "mirrors the test hook's signature")]
    const fn maybe_corrupt(&self, outcome: LpOutcome) -> LpOutcome {
        outcome
    }
}
