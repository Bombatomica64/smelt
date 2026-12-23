//! A second look at what the range analysis concluded.
//!
//! The analysis is large: it iterates, widens, narrows and refines. This module
//! takes only its conclusions and asks whether they hold together, in one pass
//! over the body and with none of the rules:
//!
//! * the claimed states are closed: what holds before a statement gives what is
//!   claimed after it, along every edge;
//! * each operator is run as JavaScript runs it, in `f64`, on the corners of
//!   its operands' ranges, and the result has to be what is claimed: in range,
//!   whole, and not `-0`;
//! * the integer code of its form is run on the same corners, and has to give
//!   the same number without leaving its Rust type;
//! * a guard has to let through each pair of corners for which it holds.
//!
//! Corners do not prove a rule. The proofs do (`proofs/src/Int32.antt`,
//! `proofs/src/Integers.antt`). They catch a slip in the Rust that follows them.

use std::collections::HashMap;

use smelt_hir::{BinOp, IntWidth};

use super::operations::{self, Form};
use super::{Analysis, Definition, Definitions, EXACT_LIMIT, Forms, Guard, Interval, State, Value};
use crate::{LocalId, Operand, Rvalue, Statement};

/// The conclusions about one body.
pub(super) struct Claims<'body> {
    /// The state on entry to each block.
    pub(super) states: &'body [State],
    /// Each candidate's definition sites.
    pub(super) definitions: &'body Definitions,
    /// Per retyped local, the range of all its values.
    pub(super) hulls: &'body HashMap<LocalId, Interval>,
    /// The integer code of each definition.
    pub(super) forms: &'body Forms,
    /// The retyped locals.
    pub(super) widths: &'body HashMap<LocalId, IntWidth>,
}

/// What is wrong with a claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Defect {
    /// An edge from this block brings a state that its target does not claim.
    Edge(usize),
    /// A guard at the end of this block cuts off a pair for which it holds.
    Guard(usize),
    /// A definition gives a value outside its local's range.
    Value(Definition),
    /// A definition's integer code differs from JavaScript.
    Code(Definition),
    /// A `usize` local may be negative, or a retyped local has no range.
    Width(LocalId),
}

impl Claims<'_> {
    /// The first claim about the body that does not hold.
    pub(super) fn defect(&self, analysis: &Analysis<'_>) -> Option<Defect> {
        self.width_defect()
            .or_else(|| self.edge_defect(analysis))
            .or_else(|| self.definition_defect(analysis))
    }

    /// Checks that each width holds the range of its local.
    fn width_defect(&self) -> Option<Defect> {
        self.widths.iter().find_map(|(local, width)| {
            let holds = self.hulls.get(local).is_some_and(|hull| {
                hull.lo.zip(hull.hi).is_some_and(|(lo, hi)| {
                    in_width(*width, lo) && in_width(*width, hi) && hi <= EXACT_LIMIT
                })
            });
            (!holds).then_some(Defect::Width(*local))
        })
    }

    /// Checks that the claims are closed under the entry and every edge.
    fn edge_defect(&self, analysis: &Analysis<'_>) -> Option<Defect> {
        let entry = Some(analysis.initial_state());
        if !covers(self.states.get(analysis.entry)?, &entry) {
            return Some(Defect::Edge(analysis.entry));
        }
        self.states.iter().enumerate().find_map(|(block, state)| {
            state.as_ref()?;
            if !guard_keeps_corners(analysis, block, state) {
                return Some(Defect::Guard(block));
            }
            analysis
                .edge_states(block, state)
                .into_iter()
                .any(|(target, edge)| {
                    self.states
                        .get(target)
                        .is_none_or(|claimed| !covers(claimed, &edge))
                })
                .then_some(Defect::Edge(block))
        })
    }

    /// Checks each definition of a retyped local that can run.
    fn definition_defect(&self, analysis: &Analysis<'_>) -> Option<Defect> {
        self.widths.iter().find_map(|(local, width)| {
            let hull = self.hulls.get(local)?;
            self.definitions.get(local)?.iter().find_map(|site| {
                let mut state = self.states.get(site.block)?.clone()?;
                let statements = &analysis.blocks.get(site.block)?.statements;
                for earlier in statements.get(..site.statement)? {
                    analysis.apply(earlier, &mut state);
                }
                let (Statement::Assign { value, .. } | Statement::AssignPlace { value, .. }) =
                    statements.get(site.statement)?
                else {
                    return Some(Defect::Value(*site));
                };
                let form = *self.forms.get(site)?;
                let operands: Vec<Vec<i128>> =
                    operations::operands(value, form, analysis.quotients)
                        .into_iter()
                        .map(|operand| corners(analysis.operand_value(operand, &state)))
                        .collect();
                self.run_corners(*site, value, form, *width, *hull, &operands)
            })
        })
    }

    /// Runs one definition on the corners of its operands.
    fn run_corners(
        &self,
        site: Definition,
        value: &Rvalue,
        form: Form,
        width: IntWidth,
        hull: Interval,
        operands: &[Vec<i128>],
    ) -> Option<Defect> {
        let within = |result: f64| {
            result.fract() == 0.0
                && !(result == 0.0 && result.is_sign_negative())
                && hull.lo.is_none_or(|lo| double(lo) <= result)
                && hull.hi.is_none_or(|hi| result <= double(hi))
        };
        let pairs = match operands {
            [only] => only.iter().map(|value| (*value, 0)).collect::<Vec<_>>(),
            [left, right] => left
                .iter()
                .flat_map(|a| right.iter().map(move |b| (*a, *b)))
                .collect(),
            _ => Vec::new(),
        };
        for (a, b) in pairs {
            let expected = expected(form, value, a, b);
            if !within(expected) {
                return Some(Defect::Value(site));
            }
            let source = match value {
                Rvalue::Binary { op, .. } => Some(*op),
                _ => None,
            };
            let found = emitted(form, source, width, a, b);
            if form != Form::Number
                && found.is_none_or(|found| double(found) != expected || !in_width(width, found))
            {
                return Some(Defect::Code(site));
            }
        }
        None
    }
}

/// What JavaScript gives for the definition `value` on the operands `a` and `b`.
#[expect(clippy::float_arithmetic, reason = "JavaScript divides doubles")]
pub(super) fn expected(form: Form, value: &Rvalue, a: i128, b: i128) -> f64 {
    match (form, value) {
        (Form::Quotient, _) => (double(a) / double(b)).floor(),
        (_, Rvalue::Binary { op, .. }) => javascript(*op, double(a), double(b)),
        _ => double(a),
    }
}

/// Whether every value of the state `inner` is one of `outer`.
fn covers(outer: &State, inner: &State) -> bool {
    match (outer, inner) {
        (_, None) => true,
        (None, Some(_)) => false,
        (Some(outer), Some(inner)) => {
            outer
                .iter()
                .zip(inner)
                .all(|(outer, inner)| match (outer, inner) {
                    (_, None) => true,
                    (None, Some(_)) => false,
                    (Some(outer), Some(inner)) => outer.contains(*inner),
                })
        }
    }
}

/// Whether both edges of the guard that ends `block` keep the pairs of corners
/// for which they are taken.
fn guard_keeps_corners(analysis: &Analysis<'_>, block: usize, entry: &State) -> bool {
    let Some(cond) = analysis.blocks.get(block).and_then(|data| {
        if let Some(crate::Terminator::Switch { cond, .. }) = &data.terminator {
            return Some(cond);
        }
        None
    }) else {
        return true;
    };
    let Some(guard) = analysis.guard(block, cond) else {
        return true;
    };
    let exit = analysis.exit_state(block, entry);
    let Some(state) = &exit else {
        return true;
    };
    let sides = [&guard.lhs, &guard.rhs].map(|operand| analysis.operand_value(operand, state));
    let [left, right] = sides.map(corners);
    [true, false].into_iter().all(|sense| {
        let refined = analysis.refine(&exit, &guard, sense);
        let kept = |operand: &Operand, value: i128| {
            refined.as_ref().is_some_and(|refined| {
                analysis
                    .operand_value(operand, refined)
                    .is_none_or(|claimed| {
                        !claimed.whole
                            || (claimed.range.lo.is_none_or(|lo| lo <= value)
                                && claimed.range.hi.is_none_or(|hi| value <= hi))
                    })
            })
        };
        left.iter().all(|a| {
            right.iter().all(|b| {
                !can_meet(&guard, *a, *b)
                    || compares(guard.op, *a, *b) != (sense != guard.negated)
                    || (kept(&guard.lhs, *a) && kept(&guard.rhs, *b))
            })
        })
    })
}

/// Whether the sides of `guard` can be `a` and `b` in one run. Two sides that
/// are the same local, each plus a constant, differ by those constants.
fn can_meet(guard: &Guard, a: i128, b: i128) -> bool {
    let origin = |operand: &Operand, value: i128| {
        let local = operand.local()?;
        let found = guard.offsets.iter().find(|(sum, ..)| *sum == local);
        Some(found.map_or((local, value), |(_, base, offset)| {
            (*base, value.saturating_sub(*offset))
        }))
    };
    match (origin(&guard.lhs, a), origin(&guard.rhs, b)) {
        (Some((left, x)), Some((right, y))) => left != right || x == y,
        _ => true,
    }
}

/// Whether `a op b` holds.
fn compares(op: BinOp, a: i128, b: i128) -> bool {
    match op {
        BinOp::Lt => a < b,
        BinOp::Lte => a <= b,
        BinOp::Gt => a > b,
        BinOp::Gte => a >= b,
        op if op.is_negated_equality() => a != b,
        _ => a == b,
    }
}

/// The values of a whole number at which a rule can go wrong: its ends, the
/// values next to them, and those around 0, 2^31 and 2^32.
fn corners(value: Option<Value>) -> Vec<i128> {
    let Some(range) = value.and_then(Value::whole_range) else {
        return Vec::new();
    };
    let mut values: Vec<i128> = [range.lo, range.hi, 0, 1 << 31, -(1 << 31), 1 << 32]
        .into_iter()
        .flat_map(|at| [at.saturating_sub(1), at, at.saturating_add(1)])
        .filter(|at| range.lo <= *at && *at <= range.hi)
        .collect();
    values.sort_unstable();
    values.dedup();
    values
}

/// `value` as JavaScript holds it.
#[expect(
    clippy::as_conversions,
    clippy::cast_precision_loss,
    reason = "every value checked is within 2^53"
)]
const fn double(value: i128) -> f64 {
    value as f64
}

/// JavaScript's `ToInt32`.
#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "this is the conversion of the specification"
)]
fn to_int32(value: f64) -> i32 {
    value.trunc().rem_euclid(4_294_967_296.0) as u32 as i32
}

/// What JavaScript gives for `x op y`.
#[expect(
    clippy::float_arithmetic,
    clippy::wildcard_enum_match_arm,
    reason = "JavaScript computes in doubles; an operator that is never integral gives NaN, which no claim admits"
)]
fn javascript(op: BinOp, x: f64, y: f64) -> f64 {
    let (m, n) = (to_int32(x), to_int32(y));
    let count = n.cast_unsigned();
    match op {
        BinOp::Add => x + y,
        BinOp::Sub => x - y,
        BinOp::Mul => x * y,
        BinOp::Rem => x % y,
        BinOp::BitAnd => f64::from(m & n),
        BinOp::BitOr => f64::from(m | n),
        BinOp::BitXor => f64::from(m ^ n),
        BinOp::Shl => f64::from(m.wrapping_shl(count)),
        BinOp::Shr => f64::from(m.wrapping_shr(count)),
        BinOp::UShr => f64::from(m.cast_unsigned().wrapping_shr(count)),
        BinOp::IMul => f64::from(m.wrapping_mul(n)),
        _ => f64::NAN,
    }
}

/// Whether a local of `width` can hold `value`.
fn in_width(width: IntWidth, value: i128) -> bool {
    match width {
        IntWidth::Usize => value >= 0 && i64::try_from(value).is_ok(),
        IntWidth::I64 => i64::try_from(value).is_ok(),
        IntWidth::I32 => i32::try_from(value).is_ok(),
    }
}

/// What the emitted code gives for the operands `a` and `b`; `None` where Rust
/// would panic, or an operand does not fit.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the emitter renders no other operator between integers"
)]
fn emitted(form: Form, source: Option<BinOp>, width: IntWidth, a: i128, b: i128) -> Option<i128> {
    let shifted = |value: i128, count: Option<i64>, left: bool| {
        let count = count.map_or(b, i128::from);
        let count = u32::try_from(count).ok().filter(|count| *count < 64)?;
        if left {
            value.checked_mul(1_i128.checked_shl(count)?)
        } else {
            value.checked_shr(count)
        }
    };
    if form.shares_width() && !in_width(width, a) {
        return None;
    }
    match form {
        Form::Plain => Some(a),
        Form::Quotient => a.checked_div(b),
        Form::Unsigned { count } => shifted(a & 0xffff_ffff, count, false),
        Form::Direct { op, count } => {
            // `a + -1` on a `usize` is written `a - 1`.
            let steps = matches!(op, BinOp::Add | BinOp::Sub);
            if !steps && count.is_none() && !in_width(width, b) {
                return None;
            }
            match op {
                BinOp::Add => a.checked_add(b),
                BinOp::Sub => a.checked_sub(b),
                BinOp::Mul => a.checked_mul(b),
                BinOp::Rem => a.checked_rem(b),
                BinOp::BitAnd => Some(a & b),
                BinOp::BitOr => Some(a | b),
                BinOp::BitXor => Some(a ^ b),
                BinOp::Shl => shifted(a, count, true),
                BinOp::Shr => shifted(a, count, false),
                _ => None,
            }
        }
        Form::Int32 => {
            let word = |value: i128| {
                let low = u32::try_from(value & 0xffff_ffff).ok()?;
                Some(low.cast_signed())
            };
            let (m, n) = (word(a)?, word(b)?);
            Some(i128::from(match source? {
                BinOp::BitAnd => m & n,
                BinOp::BitOr => m | n,
                BinOp::BitXor => m ^ n,
                BinOp::Shl => m.wrapping_shl(n.cast_unsigned()),
                BinOp::Shr => m.wrapping_shr(n.cast_unsigned()),
                BinOp::IMul => m.wrapping_mul(n),
                _ => return None,
            }))
        }
        Form::Number => None,
    }
}
