//! Emission of Python `int` operations ([`Type::PyInt`]).
//!
//! A Python `int` is a `SmeltPyInt` (see `crate::py_int`), which is not `Copy`,
//! so every operator here borrows its operands, as `emitter::bigint` does for a
//! JavaScript bigint: `&a + &b`, the spelling a hand-written port uses with
//! operator impls on references, and one that keeps a loop accumulator from
//! being cloned twice per iteration.
//!
//! Behavioural requirements (`CPython`), checked by the parity fixture
//! `python_int_precision` against `python3`:
//!
//! * `+ - * & | ^ << >>` and unary `-`/`~` are exact at every magnitude
//!   (`2 ** 100`, `x * 2` past `i64`, `9223372036854775807 + 1`);
//! * `//` and `%` floor toward negative infinity and raise
//!   `ZeroDivisionError`; `/` is correctly rounded true division into a
//!   `float`;
//! * an `int` meets a `float` by mathematical value in a comparison
//!   (`2**53 + 1 > 2.0**53`), and converts to one only through an explicit
//!   `float(n)` or arithmetic with a `float`, which raises `OverflowError`
//!   past `f64`'s range.
//!
//! Type-preservation requirement: a Python `int` operand or result is never
//! spelled `i64`, `f64` or `SmeltUnknown`; it stays `SmeltPyInt` end to end.
//! The conversions out are explicit: a sequence index (`to_index`), a size
//! (`to_size`), a `float`, or a crossing into TypeScript, which reads it as a
//! `number`.

use super::call::RenderedCall;
use super::*;
use crate::emitter::operators::Side;
use crate::py_int::PY_INT_TYPE;
use crate::rust::RustExpr;

/// How an operation with a Python `int` is computed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PyIntRule {
    /// Between two, by the borrowed operators of `SmeltPyInt`.
    Pair,
    /// Between the one on this side and a `float`, by their exact values and
    /// never through a cast that rounds.
    BesideFloat(Side),
}

impl FunctionEmitter<'_> {
    /// Whether `ty` is the Python `int` type.
    pub(super) fn is_py_int_type(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::PyInt))
    }

    /// Renders a BORROW of a Python `int` operand: a place in place (`&n`),
    /// anything else as a borrowed temporary, which lives to the end of the
    /// enclosing statement.
    pub(super) fn py_int_ref_expr(&self, operand: &Operand) -> Result<RustExpr, EmitError> {
        if let Some(place) = operand.place()
            && self.is_py_int_type(self.place_ty(place)?)
            && !self.place_reads_through_shared_capture(place)
            && !self.place_is_reference_class_field(place)
            && !self.index_place_read_is_owned(place)
        {
            return Ok(RustExpr::loose(format!(
                "&{}",
                self.place_expr(place)?.tight()
            )));
        }
        Ok(RustExpr::loose(format!(
            "&{}",
            self.operand_expr(operand)?.tight()
        )))
    }

    /// Renders a raising Python numeric operation (`Rvalue::PyNumericCall`).
    ///
    /// Every runtime method answers a `Result` whose error is the raised
    /// `SmeltPyException`; the trailing `?` is what marks the call fallible to
    /// `emit_throwing_call_terminator`, which routes the error to an
    /// enclosing `except`.
    pub(super) fn py_int_call(
        &self,
        op: smelt_hir::PyNumericOp,
        args: &[Operand],
    ) -> Result<RenderedCall, EmitError> {
        Ok(RenderedCall::propagating(self.py_numeric_text(op, args)?))
    }

    /// The text of a Python numeric operation's runtime call: a `Result` for
    /// one that can raise, the value for the others.
    fn py_numeric_text(
        &self,
        op: smelt_hir::PyNumericOp,
        args: &[Operand],
    ) -> Result<RustExpr, EmitError> {
        use smelt_hir::PyNumericOp;
        let arg = |index: usize| {
            args.get(index)
                .ok_or_else(|| EmitError::new(format!("{} is missing operand {index}", op.name())))
        };
        let int =
            |index: usize| -> Result<RustExpr, EmitError> { self.py_int_ref_expr(arg(index)?) };
        let method = |name: &str, operands: usize| -> Result<RustExpr, EmitError> {
            let receiver = int(0)?;
            let rest = (1..operands).map(int).collect::<Result<Vec<_>, _>>()?;
            Ok(RustExpr::chain(format!(
                "({receiver}).{name}({})",
                rest.iter()
                    .map(RustExpr::delimited)
                    .collect::<Vec<_>>()
                    .join(", "),
                receiver = receiver.delimited()
            )))
        };
        let text = match op {
            PyNumericOp::Parse => RustExpr::chain(format!(
                "{PY_INT_TYPE}::parse(&{}, 10)",
                self.operand_expr(arg(0)?)?.tight()
            )),
            PyNumericOp::ParseBase => RustExpr::chain(format!(
                "{PY_INT_TYPE}::parse_with_base(&{}, {})",
                self.operand_expr(arg(0)?)?.tight(),
                int(1)?.delimited()
            )),
            PyNumericOp::FromFloat => RustExpr::chain(format!(
                "{PY_INT_TYPE}::from_f64({})",
                self.operand_expr(arg(0)?)?.delimited()
            )),
            PyNumericOp::ToFloat => method("to_f64", 1)?,
            PyNumericOp::TrueDiv => method("true_div", 2)?,
            PyNumericOp::FloorDiv => method("floor_div", 2)?,
            PyNumericOp::Mod => method("modulo", 2)?,
            PyNumericOp::Pow => method("pow", 2)?,
            PyNumericOp::PowFloat => method("pow_float", 2)?,
            PyNumericOp::PowMod => method("pow_mod", 3)?,
            PyNumericOp::Shl => method("shl", 2)?,
            PyNumericOp::Shr => method("shr", 2)?,
            PyNumericOp::ToIndex => method("to_index", 1)?,
            PyNumericOp::ToSize => method("to_size", 1)?,
            PyNumericOp::RoundToInt => RustExpr::chain(format!(
                "smelt_py_round_float_to_int({})",
                self.operand_expr(arg(0)?)?.delimited()
            )),
            PyNumericOp::RoundFloat => RustExpr::chain(format!(
                "smelt_py_round_float({}, {})",
                self.operand_expr(arg(0)?)?.delimited(),
                self.operand_expr(arg(1)?)?.delimited()
            )),
            PyNumericOp::RoundInt => RustExpr::chain(format!(
                "smelt_py_round_int({}, {})",
                int(0)?.delimited(),
                self.operand_expr(arg(1)?)?.delimited()
            )),
            PyNumericOp::Chr => RustExpr::chain(format!(
                "smelt_py_chr({})",
                self.operand_expr(arg(0)?)?.delimited()
            )),
            PyNumericOp::Ord => RustExpr::chain(format!(
                "smelt_py_ord(&{})",
                self.operand_borrow_expr(arg(0)?)?.tight()
            )),
            PyNumericOp::ParseFloat => RustExpr::chain(format!(
                "smelt_py_float_parse(&{})",
                self.operand_expr(arg(0)?)?.tight()
            )),
            PyNumericOp::Range => RustExpr::chain(format!(
                "{PY_INT_TYPE}::range({}, {}, {}).map(SmeltList::from)",
                int(0)?.delimited(),
                int(1)?.delimited(),
                int(2)?.delimited()
            )),
            PyNumericOp::FloatPow => RustExpr::chain(format!(
                "smelt_py_float_pow({}, {})",
                self.operand_expr(arg(0)?)?.delimited(),
                self.operand_expr(arg(1)?)?.delimited()
            )),
            PyNumericOp::HashInt => method("py_hash", 1)?,
            PyNumericOp::HashValue => self.python_operand(arg(0)?)?.postfix(".py_hash()"),
            PyNumericOp::HashFloat => RustExpr::chain(format!(
                "smelt_py_hash_float({})",
                self.operand_expr(arg(0)?)?.delimited()
            )),
            PyNumericOp::HashText => RustExpr::chain(format!(
                "smelt_py_hash_text(&{})",
                self.operand_borrow_expr(arg(0)?)?.tight()
            )),
            PyNumericOp::HashTuple => RustExpr::chain(format!(
                "smelt_py_hash_tuple(&[{}])",
                (0..args.len())
                    .map(|index| Ok(self.operand_expr(arg(index)?)?.delimited().to_owned()))
                    .collect::<Result<Vec<_>, EmitError>>()?
                    .join(", ")
            )),
        };
        Ok(text)
    }

    /// The value of a Python numeric operation that cannot raise
    /// (`PyNumericOp::can_raise` is false), on the assignment path.
    pub(super) fn py_numeric_value_expr(
        &self,
        op: smelt_hir::PyNumericOp,
        args: &[Operand],
    ) -> Result<RustExpr, EmitError> {
        self.py_numeric_text(op, args)
    }

    /// The rule of an operation with a Python `int` operand; `None` for any other.
    ///
    /// Python's `/`, `//`, `%`, `**` and shifts are no operators here: the
    /// frontend lowers them to `PyNumericCall`s, which can raise.
    pub(super) fn py_int_rule(
        &self,
        op: smelt_hir::BinOp,
        left: TypeId,
        right: TypeId,
    ) -> Option<PyIntRule> {
        use smelt_hir::BinOp;
        let is_comparison = op.is_equality() || op.is_ordering();
        let is_exact = is_comparison
            || matches!(
                op,
                BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor
            );
        let is_float = |ty| matches!(self.mir.types.get(ty), Some(Type::Float));
        match (self.is_py_int_type(left), self.is_py_int_type(right)) {
            (true, true) if is_exact => Some(PyIntRule::Pair),
            (true, false) if is_comparison && is_float(right) => {
                Some(PyIntRule::BesideFloat(Side::Left))
            }
            (false, true) if is_comparison && is_float(left) => {
                Some(PyIntRule::BesideFloat(Side::Right))
            }
            _ => None,
        }
    }

    /// Writes `lhs op rhs` as `rule` says.
    pub(super) fn write_py_int_operation(
        &self,
        rule: PyIntRule,
        op: smelt_hir::BinOp,
        (lhs, rhs): (&Operand, &Operand),
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let text = match rule {
            PyIntRule::Pair => format!(
                "{} {} {}",
                self.py_int_ref_expr(lhs)?.as_binary_operand(),
                smelt_hir::bin_op_text(op),
                self.py_int_ref_expr(rhs)?.as_binary_operand()
            ),
            PyIntRule::BesideFloat(int_side) => {
                let (int, float) = int_side.of(lhs, rhs);
                let order = format!(
                    "({}).cmp_f64({})",
                    self.py_int_ref_expr(int)?.delimited(),
                    self.operand_expr(float)?.delimited()
                );
                Self::py_order_test(op, &order, int_side)
            }
        };
        let is_comparison = op.is_equality() || op.is_ordering();
        let result = self.type_id(if is_comparison {
            Type::Bool
        } else {
            Type::PyInt
        })?;
        if result != dest_ty && self.mir.types.get(dest_ty) == Some(&Type::Unknown) {
            return self.erase_rendered(&RustExpr::opaque(text), result);
        }
        Ok(RustExpr::loose(text))
    }

    /// The test `op` makes of `order`, how the `int` on `int_side` compares with
    /// a `float`: `None` for a NaN, which passes `!=` only, as in `CPython`.
    fn py_order_test(op: smelt_hir::BinOp, order: &str, int_side: Side) -> String {
        use smelt_hir::BinOp;
        if op.is_equality() {
            let equal = format!("{order} == Some(::std::cmp::Ordering::Equal)");
            return if op.is_negated_equality() {
                format!("!({equal})")
            } else {
                equal
            };
        }
        // `float < int` reads the same order from the other side.
        let is_less = matches!(op, BinOp::Lt | BinOp::Lte) == (int_side == Side::Left);
        let strict = if is_less { "Less" } else { "Greater" };
        if matches!(op, BinOp::Lte | BinOp::Gte) {
            format!(
                "matches!({order}, Some(::std::cmp::Ordering::{strict} | ::std::cmp::Ordering::Equal))"
            )
        } else {
            format!("{order} == Some(::std::cmp::Ordering::{strict})")
        }
    }

    /// Python's `min(a, b, ...)` / `max(a, b, ...)` over a mix of `int`s and
    /// `float`s, at the `int | float` union the frontend gives the result:
    /// `None` when `dest_ty` is not that union.
    ///
    /// `CPython` returns one of the arguments unchanged, so `max(3, 2.5)` is
    /// the `int` `3`. It keeps the first argument and replaces it with each
    /// later one that compares strictly greater (`max`) or less (`min`), so
    /// the first of equal values wins (`max(1, 1.0)` is `1`) and a NaN
    /// compares as `CPython` compares it (`max(nan, 1)` is `nan`,
    /// `max(1, nan)` is `1`). An `int` meets a `float` by exact value
    /// (`SmeltPyInt::cmp_f64`), never through a lossy conversion.
    pub(super) fn py_number_union_extrema_expr(
        &self,
        op: smelt_hir::NumericExtremaOp,
        args: &[Operand],
        dest_ty: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(members) = self.concrete_union_members(dest_ty) else {
            return Ok(None);
        };
        let arm_of = |wanted: fn(&Type) -> bool| {
            members
                .iter()
                .position(|member| self.mir.types.get(*member).is_some_and(wanted))
        };
        let (Some(int_arm), Some(float_arm), 2) = (
            arm_of(|ty| matches!(ty, Type::PyInt)),
            arm_of(|ty| matches!(ty, Type::Float)),
            members.len(),
        ) else {
            return Ok(None);
        };
        let Some((first, rest)) = args.split_first() else {
            return Err(EmitError::new("min()/max() needs a first argument"));
        };
        let union = self.union_rust_type(dest_ty)?;
        let ordering = match op {
            smelt_hir::NumericExtremaOp::Min => "Less",
            smelt_hir::NumericExtremaOp::Max => "Greater",
        };
        let reversed = match op {
            smelt_hir::NumericExtremaOp::Min => "Greater",
            smelt_hir::NumericExtremaOp::Max => "Less",
        };
        let int = format!("{union}::M{int_arm}");
        let float = format!("{union}::M{float_arm}");
        // `smelt_beats(item, best)`: `item` replaces `best`.
        let beats = format!(
            "let smelt_beats = |smelt_item: &{union}, smelt_best: &{union}| -> bool {{ match (smelt_item, smelt_best) {{ \
             ({int}(a), {int}(b)) => a.cmp(b) == ::std::cmp::Ordering::{ordering}, \
             ({float}(a), {float}(b)) => a.partial_cmp(b) == Some(::std::cmp::Ordering::{ordering}), \
             ({int}(a), {float}(b)) => a.cmp_f64(*b) == Some(::std::cmp::Ordering::{ordering}), \
             ({float}(a), {int}(b)) => b.cmp_f64(*a) == Some(::std::cmp::Ordering::{reversed}) }} }};"
        );
        let mut text = format!(
            "{{ {beats} let mut smelt_best: {union} = {};",
            self.value_at_type(first, dest_ty)?.delimited()
        );
        for arg in rest {
            text.push_str(&format!(
                " let smelt_item: {union} = {}; if smelt_beats(&smelt_item, &smelt_best) {{ smelt_best = smelt_item; }}",
                self.value_at_type(arg, dest_ty)?.delimited()
            ));
        }
        text.push_str(" smelt_best }");
        Ok(Some(RustExpr::atom(text)))
    }

    /// Python's `min(a, b, ...)` / `max(a, b, ...)` over `int`s, optionally
    /// followed by a spread list: a fold with `Ord::min`/`Ord::max`, exact at
    /// every magnitude. Equal `int`s are indistinguishable, so which of them
    /// the fold keeps cannot be observed.
    pub(super) fn py_int_extrema_expr(
        &self,
        op: smelt_hir::NumericExtremaOp,
        args: &[Operand],
        spread: Option<&Operand>,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let method = match op {
            smelt_hir::NumericExtremaOp::Min => "min",
            smelt_hir::NumericExtremaOp::Max => "max",
        };
        let (first, rest) = args
            .split_first()
            .ok_or_else(|| EmitError::new("min()/max() of ints needs a first argument"))?;
        let mut rendered = self.value_at_type(first, dest_ty)?;
        for arg in rest {
            rendered = RustExpr::chain(format!(
                "::std::cmp::Ord::{method}({}, {})",
                rendered.delimited(),
                self.value_at_type(arg, dest_ty)?.delimited()
            ));
        }
        if let Some(spread_list) = spread {
            let list_text = list_read_expr(&self.operand_expr(spread_list)?);
            rendered = list_text.postfix(format!(
                ".iter().cloned().fold({}, ::std::cmp::Ord::{method})",
                rendered.delimited()
            ));
        }
        Ok(rendered)
    }
}
