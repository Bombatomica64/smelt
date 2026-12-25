//! Operators that make a number that is not negative no larger: `a % b`,
//! `Math.floor(a / b)`, `a >> b` and `a & b` between machine integers.
//!
//! None is a difference bound. Where the operands have the right signs, the
//! result lies between 0 and an operand, and that is two of them. The model is
//! `Shrink` in `proofs/src`, and each function here names its counterpart.

use smelt_hir::BinOp;

use super::zone::{Bound, Fact, Reached, Var, ZERO, Zone, fact, plus};

/// A variable plus a constant (the model's `Operand`).
pub(super) type Operand = (Var, i64);

/// The operator of `x = a op b`. `IntegerRange` leaves one between integers only
/// where Rust's own gives what JavaScript's does, or on `i32`s that wrap alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Operation {
    /// `a % b`.
    Remainder,
    /// `a / b`, rounded toward 0.
    Quotient,
    /// `a >> b`, which keeps the sign.
    Shift,
    /// `a & b`.
    Mask,
}

impl Operation {
    /// The operation `op` is, if it is one of them.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only the listed operators have a rule; any other or future one says nothing"
    )]
    pub(super) const fn of(op: BinOp) -> Option<Self> {
        match op {
            BinOp::Rem => Some(Self::Remainder),
            BinOp::Div => Some(Self::Quotient),
            BinOp::Shr => Some(Self::Shift),
            BinOp::BitAnd => Some(Self::Mask),
            _ => None,
        }
    }

    /// The operands, some less one, that the result is not above (the model's
    /// `limits`). Where there is one, the result is not negative either.
    fn limits(self, zone: &Zone, left: Operand, right: Operand) -> Vec<Operand> {
        match self {
            Self::Remainder | Self::Quotient
                if !at_least(zone, left, 0) || !at_least(zone, right, 1) =>
            {
                Vec::new()
            }
            Self::Remainder => {
                let below = right.1.checked_sub(1).map(|offset| (right.0, offset));
                std::iter::once(left).chain(below).collect()
            }
            Self::Quotient => vec![left],
            Self::Shift => std::iter::once(left)
                .filter(|operand| at_least(zone, *operand, 0))
                .collect(),
            Self::Mask => [left, right]
                .into_iter()
                .filter(|operand| at_least(zone, *operand, 0))
                .collect(),
        }
    }
}

/// Whether `least <= operand` (the model's `at_least`).
fn at_least(zone: &Zone, (var, offset): Operand, least: i64) -> bool {
    offset
        .checked_sub(least)
        .is_some_and(|most| zone.implies(ZERO, var, most))
}

/// Whether `operand <= most`.
fn at_most(zone: &Zone, (var, offset): Operand, most: i64) -> bool {
    most.checked_sub(offset)
        .is_some_and(|bound| zone.implies(var, ZERO, bound))
}

/// `var = left operation right` (the model's `shrink`).
pub(super) fn shrink(
    zone: &mut Zone,
    var: Var,
    operation: Operation,
    left: Operand,
    right: Operand,
) -> Reached {
    let mut limits = operation.limits(zone, left, right);
    // A limit on `var` itself is about the value it had: it has to be the one
    // that `var` moves from.
    limits.sort_by_key(|(limit, _)| *limit != var);
    let Some(((from, offset), others)) = limits.split_first() else {
        zone.forget(var);
        return Ok(());
    };
    zone.assign(var, *from, Some(*offset), None)?;
    zone.assume(fact(ZERO, var, Some(0)))?;
    others
        .iter()
        .filter(|(limit, _)| *limit != var)
        .try_for_each(|(limit, most)| zone.assume(fact(var, *limit, Some(*most))))
}

/// What `var = left + right >> 1`, or `(left + right) / 2`, adds to what
/// [`shrink`] says: the half lies between the two, and where one is at most `g`
/// above the other, it is at most half of `g` above that one (the model's `halve`,
/// in `Halve`). `/` rounds toward 0, which is down only for a sum that is not
/// negative.
pub(super) fn middle(
    zone: &Zone,
    var: Var,
    operation: Operation,
    left: Operand,
    right: Operand,
) -> Vec<Fact> {
    if operation == Operation::Quotient && !(at_least(zone, left, 0) && at_least(zone, right, 0)) {
        return Vec::new();
    }
    let half = |bound: Bound| bound.map(|value| value.div_euclid(2));
    let negated = |bound: Bound| bound.and_then(i64::checked_neg);
    [(left, right), (right, left)]
        .into_iter()
        .flat_map(|((upper, above), (lower, below))| {
            // `upper + above - (lower + below) <= gap`.
            let gap = plus(zone.bound(upper, lower), above.checked_sub(below));
            [
                fact(var, lower, plus(half(gap), Some(below))),
                fact(
                    upper,
                    var,
                    plus(negated(half(negated(gap))), above.checked_neg()),
                ),
            ]
        })
        // What `var` was before is no more.
        .filter(|known| known.left != known.right)
        .collect()
}

/// `var` is the low 32 bits of `operand`, read with their sign: the same number
/// where that is an int32 (the model's `cut`).
pub(super) fn cut(zone: &mut Zone, var: Var, operand: Operand) -> Reached {
    let is_int32 =
        at_least(zone, operand, i64::from(i32::MIN)) && at_most(zone, operand, i64::from(i32::MAX));
    if is_int32 {
        return zone.assign(var, operand.0, Some(operand.1), operand.1.checked_neg());
    }
    zone.forget(var);
    Ok(())
}
