//! Standalone LP certificate checks (`CONVENTIONS.md`, "LP outcome + certificates").
//!
//! Deliberately small: plain loops over [`Rat`], nothing from the solvers.

use crate::arith::Rat;

/// `sum_k u_k v_k`, written out here so the checker shares no helper with solvers.
fn inner(u: &[Rat], v: &[Rat]) -> Rat {
    let mut acc = Rat::zero();
    for (a, b) in u.iter().zip(v) {
        acc = acc + a * b;
    }
    acc
}

/// `A x` for `A` given by rows.
fn times(a: &[Vec<Rat>], x: &[Rat]) -> Vec<Rat> {
    a.iter().map(|row| inner(row, x)).collect()
}

/// `A^T y` for `A` given by rows with `n` columns.
fn transpose_times(a: &[Vec<Rat>], y: &[Rat], n: usize) -> Vec<Rat> {
    (0..n)
        .map(|j| {
            let column: Vec<Rat> = a.iter().map(|row| row[j].clone()).collect();
            inner(&column, y)
        })
        .collect()
}

/// Checks the shape of a problem and a candidate vector pair.
fn shapes(a: &[Vec<Rat>], b: &[Rat], c: &[Rat]) -> Result<(), String> {
    if a.len() != b.len() || a.iter().any(|row| row.len() != c.len()) {
        return Err("A, b, c have inconsistent dimensions".to_owned());
    }
    Ok(())
}

/// Checks `A x <= b`.
fn primal_feasible(a: &[Vec<Rat>], b: &[Rat], x: &[Rat]) -> Result<(), String> {
    if x.len() != a.first().map_or(x.len(), Vec::len) {
        return Err("x has the wrong length".to_owned());
    }
    for (i, (lhs, rhs)) in times(a, x).iter().zip(b).enumerate() {
        if lhs > rhs {
            return Err(format!("row {i}: A x = {lhs} > b = {rhs}"));
        }
    }
    Ok(())
}

/// Checks `y >= 0` with the right length.
fn nonnegative(y: &[Rat], m: usize) -> Result<(), String> {
    if y.len() != m {
        return Err("y has the wrong length".to_owned());
    }
    y.iter()
        .position(Rat::is_negative)
        .map_or(Ok(()), |i| Err(format!("y[{i}] = {} < 0", y[i])))
}

/// Optimal: `A x <= b; y >= 0; A^T y = c; b^T y = c^T x = value`.
///
/// # Errors
/// A description of the first violated condition.
pub fn check_optimal(
    a: &[Vec<Rat>],
    b: &[Rat],
    c: &[Rat],
    (x, y, value): (&[Rat], &[Rat], &Rat),
) -> Result<(), String> {
    shapes(a, b, c)?;
    primal_feasible(a, b, x)?;
    nonnegative(y, b.len())?;
    if transpose_times(a, y, c.len()) != c {
        return Err("A^T y != c".to_owned());
    }
    let primal = inner(c, x);
    let dual = inner(b, y);
    if primal != *value || dual != *value {
        return Err(format!("c^T x = {primal}, b^T y = {dual}, value = {value}"));
    }
    Ok(())
}

/// Infeasible: `y >= 0; A^T y = 0; b^T y < 0`.
///
/// # Errors
/// A description of the first violated condition.
pub fn check_infeasible(a: &[Vec<Rat>], b: &[Rat], c: &[Rat], y: &[Rat]) -> Result<(), String> {
    shapes(a, b, c)?;
    nonnegative(y, b.len())?;
    if transpose_times(a, y, c.len()).iter().any(|v| !v.is_zero()) {
        return Err("A^T y != 0".to_owned());
    }
    let value = inner(b, y);
    if !value.is_negative() {
        return Err(format!("b^T y = {value} is not negative"));
    }
    Ok(())
}

/// Implication (the affine form of Farkas' lemma): every `x` with `A x <= b`
/// satisfies `c^T x <= d`.
///
/// The certificate is a multiplier vector `y` with `y >= 0`, `A^T y = c` and
/// `b^T y <= d`; then `c^T x = y^T (A x) <= y^T b <= d` for every feasible `x`
/// (the first inequality needs `y >= 0`). This is the check a static analysis
/// runs before it trusts a fact an untrusted solver derived: it reads only the
/// multipliers, never the solver's primal point.
///
/// # Errors
/// A description of the first violated condition.
pub fn check_implication(
    a: &[Vec<Rat>],
    b: &[Rat],
    c: &[Rat],
    d: &Rat,
    y: &[Rat],
) -> Result<(), String> {
    shapes(a, b, c)?;
    nonnegative(y, b.len())?;
    if transpose_times(a, y, c.len()) != c {
        return Err("A^T y != c".to_owned());
    }
    let bound = inner(b, y);
    if bound > *d {
        return Err(format!("b^T y = {bound} > d = {d}"));
    }
    Ok(())
}

/// Unbounded: `A x <= b; A d <= 0; c^T d > 0`.
///
/// # Errors
/// A description of the first violated condition.
pub fn check_unbounded(
    a: &[Vec<Rat>],
    b: &[Rat],
    c: &[Rat],
    x: &[Rat],
    d: &[Rat],
) -> Result<(), String> {
    shapes(a, b, c)?;
    primal_feasible(a, b, x)?;
    if d.len() != c.len() {
        return Err("d has the wrong length".to_owned());
    }
    if let Some(i) = times(a, d).iter().position(Rat::is_positive) {
        return Err(format!("row {i}: A d > 0"));
    }
    if !inner(c, d).is_positive() {
        return Err("c^T d is not positive".to_owned());
    }
    Ok(())
}

/// Strict complementarity of an optimal pair: `(b - A x) + y > 0` componentwise.
///
/// Not part of the shared certificate format; the paper's Theorem 1 promises it.
///
/// # Errors
/// The first row where both the slack and the multiplier vanish.
pub fn check_strictly_complementary(
    a: &[Vec<Rat>],
    b: &[Rat],
    x: &[Rat],
    y: &[Rat],
) -> Result<(), String> {
    let lhs_all = times(a, x);
    if a.iter().any(|row| row.len() != x.len()) || lhs_all.len() != b.len() || b.len() != y.len() {
        return Err("strict complementarity: dimension mismatch between A, x, b and y".to_owned());
    }
    for (i, ((lhs, rhs), mult)) in lhs_all.iter().zip(b).zip(y).enumerate() {
        let slack = rhs - lhs;
        if !(slack + mult).is_positive() {
            return Err(format!("row {i}: slack and multiplier both zero"));
        }
    }
    Ok(())
}

/// Rank by plain rational Gaussian elimination (independent of `linalg`).
fn rank(rows: &[Vec<Rat>]) -> usize {
    let mut m: Vec<Vec<Rat>> = rows.to_vec();
    let ncols = m.first().map_or(0, Vec::len);
    let mut r = 0;
    for col in 0..ncols {
        let Some(p) = (r..m.len()).find(|&i| !m[i][col].is_zero()) else {
            continue;
        };
        m.swap(r, p);
        for i in r + 1..m.len() {
            let f = &m[i][col] / &m[r][col];
            let pivot = m[r].clone();
            for (entry, top) in m[i].iter_mut().zip(&pivot) {
                *entry = &*entry - &(&f * top);
            }
        }
        r += 1;
    }
    r
}

/// Checks an LP outcome in the shared JSON form (Agent A's `check_lp`), including
/// `|supp y| <= rank A + 1` for infeasibility and strict complementarity when the
/// outcome claims it.
///
/// # Errors
/// Every violated condition.
pub fn check_lp(
    inst: &crate::json::LpInstance,
    out: &crate::json::LpResult,
) -> Result<(), Vec<String>> {
    use crate::json::LpResult;
    if inst.a.len() != inst.m || inst.c.len() != inst.n {
        return Err(vec!["shape mismatch".to_owned()]);
    }
    let (a, b, c) = (&inst.a, &inst.b, &inst.c);
    let result = match out {
        LpResult::Optimal {
            x,
            y,
            value,
            strictly_complementary,
        } => check_optimal(a, b, c, (x, y, value)).and_then(|()| {
            if *strictly_complementary {
                check_strictly_complementary(a, b, x, y)
            } else {
                Ok(())
            }
        }),
        LpResult::Infeasible { y } => check_infeasible(a, b, c, y).and_then(|()| {
            let support = y.iter().filter(|v| !v.is_zero()).count();
            let bound = rank(a) + 1;
            if support > bound {
                Err(format!("|supp y| = {support} > rank A + 1 = {bound}"))
            } else {
                Ok(())
            }
        }),
        LpResult::Unbounded { x, d } => check_unbounded(a, b, c, x, d),
    };
    result.map_err(|e| vec![e])
}

#[cfg(test)]
mod tests {
    //! The implication check on hand-made certificates, including the ones a
    //! checker that skipped a condition would wrongly accept.

    use super::check_implication;
    use crate::arith::Rat;

    /// `x <= 5` and `-x <= 0` as rows.
    fn box_rows() -> (Vec<Vec<Rat>>, Vec<Rat>) {
        (
            vec![vec![Rat::int(1)], vec![Rat::int(-1)]],
            vec![Rat::int(5), Rat::int(0)],
        )
    }

    #[test]
    fn a_valid_multiplier_proves_the_implication() {
        let (a, b) = box_rows();
        // 0 <= x <= 5 implies x <= 7: y = (1, 0), b^T y = 5 <= 7.
        assert_eq!(
            check_implication(
                &a,
                &b,
                &[Rat::int(1)],
                &Rat::int(7),
                &[Rat::int(1), Rat::int(0)]
            ),
            Ok(())
        );
    }

    #[test]
    fn a_negative_multiplier_is_rejected() {
        // x <= 5 does NOT imply -x <= -3 (x = 0 is feasible), yet y = -1 gives
        // A^T y = -1 = c and b^T y = -5 <= -3. Only `y >= 0` refuses it.
        let a = vec![vec![Rat::int(1)]];
        let b = vec![Rat::int(5)];
        let verdict = check_implication(&a, &b, &[Rat::int(-1)], &Rat::int(-3), &[Rat::int(-1)]);
        assert!(
            verdict.is_err(),
            "negative multiplier accepted: {verdict:?}"
        );
    }

    #[test]
    fn a_wrong_combination_or_a_weak_bound_is_rejected() {
        let (a, b) = box_rows();
        // A^T y = 2 != c = 1.
        assert!(
            check_implication(
                &a,
                &b,
                &[Rat::int(1)],
                &Rat::int(10),
                &[Rat::int(2), Rat::int(0)]
            )
            .is_err()
        );
        // b^T y = 5 > d = 4: x <= 4 does not follow from x <= 5.
        assert!(
            check_implication(
                &a,
                &b,
                &[Rat::int(1)],
                &Rat::int(4),
                &[Rat::int(1), Rat::int(0)]
            )
            .is_err()
        );
        // Wrong multiplier count.
        assert!(check_implication(&a, &b, &[Rat::int(1)], &Rat::int(5), &[Rat::int(1)]).is_err());
    }
}
