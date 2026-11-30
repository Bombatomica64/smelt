//! A subspace `C ⊆ Q^N` paired with its orthogonal complement (§4 of the paper).
//!
//! Coordinate `i`'s *side* is `+` when some nonnegative `v ∈ C` has `v_i > 0` and `-`
//! when such a vector lies in `C^⊥`; Farkas' lemma and orthogonality make exactly
//! one of the two hold.
//!
//! Both sides are kept as *spanning sets* derived directly from the input, not as
//! eliminated bases: §4 ("Recovering one circuit") and §8 ask that every trial
//! restriction be computed from the original input and the list of zero
//! coordinates, so that the number of successive exact computations on the input
//! scalars stays bounded. Re-eliminating an eliminated basis at each restriction
//! would nest minors inside minors and grow bit lengths at every step.

use crate::arith::Rat;
use crate::linalg::{Matrix, is_zero_vec, nullspace, orthogonal_complement, row_basis};

/// `C` and `C^⊥`, each by a spanning set of nonzero rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SidePair {
    /// Ambient dimension `N`.
    dim: usize,
    /// Spanning rows of `C` (the positive side).
    primal: Vec<Vec<Rat>>,
    /// Spanning rows of `C^⊥` (the negative side).
    dual: Vec<Vec<Rat>>,
}

/// Drops zero rows.
fn nonzero(rows: Vec<Vec<Rat>>) -> Vec<Vec<Rat>> {
    rows.into_iter().filter(|row| !is_zero_vec(row)).collect()
}

impl SidePair {
    /// The pair `(span(rows), span(rows)^⊥)` in `Q^dim`; the complement is one null
    /// space computation on `rows`.
    #[must_use]
    pub fn from_spanning_rows(rows: &[Vec<Rat>], dim: usize) -> Self {
        let primal = nonzero(rows.to_vec());
        let dual = orthogonal_complement(&primal, dim);
        Self { dim, primal, dual }
    }

    /// Ambient dimension.
    #[must_use]
    pub const fn dim(&self) -> usize {
        self.dim
    }

    /// Spanning rows of `C` (empty iff `C = 0`).
    #[must_use]
    pub fn primal(&self) -> &[Vec<Rat>] {
        &self.primal
    }

    /// Spanning rows of `C^⊥` (empty iff `C^⊥ = 0`).
    #[must_use]
    pub fn dual(&self) -> &[Vec<Rat>] {
        &self.dual
    }

    /// An independent basis of `C` (one elimination of the spanning rows).
    #[must_use]
    pub fn primal_basis(&self) -> Vec<Vec<Rat>> {
        row_basis(&self.primal, self.dim)
    }

    /// The pair with the two sides exchanged, `(C^⊥, C)`.
    #[must_use]
    pub fn swapped(&self) -> Self {
        Self {
            dim: self.dim,
            primal: self.dual.clone(),
            dual: self.primal.clone(),
        }
    }

    /// `(C ∩ {v_j = 0, j ∈ zeros}, C^⊥ + span{e_j : j ∈ zeros})`.
    ///
    /// The primal side is `{ξ^T S : (ξ^T S)_Z = 0}` for the spanning rows `S`: one
    /// null space of the columns `S_Z`, multiplied back into `S`. The dual side
    /// needs no arithmetic. Callers restrict the *original* pair with the full list
    /// of zeros, never a previously restricted pair.
    #[must_use]
    pub fn restricted(&self, zeros: &[usize]) -> Self {
        let k = self.primal.len();
        let constraints: Vec<Vec<Rat>> = zeros
            .iter()
            .map(|&j| self.primal.iter().map(|row| row[j].clone()).collect())
            .collect();
        let coefficient_space =
            Matrix::from_rows(constraints, k).map_or_else(Vec::new, |m| nullspace(&m));
        let spanning = Matrix::from_rows(self.primal.clone(), self.dim).unwrap_or_default();
        let primal = nonzero(
            coefficient_space
                .iter()
                .map(|xi| spanning.vec_mul(xi))
                .collect(),
        );
        let mut dual = self.dual.clone();
        for &j in zeros {
            let mut unit = vec![Rat::zero(); self.dim];
            unit[j] = Rat::one();
            dual.push(unit);
        }
        Self {
            dim: self.dim,
            primal,
            dual,
        }
    }
}
