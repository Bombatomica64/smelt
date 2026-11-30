//! Linear programs in the shared canonical form and their solvers.
//!
//! The canonical form (`CONVENTIONS.md`): maximize `c^T x` subject to `A x <= b`,
//! `x` free. Every solver returns one of three certified outcomes:
//!
//! * [`LpOutcome::Optimal`]: `A x <= b`, `y >= 0`, `A^T y = c`, `b^T y = c^T x = value`;
//! * [`LpOutcome::Infeasible`]: a Farkas vector `y >= 0`, `A^T y = 0`, `b^T y < 0`;
//! * [`LpOutcome::Unbounded`]: a feasible `x` and a ray `d` with `A d <= 0`, `c^T d > 0`.
//!
//! Two backends implement [`LpBackend`]:
//!
//! * [`ReferenceSimplex`]: exact rational two-phase simplex with Bland's rule. A
//!   reference/differential backend; it is *not* strongly polynomial.
//! * `paper::PaperBackend` (a separate layer above this one and `prices`):
//!   the reduction of Theorem 1 of the paper (homogenized slack
//!   space, side decisions, circuit recovery by coordinate restriction, mixed strict
//!   systems for unboundedness and strictly complementary optima). Which side oracle
//!   it runs on is explicit; see the `paper` module for what is faithful and what is not.
//!
//! Every outcome can be checked independently by [`crate::certificates::lp`].

pub mod simplex;

use std::fmt;

use crate::arith::Rat;
use crate::linalg::Matrix;

pub use simplex::ReferenceSimplex;

/// `maximize c^T x subject to A x <= b`, `x` free.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LpProblem {
    /// Constraint matrix, `m x n`.
    a: Matrix,
    /// Right-hand side, length `m`.
    b: Vec<Rat>,
    /// Objective, length `n`.
    c: Vec<Rat>,
}

impl LpProblem {
    /// Builds a problem, checking that the dimensions agree.
    ///
    /// # Errors
    /// [`LpError::Malformed`] when `b` or `c` do not match the shape of `a`.
    pub fn new(a: Matrix, b: Vec<Rat>, c: Vec<Rat>) -> Result<Self, LpError> {
        if b.len() != a.nrows() || c.len() != a.ncols() {
            return Err(LpError::Malformed(format!(
                "A is {}x{}, b has {} entries, c has {}",
                a.nrows(),
                a.ncols(),
                b.len(),
                c.len()
            )));
        }
        Ok(Self { a, b, c })
    }

    /// Builds a problem from row vectors.
    ///
    /// # Errors
    /// [`LpError::Malformed`] when the rows are ragged or the lengths disagree.
    pub fn from_rows(rows: Vec<Vec<Rat>>, b: Vec<Rat>, c: Vec<Rat>) -> Result<Self, LpError> {
        let a = Matrix::from_rows(rows, c.len())
            .ok_or_else(|| LpError::Malformed("ragged constraint rows".to_owned()))?;
        Self::new(a, b, c)
    }

    /// The constraint matrix.
    #[must_use]
    pub const fn a(&self) -> &Matrix {
        &self.a
    }

    /// The right-hand side.
    #[must_use]
    pub fn b(&self) -> &[Rat] {
        &self.b
    }

    /// The objective.
    #[must_use]
    pub fn c(&self) -> &[Rat] {
        &self.c
    }

    /// Number of constraints `m`.
    #[must_use]
    pub const fn num_constraints(&self) -> usize {
        self.a.nrows()
    }

    /// Number of variables `n`.
    #[must_use]
    pub const fn num_variables(&self) -> usize {
        self.a.ncols()
    }
}

/// A certified LP outcome (the trichotomy is closed: no other case exists).
#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "LP duality makes these three outcomes exhaustive"
)]
pub enum LpOutcome {
    /// An optimal primal-dual pair.
    Optimal {
        /// Optimal primal point.
        x: Vec<Rat>,
        /// Optimal dual multipliers, one per constraint.
        y: Vec<Rat>,
        /// The optimal value `c^T x = b^T y`.
        value: Rat,
    },
    /// No feasible point; `y` is a Farkas certificate.
    Infeasible {
        /// Farkas multipliers: `y >= 0`, `A^T y = 0`, `b^T y < 0`.
        y: Vec<Rat>,
    },
    /// Feasible with an improving ray.
    Unbounded {
        /// A feasible point.
        x: Vec<Rat>,
        /// An improving recession direction.
        d: Vec<Rat>,
    },
}

/// Why a backend did not return a certified outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LpError {
    /// The input is outside what this backend implements (with the reason).
    Unsupported(String),
    /// The input is not a well-formed problem.
    Malformed(String),
    /// An internal invariant failed; this is a bug, never a property of the input.
    Internal(String),
}

impl fmt::Display for LpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported(reason) => write!(f, "unsupported: {reason}"),
            Self::Malformed(reason) => write!(f, "malformed: {reason}"),
            Self::Internal(reason) => write!(f, "internal error: {reason}"),
        }
    }
}

impl std::error::Error for LpError {}

/// A solver for [`LpProblem`].
pub trait LpBackend {
    /// A stable name for reports and benchmarks.
    fn name(&self) -> &'static str;

    /// Solves the problem, returning a certified outcome.
    ///
    /// # Errors
    /// [`LpError::Unsupported`] when the backend cannot handle this instance (with
    /// the reason), [`LpError::Internal`] on a violated invariant.
    fn solve(&self, problem: &LpProblem) -> Result<LpOutcome, LpError>;

    /// Whether every [`LpOutcome::Optimal`] this backend returns is strictly
    /// complementary (`b - A x + y > 0`), as Theorem 1 promises.
    fn strictly_complementary(&self) -> bool {
        false
    }
}

/// Feasibility of `A x <= b` with a certificate either way.
#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "Farkas' lemma makes the two outcomes exhaustive"
)]
pub enum Feasibility {
    /// A point with `A x <= b`.
    Feasible(Vec<Rat>),
    /// Farkas multipliers `y >= 0`, `A^T y = 0`, `b^T y < 0`.
    Infeasible(Vec<Rat>),
}
