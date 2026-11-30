//! `ReferenceSimplex`: exact rational two-phase revised simplex with Bland's rule.
//!
//! This is the reference/differential backend. It is exact and always terminates
//! (Bland's rule prevents cycling), but its pivot count can be exponential, so it
//! is **not** a strongly polynomial algorithm and nothing here claims otherwise.
//!
//! Standard form. Each free variable is split, `x = x+ - x-`, each row gets a slack,
//! and rows with `b_i < 0` are negated (`d_i = -1`) and get an artificial variable:
//!
//! ```text
//!   d_i (A_i x+ - A_i x- + s_i) + [d_i = -1] a_i = |b_i|,   all variables >= 0.
//! ```
//!
//! Phase 1 maximizes `-sum a`. A negative optimum yields the Farkas vector
//! `y_i = d_i pi_i` from the phase-1 duals `pi`: dual feasibility on the `x+`/`x-`
//! columns gives `A^T y = 0`, on the slack columns `y >= 0`, and `b^T y` equals
//! the negative phase-1 value. Phase 2 maximizes `c^T x` with artificial columns
//! barred from entering; its duals give `y` with `A^T y = c`, `y >= 0`,
//! `b^T y = c^T x`. An entering column with no positive entry gives the ray.

use crate::arith::{Rat, dot};
use crate::lp::{Feasibility, LpBackend, LpError, LpOutcome, LpProblem};

/// Exact two-phase simplex with Bland's anti-cycling rule (reference backend).
#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct ReferenceSimplex;

impl ReferenceSimplex {
    /// A new reference solver.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Decides feasibility of `A x <= b` (the objective is ignored).
    ///
    /// # Errors
    /// [`LpError::Internal`] on a violated invariant.
    pub fn feasibility(problem: &LpProblem) -> Result<Feasibility, LpError> {
        let mut tableau = Tableau::new(problem);
        match tableau.phase_one()? {
            PhaseOne::Infeasible(y) => Ok(Feasibility::Infeasible(y)),
            PhaseOne::Feasible => Ok(Feasibility::Feasible(tableau.primal_x())),
        }
    }
}

impl LpBackend for ReferenceSimplex {
    fn name(&self) -> &'static str {
        "reference-simplex"
    }

    fn solve(&self, problem: &LpProblem) -> Result<LpOutcome, LpError> {
        let mut tableau = Tableau::new(problem);
        if let PhaseOne::Infeasible(y) = tableau.phase_one()? {
            return Ok(LpOutcome::Infeasible { y });
        }
        tableau.phase_two()
    }
}

/// What variable a standard-form column stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Column {
    /// `x+_j`.
    Plus(usize),
    /// `x-_j`.
    Minus(usize),
    /// Slack of row `i`.
    Slack(usize),
    /// Artificial of row `i`.
    Artificial(usize),
}

/// Result of phase 1.
enum PhaseOne {
    /// A feasible basis was found.
    Feasible,
    /// Farkas certificate.
    Infeasible(Vec<Rat>),
}

/// How a pricing pass ended.
enum Pricing {
    /// No improving column: the duals.
    Optimal(Vec<Rat>),
    /// The column at this index enters.
    Enter(usize),
}

/// Outcome of a ratio test.
enum Ratio {
    /// Pivot on this row.
    Leave(usize),
    /// No row limits the step: the entering column is a ray.
    Unbounded,
}

/// Dense revised-simplex state with an explicit basis inverse.
struct Tableau<'p> {
    /// The problem being solved.
    problem: &'p LpProblem,
    /// Row signs `d_i` (+1 or -1) making the right-hand side nonnegative.
    signs: Vec<Rat>,
    /// All standard-form columns, in Bland order.
    columns: Vec<Column>,
    /// Basic column index per row.
    basis: Vec<usize>,
    /// Basis inverse, `m x m`.
    binv: Vec<Vec<Rat>>,
    /// Values of the basic variables.
    beta: Vec<Rat>,
}

impl<'p> Tableau<'p> {
    /// The initial slack/artificial basis.
    fn new(problem: &'p LpProblem) -> Self {
        let m = problem.num_constraints();
        let n = problem.num_variables();
        let signs: Vec<Rat> = problem
            .b()
            .iter()
            .map(|v| {
                if v.is_negative() {
                    Rat::int(-1)
                } else {
                    Rat::one()
                }
            })
            .collect();
        let mut columns: Vec<Column> = (0..n).map(Column::Plus).collect();
        columns.extend((0..n).map(Column::Minus));
        columns.extend((0..m).map(Column::Slack));
        let mut basis = Vec::with_capacity(m);
        for (i, sign) in signs.iter().enumerate() {
            if sign.is_negative() {
                basis.push(columns.len());
                columns.push(Column::Artificial(i));
            } else {
                basis.push(2 * n + i);
            }
        }
        let binv = (0..m).map(|i| unit(m, i)).collect();
        let beta = problem.b().iter().map(Rat::abs).collect();
        Self {
            problem,
            signs,
            columns,
            basis,
            binv,
            beta,
        }
    }

    /// Standard-form column `j` as a dense vector of length `m`.
    fn column(&self, j: usize) -> Vec<Rat> {
        let m = self.signs.len();
        match self.columns[j] {
            Column::Plus(k) => (0..m)
                .map(|i| &self.signs[i] * self.problem.a().get(i, k))
                .collect(),
            Column::Minus(k) => (0..m)
                .map(|i| -(&self.signs[i] * self.problem.a().get(i, k)))
                .collect(),
            Column::Slack(i) => {
                let mut out = vec![Rat::zero(); m];
                out[i] = self.signs[i].clone();
                out
            }
            Column::Artificial(i) => unit(m, i),
        }
    }

    /// Phase-2 objective coefficient of column `j`.
    fn cost_two(&self, j: usize) -> Rat {
        match self.columns[j] {
            Column::Plus(k) => self.problem.c()[k].clone(),
            Column::Minus(k) => -&self.problem.c()[k],
            Column::Slack(_) | Column::Artificial(_) => Rat::zero(),
        }
    }

    /// Phase-1 objective coefficient of column `j`.
    fn cost_one(&self, j: usize) -> Rat {
        if matches!(self.columns[j], Column::Artificial(_)) {
            Rat::int(-1)
        } else {
            Rat::zero()
        }
    }

    /// Simplex multipliers `pi = c_B^T B^{-1}`.
    fn duals(&self, cost: &impl Fn(&Self, usize) -> Rat) -> Vec<Rat> {
        let m = self.signs.len();
        let mut pi = vec![Rat::zero(); m];
        for (row, &col) in self.basis.iter().enumerate() {
            crate::linalg::add_scaled(&mut pi, &cost(self, col), &self.binv[row]);
        }
        pi
    }

    /// Bland pricing: the lowest-index admissible column with positive reduced cost.
    fn price(
        &self,
        cost: &impl Fn(&Self, usize) -> Rat,
        admissible: &impl Fn(Column) -> bool,
    ) -> Pricing {
        let pi = self.duals(cost);
        for j in 0..self.columns.len() {
            if self.basis.contains(&j) || !admissible(self.columns[j]) {
                continue;
            }
            if (cost(self, j) - dot(&pi, &self.column(j))).is_positive() {
                return Pricing::Enter(j);
            }
        }
        Pricing::Optimal(pi)
    }

    /// `B^{-1} a_j`.
    fn direction(&self, j: usize) -> Vec<Rat> {
        let col = self.column(j);
        self.binv.iter().map(|row| dot(row, &col)).collect()
    }

    /// Bland ratio test: minimum ratio, ties broken by the lowest basic column index.
    fn ratio_test(&self, alpha: &[Rat]) -> Ratio {
        let mut best: Option<(usize, Rat)> = None;
        for (row, a) in alpha.iter().enumerate() {
            if !a.is_positive() {
                continue;
            }
            let ratio = &self.beta[row] / a;
            let better = best.as_ref().is_none_or(|(r, b)| {
                ratio < *b || (ratio == *b && self.basis[row] < self.basis[*r])
            });
            if better {
                best = Some((row, ratio));
            }
        }
        best.map_or(Ratio::Unbounded, |(row, _)| Ratio::Leave(row))
    }

    /// Pivots column `j` into the basis at `row`.
    fn pivot(&mut self, row: usize, j: usize, alpha: &[Rat]) {
        let inv = Rat::one() / &alpha[row];
        let pivot_row: Vec<Rat> = self.binv[row].iter().map(|v| v * &inv).collect();
        let pivot_beta = &self.beta[row] * &inv;
        for (i, a) in alpha.iter().enumerate() {
            if i == row || a.is_zero() {
                continue;
            }
            let factor = -a;
            crate::linalg::add_scaled(&mut self.binv[i], &factor, &pivot_row);
            self.beta[i] = &self.beta[i] + &(&factor * &pivot_beta);
        }
        self.binv[row] = pivot_row;
        self.beta[row] = pivot_beta;
        self.basis[row] = j;
    }

    /// Runs phase 1 and, when feasible, removes artificials from the basis.
    fn phase_one(&mut self) -> Result<PhaseOne, LpError> {
        let pi = loop {
            match self.price(&Self::cost_one, &|_| true) {
                Pricing::Optimal(pi) => break pi,
                Pricing::Enter(j) => {
                    let alpha = self.direction(j);
                    match self.ratio_test(&alpha) {
                        Ratio::Leave(row) => self.pivot(row, j, &alpha),
                        Ratio::Unbounded => {
                            return Err(LpError::Internal(
                                "phase 1 is bounded above by 0".to_owned(),
                            ));
                        }
                    }
                }
            }
        };
        let artificial_mass =
            self.basis
                .iter()
                .zip(&self.beta)
                .fold(Rat::zero(), |acc, (&col, value)| {
                    if matches!(self.columns[col], Column::Artificial(_)) {
                        acc + value
                    } else {
                        acc
                    }
                });
        if artificial_mass.is_positive() {
            let y = pi.iter().zip(&self.signs).map(|(p, d)| p * d).collect();
            return Ok(PhaseOne::Infeasible(minimal_support(self.problem, y)));
        }
        self.drive_out_artificials();
        Ok(PhaseOne::Feasible)
    }

    /// Degenerate pivots replacing basic artificials (all at zero) by real columns.
    ///
    /// A row where no real column has a nonzero entry is redundant; its artificial
    /// stays basic at zero and no later pivot can change it.
    fn drive_out_artificials(&mut self) {
        for row in 0..self.basis.len() {
            if !matches!(self.columns[self.basis[row]], Column::Artificial(_)) {
                continue;
            }
            let replacement = (0..self.columns.len()).find(|&j| {
                !matches!(self.columns[j], Column::Artificial(_))
                    && !self.basis.contains(&j)
                    && !self.direction(j)[row].is_zero()
            });
            if let Some(j) = replacement {
                let alpha = self.direction(j);
                self.pivot(row, j, &alpha);
            }
        }
    }

    /// Phase 2 from a feasible basis.
    fn phase_two(&mut self) -> Result<LpOutcome, LpError> {
        let real = |col: Column| !matches!(col, Column::Artificial(_));
        loop {
            match self.price(&Self::cost_two, &real) {
                Pricing::Optimal(pi) => {
                    let x = self.primal_x();
                    let y = pi.iter().zip(&self.signs).map(|(p, d)| p * d).collect();
                    let value = dot(self.problem.c(), &x);
                    return Ok(LpOutcome::Optimal { x, y, value });
                }
                Pricing::Enter(j) => {
                    let alpha = self.direction(j);
                    match self.ratio_test(&alpha) {
                        Ratio::Leave(row) => self.pivot(row, j, &alpha),
                        Ratio::Unbounded => {
                            let x = self.primal_x();
                            let d = self.ray(j, &alpha);
                            return Ok(LpOutcome::Unbounded { x, d });
                        }
                    }
                }
            }
        }
    }

    /// The current basic solution in the original variables.
    fn primal_x(&self) -> Vec<Rat> {
        let values: Vec<(usize, Rat)> = self
            .basis
            .iter()
            .copied()
            .zip(self.beta.iter().cloned())
            .collect();
        self.original_vector(&values)
    }

    /// The improving ray when column `j` enters with direction `alpha`.
    fn ray(&self, j: usize, alpha: &[Rat]) -> Vec<Rat> {
        let mut values: Vec<(usize, Rat)> = vec![(j, Rat::one())];
        values.extend(self.basis.iter().zip(alpha).map(|(&col, a)| (col, -a)));
        self.original_vector(&values)
    }

    /// Maps standard-form values to `x = x+ - x-`.
    fn original_vector(&self, values: &[(usize, Rat)]) -> Vec<Rat> {
        let mut x = vec![Rat::zero(); self.problem.num_variables()];
        for (col, value) in values {
            match self.columns[*col] {
                Column::Plus(k) => x[k] = &x[k] + value,
                Column::Minus(k) => x[k] = &x[k] - value,
                Column::Slack(_) | Column::Artificial(_) => {}
            }
        }
        x
    }
}

/// Shrinks a Farkas vector to linearly independent support (Carathéodory).
///
/// While the columns `(A_i, b_i)` on the support are dependent, move along a null
/// vector `z` of them (so `A^T y` and `b^T y` are unchanged) until an entry hits
/// zero. The final support indexes independent columns of `[A | b]^T`, so
/// `|supp y| <= rank [A | b] <= rank A + 1`, the bound Theorem 1 promises.
fn minimal_support(problem: &LpProblem, mut y: Vec<Rat>) -> Vec<Rat> {
    let n = problem.num_variables();
    loop {
        let support: Vec<usize> = (0..y.len()).filter(|&i| y[i].is_positive()).collect();
        let rows: Vec<Vec<Rat>> = (0..=n)
            .map(|j| {
                support
                    .iter()
                    .map(|&i| {
                        if j < n {
                            problem.a().get(i, j).clone()
                        } else {
                            problem.b()[i].clone()
                        }
                    })
                    .collect()
            })
            .collect();
        let Some(columns) = crate::linalg::Matrix::from_rows(rows, support.len()) else {
            return y;
        };
        let Some(null) = crate::linalg::nullspace(&columns).into_iter().next() else {
            return y;
        };
        let z: Vec<Rat> = if null.iter().any(Rat::is_positive) {
            null
        } else {
            null.iter().map(|v| -v).collect()
        };
        let step = support
            .iter()
            .zip(&z)
            .filter(|(_, zk)| zk.is_positive())
            .map(|(&i, zk)| &y[i] / zk)
            .min()
            .unwrap_or_else(Rat::zero);
        for (&i, zk) in support.iter().zip(&z) {
            y[i] = &y[i] - &(&step * zk);
        }
    }
}

/// The unit vector `e_i` of length `m`.
fn unit(m: usize, i: usize) -> Vec<Rat> {
    let mut out = vec![Rat::zero(); m];
    out[i] = Rat::one();
    out
}
