//! A subspace `C ⊆ Q^N` paired with its orthogonal complement (§4 of the paper).
//!
//! Coordinate `i`'s *side* is `+` when some nonnegative `v ∈ C` has `v_i > 0` and `-`
//! when such a vector lies in `C^⊥`; Farkas' lemma and orthogonality make exactly
//! one of the two hold.

use crate::arith::Rat;
use crate::linalg::{Matrix, nullspace, orthogonal_complement, row_basis};

/// `C` and `C^⊥`, each by a basis of independent rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SidePair {
    /// Ambient dimension `N`.
    dim: usize,
    /// Basis of `C` (the positive side).
    primal: Vec<Vec<Rat>>,
    /// Basis of `C^⊥` (the negative side).
    dual: Vec<Vec<Rat>>,
}

impl SidePair {
    /// The pair `(span(rows), span(rows)^⊥)` in `Q^dim`.
    #[must_use]
    pub fn from_spanning_rows(rows: &[Vec<Rat>], dim: usize) -> Self {
        let primal = row_basis(rows, dim);
        let dual = orthogonal_complement(&primal, dim);
        Self { dim, primal, dual }
    }

    /// Ambient dimension.
    #[must_use]
    pub const fn dim(&self) -> usize {
        self.dim
    }

    /// Basis of `C`.
    #[must_use]
    pub fn primal(&self) -> &[Vec<Rat>] {
        &self.primal
    }

    /// Basis of `C^⊥`.
    #[must_use]
    pub fn dual(&self) -> &[Vec<Rat>] {
        &self.dual
    }

    /// The pair with the two sides exchanged, `(C^⊥, C)`.
    #[must_use]
    pub fn swapped(&self) -> Self {
        Self { dim: self.dim, primal: self.dual.clone(), dual: self.primal.clone() }
    }

    /// `(C ∩ {v_j = 0, j ∈ zeros}, its complement)`, computed from this pair's basis.
    ///
    /// Following §4 ("Recovering one circuit"), callers always restrict the
    /// *original* pair with the full list of zero coordinates, so the number of
    /// successive exact computations on the input scalars stays bounded.
    #[must_use]
    pub fn restricted(&self, zeros: &[usize]) -> Self {
        let k = self.primal.len();
        // Coefficient vectors ξ with (ξ^T B)_j = 0 for j in zeros.
        let constraints: Vec<Vec<Rat>> =
            zeros.iter().map(|&j| self.primal.iter().map(|row| row[j].clone()).collect()).collect();
        let coefficient_space = Matrix::from_rows(constraints, k).map_or_else(Vec::new, |m| nullspace(&m));
        let basis_matrix = Matrix::from_rows(self.primal.clone(), self.dim).unwrap_or_default();
        let spanning: Vec<Vec<Rat>> = coefficient_space.iter().map(|xi| basis_matrix.vec_mul(xi)).collect();
        Self::from_spanning_rows(&spanning, self.dim)
    }
}
