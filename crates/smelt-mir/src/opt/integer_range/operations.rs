//! Which value an operator gives, and which integer code computes it.
//!
//! [`arithmetic`](super::arithmetic) says what range a result has. This module
//! applies it to a MIR operator and picks the [`Form`] of the emitted code. A
//! form is chosen from ranges alone, so it is right wherever the ranges are.

use std::collections::HashMap;

use smelt_hir::{BinOp, NumericRoundOp};

use super::arithmetic::Range;
use super::{Candidates, Value, integral_constant, is_integer_operand};
use crate::{BasicBlock, Constant, LocalDecl, LocalId, LocalKind, Operand, Rvalue, Statement};

/// The integer code of one definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Form {
    /// A copy, a constant or a length.
    Plain,
    /// `a op b` on the group's own integers. For a shift by a constant, `count`
    /// is the constant modulo 32.
    Direct {
        /// The Rust operator; not always the source's (`Math.imul` may be `*`).
        op: BinOp,
        /// The count of a shift, when it is a constant.
        count: Option<i64>,
    },
    /// `(a & 4294967295) >> b`: `>>>` of an integer that may be negative.
    Unsigned {
        /// The count, when it is a constant.
        count: Option<i64>,
    },
    /// `a op b` on `i32`s, which wrap as JavaScript's do.
    Int32,
    /// `Math.floor(a / b)` as an integer division.
    Quotient,
    /// JavaScript's operator on `number`s, whose result is cast to the integer.
    Number,
}

impl Form {
    /// Whether the operands are read as integers of the destination's width.
    pub(super) const fn shares_width(self) -> bool {
        matches!(
            self,
            Self::Plain | Self::Direct { .. } | Self::Unsigned { .. } | Self::Quotient
        )
    }

    /// The count of a shift, modulo 32, when it is known.
    pub(super) const fn count(self) -> Option<i64> {
        match self {
            Self::Direct { count, .. } | Self::Unsigned { count } => count,
            Self::Plain | Self::Int32 | Self::Quotient | Self::Number => None,
        }
    }

    /// Whether the operator is one that costs less on integers than on `f64`s.
    pub(super) const fn gain(self) -> i64 {
        match self {
            Self::Direct {
                op: BinOp::Add | BinOp::Sub | BinOp::Mul,
                ..
            }
            | Self::Plain
            | Self::Number => 0,
            Self::Quotient => 2,
            // An `f64` remainder is a library call, and a bit operation on
            // `f64`s converts both operands and the result.
            Self::Direct { .. } | Self::Unsigned { .. } | Self::Int32 => 8,
        }
    }
}

/// Whether `op` takes the 32 low bits of its operands, whatever they are.
pub(super) const fn is_bit_operation(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::BitAnd
            | BinOp::BitOr
            | BinOp::BitXor
            | BinOp::Shl
            | BinOp::Shr
            | BinOp::UShr
            | BinOp::IMul
    )
}

/// The value of `left op right`, and its form when both operands are integers.
pub(super) fn binary(op: BinOp, left: Value, right: Value) -> (Value, Form) {
    let (lhs, rhs) = (left.whole_range(), right.whole_range());
    let direct = |written| Form::Direct {
        op: written,
        count: None,
    };
    let proven = |range: Option<Range>| range.map_or_else(Value::any, Value::whole);
    let both = lhs.zip(rhs);
    match op {
        BinOp::Add => (left.add(right), direct(op)),
        BinOp::Sub => (left.sub(right), direct(op)),
        BinOp::Mul => (
            proven(both.and_then(|(one, other)| one.product(other))),
            direct(op),
        ),
        BinOp::Rem => (
            proven(both.and_then(|(dividend, divisor)| dividend.remainder(divisor))),
            direct(op),
        ),
        BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor => {
            let range = bitwise(op, lhs, rhs);
            // An `i64` holds an int32 with its sign, and a mask that is not
            // negative drops every bit in which a wider integer differs.
            let int32s = both.is_some_and(|(one, other)| {
                (one.is_within(Range::INT32) && other.is_within(Range::INT32))
                    || (op == BinOp::BitAnd && range.lo >= 0)
            });
            (Value::whole(range), bits_form(both, int32s, direct(op)))
        }
        BinOp::IMul => {
            let range = both.map_or(Range::INT32, |(one, other)| one.wrapping_product(other));
            let exact = both.and_then(|(one, other)| one.product(other)) == Some(range);
            (
                Value::whole(range),
                bits_form(both, exact, direct(BinOp::Mul)),
            )
        }
        BinOp::Shl | BinOp::Shr | BinOp::UShr => shift(op, lhs, rhs),
        BinOp::Div
        | BinOp::Eq
        | BinOp::StrictEq
        | BinOp::JsStrictEq
        | BinOp::JsLooseEq
        | BinOp::NotEq
        | BinOp::StrictNotEq
        | BinOp::JsStrictNotEq
        | BinOp::JsLooseNotEq
        | BinOp::Lt
        | BinOp::Lte
        | BinOp::Gt
        | BinOp::Gte
        | BinOp::And
        | BinOp::Or => (Value::any(), Form::Number),
    }
}

/// `direct` where it is right, else the form that wraps; integers beyond 2^53
/// and other numbers are left to JavaScript's own operator.
const fn bits_form(both: Option<(Range, Range)>, is_direct: bool, direct: Form) -> Form {
    match both {
        Some(_) if is_direct => direct,
        Some(_) => Form::Int32,
        None => Form::Number,
    }
}

/// The range of `&`, `|` or `^`.
fn bitwise(op: BinOp, left: Option<Range>, right: Option<Range>) -> Range {
    if op == BinOp::BitAnd {
        return Range::masked(left, right);
    }
    left.zip(right)
        .map_or(Range::INT32, |(one, other)| one.either_bits(other))
}

/// The value and the form of a shift.
fn shift(op: BinOp, shifted: Option<Range>, by: Option<Range>) -> (Value, Form) {
    let constant = by.filter(|bits| bits.lo == bits.hi).map(|bits| bits.lo);
    let count = constant.and_then(|bits| i64::try_from(bits.rem_euclid(32)).ok());
    // Rust shifts by the count itself, so an unknown one has to be below 32.
    let fits = count.is_some() || by.is_some_and(|bits| bits.lo >= 0 && bits.hi < 32);
    let source = if op == BinOp::UShr {
        Range::UINT32
    } else {
        Range::INT32
    };
    let unwrapped = shifted.filter(|value| value.is_within(source));
    if op == BinOp::Shl {
        let known = shifted.zip(constant);
        let result = known.map_or(Range::INT32, |(value, bits)| value.shifted_left(bits));
        let exact = known
            .is_some_and(|(value, bits)| Some(result) == value.product(Range::power_of_two(bits)));
        let direct = Form::Direct { op, count };
        return (
            Value::whole(result),
            bits_form(shifted.zip(by), exact, direct),
        );
    }
    let range = unwrapped.unwrap_or(source).shifted_right(constant);
    let form = match (shifted.zip(by), unwrapped) {
        (None, _) => Form::Number,
        (Some(_), Some(_)) if fits => Form::Direct {
            op: BinOp::Shr,
            count,
        },
        (Some(_), _) if op == BinOp::Shr => Form::Int32,
        (Some(_), _) if fits => Form::Unsigned { count },
        (Some(_), _) => Form::Number,
    };
    (Value::whole(range), form)
}

/// An operation whose only reader finds its operands as they were.
#[derive(Debug, Clone)]
pub(in crate::opt) struct Step {
    /// The block of the operation.
    pub(super) block: usize,
    /// The statement of the operation.
    pub(super) statement: usize,
    /// The left operand; of a division, the dividend.
    pub(in crate::opt) lhs: Operand,
    /// The right operand; of a division, the divisor.
    pub(in crate::opt) rhs: Operand,
}

/// The [`Step`] each temporary holds.
pub(in crate::opt) type Steps = HashMap<LocalId, Step>;

/// The temporaries that hold a division; the reader can divide itself.
pub(super) type Quotients = Steps;

/// The temporaries that hold the result of `op`, are read once, in the same
/// block, and find the operands of `op` unchanged there. A local that a closure
/// shares can change unseen, and is the caller's to refuse.
pub(in crate::opt) fn read_beside_operands(
    blocks: &[BasicBlock],
    locals: &[LocalDecl],
    op: BinOp,
) -> Steps {
    let mut reads: HashMap<LocalId, usize> = HashMap::new();
    let mut writes: HashMap<LocalId, usize> = HashMap::new();
    let mut count = |local| {
        let seen: &mut usize = reads.entry(local).or_default();
        *seen = seen.saturating_add(1);
    };
    for block in blocks {
        for statement in &block.statements {
            statement.read_locals(&mut count);
            if let Some(dest) = statement.defs() {
                let seen = writes.entry(dest).or_default();
                *seen = seen.saturating_add(1);
            }
        }
        if let Some(terminator) = &block.terminator {
            terminator.reads(|operand| operand.read_locals(&mut count));
        }
    }
    let once = |counts: &HashMap<LocalId, usize>, local| counts.get(&local) == Some(&1);
    let mut found = Steps::new();
    for (block_index, block) in blocks.iter().enumerate() {
        for (index, statement) in block.statements.iter().enumerate() {
            let Statement::Assign {
                dest,
                value:
                    Rvalue::Binary {
                        op: found_op,
                        lhs,
                        rhs,
                    },
            } = statement
            else {
                continue;
            };
            let is_temporary = locals
                .get(dest.index())
                .is_some_and(|decl| matches!(decl.kind, LocalKind::Temp));
            if *found_op != op || !is_temporary || !once(&reads, *dest) || !once(&writes, *dest) {
                continue;
            }
            let operands = [lhs.local(), rhs.local()];
            let mut rest = block.statements.iter().skip(index.saturating_add(1));
            let reader = rest.find(|later| {
                let mut stops = later
                    .defs()
                    .is_some_and(|written| operands.contains(&Some(written)));
                later.read_locals(|local| stops |= local == *dest);
                stops
            });
            let mut is_read = false;
            if let Some(first) = reader {
                first.read_locals(|local| is_read |= local == *dest);
            }
            if is_read {
                found.insert(
                    *dest,
                    Step {
                        block: block_index,
                        statement: index,
                        lhs: lhs.clone(),
                        rhs: rhs.clone(),
                    },
                );
            }
        }
    }
    found
}

/// The division that `value` rounds down, if it is `Math.floor(a / b)`,
/// `Math.trunc(a / b)` or `(a / b) | 0`: for a quotient that is not negative
/// they agree, `| 0` up to the largest int32.
pub(super) fn rounded_quotient<'body>(
    value: &Rvalue,
    quotients: &'body Quotients,
) -> Option<&'body Step> {
    let operand = match value {
        Rvalue::NumericRound {
            op: NumericRoundOp::Floor | NumericRoundOp::Trunc,
            operand,
        } => operand,
        Rvalue::Binary {
            op: BinOp::BitOr,
            lhs,
            rhs: Operand::Const(zero),
        } if integral_constant(zero) == Some(0) => lhs,
        _ => return None,
    };
    quotients.get(&operand.local()?)
}

/// Whether `value` defines an integer whenever its operands' ranges prove it. A
/// local that holds a function's length is no candidate, so it is never asked.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "nothing else gives a whole number by a rule of this module"
)]
pub(super) fn is_integer_definition(
    value: &Rvalue,
    candidates: &Candidates,
    quotients: &Quotients,
) -> bool {
    match value {
        Rvalue::Use(operand) => is_integer_operand(operand, candidates),
        Rvalue::Binary {
            op: BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Rem,
            lhs,
            rhs,
        } => is_integer_operand(lhs, candidates) && is_integer_operand(rhs, candidates),
        Rvalue::Binary { op, .. } => is_bit_operation(*op),
        Rvalue::NumericRound { .. } => rounded_quotient(value, quotients).is_some_and(|quotient| {
            is_integer_operand(&quotient.lhs, candidates)
                && is_integer_operand(&quotient.rhs, candidates)
        }),
        Rvalue::Len { .. } | Rvalue::ArrayLength { .. } => true,
        _ => false,
    }
}

/// A well-typed form for a definition that never runs, so has no ranges.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every definition without an operator is a plain one"
)]
pub(super) fn unreached_form(value: &Rvalue, quotients: &Quotients) -> Form {
    match value {
        Rvalue::Binary { op, .. } if is_bit_operation(*op) => Form::Number,
        Rvalue::Binary { op, .. } => Form::Direct {
            op: *op,
            count: None,
        },
        _ if rounded_quotient(value, quotients).is_some() => Form::Quotient,
        _ => Form::Plain,
    }
}

/// The operands a definition of this form computes with.
pub(super) fn operands<'body>(
    value: &'body Rvalue,
    form: Form,
    quotients: &'body Quotients,
) -> Vec<&'body Operand> {
    match (form, value) {
        (Form::Quotient, _) => rounded_quotient(value, quotients)
            .map_or_default(|quotient| vec![&quotient.lhs, &quotient.rhs]),
        (_, Rvalue::Binary { lhs, rhs, .. }) => vec![lhs, rhs],
        (_, Rvalue::Use(operand)) => vec![operand],
        _ => Vec::new(),
    }
}

/// The local whose low 32 bits `lhs op rhs` leaves as they are: `x | 0`,
/// `x ^ 0`, `x << 0` and `x >> 0`.
pub(super) fn unchanged_operand<'body>(
    op: BinOp,
    lhs: &'body Operand,
    rhs: &Operand,
) -> Option<&'body Operand> {
    let is_kept = matches!(op, BinOp::BitOr | BinOp::BitXor | BinOp::Shl | BinOp::Shr)
        && matches!(rhs, Operand::Const(zero) if integral_constant(zero) == Some(0));
    (is_kept && lhs.local().is_some()).then_some(lhs)
}

/// Which `i32` constant stands for a constant operand of a bit operation.
pub(super) type Low = fn(&Constant) -> Option<Constant>;

/// The integer constant for the low 32 bits of `constant`, as an `i32` holds them.
pub(super) fn int32_constant(constant: &Constant) -> Option<Constant> {
    let wrapped = integral_constant(constant)?.rem_euclid(1 << 32);
    let word = u32::try_from(wrapped).ok()?;
    Some(Constant::Int(i64::from(word.cast_signed())))
}

/// The integer constant for the low five bits of `constant`, all that a shift uses.
pub(super) fn shift_count(constant: &Constant) -> Option<Constant> {
    let count = integral_constant(constant)?.rem_euclid(32);
    i64::try_from(count).ok().map(Constant::Int)
}
