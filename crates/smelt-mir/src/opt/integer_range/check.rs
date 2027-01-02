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
use super::related::Known;
use super::{
    Analysis, Definition, Definitions, EXACT_LIMIT, Forms, Guard, Hulls, Interval, Related, State,
    Value, defined_value,
};
use crate::{LocalId, Operand, Rvalue};

/// The conclusions about one body.
pub(super) struct Claims<'body> {
    /// The state on entry to each block.
    pub(super) states: &'body [State],
    /// Each candidate's definition sites.
    pub(super) definitions: &'body Definitions,
    /// Per retyped local, the range of all its values.
    pub(super) hulls: &'body Hulls,
    /// The integer code of each definition.
    pub(super) forms: &'body Forms,
    /// The retyped locals.
    pub(super) widths: &'body HashMap<LocalId, IntWidth>,
    /// The differences that some of the ranges rest on.
    pub(super) related: Option<&'body Related>,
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
    /// A difference is about a local that may hold no exact integer.
    Relation(LocalId),
}

impl Claims<'_> {
    /// The first claim about the body that does not hold.
    pub(super) fn defect(&self, analysis: &Analysis<'_>) -> Option<Defect> {
        self.width_defect()
            .or_else(|| self.relation_defect())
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

    /// Checks that the differences are only about locals whose every value, given
    /// them, is an exact integer.
    fn relation_defect(&self) -> Option<Defect> {
        self.related?
            .integers
            .iter()
            .find(|local| !self.hulls.get(local).is_some_and(|hull| hull.is_bounded()))
            .map(|local| Defect::Relation(*local))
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
                let entry = self.states.get(site.block)?.clone()?;
                let mut known = Known::at(site.block, entry, self.related);
                let statements = &analysis.blocks.get(site.block)?.statements;
                for earlier in statements.get(..site.statement)? {
                    analysis.advance(earlier, &mut known, self.related);
                }
                let mut state = analysis.values_at(&known, self.related);
                if let Some(statement) = statements.get(site.statement) {
                    analysis.before(statement, &mut state);
                }
                let Some(value) = defined_value(analysis.blocks, *site) else {
                    return Some(Defect::Value(*site));
                };
                let form = *self.forms.get(site)?;
                let operands: Vec<Vec<i128>> =
                    operations::operands(value, form, analysis.quotients)
                        .into_iter()
                        .map(|operand| corners(analysis.operand_value(operand, &state)))
                        .collect();
                run_corners(value, form, *width, *hull, &operands).map(|defect| defect(*site))
            })
        })
    }
}

/// The defect of a definition, given where it is.
type DefectAt = fn(Definition) -> Defect;

/// Runs one definition on the corners of its operands, and says what is wrong
/// with it.
fn run_corners(
    value: &Rvalue,
    form: Form,
    width: IntWidth,
    hull: Interval,
    operands: &[Vec<i128>],
) -> Option<DefectAt> {
    let within = |result: f64| {
        result.fract() == 0.0_f64
            && !(result == 0.0_f64 && result.is_sign_negative())
            && hull.lo.is_none_or(|lo| double(lo) <= result)
            && hull.hi.is_none_or(|hi| result <= double(hi))
    };
    let pairs = match operands {
        [only] => only.iter().map(|corner| (*corner, 0_i128)).collect(),
        [lefts, rights] => lefts
            .iter()
            .flat_map(|left| rights.iter().map(move |right| (*left, *right)))
            .collect(),
        _ => Vec::new(),
    };
    let source = if let Rvalue::Binary { op, .. } = value {
        Some(*op)
    } else {
        None
    };
    for (left, right) in pairs {
        let wanted = expected(form, value, left, right);
        if !within(wanted) {
            return Some(Defect::Value);
        }
        // `wanted` is not `-0`, so equal numbers have equal bits.
        let is_right =
            |found: i128| double(found).to_bits() == wanted.to_bits() && in_width(width, found);
        if form != Form::Number && !emitted(form, source, width, left, right).is_some_and(is_right)
        {
            return Some(Defect::Code);
        }
    }
    None
}

/// What JavaScript gives for the definition `value` on the operands `left` and
/// `right`.
#[expect(clippy::float_arithmetic, reason = "JavaScript divides doubles")]
pub(super) fn expected(form: Form, value: &Rvalue, left: i128, right: i128) -> f64 {
    match (form, value) {
        (Form::Quotient, _) => (double(left) / double(right)).floor(),
        (_, Rvalue::Binary { op, .. }) => javascript(*op, double(left), double(right)),
        _ => double(left),
    }
}

/// Whether every value of the state `inner` is one of `outer`.
fn covers(outer: &State, inner: &State) -> bool {
    match (outer, inner) {
        (_, None) => true,
        (None, Some(_)) => false,
        (Some(claimed), Some(given)) => claimed.iter().zip(given).all(|pair| match pair {
            (_, None) => true,
            (None, Some(_)) => false,
            (Some(all), Some(some)) => all.contains(*some),
        }),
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
    let [lefts, rights] = sides.map(corners);
    [true, false].into_iter().all(|sense| {
        let refined = analysis.refine(&exit, &guard, sense);
        let kept = |operand: &Operand, value: i128| {
            refined.as_ref().is_some_and(|after| {
                analysis
                    .operand_value(operand, after)
                    .is_none_or(|claimed| {
                        !claimed.whole
                            || (claimed.range.lo.is_none_or(|lo| lo <= value)
                                && claimed.range.hi.is_none_or(|hi| value <= hi))
                    })
            })
        };
        lefts.iter().all(|left| {
            rights.iter().all(|right| {
                !can_meet(&guard, *left, *right)
                    || compares(guard.op, *left, *right) != (sense != guard.negated)
                    || (kept(&guard.lhs, *left) && kept(&guard.rhs, *right))
            })
        })
    })
}

/// Whether the sides of `guard` can be `left` and `right` in one run. Two sides that
/// are the same local, each plus a constant, differ by those constants.
fn can_meet(guard: &Guard, left: i128, right: i128) -> bool {
    let origin = |operand: &Operand, value: i128| {
        let local = operand.local()?;
        let found = guard.offsets.iter().find(|(sum, ..)| *sum == local);
        Some(found.map_or((local, value), |(_, base, offset)| {
            (*base, value.saturating_sub(*offset))
        }))
    };
    match (origin(&guard.lhs, left), origin(&guard.rhs, right)) {
        (Some((left_base, left_start)), Some((right_base, right_start))) => {
            left_base != right_base || left_start == right_start
        }
        _ => true,
    }
}

/// Whether `left op right` holds.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "a guard is a comparison, and what is not an order is an equality"
)]
const fn compares(op: BinOp, left: i128, right: i128) -> bool {
    match op {
        BinOp::Lt => left < right,
        BinOp::Lte => left <= right,
        BinOp::Gt => left > right,
        BinOp::Gte => left >= right,
        _ => (left == right) != op.is_negated_equality(),
    }
}

/// Where a rule can change its answer.
const EDGES: [i128; 4] = [0, 1 << 31, -(1 << 31), 1 << 32];

/// The values of a whole number at which a rule can go wrong: its ends, those of
/// [`EDGES`] it contains, and the values next to them.
fn corners(value: Option<Value>) -> Vec<i128> {
    let Some(range) = value.and_then(Value::whole_range) else {
        return Vec::new();
    };
    let mut values: Vec<i128> = [range.lo, range.hi]
        .into_iter()
        .chain(EDGES)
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
    (value.trunc().rem_euclid(4_294_967_296.0) as u32).cast_signed()
}

/// What JavaScript gives for `left op right`.
#[expect(
    clippy::float_arithmetic,
    clippy::wildcard_enum_match_arm,
    reason = "JavaScript computes in doubles; an operator that is never integral gives NaN, which no claim admits"
)]
fn javascript(op: BinOp, left: f64, right: f64) -> f64 {
    let (word, other) = (to_int32(left), to_int32(right));
    let count = other.cast_unsigned();
    match op {
        BinOp::Add => left + right,
        BinOp::Sub => left - right,
        BinOp::Mul => left * right,
        BinOp::Rem => left % right,
        BinOp::BitAnd => f64::from(word & other),
        BinOp::BitOr => f64::from(word | other),
        BinOp::BitXor => f64::from(word ^ other),
        BinOp::Shl => f64::from(word.wrapping_shl(count)),
        BinOp::Shr => f64::from(word.wrapping_shr(count)),
        BinOp::UShr => f64::from(word.cast_unsigned().wrapping_shr(count)),
        BinOp::IMul => f64::from(word.wrapping_mul(other)),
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

/// What the emitted code gives for the operands `left` and `right`; `None` where
/// Rust would panic, or an operand does not fit.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the emitter renders no other operator between integers"
)]
fn emitted(
    form: Form,
    source: Option<BinOp>,
    width: IntWidth,
    left: i128,
    right: i128,
) -> Option<i128> {
    let bits = |constant: Option<i64>| {
        u32::try_from(constant.map_or(right, i128::from))
            .ok()
            .filter(|bits| *bits < 64)
    };
    if form.shares_width() && !in_width(width, left) {
        return None;
    }
    match form {
        Form::Plain => Some(left),
        Form::Quotient => left.checked_div(right),
        Form::Unsigned { count } => (left & 0xffff_ffff).checked_shr(bits(count)?),
        Form::Direct { op, count } => {
            // `a + -1` on a `usize` is written `a - 1`.
            let steps = matches!(op, BinOp::Add | BinOp::Sub);
            if !steps && count.is_none() && !in_width(width, right) {
                return None;
            }
            match op {
                BinOp::Add => left.checked_add(right),
                BinOp::Sub => left.checked_sub(right),
                BinOp::Mul => left.checked_mul(right),
                BinOp::Rem => left.checked_rem(right),
                BinOp::BitAnd => Some(left & right),
                BinOp::BitOr => Some(left | right),
                BinOp::BitXor => Some(left ^ right),
                BinOp::Shl => left.checked_mul(1_i128.checked_shl(bits(count)?)?),
                BinOp::Shr => left.checked_shr(bits(count)?),
                _ => None,
            }
        }
        Form::Int32 => {
            let low = |value: i128| {
                let low_bits = u32::try_from(value & 0xffff_ffff).ok()?;
                Some(low_bits.cast_signed())
            };
            let (word, other) = (low(left)?, low(right)?);
            Some(i128::from(match source? {
                BinOp::BitAnd => word & other,
                BinOp::BitOr => word | other,
                BinOp::BitXor => word ^ other,
                BinOp::Shl => word.wrapping_shl(other.cast_unsigned()),
                BinOp::Shr => word.wrapping_shr(other.cast_unsigned()),
                BinOp::IMul => word.wrapping_mul(other),
                _ => return None,
            }))
        }
        Form::Number => None,
    }
}
