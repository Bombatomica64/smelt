//! Linear rows over integer variables and conjunctions of them.
//!
//! A [`Row`] is `sum_v c_v * v <= bound` with small integer coefficients; a
//! [`Facts`] is a finite conjunction of rows, the abstract state the analysis
//! carries along every control-flow edge. Every variable is integer-valued at
//! run time (a `FixedInt` local or a `Vec` length), but nothing here relies on
//! that: projection is real Fourier–Motzkin elimination, which is exact over
//! the rationals and therefore over-approximates the integer states, so every
//! operation is sound (it never invents a row the states do not satisfy).
//!
//! Arithmetic is checked: a row whose coefficients or bound would leave `i64`
//! is dropped, which only weakens the conjunction.

use std::collections::{BTreeMap, BTreeSet};

/// Index of an analysis variable (a column of every LP).
pub(super) type Var = u32;

/// Largest number of rows a conjunction keeps; beyond it the newest rows are
/// dropped (sound: fewer rows describe more states).
const MAX_ROWS: usize = 48;

/// Largest number of rows one Fourier–Motzkin step may combine; beyond it the
/// eliminated variable's rows are dropped instead of combined.
const MAX_COMBINATIONS: usize = 64;

/// `sum_v coeffs[v] * v <= bound`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct Row {
    /// Non-zero coefficients, by variable.
    pub(super) coeffs: BTreeMap<Var, i64>,
    /// Right-hand side.
    pub(super) bound: i64,
}

impl Row {
    /// `sum coeffs <= bound`, dropping zero coefficients.
    pub(super) fn new(coeffs: impl IntoIterator<Item = (Var, i64)>, bound: i64) -> Option<Self> {
        let mut map: BTreeMap<Var, i64> = BTreeMap::new();
        for (var, coeff) in coeffs {
            let entry = map.entry(var).or_insert(0);
            *entry = entry.checked_add(coeff)?;
        }
        map.retain(|_, coeff| *coeff != 0);
        Some(Self { coeffs: map, bound })
    }

    /// Coefficient of `var` (zero when absent).
    pub(super) fn coeff(&self, var: Var) -> i64 {
        self.coeffs.get(&var).copied().unwrap_or(0)
    }

    /// Whether the row mentions `var`.
    pub(super) fn mentions(&self, var: Var) -> bool {
        self.coeffs.contains_key(&var)
    }

    /// `Some(true)` for a row every state satisfies (`0 <= b`, `b >= 0`),
    /// `Some(false)` for one none does (`0 <= b`, `b < 0`), `None` otherwise.
    fn constant_truth(&self) -> Option<bool> {
        self.coeffs.is_empty().then_some(self.bound >= 0)
    }

    /// `own_scale * self + other_scale * other` for non-negative scales (a
    /// valid consequence of the two rows).
    fn combine(&self, own_scale: i64, other: &Self, other_scale: i64) -> Option<Self> {
        let mut coeffs: Vec<(Var, i64)> = Vec::new();
        for (var, coeff) in &self.coeffs {
            coeffs.push((*var, coeff.checked_mul(own_scale)?));
        }
        for (var, coeff) in &other.coeffs {
            coeffs.push((*var, coeff.checked_mul(other_scale)?));
        }
        let bound = self
            .bound
            .checked_mul(own_scale)?
            .checked_add(other.bound.checked_mul(other_scale)?)?;
        Self::new(coeffs, bound).map(Self::reduced)
    }

    /// The row divided by the gcd of its coefficients and bound (same set).
    fn reduced(self) -> Self {
        let common = self
            .coeffs
            .values()
            .fold(self.bound.unsigned_abs(), |acc, coeff| {
                gcd(acc, coeff.unsigned_abs())
            });
        let Ok(divisor) = i64::try_from(common) else {
            return self;
        };
        if divisor <= 1 {
            return self;
        }
        // Exact: the divisor divides every coefficient and the bound.
        let divided: Option<BTreeMap<Var, i64>> = self
            .coeffs
            .iter()
            .map(|(var, coeff)| coeff.checked_div(divisor).map(|quotient| (*var, quotient)))
            .collect();
        match (divided, self.bound.checked_div(divisor)) {
            (Some(coeffs), Some(bound)) => Self { coeffs, bound },
            _ => self,
        }
    }

    /// The row with every occurrence of `from` renamed to `to` (`to` absent).
    fn renamed(&self, from: Var, to: Var) -> Self {
        Self {
            coeffs: self
                .coeffs
                .iter()
                .map(|(var, coeff)| (if *var == from { to } else { *var }, *coeff))
                .collect(),
            bound: self.bound,
        }
    }
}

/// Greatest common divisor (`gcd(0, 0) = 0`).
const fn gcd(mut left: u64, mut right: u64) -> u64 {
    while let Some(rest) = left.checked_rem(right) {
        left = right;
        right = rest;
    }
    left
}

/// The rows a predicate selects, and the others.
type Partition<T> = (Vec<T>, Vec<T>);

/// A conjunction of rows; `rows` empty means "nothing known".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Facts {
    /// The rows, ordered so iteration (and every LP built from it) is deterministic.
    pub(super) rows: BTreeSet<Row>,
}

impl Facts {
    /// Adds `row`. Returns `false` when the row is unsatisfiable on its own
    /// (`0 <= negative`), which makes the whole conjunction empty.
    pub(super) fn add(&mut self, row: Row) -> bool {
        if let Some(truth) = row.constant_truth() {
            return truth;
        }
        if self.rows.len() < MAX_ROWS {
            self.rows.insert(row.reduced());
        }
        true
    }

    /// Adds `lhs = rhs` for two affine forms given as `(coeffs, constant)`:
    /// `sum lhs + l0 = sum rhs + r0`. Returns `false` when it is unsatisfiable.
    pub(super) fn add_equality(&mut self, difference: &[(Var, i64)], constant: i64) -> bool {
        // difference + constant = 0, i.e. difference <= -constant and -difference <= constant.
        let Some(negated) = constant.checked_neg() else {
            return true;
        };
        let Some(negated_terms) = difference
            .iter()
            .map(|(var, coeff)| {
                coeff
                    .checked_neg()
                    .map(|negated_coeff| (*var, negated_coeff))
            })
            .collect::<Option<Vec<(Var, i64)>>>()
        else {
            return true;
        };
        let (Some(upper), Some(lower)) = (
            Row::new(difference.iter().copied(), negated),
            Row::new(negated_terms, constant),
        ) else {
            return true;
        };
        self.add(upper) && self.add(lower)
    }

    /// Projects `var` out (Fourier–Motzkin): the result describes exactly the
    /// states some value of `var` extends to a state of `self` (over the
    /// rationals). Returns `false` when a combination is unsatisfiable.
    pub(super) fn eliminate(&mut self, var: Var) -> bool {
        let (mentioning, kept): Partition<Row> = std::mem::take(&mut self.rows)
            .into_iter()
            .partition(|row| row.mentions(var));
        self.rows = kept.into_iter().collect();
        let (positive, negative): Partition<&Row> =
            mentioning.iter().partition(|row| row.coeff(var) > 0);
        if positive.len().saturating_mul(negative.len()) > MAX_COMBINATIONS {
            return true;
        }
        for upper in &positive {
            for lower in &negative {
                // c_u > 0, c_l < 0: (-c_l) * upper + c_u * lower cancels var.
                let Some(upper_scale) = lower.coeff(var).checked_neg() else {
                    continue;
                };
                let lower_scale = upper.coeff(var);
                if let Some(row) = upper.combine(upper_scale, lower, lower_scale)
                    && !self.add(row)
                {
                    return false;
                }
            }
        }
        true
    }

    /// Renames `from` to `to`; `to` must not occur.
    pub(super) fn rename(&mut self, from: Var, to: Var) {
        self.rows = self.rows.iter().map(|row| row.renamed(from, to)).collect();
    }

    /// Whether some row of `self` is syntactically at least as strong as `row`
    /// (same coefficients, bound no larger): an implication needing no LP.
    pub(super) fn has_at_least(&self, row: &Row) -> bool {
        self.rows
            .iter()
            .any(|own| own.coeffs == row.coeffs && own.bound <= row.bound)
    }

    /// The rows whose variables connect (through shared variables) to `seed`.
    ///
    /// An implication about `seed`'s variables only ever needs these: the
    /// other rows constrain disjoint variables, so dropping them leaves the
    /// projection onto `seed`'s variables unchanged unless they are
    /// infeasible, and infeasibility is never used to prove a site.
    pub(super) fn component(&self, seed: &Row) -> Vec<&Row> {
        let mut vars: BTreeSet<Var> = seed.coeffs.keys().copied().collect();
        let mut taken = vec![false; self.rows.len()];
        loop {
            let mut grew = false;
            for (row, done) in self.rows.iter().zip(taken.iter_mut()) {
                if !*done && row.coeffs.keys().any(|var| vars.contains(var)) {
                    *done = true;
                    vars.extend(row.coeffs.keys().copied());
                    grew = true;
                }
            }
            if !grew {
                break;
            }
        }
        self.rows
            .iter()
            .zip(taken)
            .filter_map(|(row, done)| done.then_some(row))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    //! Projection and normalization on small hand-checked conjunctions.

    use super::{Facts, Row};

    #[expect(
        clippy::expect_used,
        reason = "the test rows are small; overflow is a test bug"
    )]
    fn row(coeffs: &[(u32, i64)], bound: i64) -> Row {
        Row::new(coeffs.iter().copied(), bound).expect("small coefficients")
    }

    #[test]
    fn eliminating_a_middle_variable_keeps_the_transitive_bound() {
        // i - t <= -1, t - L <= 0  ==>  i - L <= -1.
        let mut facts = Facts::default();
        assert!(facts.add(row(&[(0, 1), (1, -1)], -1)));
        assert!(facts.add(row(&[(1, 1), (2, -1)], 0)));
        assert!(facts.eliminate(1));
        assert!(
            facts.has_at_least(&row(&[(0, 1), (2, -1)], -1)),
            "{facts:?}"
        );
        assert!(facts.rows.iter().all(|r| !r.mentions(1)));
    }

    #[test]
    fn contradictory_rows_are_reported() {
        // x <= 0 and -x <= -1 combine to 0 <= -1.
        let mut facts = Facts::default();
        assert!(facts.add(row(&[(0, 1)], 0)));
        assert!(facts.add(row(&[(0, -1)], -1)));
        assert!(!facts.eliminate(0));
    }

    #[test]
    fn rows_are_divided_by_their_common_divisor_only_exactly() {
        let mut facts = Facts::default();
        assert!(facts.add(row(&[(0, 2), (1, -2)], -4)));
        assert!(facts.has_at_least(&row(&[(0, 1), (1, -1)], -2)));
        // 2x <= 3 is NOT reduced to x <= 1 (that would need integrality).
        let mut odd = Facts::default();
        assert!(odd.add(row(&[(0, 2)], 3)));
        assert!(!odd.has_at_least(&row(&[(0, 1)], 1)));
    }
}
