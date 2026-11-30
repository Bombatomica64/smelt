//! Exact linear algebra: fraction-free (Bareiss) elimination and the subspace
//! operations the paper's side decisions and witness recovery need.
//!
//! Rows are first scaled to integers (row scaling changes neither the row space
//! nor the null space). Elimination is then the fraction-free Bareiss scheme: every
//! entry after step `k` is a `(k+1) x (k+1)` minor of the scaled input, so its bit
//! length stays bounded by the Hadamard bound instead of doubling per step
//! (Section 7 of the paper, "Arithmetic and bit lengths", asks for exactly this
//! kind of determinant-preserving elimination). Each integer ring step is counted
//! through [`crate::arith::record_int_op`].
//!
//! Subspaces of `Q^N` are represented by a list of linearly independent basis rows.

use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{One, Zero};

use crate::arith::{Rat, dot, record_int_op};

/// A dense rational matrix stored by rows.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Matrix {
    /// Number of columns (kept explicitly so zero-row matrices keep their width).
    ncols: usize,
    /// The rows, each of length `ncols`.
    rows: Vec<Vec<Rat>>,
}

impl Matrix {
    /// Builds a matrix from rows; `None` when a row has the wrong length.
    #[must_use]
    pub fn from_rows(rows: Vec<Vec<Rat>>, ncols: usize) -> Option<Self> {
        rows.iter()
            .all(|row| row.len() == ncols)
            .then_some(Self { ncols, rows })
    }

    /// The `nrows x ncols` zero matrix.
    #[must_use]
    pub fn zeros(nrows: usize, ncols: usize) -> Self {
        Self {
            ncols,
            rows: vec![vec![Rat::zero(); ncols]; nrows],
        }
    }

    /// The `n x n` identity.
    #[must_use]
    pub fn identity(size: usize) -> Self {
        let mut out = Self::zeros(size, size);
        for (i, row) in out.rows.iter_mut().enumerate() {
            row[i] = Rat::one();
        }
        out
    }

    /// Number of rows.
    #[must_use]
    pub const fn nrows(&self) -> usize {
        self.rows.len()
    }

    /// Number of columns.
    #[must_use]
    pub const fn ncols(&self) -> usize {
        self.ncols
    }

    /// The rows.
    #[must_use]
    pub fn rows(&self) -> &[Vec<Rat>] {
        &self.rows
    }

    /// Consumes the matrix into its rows.
    #[must_use]
    pub fn into_rows(self) -> Vec<Vec<Rat>> {
        self.rows
    }

    /// Row `i`.
    #[must_use]
    pub fn row(&self, i: usize) -> &[Rat] {
        &self.rows[i]
    }

    /// Entry `(i, j)`.
    #[must_use]
    pub fn get(&self, i: usize, j: usize) -> &Rat {
        &self.rows[i][j]
    }

    /// Column `j` as a vector.
    #[must_use]
    pub fn column(&self, j: usize) -> Vec<Rat> {
        self.rows.iter().map(|row| row[j].clone()).collect()
    }

    /// The transpose.
    #[must_use]
    pub fn transpose(&self) -> Self {
        let rows = (0..self.ncols).map(|j| self.column(j)).collect();
        Self {
            ncols: self.rows.len(),
            rows,
        }
    }

    /// `M x`.
    #[must_use]
    pub fn mul_vec(&self, x: &[Rat]) -> Vec<Rat> {
        self.rows.iter().map(|row| dot(row, x)).collect()
    }

    /// `y^T M`.
    #[must_use]
    pub fn vec_mul(&self, y: &[Rat]) -> Vec<Rat> {
        let mut out = vec![Rat::zero(); self.ncols];
        for (coef, row) in y.iter().zip(&self.rows) {
            add_scaled(&mut out, coef, row);
        }
        out
    }

    /// Appends a row; `false` (and no change) when its length is wrong.
    pub fn push_row(&mut self, row: Vec<Rat>) -> bool {
        if row.len() != self.ncols {
            return false;
        }
        self.rows.push(row);
        true
    }
}

/// `acc += coef * row`, skipping zero work.
pub fn add_scaled(acc: &mut [Rat], coef: &Rat, row: &[Rat]) {
    if coef.is_zero() {
        return;
    }
    for (slot, entry) in acc.iter_mut().zip(row) {
        if !entry.is_zero() {
            *slot = &*slot + &(coef * entry);
        }
    }
}

/// A row scaled to integers by the least common multiple of its denominators.
#[must_use]
pub fn integer_row(row: &[Rat]) -> Vec<BigInt> {
    let lcm = row
        .iter()
        .fold(BigInt::one(), |acc, entry| acc.lcm(entry.denom()));
    row.iter()
        .map(|entry| entry.numer() * (&lcm / entry.denom()))
        .collect()
}

/// Result of fraction-free forward elimination.
#[derive(Clone, Debug)]
struct Echelon {
    /// Nonzero echelon rows (integers), one per pivot, in pivot order.
    rows: Vec<Vec<BigInt>>,
    /// Pivot column of each echelon row, strictly increasing.
    pivots: Vec<usize>,
    /// Parity of the row swaps performed (for determinants).
    swaps_odd: bool,
}

/// Fraction-free (Bareiss) forward elimination of integer rows of width `ncols`.
fn bareiss(mut rows: Vec<Vec<BigInt>>, ncols: usize) -> Echelon {
    let mut pivots = Vec::new();
    let mut prev = BigInt::one();
    let mut swaps_odd = false;
    let mut rank = 0;
    for col in 0..ncols {
        let Some(found) = (rank..rows.len()).find(|&r| !rows[r][col].is_zero()) else {
            continue;
        };
        if found != rank {
            rows.swap(found, rank);
            swaps_odd = !swaps_odd;
        }
        eliminate_below(&mut rows, rank, col, &prev);
        prev.clone_from(&rows[rank][col]);
        pivots.push(col);
        rank += 1;
    }
    rows.truncate(rank);
    Echelon {
        rows,
        pivots,
        swaps_odd,
    }
}

/// One Bareiss step: clears column `col` below row `top`, dividing exactly by `prev`.
fn eliminate_below(rows: &mut [Vec<BigInt>], top: usize, col: usize, prev: &BigInt) {
    let (head, tail) = rows.split_at_mut(top + 1);
    let pivot_row = &head[top];
    let pivot = &pivot_row[col];
    for row in tail {
        let factor = row[col].clone();
        for j in col..row.len() {
            let numer = pivot * &row[j] - &factor * &pivot_row[j];
            record_int_op(&numer);
            // Sylvester's identity makes this division exact.
            row[j] = numer.div_floor(prev);
        }
    }
}

/// Fraction-free elimination of rational rows.
fn echelon_of(rows: &[Vec<Rat>], ncols: usize) -> Echelon {
    bareiss(rows.iter().map(|row| integer_row(row)).collect(), ncols)
}

/// Rank of a matrix.
#[must_use]
pub fn rank(matrix: &Matrix) -> usize {
    echelon_of(matrix.rows(), matrix.ncols()).pivots.len()
}

/// Determinant of a square matrix (`None` if not square).
#[must_use]
pub fn determinant(matrix: &Matrix) -> Option<Rat> {
    let size = matrix.nrows();
    if size != matrix.ncols() {
        return None;
    }
    if size == 0 {
        return Some(Rat::one());
    }
    let scale = matrix.rows().iter().fold(Rat::one(), |acc, row| {
        let lcm = row
            .iter()
            .fold(BigInt::one(), |l, entry| l.lcm(entry.denom()));
        acc * Rat::from_bigint(lcm)
    });
    let echelon = echelon_of(matrix.rows(), size);
    if echelon.pivots.len() < size {
        return Some(Rat::zero());
    }
    let last = Rat::from_bigint(echelon.rows[size - 1][size - 1].clone());
    let signed = if echelon.swaps_odd { -last } else { last };
    signed.checked_div(&scale)
}

/// Solves the upper-echelon system for the pivot variables, given values of the
/// free variables already placed in `x`.
fn back_substitute(echelon: &Echelon, rhs: &[Rat], x: &mut [Rat]) {
    for (k, row) in echelon.rows.iter().enumerate().rev() {
        let pivot_col = echelon.pivots[k];
        let mut acc = rhs[k].clone();
        for (j, entry) in row.iter().enumerate().take(x.len()).skip(pivot_col + 1) {
            if !entry.is_zero() && !x[j].is_zero() {
                acc = acc - Rat::from_bigint(entry.clone()) * &x[j];
            }
        }
        x[pivot_col] = acc / Rat::from_bigint(row[pivot_col].clone());
    }
}

/// A basis of `{x : M x = 0}` (one vector per free column).
#[must_use]
pub fn nullspace(matrix: &Matrix) -> Vec<Vec<Rat>> {
    let ncols = matrix.ncols();
    let echelon = echelon_of(matrix.rows(), ncols);
    let zeros_rhs = vec![Rat::zero(); echelon.rows.len()];
    (0..ncols)
        .filter(|col| !echelon.pivots.contains(col))
        .map(|free| {
            let mut x = vec![Rat::zero(); ncols];
            x[free] = Rat::one();
            back_substitute(&echelon, &zeros_rhs, &mut x);
            x
        })
        .collect()
}

/// One solution of `M x = rhs` (free variables zero), or `None` if inconsistent.
#[must_use]
pub fn solve(matrix: &Matrix, rhs: &[Rat]) -> Option<Vec<Rat>> {
    let ncols = matrix.ncols();
    let augmented: Vec<Vec<Rat>> = matrix
        .rows()
        .iter()
        .zip(rhs)
        .map(|(row, value)| {
            let mut out = row.clone();
            out.push(value.clone());
            out
        })
        .collect();
    let echelon = echelon_of(&augmented, ncols + 1);
    if echelon.pivots.last() == Some(&ncols) {
        return None;
    }
    let reduced_rhs: Vec<Rat> = echelon
        .rows
        .iter()
        .map(|row| Rat::from_bigint(row[ncols].clone()))
        .collect();
    let mut x = vec![Rat::zero(); ncols];
    back_substitute(&echelon, &reduced_rhs, &mut x);
    Some(x)
}

/// A basis (integer-valued rows) of the row space of `rows` of width `ncols`.
#[must_use]
pub fn row_basis(rows: &[Vec<Rat>], ncols: usize) -> Vec<Vec<Rat>> {
    echelon_of(rows, ncols)
        .rows
        .into_iter()
        .map(|row| row.into_iter().map(Rat::from_bigint).collect())
        .collect()
}

/// A basis of the column space of `matrix`, as rows.
#[must_use]
pub fn column_basis(matrix: &Matrix) -> Vec<Vec<Rat>> {
    let transposed = matrix.transpose();
    row_basis(transposed.rows(), transposed.ncols())
}

/// A basis of the orthogonal complement of the span of `basis` in `Q^ncols`.
#[must_use]
pub fn orthogonal_complement(basis: &[Vec<Rat>], ncols: usize) -> Vec<Vec<Rat>> {
    let matrix = Matrix {
        ncols,
        rows: basis.to_vec(),
    };
    nullspace(&matrix)
}

/// Orthogonal projection of `v` onto the span of the independent rows `basis`.
///
/// Solves the normal equations `(B B^T) l = B v` and returns `B^T l`.
#[must_use]
pub fn project(basis: &[Vec<Rat>], v: &[Rat]) -> Vec<Rat> {
    if basis.is_empty() {
        return vec![Rat::zero(); v.len()];
    }
    let gram: Vec<Vec<Rat>> = basis
        .iter()
        .map(|bi| basis.iter().map(|bj| dot(bi, bj)).collect())
        .collect();
    let rhs: Vec<Rat> = basis.iter().map(|bi| dot(bi, v)).collect();
    let gram_matrix = Matrix {
        ncols: basis.len(),
        rows: gram,
    };
    let coefficients = solve(&gram_matrix, &rhs).unwrap_or_else(|| vec![Rat::zero(); basis.len()]);
    let basis_matrix = Matrix {
        ncols: v.len(),
        rows: basis.to_vec(),
    };
    basis_matrix.vec_mul(&coefficients)
}

/// Upper bound on `log2` of every square minor of the integer-scaled `rows`.
///
/// Hadamard: a `k x k` minor is at most the product of the Euclidean norms of its
/// rows, each at most the norm of the full row. Returns `sum_r ceil(log2 ||r||)`.
#[must_use]
pub fn hadamard_log2_bound(rows: &[Vec<Rat>]) -> u64 {
    rows.iter()
        .map(|row| {
            let squared: BigInt = integer_row(row).iter().map(|v| v * v).sum();
            if squared.is_zero() {
                0
            } else {
                squared.bits().div_ceil(2)
            }
        })
        .sum()
}

/// Whether every entry of `v` is zero.
#[must_use]
pub fn is_zero_vec(v: &[Rat]) -> bool {
    v.iter().all(Rat::is_zero)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(rows: &[&[i64]]) -> Matrix {
        let ncols = rows.first().map_or(0, |r| r.len());
        Matrix::from_rows(
            rows.iter()
                .map(|r| r.iter().map(|&v| Rat::int(v)).collect())
                .collect(),
            ncols,
        )
        .expect("rectangular")
    }

    #[test]
    fn determinant_matches_cofactor_expansion() {
        let a = m(&[&[2, -1, 0], &[1, 3, 4], &[0, 5, -2]]);
        // 2*(3*-2 - 4*5) - (-1)*(1*-2 - 0) + 0 = 2*(-26) + (-2) = -54
        assert_eq!(determinant(&a), Some(Rat::int(-54)), "3x3 determinant");
        let swapped = m(&[&[0, 1], &[1, 0]]);
        assert_eq!(
            determinant(&swapped),
            Some(Rat::int(-1)),
            "swap changes sign"
        );
        let singular = m(&[&[1, 2], &[2, 4]]);
        assert_eq!(determinant(&singular), Some(Rat::zero()), "singular");
    }

    #[test]
    fn nullspace_vectors_are_annihilated() {
        let a = m(&[&[1, 2, 3, 4], &[2, 4, 7, 9], &[3, 6, 10, 13]]);
        let basis = nullspace(&a);
        assert_eq!(basis.len(), 4 - rank(&a), "rank-nullity");
        for v in &basis {
            assert!(is_zero_vec(&a.mul_vec(v)), "A v = 0");
        }
    }

    #[test]
    fn solve_finds_solution_or_reports_inconsistency() {
        let a = m(&[&[1, 1], &[1, -1]]);
        let x = solve(&a, &[Rat::int(3), Rat::int(1)]).expect("consistent");
        assert_eq!(x, vec![Rat::int(2), Rat::int(1)], "unique solution");
        let b = m(&[&[1, 1], &[2, 2]]);
        assert!(
            solve(&b, &[Rat::int(1), Rat::int(3)]).is_none(),
            "inconsistent"
        );
    }

    #[test]
    fn projection_is_idempotent_and_orthogonal() {
        let basis = vec![vec![Rat::int(1), Rat::int(1), Rat::zero()]];
        let v = vec![Rat::int(3), Rat::int(1), Rat::int(5)];
        let p = project(&basis, &v);
        assert_eq!(p, vec![Rat::int(2), Rat::int(2), Rat::zero()], "projection");
        let residual: Vec<Rat> = v.iter().zip(&p).map(|(a, b)| a - b).collect();
        assert!(dot(&residual, &basis[0]).is_zero(), "residual orthogonal");
    }

    #[test]
    fn complement_dimensions_add_up() {
        let basis = row_basis(m(&[&[1, 2, 3], &[2, 4, 6], &[0, 1, 1]]).rows(), 3);
        assert_eq!(basis.len(), 2, "rank 2");
        let comp = orthogonal_complement(&basis, 3);
        assert_eq!(comp.len(), 1, "complement dimension");
        for b in &basis {
            assert!(dot(b, &comp[0]).is_zero(), "orthogonal");
        }
    }
}
