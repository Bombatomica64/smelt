//! The paper's LP algorithm (Theorem 1): certificates from side decisions.
//!
//! # Pipeline (faithful to the proof of Theorem 1 and §4)
//!
//! 1. **Feasibility of `A x <= b`.** Homogenize the slacks into
//!    `C = {(α b - A x, α)}` with `C^⊥ = {(y, -b^T y) : A^T y = 0}`, decide the side
//!    of the last (homogenizing) coordinate, and recover a witness circuit by
//!    coordinate restriction ([`recovery`]). On the primal side, dividing by the
//!    last entry and solving gives `x`; on the dual side the circuit is a Farkas
//!    vector with `|supp y| <= 1 + rank A`.
//! 2. **Mixed strict systems.** Homogenize with `α >= 1` and require each strict
//!    slack to be at least one; the result is an ordinary feasibility problem.
//! 3. **Unboundedness.** Solve `A r <= 0, c^T r > 0` as a mixed system.
//! 4. **Optimality.** Solve the single mixed system
//!    `A x <= b, y >= 0, A^T y = c, b^T y <= c^T x, b - A x + y > 0`, which returns a
//!    *strictly complementary* optimal pair without knowing the optimal value.
//!    (`b^T y >= c^T x` holds for every feasible pair by weak duality, so the
//!    equality of the paper is imposed as one inequality.)
//!
//! # Side oracles
//!
//! The pipeline is generic over [`sides::SideOracle`]:
//!
//! * [`SideOracleKind::ExtremalPrices`]: Theorem 2's market driven by the paper's
//!   label test, with exact power-of-two scaling instead of the Calibration theorem
//!   (see [`sides::ExtremalPriceSides`]). Its expert pool grows like
//!   `R^{N}`, so it runs only on very small systems and returns
//!   [`LpError::Unsupported`] beyond its pool limit. It is not strongly polynomial.
//! * [`SideOracleKind::DirectLp`]: each side question answered by one exact LP on
//!   the reference simplex. Everything around it (homogenization, recovery,
//!   certificates, strict complementarity) is the paper's pipeline; the side
//!   decisions are reference computations. Not strongly polynomial.
//!
//! The Calibration theorem (§6), the compression of minor magnitudes by
//! Frank–Tardos rounding and lattice reduction (§7) and the recursive amplification
//! of Theorem 2 (§§5.2–5.6) are not implemented; the README records why.

pub mod recovery;
pub mod sides;
pub mod subspace;

use crate::arith::{Rat, dot};
use crate::linalg::{Matrix, solve};
use crate::lp::{Feasibility, LpBackend, LpError, LpOutcome, LpProblem};
use crate::prices::PriceSearchConfig;
use recovery::recover_circuit;
use sides::{DirectLpSides, ExtremalPriceSides, Side, SideOracle};
use subspace::SidePair;

/// Which side oracle drives the pipeline.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum SideOracleKind {
    /// Theorem 2 with label tests (tiny instances only).
    ExtremalPrices(PriceSearchConfig),
    /// One reference LP per side question.
    DirectLp,
}

/// Theorem 1's certificate pipeline over a chosen side oracle.
#[derive(Clone, Debug)]
pub struct PaperBackend {
    /// The side oracle.
    kind: SideOracleKind,
}

/// A system of weak and strict inequalities over `n` variables.
struct MixedSystem {
    /// Number of variables.
    n: usize,
    /// Weak rows `G z <= g`.
    weak: Vec<(Vec<Rat>, Rat)>,
    /// Strict rows `G' z < g'`.
    strict: Vec<(Vec<Rat>, Rat)>,
}

impl PaperBackend {
    /// The pipeline driven by extremal prices (Theorem 2).
    #[must_use]
    pub const fn extremal_prices(config: PriceSearchConfig) -> Self {
        Self {
            kind: SideOracleKind::ExtremalPrices(config),
        }
    }

    /// The pipeline driven by reference side LPs.
    #[must_use]
    pub const fn direct() -> Self {
        Self {
            kind: SideOracleKind::DirectLp,
        }
    }

    /// The configured side oracle.
    #[must_use]
    pub const fn kind(&self) -> &SideOracleKind {
        &self.kind
    }

    /// Runs `f` with the configured oracle.
    fn with_oracle<T>(&self, f: impl FnOnce(&dyn SideOracle) -> T) -> T {
        match &self.kind {
            SideOracleKind::ExtremalPrices(config) => f(&ExtremalPriceSides::new(config.clone())),
            SideOracleKind::DirectLp => f(&DirectLpSides),
        }
    }

    /// Decides `A x <= b` through the homogenized slack space (step 1).
    ///
    /// The Farkas vector returned is a circuit: `|supp y| <= 1 + rank A`.
    ///
    /// # Errors
    /// Errors of the side oracle (for example [`LpError::Unsupported`]).
    pub fn feasibility(&self, a: &Matrix, b: &[Rat]) -> Result<Feasibility, LpError> {
        let (m, n) = (a.nrows(), a.ncols());
        let mut generator_rows: Vec<Vec<Rat>> = (0..m)
            .map(|i| {
                let mut row: Vec<Rat> = a.row(i).iter().map(|v| -v).collect();
                row.push(b[i].clone());
                row
            })
            .collect();
        let mut last = vec![Rat::zero(); n];
        last.push(Rat::one());
        generator_rows.push(last);
        let generator = Matrix::from_rows(generator_rows, n + 1)
            .ok_or_else(|| LpError::Malformed("ragged constraint matrix".to_owned()))?;
        let pair = SidePair::from_spanning_rows(generator.transpose().rows(), m + 1);
        let witness = self.with_oracle(|oracle| recover_circuit(oracle, &pair, m))?;
        let scale = witness.vector[m].clone();
        match witness.side {
            Side::Primal => {
                let z = solve(&generator, &witness.vector)
                    .ok_or_else(|| LpError::Internal("primal witness outside C".to_owned()))?;
                Ok(Feasibility::Feasible(
                    z[..n].iter().map(|v| v / &scale).collect(),
                ))
            }
            Side::Dual => Ok(Feasibility::Infeasible(
                witness.vector[..m].iter().map(|v| v / &scale).collect(),
            )),
        }
    }

    /// A solution of a mixed weak/strict system, or `None` if it has none (step 2).
    fn solve_mixed(&self, system: &MixedSystem) -> Result<Option<Vec<Rat>>, LpError> {
        let n = system.n;
        let homogenize = |(row, rhs): &(Vec<Rat>, Rat)| {
            let mut out = row.clone();
            out.push(-rhs);
            out
        };
        let mut rows: Vec<Vec<Rat>> = system.weak.iter().map(homogenize).collect();
        let mut rhs = vec![Rat::zero(); system.weak.len()];
        rows.extend(system.strict.iter().map(homogenize));
        rhs.extend(system.strict.iter().map(|_| Rat::int(-1)));
        let mut alpha_row = vec![Rat::zero(); n];
        alpha_row.push(Rat::int(-1));
        rows.push(alpha_row);
        rhs.push(Rat::int(-1));
        let matrix = Matrix::from_rows(rows, n + 1).ok_or_else(|| {
            LpError::Internal("mixed system rows have the wrong width".to_owned())
        })?;
        match self.feasibility(&matrix, &rhs)? {
            Feasibility::Feasible(q) => Ok(Some(q[..n].iter().map(|v| v / &q[n]).collect())),
            Feasibility::Infeasible(_) => Ok(None),
        }
    }

    /// Step 3: a ray `A r <= 0, c^T r > 0`, if any.
    fn improving_ray(&self, problem: &LpProblem) -> Result<Option<Vec<Rat>>, LpError> {
        let weak = problem
            .a()
            .rows()
            .iter()
            .map(|row| (row.clone(), Rat::zero()))
            .collect();
        let strict = vec![(problem.c().iter().map(|v| -v).collect(), Rat::zero())];
        self.solve_mixed(&MixedSystem {
            n: problem.num_variables(),
            weak,
            strict,
        })
    }

    /// Step 4: a strictly complementary optimal pair `(x, y)`.
    fn optimal_pair(&self, problem: &LpProblem) -> Result<(Vec<Rat>, Vec<Rat>), LpError> {
        let system = optimality_system(problem);
        let (m, n) = (problem.num_constraints(), problem.num_variables());
        let z = self.solve_mixed(&system)?.ok_or_else(|| {
            LpError::Internal("optimality system infeasible for a bounded feasible LP".to_owned())
        })?;
        Ok((z[..n].to_vec(), z[n..n + m].to_vec()))
    }
}

/// `A x <= b, -y <= 0, A^T y <= c, -A^T y <= -c, b^T y - c^T x <= 0`, strict
/// `A x - y < b`, over `(x, y)`.
fn optimality_system(problem: &LpProblem) -> MixedSystem {
    let (m, n) = (problem.num_constraints(), problem.num_variables());
    let a = problem.a();
    let row_xy = |x_part: Vec<Rat>, y_part: Vec<Rat>| [x_part, y_part].concat();
    let unit = |i: usize, value: Rat| {
        let mut out = vec![Rat::zero(); m];
        out[i] = value;
        out
    };
    let mut weak = Vec::new();
    for i in 0..m {
        weak.push((
            row_xy(a.row(i).to_vec(), vec![Rat::zero(); m]),
            problem.b()[i].clone(),
        ));
        weak.push((
            row_xy(vec![Rat::zero(); n], unit(i, Rat::int(-1))),
            Rat::zero(),
        ));
    }
    for j in 0..n {
        let column = a.column(j);
        let negated: Vec<Rat> = column.iter().map(|v| -v).collect();
        weak.push((row_xy(vec![Rat::zero(); n], column), problem.c()[j].clone()));
        weak.push((row_xy(vec![Rat::zero(); n], negated), -&problem.c()[j]));
    }
    let gap = row_xy(
        problem.c().iter().map(|v| -v).collect(),
        problem.b().to_vec(),
    );
    weak.push((gap, Rat::zero()));
    let strict = (0..m)
        .map(|i| {
            (
                row_xy(a.row(i).to_vec(), unit(i, Rat::int(-1))),
                problem.b()[i].clone(),
            )
        })
        .collect();
    MixedSystem {
        n: n + m,
        weak,
        strict,
    }
}

impl LpBackend for PaperBackend {
    fn name(&self) -> &'static str {
        match self.kind {
            SideOracleKind::ExtremalPrices(_) => "paper-extremal-prices",
            SideOracleKind::DirectLp => "paper-direct-sides",
        }
    }

    fn strictly_complementary(&self) -> bool {
        matches!(self.kind, SideOracleKind::DirectLp)
    }

    fn solve(&self, problem: &LpProblem) -> Result<LpOutcome, LpError> {
        let x = match self.feasibility(problem.a(), problem.b())? {
            Feasibility::Infeasible(y) => return Ok(LpOutcome::Infeasible { y }),
            Feasibility::Feasible(x) => x,
        };
        let pure_feasibility = problem.c().iter().all(Rat::is_zero);
        if pure_feasibility && matches!(self.kind, SideOracleKind::ExtremalPrices(_)) {
            // The optimality system is far beyond the extremal-price pool limit;
            // for c = 0 the feasible point with y = 0 is already optimal.
            let y = vec![Rat::zero(); problem.num_constraints()];
            return Ok(LpOutcome::Optimal {
                x,
                y,
                value: Rat::zero(),
            });
        }
        if let Some(d) = self.improving_ray(problem)? {
            return Ok(LpOutcome::Unbounded { x, d });
        }
        let (x_opt, y) = self.optimal_pair(problem)?;
        let value = dot(problem.c(), &x_opt);
        Ok(LpOutcome::Optimal { x: x_opt, y, value })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::certificates::lp::{check_infeasible, check_strictly_complementary};

    fn rat_rows(rows: &[&[i64]]) -> Vec<Vec<Rat>> {
        rows.iter()
            .map(|r| r.iter().map(|&v| Rat::int(v)).collect())
            .collect()
    }

    #[test]
    fn farkas_certificate_is_a_normalized_circuit() {
        // x <= 1, -x <= -2: infeasible; the circuit is y = (1, 1) with b^T y = -1.
        let a = Matrix::from_rows(rat_rows(&[&[1], &[-1]]), 1).expect("shape");
        let b = vec![Rat::one(), Rat::int(-2)];
        for backend in [
            PaperBackend::direct(),
            PaperBackend::extremal_prices(PriceSearchConfig::default()),
        ] {
            let y = match backend.feasibility(&a, &b) {
                Ok(Feasibility::Infeasible(y)) => y,
                other => vec![Rat::int(-1); usize::from(other.is_ok())],
            };
            assert_eq!(y, vec![Rat::one(), Rat::one()], "{}", backend.name());
            assert!(
                check_infeasible(a.rows(), &b, &[Rat::zero()], &y).is_ok(),
                "certificate"
            );
        }
    }

    #[test]
    fn paper_figure_side_is_decided_by_extremal_prices() {
        // Figure 2: C = span{(1/16, 1)}; coordinate 0 is on the primal side although
        // its entry is 16 times smaller than the other.
        let pair =
            SidePair::from_spanning_rows(&[vec![Rat::ratio(1, 16).expect("nz"), Rat::one()]], 2);
        let oracle = ExtremalPriceSides::default();
        assert_eq!(
            oracle.side(&pair, 0),
            Ok(Side::Primal),
            "small entry still primal"
        );
        assert_eq!(
            oracle.side(&pair.swapped(), 0),
            Ok(Side::Dual),
            "swapped pair"
        );
    }

    #[test]
    fn optimal_pairs_are_strictly_complementary() {
        // max x1 + x2 on the square [0,1]^2 with a redundant copy of x1 <= 1: the
        // optimum is degenerate, yet the returned pair is strictly complementary.
        let rows = rat_rows(&[&[1, 0], &[0, 1], &[-1, 0], &[0, -1], &[1, 0]]);
        let b = vec![Rat::one(), Rat::one(), Rat::zero(), Rat::zero(), Rat::one()];
        let problem = LpProblem::from_rows(rows, b, vec![Rat::one(), Rat::one()]).expect("shape");
        let solved = PaperBackend::direct().solve(&problem);
        let (x, y, value) = match solved {
            Ok(LpOutcome::Optimal { x, y, value }) => Some((x, y, value)),
            _ => None,
        }
        .expect("bounded and feasible");
        assert_eq!(value, Rat::int(2), "optimal value");
        assert!(
            check_strictly_complementary(problem.a().rows(), problem.b(), &x, &y).is_ok(),
            "{y:?}"
        );
    }
}
