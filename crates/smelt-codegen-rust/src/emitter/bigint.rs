//! Emission of JavaScript `bigint` operations ([`Type::BigInt`]).
//!
//! A bigint is a `num_bigint::BigInt` (see `crate::bigint_prelude`), which is
//! not `Copy`, so every operator here works on BORROWED operands: `&a + &b`
//! rather than `a.clone() + b.clone()`. `num-bigint` implements its operators
//! for references, which is the spelling a hand-written port uses, and it keeps
//! a hot loop such as `result = (result << 8n) + BigInt(byte)` from cloning its
//! accumulator twice per iteration.
//!
//! Behavioral requirements (ECMA-262 `BigInt::*`), checked by the end-to-end
//! example `170_bigint_arbitrary_precision` against Node:
//!
//! * `+ - * & | ^` and unary `-` / `~` are exact at every magnitude;
//! * `/` truncates toward zero and `%` takes the dividend's sign; both throw a
//!   catchable `RangeError` on a zero divisor, as `**` does on a negative
//!   exponent (those three are fallible builtin calls, see
//!   [`FunctionEmitter::bigint_builtin_call`]);
//! * `>>` floors (`-5n >> 1n` is `-3n`), and a negative count reverses `<<`;
//! * a bigint compares with a `number` by mathematical value (`1n < 1.5`,
//!   `2n == 2`), `===` between the two is always `false`, and nothing is
//!   ordered against `NaN`;
//! * arithmetic mixing a bigint and a number is a `TypeError`.
//!
//! Type-preservation requirement: a bigint operand or result is never spelled
//! `f64`, `i64` or `SmeltUnknown`; it stays `num_bigint::BigInt` end to end.

use super::*;
use crate::bigint_prelude::BIGINT_TYPE;
use crate::emitter::call::RenderedCall;
use crate::emitter::operators::Side;
use crate::rust::RustExpr;

/// How an operation with a `bigint` is computed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BigIntRule {
    /// Both operands are one.
    Pair,
    /// The operand on this side is one, and the other a number.
    BesideNumber(Side),
    /// An operand is one or a number, which its value says: by the runtime.
    ByValue,
}

/// What a match over the erased carrier reads out of the value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TagReading {
    /// Whether it is truthy.
    Truth,
    /// Its text.
    Text,
    /// Its JavaScript number.
    Number,
    /// The number it is as the key of an element.
    Key,
    /// The whole part of its JavaScript number.
    Integer,
}

/// What a `bigint` gives where a number is needed: the `TypeError` of a value of
/// the wrong type.
const NO_NUMBER: &str = "smelt_bigint_type_error(\"Cannot convert a BigInt value to a number\")";

impl FunctionEmitter<'_> {
    /// Whether `ty` is the JavaScript `bigint` type.
    pub(super) fn is_bigint_type(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::BigInt))
    }

    /// The `SmeltUnknown::BigInt` arm `arm` of an exhaustive match over the
    /// erased carrier, or nothing in a crate without bigints.
    ///
    /// The tag only exists when the crate carries a bigint (the variant is
    /// pay-for-use, like the rest of the bigint runtime), so a match that lists
    /// every tag splices this in instead of naming the variant unconditionally.
    pub(super) fn bigint_unknown_arm(&self, arm: &str) -> String {
        if self.context.needs_bigint() {
            format!("{arm} ")
        } else {
            String::new()
        }
    }

    /// The arms of an exhaustive match over the erased carrier for the tags
    /// only some crates have: a JavaScript `bigint` and a Python value of no
    /// static type. Each answers the match's `reading` of its own value.
    pub(super) fn optional_tag_arms(&self, reading: TagReading) -> String {
        self.tag_arms(reading, "", "")
    }

    /// [`Self::optional_tag_arms`] of a match over an `Option` of the carrier.
    pub(super) fn present_tag_arms(&self, reading: TagReading) -> String {
        self.tag_arms(reading, "Some(", ")")
    }

    /// The arms of [`Self::optional_tag_arms`], each pattern between `open`
    /// and `close`.
    fn tag_arms(&self, reading: TagReading, open: &str, close: &str) -> String {
        let (bigint, python) = match reading {
            TagReading::Truth => (
                "value.sign() != ::num_bigint::Sign::NoSign",
                "value.truthy()",
            ),
            TagReading::Text => ("value.to_string()", "value.to_string()"),
            TagReading::Number => (NO_NUMBER, "value.to_js_number()"),
            TagReading::Key => ("smelt_bigint_to_number(&value)", "value.to_js_number()"),
            TagReading::Integer => (NO_NUMBER, "value.to_js_number() as i64"),
        };
        let mut arms = self.bigint_unknown_arm(&format!(
            "{open}SmeltUnknown::BigInt({}){close} => {bigint},",
            if bigint == NO_NUMBER { "_" } else { "value" }
        ));
        if self.context.demand().has(Need::PyValue) {
            arms.push_str(&format!(
                "{open}SmeltUnknown::Python(value){close} => {python}, "
            ));
        }
        arms
    }

    /// The arm of a match over the erased carrier for a `String`, `Number` or
    /// `Boolean` object, which reads as the primitive it holds; nothing in a
    /// program without one. It stands before the arm of every other object.
    /// (Such an object is truthy like any other.)
    pub(super) fn boxed_primitive_arm(&self, reading: TagReading) -> String {
        let read = match reading {
            TagReading::Text => "smelt_erased_to_js_string(&smelt_primitive).to_string()",
            TagReading::Number | TagReading::Key => "smelt_unknown_to_number(&smelt_primitive)",
            TagReading::Integer => "smelt_unknown_to_number(&smelt_primitive) as i64",
            TagReading::Truth => return String::new(),
        };
        if self.context.demand().has(Need::BoxedPrimitives) {
            format!(
                "SmeltUnknown::Object(smelt_object) if let Some(smelt_primitive) = smelt_boxed_primitive(&smelt_object) => {read}, "
            )
        } else {
            String::new()
        }
    }

    /// Renders a BORROW of a bigint operand.
    ///
    /// A place is borrowed in place (`&value`), which is what lets an operator
    /// read it without the clone `operand_expr` adds for a non-`Copy` read; a
    /// constant is borrowed as a temporary, which lives to the end of the
    /// enclosing statement.
    pub(super) fn bigint_ref_expr(&self, operand: &Operand) -> Result<RustExpr, EmitError> {
        match operand {
            Operand::Copy(place) | Operand::Move(place)
                if self.is_bigint_type(self.place_ty(place)?)
                    && !self.place_reads_through_shared_capture(place)
                    && !self.place_is_reference_class_field(place)
                    && !self.index_place_read_is_owned(place) =>
            {
                self.place_reference(place)
            }
            Operand::Const(_) => Ok(RustExpr::loose(format!(
                "&{}",
                self.operand_expr(operand)?.tight()
            ))),
            // Any other place read renders an owned value to borrow.
            Operand::Copy(_) | Operand::Move(_) => Ok(RustExpr::loose(format!(
                "&({})",
                self.operand_expr(operand)?.delimited()
            ))),
        }
    }

    /// Renders a bigint operand as an OWNED `BigInt`, converting a numeric
    /// constant the frontend left untyped.
    fn bigint_owned_expr(&self, operand: &Operand) -> Result<RustExpr, EmitError> {
        if let Operand::Const(Constant::BigInt(digits)) = operand {
            Ok(crate::bigint_prelude::literal_expr(digits))
        } else {
            self.operand_expr(operand)
        }
    }

    /// Whether a value of `ty` can hold a bigint at run time: a bigint, or a
    /// union (or optional) with a bigint member.
    pub(super) fn type_may_hold_bigint(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::BigInt) => true,
            Some(Type::Union(items)) => items.iter().any(|item| self.type_may_hold_bigint(*item)),
            Some(Type::Optional(inner, _)) => self.type_may_hold_bigint(*inner),
            _ => false,
        }
    }

    /// The rule of an operation of which an operand is a `bigint`, or may be one;
    /// `None` for any other.
    ///
    /// A value of the type `number | bigint` (`let out = isBig ? 0n : 0`) is one
    /// or the other by the values: `out += value` adds two bigints or two
    /// numbers, and throws for a mix. An operand that is erased, or may be
    /// absent, beside a `bigint` is left to the rules of those.
    pub(super) fn bigint_rule(
        &self,
        op: smelt_hir::BinOp,
        left: TypeId,
        right: TypeId,
    ) -> Option<BigIntRule> {
        use smelt_hir::BinOp;
        let may_be_one = |ty| !self.is_bigint_type(ty) && self.type_may_hold_bigint(ty);
        let is_computed = !op.is_equality()
            && !op.is_ordering()
            && !matches!(op, BinOp::And | BinOp::Or | BinOp::IMul);
        if self.context.needs_bigint() && is_computed && (may_be_one(left) || may_be_one(right)) {
            return Some(BigIntRule::ByValue);
        }
        if matches!(op, BinOp::And | BinOp::Or | BinOp::IMul) {
            return None;
        }
        let is_number = |ty| {
            matches!(
                self.mir.types.get(ty),
                Some(Type::Float | Type::Int | Type::FixedInt(_))
            )
        };
        match (self.is_bigint_type(left), self.is_bigint_type(right)) {
            (true, true) => Some(BigIntRule::Pair),
            (true, false) if is_number(right) => Some(BigIntRule::BesideNumber(Side::Left)),
            (false, true) if is_number(left) => Some(BigIntRule::BesideNumber(Side::Right)),
            _ => None,
        }
    }

    /// Writes `lhs op rhs` as `rule` says.
    pub(super) fn write_bigint_operation(
        &self,
        rule: BigIntRule,
        op: smelt_hir::BinOp,
        (lhs, rhs): (&Operand, &Operand),
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let text = match rule {
            BigIntRule::ByValue => {
                let computed = RustExpr::chain(format!(
                    "smelt_unknown_arithmetic({:?}, {}, {})",
                    smelt_hir::bin_op_text(op),
                    self.erase(lhs)?.delimited(),
                    self.erase(rhs)?.delimited()
                ));
                let unknown = self.type_id(Type::Unknown)?;
                return if dest_ty == unknown {
                    Ok(computed)
                } else {
                    self.rendered_at_type(&computed, unknown, dest_ty, &self.render_scope())
                };
            }
            BigIntRule::Pair => self.bigint_pair(op, lhs, rhs)?,
            BigIntRule::BesideNumber(big) => self.bigint_beside_number(op, lhs, rhs, big)?,
        };
        let is_comparison = op.is_equality() || op.is_ordering();
        let result = self.type_id(if is_comparison {
            Type::Bool
        } else {
            Type::BigInt
        })?;
        // A result stored into an erased slot crosses the boundary through the
        // ordinary erasure.
        if result != dest_ty && self.mir.types.get(dest_ty) == Some(&Type::Unknown) {
            return self.erase_rendered(&RustExpr::opaque(text), result);
        }
        Ok(RustExpr::from(text))
    }

    /// Writes an operation between two bigints.
    fn bigint_pair(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<String, EmitError> {
        use smelt_hir::BinOp;
        let left = self.bigint_ref_expr(lhs)?;
        let right = self.bigint_ref_expr(rhs)?;
        let sign = smelt_hir::bin_op_text(op);
        if op.is_equality() {
            return Ok(format!(
                "{} {sign} {}",
                left.as_binary_operand(),
                right.as_binary_operand()
            ));
        }
        // Fallible: the frontend lowers bigint `/`, `%`, `<<` and `>>` to a
        // builtin call (`BigIntOp::Div`/`Rem`/`Shl`/`Shr`), so an operator never
        // carries them; the same helpers are written here should a pass ever
        // rebuild one, with the throw routed through the panic channel.
        let fallible = if op == BinOp::Shl {
            "smelt_bigint_shl"
        } else if op == BinOp::Shr {
            "smelt_bigint_shr"
        } else if op == BinOp::Div {
            "smelt_bigint_div"
        } else if op == BinOp::Rem {
            "smelt_bigint_rem"
        } else if op == BinOp::UShr {
            return Ok(
                "smelt_bigint_type_error(\"BigInts have no unsigned right shift, use >> instead\")"
                    .to_owned(),
            );
        } else {
            return Ok(format!("{} {sign} {}", left.delimited(), right.delimited()));
        };
        Ok(format!(
            "{fallible}({}, {}).unwrap_or_else(|smelt_error| smelt_panic_throw(smelt_error))",
            left.delimited(),
            right.delimited()
        ))
    }

    /// Writes an operation between a bigint, on the side `big_side`, and a number.
    ///
    /// Comparisons are by mathematical value; `===` is `false` because the two
    /// are different types; arithmetic throws JavaScript's `TypeError`.
    fn bigint_beside_number(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
        big_side: Side,
    ) -> Result<String, EmitError> {
        use smelt_hir::BinOp;
        let (big, number) = big_side.of(lhs, rhs);
        let is_loose = matches!(
            op,
            BinOp::Eq | BinOp::NotEq | BinOp::JsLooseEq | BinOp::JsLooseNotEq
        );
        if op.is_equality() && !is_loose {
            return Ok(op.is_negated_equality().to_string());
        }
        if !op.is_equality() && !op.is_ordering() {
            return Ok("smelt_bigint_type_error(\"Cannot mix BigInt and other types, use explicit conversions\")".to_owned());
        }
        let number_text = self.operand_expr(number)?;
        let number_at_float = if matches!(
            self.mir.types.get(self.operand_ty(number)?),
            Some(Type::Float)
        ) {
            number_text
        } else {
            RustExpr::cast(format!("{} as f64", number_text.as_cast_operand()))
        };
        let ordering = format!(
            "smelt_bigint_compare_number({}, {})",
            self.bigint_ref_expr(big)?.delimited(),
            number_at_float.delimited()
        );
        // Loose `==` between a bigint and a number is this same comparison by
        // mathematical value (ECMA-262 IsLooselyEqual, step 13).
        if is_loose {
            return Ok(format!(
                "{}matches!({ordering}, Some(::std::cmp::Ordering::Equal))",
                if op.is_negated_equality() { "!" } else { "" }
            ));
        }
        // The helper orders `bigint` against `number`; a `number < bigint`
        // comparison reads the same ordering from the other side.
        let is_less = matches!(op, BinOp::Lt | BinOp::Lte) == (big_side == Side::Left);
        Ok(format!(
            "matches!({ordering}, Some(::std::cmp::Ordering::{}{}))",
            if is_less { "Less" } else { "Greater" },
            if matches!(op, BinOp::Lte | BinOp::Gte) {
                " | ::std::cmp::Ordering::Equal"
            } else {
                ""
            }
        ))
    }

    /// Renders a fallible bigint builtin call (`Rvalue::BigIntCall`).
    ///
    /// The trailing `?` is what marks the call fallible to
    /// `emit_throwing_call_terminator`, which binds the caught `RangeError`
    /// and jumps to the handler's catch block.
    pub(super) fn bigint_builtin_call(
        &self,
        op: smelt_hir::BigIntOp,
        args: &[Operand],
    ) -> Result<RenderedCall, EmitError> {
        use smelt_hir::BigIntOp;
        let arg = |index: usize| {
            args.get(index)
                .ok_or_else(|| EmitError::new(format!("{} is missing operand {index}", op.name())))
        };
        match op {
            BigIntOp::From => self.bigint_from_call(arg(0)?),
            BigIntOp::AsIntN | BigIntOp::AsUintN => {
                let helper = if op == BigIntOp::AsIntN {
                    "smelt_bigint_as_int_n"
                } else {
                    "smelt_bigint_as_uint_n"
                };
                let bits = arg(0)?;
                let value = arg(1)?;
                let bits_text = self.bigint_width_expr(bits)?;
                Ok(RenderedCall::propagating(RustExpr::chain(format!(
                    "{helper}({bits_text}, {})",
                    self.bigint_operand_ref_expr(value)?.delimited(),
                    bits_text = bits_text.delimited()
                ))))
            }
            BigIntOp::JsonStringify => {
                // Serialized through the erased carrier like every
                // `JSON.stringify` (see `json_stringify_expr`); its
                // `Serialize` impl is what refuses a `SmeltUnknown::BigInt`,
                // and that refusal is the only error it can raise.
                let value = arg(0)?;
                let erased =
                    self.erase_rendered(&self.operand_expr(value)?, self.operand_ty(value)?)?;
                Ok(RenderedCall::propagating(RustExpr::atom(format!(
                    "{json}{erased}).map(JsString::from).map_err(|_| smelt_bigint_type_error_value(\"Do not know how to serialize a BigInt\".to_owned()))",
                    json = smelt_stdlib::runtime_symbols::boundary::JSON_TO_STRING,
                    erased = erased.delimited()
                ))))
            }
            BigIntOp::ToStringRadix => {
                let radix = arg(1)?;
                let radix_operand = self.operand_expr(radix)?;
                let radix_text = if matches!(
                    self.mir.types.get(self.operand_ty(radix)?),
                    Some(Type::Float)
                ) {
                    radix_operand
                } else {
                    RustExpr::cast(format!(
                        "{radix_operand} as f64",
                        radix_operand = radix_operand.as_cast_operand()
                    ))
                };
                Ok(RenderedCall::propagating(RustExpr::chain(format!(
                    "smelt_bigint_to_string_radix({}, {radix_text}).map(JsString::from)",
                    self.bigint_operand_ref_expr(arg(0)?)?.delimited(),
                    radix_text = radix_text.delimited()
                ))))
            }
            BigIntOp::Div | BigIntOp::Rem | BigIntOp::Pow | BigIntOp::Shl | BigIntOp::Shr => {
                #[expect(
                    clippy::wildcard_enum_match_arm,
                    reason = "sub-dispatch: the enclosing arm admits only `Div`/`Rem`/`Pow`/`Shl`/`Shr`"
                )]
                let helper = match op {
                    BigIntOp::Div => "smelt_bigint_div",
                    BigIntOp::Rem => "smelt_bigint_rem",
                    BigIntOp::Shl => "smelt_bigint_shl",
                    BigIntOp::Shr => "smelt_bigint_shr",
                    _ => "smelt_bigint_pow",
                };
                Ok(RenderedCall::propagating(RustExpr::chain(format!(
                    "{helper}({}, {})",
                    self.bigint_operand_ref_expr(arg(0)?)?.delimited(),
                    self.bigint_operand_ref_expr(arg(1)?)?.delimited()
                ))))
            }
        }
    }

    /// A borrowed bigint operand, converting an erased one at the boundary.
    ///
    /// An `unknown` operand reaching a bigint operation (a generic or `any`
    /// value) goes through the checked `ToBigInt` adapter rather than a cast.
    fn bigint_operand_ref_expr(&self, operand: &Operand) -> Result<RustExpr, EmitError> {
        let ty = self.operand_ty(operand)?;
        if self.is_bigint_type(ty) {
            return self.bigint_ref_expr(operand);
        }
        Ok(RustExpr::loose(format!(
            "&{}",
            self.bigint_from_value(operand, ty, true)?.tight()
        )))
    }

    /// `BigInt(value)`, a call that propagates its `RangeError` or `SyntaxError`.
    fn bigint_from_call(&self, operand: &Operand) -> Result<RenderedCall, EmitError> {
        let ty = self.operand_ty(operand)?;
        if self.is_bigint_type(ty) {
            // `BigInt(1n)` is the value itself; the `Ok(..)` keeps the call
            // shape the throwing-terminator emitter expects.
            return Ok(RenderedCall::propagating(RustExpr::loose(format!(
                "Ok::<{BIGINT_TYPE}, Box<dyn ::std::error::Error>>({})",
                self.bigint_owned_expr(operand)?.delimited()
            ))));
        }
        Ok(RenderedCall::propagating(
            self.bigint_from_value(operand, ty, false)?,
        ))
    }

    /// The `Result`-returning conversion of a non-bigint value to a bigint.
    ///
    /// With `panic_route`, the result is unwrapped through the panic channel
    /// instead (for a conversion nested inside another operation's arguments).
    fn bigint_from_value(
        &self,
        operand: &Operand,
        ty: TypeId,
        panic_route: bool,
    ) -> Result<RustExpr, EmitError> {
        let text = match self.mir.types.get(ty) {
            Some(Type::Float) => RustExpr::chain(format!(
                "smelt_bigint_from_number({})",
                self.operand_expr(operand)?.delimited()
            )),
            Some(Type::Int | Type::FixedInt(_)) => RustExpr::chain(format!(
                "smelt_bigint_from_number({} as f64)",
                self.operand_expr(operand)?.as_cast_operand()
            )),
            Some(Type::String | Type::PyStr) => RustExpr::chain(format!(
                "smelt_bigint_from_string({})",
                self.operand_expr(operand)?.looked_at().delimited()
            )),
            // `BigInt(true)` is `1n`; a boolean never throws.
            Some(Type::Bool) => RustExpr::loose(format!(
                "Ok::<{BIGINT_TYPE}, Box<dyn ::std::error::Error>>({BIGINT_TYPE}::from(i64::from({})))",
                self.operand_expr(operand)?.delimited()
            )),
            _ => RustExpr::chain(format!(
                "smelt_bigint_from_unknown(&{})",
                self.erase(operand)?.tight()
            )),
        };
        Ok(if panic_route {
            text.postfix(".unwrap_or_else(|error| smelt_panic_throw(error))")
        } else {
            text
        })
    }

    /// An `asIntN`/`asUintN` width as the `f64` the runtime's `ToIndex` takes.
    fn bigint_width_expr(&self, bits: &Operand) -> Result<RustExpr, EmitError> {
        match self.mir.types.get(self.operand_ty(bits)?) {
            Some(Type::Float) => self.operand_expr(bits),
            Some(Type::Int | Type::FixedInt(_)) => Ok(RustExpr::cast(format!(
                "{} as f64",
                self.operand_expr(bits)?.as_cast_operand()
            ))),
            _ => {
                let float_ty = self.type_id(Type::Float)?;
                self.primitive_cast_expr(smelt_hir::PrimitiveCastOp::ToFloat, bits, float_ty)
            }
        }
    }
}
