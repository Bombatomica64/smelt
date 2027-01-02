//! `int32` from `"bun"`: a 32-bit integer that the build proves.
//!
//! The design is the one Bun proposed in oven-sh/bun#45631 as of commit
//! 1ce5e158 (October 2026): its proof rules and the wording of its diagnostics.
//! Bun changed it before releasing. In Bun 1.5 the type is a hint behind a run-
//! time check, and a value that is no int32 takes a slower path with the same
//! result. Smelt keeps the proposal's rule, because a Rust `i32` has no slower
//! path to take. What follows describes Smelt; "Bun's proposal" is that commit.
//!
//! # The rule
//!
//! `import type { int32 } from "bun"` names a whole number from `-2^31` to
//! `2^31 - 1`. Only the type that `"bun"` declares has this meaning, under any
//! local name it is imported or aliased as; a module's own
//! `type int32 = number` is a `number`. It has this meaning only where it is the
//! WHOLE type of a variable, field, parameter or result; inside another type
//! (`int32[]`, `int32 | undefined`, `Map<string, int32>`) it is `number`. An
//! optional field or parameter `x?: int32` is an int32 or `undefined`.
//!
//! * **Type preservation.** Such a slot is an `I32` [`Type::FixedInt`] in HIR, so
//!   it is a Rust `i32` (an `Option<i32>` when optional) in the generated code:
//!   a struct field, a parameter, a return type, a local.
//! * **Behavior.** Every value STORED into an int32 slot must be provably an
//!   int32 (see [`Int32Prover`]); otherwise lowering stops with a diagnostic.
//!   Because every store is proven, the exact conversion `value as i32` never
//!   loses information, and nothing is checked when the program runs. Every READ
//!   of an int32 slot is converted back to a `number` (`as f64`, exact) right
//!   where it is lowered, so all arithmetic on int32 values stays JavaScript
//!   `number` arithmetic: `a + b` of two int32 values is the `f64` sum, never a
//!   wrapping or panicking `i32` add. `x as int32` is `x | 0` (`ToInt32`).
//!
//! # Where a store can hide
//!
//! One walk visits every statement and every expression of a body, the
//! statements inside expressions (`f(i++)`) included, and hands each stored
//! value to one function, [`ModuleBuilder::store`]. What an operation does with
//! its operands is stated in one table, [`ModuleBuilder::int32_operand_slots`]:
//! which one is stored into the receiver, which only goes into the result, what
//! a callback is given and where its result goes ([`containers`]).
//! An operation the table does not name is not assumed harmless: its operands
//! are checked against every int32 record its other operands and its result
//! have room for ([`Slot::Unstated`]).
//!
//! A record reaches a slot of another type in two ways. A literal is followed
//! into the slot property by property. Any other value was stored under its own
//! type, and is copied or seen under the slot's: an int32 may become a `number`
//! there, and a `number` never an int32 ([`records`]). A write through the wider
//! name (`const l: { column: number } = cursor`) that is no int32 is kept beside
//! the record by the generated code, and reading it as an int32 throws. A value
//! whose type was erased (`any`, `unknown`) is outside the proof.
//!
//! # Diagnostic codes
//!
//! Smelt diagnostic codes are stable strings; the int32 family is named after
//! the code of Bun's proposal it reproduces:
//!
//! | Smelt code                        | Proposal | Meaning                                         |
//! | --------------------------------- | -------- | ----------------------------------------------- |
//! | `smelt::int32-unproven`           | TS100031 | a stored value is not provably an int32         |
//! | `smelt::int32-not-int32`          | TS100032 | a stored constant is not an int32 at all        |
//! | `smelt::int32-function-as-value`  | TS100033 | a function with an int32 parameter is a value   |
//! | `smelt::int32-differs`            | TS100034 | a member is int32 in only one of two related types |

use std::collections::{HashMap, HashSet};

use oxc::ast::ast::{TSType, TSTypeName, TSTypeReference};
use smelt_hir::type_normalize::{peel_optional, rebuild_optional};
use smelt_hir::{
    Absence, BinOp, BlockId, Body, BodyId, Expr, ExprId, ExprKind, IntWidth, Item, ItemId, Literal,
    LocalId, NumericExtremaOp, Pattern, PrimitiveCastOp, Span, Stmt, StmtId, StringSearchOp,
    Symbol, Type, TypeId, UnaryOp,
};
use smelt_stdlib::DiagnosticCategory;

use super::ModuleBuilder;
use crate::SmeltError;

mod containers;
mod literals;
mod records;
#[cfg(test)]
mod shared_cases;

use records::{Differs, Extent, Member, Records};

/// The module whose `int32` export carries the meaning.
pub(super) const BUN_MODULE: &str = "bun";

/// What a type checker needs to know of `"bun"` for the surface this module
/// models: its `int32` type, which is a `number` to TypeScript (`"bun"` declares it
/// that way; the 32-bit proof is Smelt's, not the checker's).
pub(super) const BUN_DECLARATION: &str =
    "declare module \"bun\" {\n  export type int32 = number;\n}\n";
/// The export name of the type.
pub(super) const INT32_EXPORT: &str = "int32";
/// Smallest int32.
const INT32_MIN: i128 = -2_147_483_648;
/// Largest int32.
const INT32_MAX: i128 = 2_147_483_647;
/// Largest length a JavaScript string can have.
const MAX_STRING_LENGTH: i128 = INT32_MAX;
/// Largest magnitude below which every whole `number` is exact.
const MAX_EXACT: i128 = 9_007_199_254_740_992;
/// Largest length a JavaScript array can have.
const MAX_ARRAY_LENGTH: i128 = 4_294_967_295;
/// Source text longer than this is described rather than quoted.
const MAX_QUOTED_LENGTH: usize = 48;

/// Diagnostic code for an unproven store (TS100031 in Bun's proposal).
pub(in crate::lowering) const UNPROVEN_CODE: &str = "smelt::int32-unproven";
/// Diagnostic code for a constant that is not an int32 (TS100032 in Bun's proposal).
pub(in crate::lowering) const NOT_AN_INT32_CODE: &str = "smelt::int32-not-int32";
/// Diagnostic code for a function with an int32 parameter used as a value (TS100033 in Bun's proposal).
pub(in crate::lowering) const USED_AS_A_VALUE_CODE: &str = "smelt::int32-function-as-value";
/// Diagnostic code for a member that is int32 in only one of two related types (TS100034 in Bun's proposal).
pub(in crate::lowering) const DIFFERS_CODE: &str = "smelt::int32-differs";

/// The expression `id` of `body`.
fn expr_at(body: &Body, id: ExprId) -> &Expr {
    &body.exprs[id.0 as usize]
}

/// Whether `ty` is an int32 slot, and whether it is the optional form.
fn int32_slot(types: &smelt_hir::TypeInterner, ty: TypeId) -> Option<bool> {
    match types.get(ty)? {
        Type::FixedInt(IntWidth::I32) => Some(false),
        Type::Optional(inner, _) if types.get(*inner) == Some(&Type::FixedInt(IntWidth::I32)) => {
            Some(true)
        }
        _ => None,
    }
}

/// Whether a value is written out part by part, and checked that way.
const fn is_followed(kind: &ExprKind) -> bool {
    matches!(
        kind,
        ExprKind::DictLit(_)
            | ExprKind::ListLit(_)
            | ExprKind::SetLit(_)
            | ExprKind::TupleLit(_)
            | ExprKind::Conditional { .. }
            | ExprKind::Block(_)
    )
}

/// Builds a diagnostic of the int32 family.
fn int32_error(code: &'static str, span: Span, message: String) -> SmeltError {
    SmeltError {
        code,
        category: DiagnosticCategory::TypeConstraint,
        span,
        message,
        note: None,
    }
}

/// The slot a value is stored into, for the diagnostic's subject.
#[derive(Debug, Clone)]
enum Int32Place {
    /// A local variable: `'name'`.
    Variable(String),
    /// A parameter of a function: `Parameter 'by' of 'advance'`.
    Parameter {
        /// Parameter name.
        name: String,
        /// Function name, when it has one.
        function: Option<String>,
    },
    /// A property of a class or interface: `Property 'column' of 'Cursor'`.
    Property {
        /// Property name.
        name: String,
        /// Declaring type name, when known.
        container: Option<String>,
    },
    /// A function's result: `The result of 'advance'`.
    Result(Option<String>),
}

impl Int32Place {
    /// The subject of an int32 diagnostic, in the wording of Bun's proposal.
    fn describe(&self) -> String {
        match self {
            Self::Variable(name) => format!("'{name}'"),
            Self::Parameter {
                name,
                function: Some(function),
            } => format!("Parameter '{name}' of '{function}'"),
            Self::Parameter {
                name,
                function: None,
            } => format!("Parameter '{name}'"),
            Self::Property {
                name,
                container: Some(container),
            } => format!("Property '{name}' of '{container}'"),
            Self::Property {
                name,
                container: None,
            } => format!("Property '{name}'"),
            Self::Result(Some(function)) => format!("The result of '{function}'"),
            Self::Result(None) => "The result of this function".to_owned(),
        }
    }
}

/// Why a value could not be proven an int32.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Unproven {
    /// The value is a whole number in this range, which leaves the int32 range.
    Range(i128, i128),
    /// A division can leave a fraction.
    Division,
    /// A product can be too large to be exact, and it can be `-0`.
    Product,
    /// A remainder can be `-0` or `NaN`.
    Remainder,
    /// A power can be out of range or have a fraction.
    Power,
    /// The negative of `0` is `-0`.
    Negation,
    /// Nothing more is known than that it is a `number`.
    Number,
}

impl Unproven {
    /// The reason, in the wording of Bun's proposal.
    fn describe(&self) -> String {
        match self {
            Self::Range(minimum, maximum) => {
                format!("it can be anything from {minimum} to {maximum}")
            }
            Self::Division => "a division can leave a fraction".to_owned(),
            Self::Product => "a product can be too large to be exact, and it can be -0".to_owned(),
            Self::Remainder => "a remainder can be -0 or NaN".to_owned(),
            Self::Power => "a power can be out of range or have a fraction".to_owned(),
            Self::Negation => "the negative of 0 is -0, which is not an int32".to_owned(),
            Self::Number => "all that is known is that it is a 'number', which can have a fraction, be out of range, or be NaN or -0".to_owned(),
        }
    }
}

/// Proves values to be int32s by interval reasoning over HIR expressions.
///
/// A proven value is a whole number in `[-2^31, 2^31 - 1]` that is never `-0`
/// or `NaN`. The rules are the table of
/// Bun's proposal:
///
/// * an integer constant in range (constants are folded through `-`, `+`,
///   `-`, `*`, `/`, `%` and `**` first);
/// * another int32: a variable, a field, a parameter, a result (each read is a
///   `ToFloat` conversion of an int32 slot);
/// * `a | b`, `a & b`, `a ^ b`, `~a`, `a << n`, `a >> n` of any numbers, and
///   `a >>> n` when its range fits (`a >>> 0` reaches `2^32 - 1`);
/// * `text.length`, `text.indexOf(..)` and `text.lastIndexOf(..)` of strings
///   (an array's `.length` reaches `2^32 - 1`);
/// * arithmetic whose interval stays in range (`(a & 255) * 3 + 1`), where a
///   product is only proven when it cannot be `-0` and a remainder only when
///   the dividend is not negative and the divisor positive;
/// * `Math.max` and `Math.min` of proven values, and the length of a list
///   literal;
/// * a `number` counter that starts at a proven value and that every write moves
///   by one, where a test bounds it (`for (let i = 0; i < 3; i++)`);
/// * `i + 1` and `i++` where a test `i < end` (or `i <= end`, `i > start`,
///   `i >= start`) bounds `i`; the caller supplies the refined intervals.
struct Int32Prover<'a> {
    /// The body holding the expressions.
    body: &'a Body,
    /// The crate's types.
    types: &'a smelt_hir::TypeInterner,
    /// Locals whose range is known here: a `const` bound to a value with that
    /// range, or an int32 a dominating test narrowed.
    refined: &'a HashMap<LocalId, (i128, i128)>,
}

impl Int32Prover<'_> {
    /// The expression `id`.
    fn expr(&self, id: ExprId) -> &Expr {
        expr_at(self.body, id)
    }

    /// The constant `number` an expression always evaluates to, if any.
    fn constant(&self, id: ExprId) -> Option<f64> {
        match &self.expr(id).kind {
            ExprKind::Literal(Literal::Float(value)) => Some(*value),
            ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToFloat,
                operand,
            } => self.constant(*operand),
            ExprKind::UnaryOp {
                op: UnaryOp::Neg,
                operand,
            } => self.constant(*operand).map(|value| -value),
            ExprKind::BinOp { op, lhs, rhs } => {
                let (lhs, rhs) = (self.constant(*lhs)?, self.constant(*rhs)?);
                match op {
                    BinOp::Add => Some(lhs + rhs),
                    BinOp::Sub => Some(lhs - rhs),
                    BinOp::Mul => Some(lhs * rhs),
                    BinOp::Div => Some(lhs / rhs),
                    BinOp::Rem => Some(lhs % rhs),
                    _ => None,
                }
            }
            // A literal with a spread is another expression.
            ExprKind::Len { operand } => match &self.expr(*operand).kind {
                ExprKind::ListLit(items) => u32::try_from(items.len()).ok().map(f64::from),
                _ => None,
            },
            ExprKind::NumericPow { base, exponent } => {
                let (base, exponent) = (self.constant(*base)?, self.constant(*exponent)?);
                // JavaScript differs from IEEE `pow` here: `1 ** NaN` is `NaN`.
                if exponent.is_nan()
                    || (exponent.is_infinite() && whole_number(base.abs()) == Some(1))
                {
                    return Some(f64::NAN);
                }
                Some(base.powf(exponent))
            }
            _ => None,
        }
    }

    /// The interval of whole numbers (never `-0` or `NaN`) an expression is
    /// proven to stay in, or why none is known.
    ///
    /// The interval is exact arithmetic, and a `number` is only that up to
    /// `2^53`: a wider result says nothing about the rounded value, so it is
    /// no proof for what is computed from it (`(a * 2 ** 40) % 7`).
    fn interval(&self, id: ExprId) -> Result<(i128, i128), Unproven> {
        let (lo, hi) = self.unrounded_interval(id)?;
        if lo >= -MAX_EXACT && hi <= MAX_EXACT {
            return Ok((lo, hi));
        }
        Err(match self.expr(id).kind {
            ExprKind::BinOp { op: BinOp::Mul, .. } => Unproven::Product,
            _ => Unproven::Range(lo, hi),
        })
    }

    /// Whether an expression reads a slot that holds an int32 when present.
    fn reads_int32_slot(&self, id: ExprId) -> bool {
        let expr = self.expr(id);
        match &expr.kind {
            ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToFloat,
                operand,
            } => self.reads_int32_slot(*operand),
            kind => is_slot_read(kind) && int32_slot(self.types, expr.ty).is_some(),
        }
    }

    /// [`Self::interval`] before the check that it is exact.
    fn unrounded_interval(&self, id: ExprId) -> Result<(i128, i128), Unproven> {
        if let Some(value) = self.constant(id) {
            return whole_number(value)
                .map(|value| (value, value))
                .ok_or(Unproven::Number);
        }
        let expr = self.expr(id);
        match &expr.kind {
            ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToFloat,
                operand,
            } => self.interval(*operand),
            // Already proven where it was converted.
            ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToInt32,
                ..
            } => Ok((INT32_MIN, INT32_MAX)),
            ExprKind::Local(local) if self.refined.contains_key(local) => Ok(self.refined[local]),
            kind if is_slot_read(kind) && int32_slot(self.types, expr.ty) == Some(false) => {
                Ok((INT32_MIN, INT32_MAX))
            }
            // The value of an assignment expression is its block's.
            ExprKind::Block(block) => self.body.blocks[block.0 as usize]
                .tail
                .map_or(Err(Unproven::Number), |tail| self.interval(tail)),
            // `a: int32 = 1` binds what the caller passed, an int32, or the
            // default.
            ExprKind::OptionalCoalesce { optional, fallback }
            | ExprKind::OptionalDefault { optional, fallback }
                if self.reads_int32_slot(*optional) =>
            {
                let (lo, hi) = self.interval(*fallback)?;
                Ok((lo.min(INT32_MIN), hi.max(INT32_MAX)))
            }
            ExprKind::BinOp { op, lhs, rhs } => self.binary_interval(*op, *lhs, *rhs),
            ExprKind::UnaryOp {
                op: UnaryOp::Neg,
                operand,
            } => {
                let (lo, hi) = self.interval(*operand)?;
                if lo <= 0 && hi >= 0 {
                    return Err(Unproven::Negation);
                }
                Ok((-hi, -lo))
            }
            ExprKind::Conditional {
                then_expr,
                else_expr,
                ..
            } => {
                let (then_range, else_range) =
                    (self.interval(*then_expr)?, self.interval(*else_expr)?);
                Ok((
                    then_range.0.min(else_range.0),
                    then_range.1.max(else_range.1),
                ))
            }
            ExprKind::Len { operand } => match self.types.get(self.expr(*operand).ty) {
                Some(Type::String) => Ok((0, MAX_STRING_LENGTH)),
                _ => Err(Unproven::Range(0, MAX_ARRAY_LENGTH)),
            },
            ExprKind::StringSearch {
                op: StringSearchOp::Find | StringSearchOp::RFind | StringSearchOp::Regex,
                ..
            } => Ok((-1, MAX_STRING_LENGTH - 1)),
            ExprKind::NumericExtrema {
                op,
                args,
                spread: None,
            } => {
                let pick = |a: i128, b: i128| match op {
                    NumericExtremaOp::Max => a.max(b),
                    NumericExtremaOp::Min => a.min(b),
                };
                let mut ranges = args.iter().map(|arg| self.interval(*arg));
                let first = ranges.next().unwrap_or(Err(Unproven::Number))?;
                ranges.try_fold(first, |found, range| {
                    let range = range?;
                    Ok((pick(found.0, range.0), pick(found.1, range.1)))
                })
            }
            ExprKind::NumericPow { .. } => Err(Unproven::Power),
            ExprKind::NumericUnaryFunc {
                op: smelt_hir::NumericUnaryFuncOp::Clz32,
                ..
            } => Ok((0, 32)),
            _ => Err(Unproven::Number),
        }
    }

    /// The interval of a binary operation.
    fn binary_interval(
        &self,
        op: BinOp,
        lhs: ExprId,
        rhs: ExprId,
    ) -> Result<(i128, i128), Unproven> {
        match op {
            BinOp::BitOr | BinOp::BitXor | BinOp::Shl | BinOp::IMul => Ok((INT32_MIN, INT32_MAX)),
            BinOp::BitAnd => {
                // A mask that is known not negative bounds the result to `[0, mask]`.
                Ok([lhs, rhs]
                    .into_iter()
                    .filter_map(|side| self.interval(side).ok())
                    .filter(|(lo, hi)| *lo >= 0 && *hi <= INT32_MAX)
                    .map(|(_, hi)| hi)
                    .min()
                    .map_or((INT32_MIN, INT32_MAX), |mask| (0, mask)))
            }
            BinOp::Shr => {
                // `a >> n` with a constant shift divides the int32 range.
                Ok(self.constant(rhs).and_then(whole_number).map_or(
                    (INT32_MIN, INT32_MAX),
                    |shift| {
                        let shift = shift.rem_euclid(32);
                        (INT32_MIN >> shift, INT32_MAX >> shift)
                    },
                ))
            }
            BinOp::UShr => {
                let top = self
                    .constant(rhs)
                    .and_then(whole_number)
                    .map_or(MAX_ARRAY_LENGTH, |shift| {
                        MAX_ARRAY_LENGTH >> shift.rem_euclid(32)
                    });
                Ok((0, top))
            }
            BinOp::Add => {
                let (left, right) = (self.interval(lhs)?, self.interval(rhs)?);
                Ok((left.0 + right.0, left.1 + right.1))
            }
            BinOp::Sub => {
                let (left, right) = (self.interval(lhs)?, self.interval(rhs)?);
                Ok((left.0 - right.1, left.1 - right.0))
            }
            BinOp::Mul => {
                let (Ok(left), Ok(right)) = (self.interval(lhs), self.interval(rhs)) else {
                    return Err(Unproven::Product);
                };
                // `0 * -n` is `-0`: a product is only an int32 when no factor
                // can be zero while the other can be negative.
                let zero_with_negative =
                    (contains_zero(left) && right.0 < 0) || (contains_zero(right) && left.0 < 0);
                if zero_with_negative {
                    return Err(Unproven::Product);
                }
                let products = [
                    left.0 * right.0,
                    left.0 * right.1,
                    left.1 * right.0,
                    left.1 * right.1,
                ];
                let lo = products.iter().copied().min().unwrap_or(0);
                let hi = products.iter().copied().max().unwrap_or(0);
                Ok((lo, hi))
            }
            BinOp::Rem => {
                let (Ok(dividend), Ok(divisor)) = (self.interval(lhs), self.interval(rhs)) else {
                    return Err(Unproven::Remainder);
                };
                if dividend.0 < 0 || divisor.0 <= 0 {
                    return Err(Unproven::Remainder);
                }
                Ok((0, dividend.1.min(divisor.1 - 1)))
            }
            BinOp::Div => Err(Unproven::Division),
            _ => Err(Unproven::Number),
        }
    }

    /// Ranges a test `cond == sense` gives to the int32 locals it compares.
    ///
    /// Understands `<`, `<=`, `>`, `>=` between an int32 local and an
    /// expression with a proven range, `&&` when `sense` is true and `||` when
    /// it is false.
    fn refine_from(&self, cond: ExprId, sense: bool, refined: &mut HashMap<LocalId, (i128, i128)>) {
        // `a && b` is `a ? b : false`, and `a || b` is `a ? true : b`: the
        // constant arm is not the one taken when the test comes out otherwise.
        if let ExprKind::Conditional {
            cond: test,
            then_expr,
            else_expr,
        } = self.expr(cond).kind
        {
            let constant = |id: ExprId| match self.expr(id).kind {
                ExprKind::Literal(Literal::Bool(value)) => Some(value),
                _ => None,
            };
            if constant(else_expr) == Some(!sense) {
                self.refine_from(test, true, refined);
                self.refine_from(then_expr, sense, refined);
            } else if constant(then_expr) == Some(!sense) {
                self.refine_from(test, false, refined);
                self.refine_from(else_expr, sense, refined);
            }
            return;
        }
        let ExprKind::BinOp { op, lhs, rhs } = self.expr(cond).kind else {
            if let ExprKind::UnaryOp {
                op: UnaryOp::Not,
                operand,
            } = self.expr(cond).kind
            {
                self.refine_from(operand, !sense, refined);
            }
            return;
        };
        if (op == BinOp::And && sense) || (op == BinOp::Or && !sense) {
            self.refine_from(lhs, sense, refined);
            self.refine_from(rhs, sense, refined);
            return;
        }
        let op = if sense {
            op
        } else {
            match op {
                BinOp::Lt => BinOp::Gte,
                BinOp::Lte => BinOp::Gt,
                BinOp::Gt => BinOp::Lte,
                BinOp::Gte => BinOp::Lt,
                _ => return,
            }
        };
        let local_of = |side: ExprId| match &self.expr(side).kind {
            ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToFloat,
                operand,
            } => match self.expr(*operand).kind {
                ExprKind::Local(local)
                    if int32_slot(self.types, self.expr(*operand).ty) == Some(false) =>
                {
                    Some(local)
                }
                _ => None,
            },
            // A `number` that is known to be whole ([`counter_range`]).
            ExprKind::Local(local) => self.refined.contains_key(local).then_some(*local),
            _ => None,
        };
        let mut narrow = |local: LocalId, lo: i128, hi: i128| {
            let entry = refined.entry(local).or_insert_with(|| {
                self.refined
                    .get(&local)
                    .copied()
                    .unwrap_or((INT32_MIN, INT32_MAX))
            });
            entry.0 = entry.0.max(lo);
            entry.1 = entry.1.min(hi);
        };
        if let (Some(local), Ok(bound)) = (local_of(lhs), self.interval(rhs)) {
            match op {
                BinOp::Lt => narrow(local, -MAX_EXACT, bound.1 - 1),
                BinOp::Lte => narrow(local, -MAX_EXACT, bound.1),
                BinOp::Gt => narrow(local, bound.0 + 1, MAX_EXACT),
                BinOp::Gte => narrow(local, bound.0, MAX_EXACT),
                _ => {}
            }
        }
        if let (Some(local), Ok(bound)) = (local_of(rhs), self.interval(lhs)) {
            match op {
                BinOp::Gt => narrow(local, -MAX_EXACT, bound.1 - 1),
                BinOp::Gte => narrow(local, -MAX_EXACT, bound.1),
                BinOp::Lt => narrow(local, bound.0 + 1, MAX_EXACT),
                BinOp::Lte => narrow(local, bound.0, MAX_EXACT),
                _ => {}
            }
        }
    }
}

/// Whether an expression reads a slot (so an int32 type on it is a proven
/// fact about the stored value) rather than computing a new value.
const fn is_slot_read(kind: &ExprKind) -> bool {
    matches!(
        kind,
        ExprKind::Local(_)
            | ExprKind::Field { .. }
            | ExprKind::OptionalField { .. }
            | ExprKind::GlobalGet { .. }
            | ExprKind::Call { .. }
            | ExprKind::Method { .. }
            | ExprKind::OptionalMethod { .. }
            | ExprKind::ClosureCall { .. }
    )
}

/// The range of a `number` that starts in `start` and that every write moves by
/// one, `up`, `down` or both.
///
/// It stays whole and never becomes `-0`. It cannot pass `2^53`: one more than
/// that rounds back to it.
fn counter_range(start: (i128, i128), up: bool, down: bool) -> (i128, i128) {
    (
        if down { -MAX_EXACT } else { start.0 },
        if up { MAX_EXACT } else { start.1 },
    )
}

/// Whether an interval holds `0`.
const fn contains_zero(range: (i128, i128)) -> bool {
    range.0 <= 0 && range.1 >= 0
}

/// `value` as a whole number, when it is one and not `-0`.
fn whole_number(value: f64) -> Option<i128> {
    if !value.is_finite()
        || value.fract() != 0.0_f64
        || (value == 0.0_f64 && value.is_sign_negative())
        || value.abs() > 9_007_199_254_740_992.0_f64
    {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "value is integral and within 2^53, so it converts exactly"
    )]
    Some(value as i128)
}

/// One test known to hold (or fail) where a statement or expression runs.
#[derive(Debug, Clone)]
struct Guard {
    /// The tested condition.
    cond: ExprId,
    /// Whether the condition is true (`then`) or false (`else`) there.
    sense: bool,
    /// The blocks the test governs, to look for other writes in.
    blocks: Vec<BlockId>,
    /// The expressions the test governs (`a < 9 ? f(a + 1) : 0`).
    exprs: Vec<ExprId>,
    /// Loop nesting depth of the statements the test governs directly. A
    /// store nested in a further loop runs many times per test, so the test
    /// bounds its own write only at exactly this depth.
    depth: usize,
}

/// Where the walk over one body stands.
struct StoreWalk<'r> {
    /// The body's declared result and its display name.
    result: Option<&'r (TypeId, Option<String>)>,
    /// The classes and interfaces that carry an int32.
    records: &'r Records,
    /// The tests that dominate the position, innermost last.
    guards: Vec<Guard>,
    /// The innermost statement being walked.
    statement: Option<StmtId>,
    /// Loop nesting depth.
    depth: usize,
    /// The `const` numbers bound so far to a value with a proven range. Such a
    /// local holds that value wherever it is read, so the range is its own.
    constants: HashMap<LocalId, (i128, i128)>,
    /// The expressions already walked: a desugaring can share one.
    visited: HashSet<ExprId>,
}

/// Where a child of an expression is stored.
#[derive(Debug, Clone)]
enum Slot {
    /// It is only read.
    Read,
    /// Into a slot of this type.
    Of(TypeId, Int32Place),
    /// Its members are copied into a record of this type.
    CopiedInto(TypeId),
    /// Somewhere in a value of this type, as a part of it that it can be.
    Among(TypeId),
    /// It is a container, and these parts of it go somewhere in a value.
    Gives {
        /// The types of the parts.
        parts: Vec<TypeId>,
        /// The type of the value they go into.
        into: TypeId,
    },
    /// It is a function that the operation calls.
    Callback {
        /// The type of each argument; `None` for a number.
        given: Vec<Option<TypeId>>,
        /// The type of what its results go into, when they are kept.
        returned: Option<TypeId>,
    },
    /// Nothing states where: anywhere the operation's other operands and its
    /// result have room for it. An operation this module does not know is one.
    Unstated,
}

impl ModuleBuilder<'_> {
    /// Whether `reference` names Bun's `int32`.
    ///
    /// The test is the name's ORIGIN, not its spelling: the local name must
    /// be imported from `"bun"` as its `int32` export (under any alias), or be
    /// `int32` read through a namespace import of `"bun"`. A module's own
    /// `type int32 = number` is not imported, so it stays a `number`.
    pub(in crate::lowering) fn is_bun_int32_reference(
        &self,
        reference: &TSTypeReference<'_>,
    ) -> bool {
        if reference.type_arguments.is_some() {
            return false;
        }
        match &reference.type_name {
            TSTypeName::IdentifierReference(name) => {
                let local = name.name.as_str();
                self.imports.import_source(local) == Some(BUN_MODULE)
                    && self.imports.imported_name(local) == Some(INT32_EXPORT)
            }
            TSTypeName::QualifiedName(qualified) => {
                let TSTypeName::IdentifierReference(namespace) = &qualified.left else {
                    return false;
                };
                let namespace = namespace.name.as_str();
                qualified.right.name.as_str() == INT32_EXPORT
                    && self.names_import_namespace(namespace)
                    && self.imports.import_source(namespace) == Some(BUN_MODULE)
            }
            TSTypeName::ThisExpression(_) => false,
        }
    }

    /// Whether a type annotation is exactly Bun's `int32`.
    pub(in crate::lowering) fn is_bun_int32_annotation(&self, ty: &TSType<'_>) -> bool {
        match ty {
            TSType::TSTypeReference(reference) => self.is_bun_int32_reference(reference),
            TSType::TSParenthesizedType(inner) => {
                self.is_bun_int32_annotation(&inner.type_annotation)
            }
            _ => false,
        }
    }

    /// `ty` with every int32 slot type NESTED in it replaced by `number`.
    ///
    /// `keep_top` keeps a top-level `FixedInt(I32)`: that is the "whole type"
    /// position (an aliased `type I = int32` used as a field's type). Only the
    /// shapes that can hold a type are rebuilt; everything else is returned as
    /// is.
    pub(in crate::lowering) fn int32_only_as_whole_type(
        &mut self,
        ty: TypeId,
        keep_top: bool,
    ) -> TypeId {
        // The interner's index, not a scan of every type per annotation (#571).
        let int32 = Type::FixedInt(IntWidth::I32);
        if self.ctx.krate.types.lookup(&int32).is_none() {
            return ty;
        }
        self.strip_nested_int32(ty, keep_top, 0)
    }

    /// Recursive worker of [`Self::int32_only_as_whole_type`].
    fn strip_nested_int32(&mut self, ty: TypeId, keep_top: bool, depth: usize) -> TypeId {
        if depth > 32 {
            return ty;
        }
        let Some(shape) = self.ctx.krate.types.get(ty).cloned() else {
            return ty;
        };
        let nested =
            |builder: &mut Self, inner: TypeId| builder.strip_nested_int32(inner, false, depth + 1);
        let rebuilt = match shape {
            Type::FixedInt(IntWidth::I32) if keep_top => return ty,
            Type::FixedInt(IntWidth::I32) => Type::Float,
            // Every other layer keeps its shape with each child rewritten,
            // through the one child visitor, so no variant is skipped.
            other => {
                let Some(rewritten) = other.try_map_children(|child| Some(nested(self, child)))
                else {
                    return ty;
                };
                rewritten
            }
        };
        self.ctx.krate.types.intern(rebuilt)
    }

    /// Converts a read of an int32 slot into the `number` it denotes.
    ///
    /// Called on every lowered expression: an expression typed as an int32 slot
    /// (a variable, field, parameter or call result) becomes an exact `ToFloat`
    /// conversion of it, so every consumer sees an ordinary `number`. Anything
    /// else is returned unchanged.
    pub(in crate::lowering) fn int32_read_as_number(
        &mut self,
        expr: ExprId,
        body: &mut Body,
    ) -> ExprId {
        let ty = body.exprs[expr.0 as usize].ty;
        let Some(optional) = int32_slot(&self.ctx.krate.types, ty) else {
            return expr;
        };
        let float = self.ctx.krate.types.intern(Type::Float);
        let number = if optional {
            self.ctx
                .krate
                .types
                .intern(Type::Optional(float, Absence::Undefined))
        } else {
            float
        };
        let span = body.exprs[expr.0 as usize].span;
        body.push_expr(Expr {
            kind: ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToFloat,
                operand: expr,
            },
            ty: number,
            span,
        })
    }

    /// Lowers JavaScript `~a`.
    ///
    /// `~a` is `ToInt32(a)` with every bit flipped, which is exactly
    /// `a ^ -1`: the existing exact `ToInt32` bitwise lowering then applies,
    /// and the result is a `number` (an int32, by the prover's table).
    pub(in crate::lowering) fn bitwise_not_expression(
        &mut self,
        unary: &oxc::ast::ast::UnaryExpression<'_>,
        body: &mut Body,
    ) -> Result<ExprId, SmeltError> {
        let argument = self.expression(&unary.argument, body)?;
        let operand = self.negated_operand(argument, body);
        let span = self.span(unary.span.start, unary.span.end);
        if let Some(not) = self.bigint_bitwise_not(operand, span, body) {
            return Ok(not);
        }
        let float = self.ctx.krate.types.intern(Type::Float);
        let all_ones = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Float(-1.0)),
            ty: float,
            span,
        });
        let answer = body.push_expr(Expr {
            kind: ExprKind::BinOp {
                op: BinOp::BitXor,
                lhs: operand,
                rhs: all_ones,
            },
            ty: float,
            span,
        });
        self.note_computation(answer, BinOp::BitXor, (argument, all_ones), body);
        Ok(answer)
    }

    /// TS100034 for a class member whose int32-ness differs from the member
    /// of the interface it implements, if that is why the member types differ.
    pub(in crate::lowering) fn int32_member_mismatch(
        &self,
        class: Symbol,
        interface: Symbol,
        member: Symbol,
        class_ty: TypeId,
        interface_ty: TypeId,
        span: Span,
    ) -> Option<SmeltError> {
        let types = &self.ctx.krate.types;
        if int32_slot(types, class_ty).is_some() == int32_slot(types, interface_ty).is_some() {
            return None;
        }
        Some(int32_error(
            DIFFERS_CODE,
            span,
            format!(
                "A '{}' is used as a '{}', and '{}' is an 'int32' in only one of the two. Declare it 'int32' in both, or in neither.",
                self.source_symbol(class),
                self.source_symbol(interface),
                self.source_symbol(member),
            ),
        ))
    }

    /// Lowers `value as int32`: Bun's proposal converts between primitives here,
    /// so it is `value | 0` (`ToInt32`), a `number`.
    pub(in crate::lowering) fn int32_assertion_expression(
        &mut self,
        value: ExprId,
        span: oxc::span::Span,
        body: &mut Body,
    ) -> ExprId {
        let span = self.span(span.start, span.end);
        self.int32_bit_or_zero(value, span, body)
    }

    /// `value | 0`.
    fn int32_bit_or_zero(&mut self, value: ExprId, span: Span, body: &mut Body) -> ExprId {
        let float = self.ctx.krate.types.intern(Type::Float);
        let zero = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Float(0.0)),
            ty: float,
            span,
        });
        body.push_expr(Expr {
            kind: ExprKind::BinOp {
                op: BinOp::BitOr,
                lhs: value,
                rhs: zero,
            },
            ty: float,
            span,
        })
    }

    /// Proves and converts every int32 store in the bodies lowered for this module.
    ///
    /// Runs once, after the module's items and bodies exist, so every
    /// signature a store needs (a callee's parameters, a method's, a class's
    /// fields) is known. Also reports a function with an int32 parameter used
    /// as a value (TS100033) and a member that is int32 in only one of a class
    /// and the interface or base class it is used as (TS100034).
    pub(in crate::lowering) fn finish_int32_bodies(
        &mut self,
        first_body: usize,
        module_items: &[ItemId],
    ) -> Result<(), SmeltError> {
        if !self
            .ctx
            .krate
            .types
            .all()
            .contains(&Type::FixedInt(IntWidth::I32))
        {
            return Ok(());
        }
        let records = Records::of(&self.ctx.krate);
        self.check_int32_members_agree(&records, module_items)?;
        let results = self.body_results();
        // The pass rewrites bodies in place and reads only items, types and
        // symbols. The bodies are moved out of the crate for its duration, so
        // `krate.bodies` is empty while it runs: a read of another body through
        // the crate cannot observe a placeholder or a half-rewritten body (it
        // finds nothing), and every body is put back on every exit path.
        let mut bodies = std::mem::take(&mut self.ctx.krate.bodies);
        let outcome = bodies.iter_mut().skip(first_body).try_for_each(|body| {
            let id = body.id;
            self.finish_int32_body(body, &records, results.get(&id))
        });
        self.ctx.krate.bodies = bodies;
        outcome
    }

    /// Whether the record `wanted` says `number` where the record `narrower` has
    /// an int32, so that `narrower` must not type a value written for `wanted`.
    pub(in crate::lowering) fn int32_narrower_than(
        &self,
        narrower: TypeId,
        wanted: TypeId,
    ) -> bool {
        let types = &self.ctx.krate.types;
        narrower != wanted
            && types.all().contains(&Type::FixedInt(IntWidth::I32))
            && Records::of(&self.ctx.krate)
                .agree(types, wanted, narrower, Extent::Seen)
                .is_err_and(|differs| differs.value.is_some())
    }

    /// Whether a value of type `ty` can reach an int32 member of a record.
    pub(in crate::lowering) fn reaches_int32(&self, ty: TypeId) -> bool {
        let types = &self.ctx.krate.types;
        types.all().contains(&Type::FixedInt(IntWidth::I32))
            && Records::of(&self.ctx.krate).holds(types, ty)
    }

    /// The type of an expression that answers a record seen as `view`
    /// ([`Self::int32_narrower_than`]) or a value of type `other`: `view` with
    /// the absences of `other` added.
    ///
    /// `None` where `view` cannot hold every present value of `other` as it is
    /// (`up ? cursor : "text"` where a `{ x: number }` is asked for).
    pub(in crate::lowering) fn view_holding(
        &mut self,
        view: TypeId,
        other: TypeId,
    ) -> Option<TypeId> {
        let types = &self.ctx.krate.types;
        let (view_base, view_undefined, view_null) = peel_optional(types, view);
        let (base, undefined, null) = peel_optional(types, other);
        let (undefined, null) = match types.get(base) {
            Some(Type::None(Absence::Undefined)) => (true, null),
            Some(Type::None(Absence::Null)) => (undefined, true),
            _ if Records::of(&self.ctx.krate).holds_as_is(
                types,
                view_base,
                base,
                &mut HashSet::new(),
            ) =>
            {
                (undefined, null)
            }
            _ => return None,
        };
        Some(rebuild_optional(
            &mut self.ctx.krate.types,
            view_base,
            view_undefined || undefined,
            view_null || null,
        ))
    }

    /// Every body's declared result type and display name.
    fn body_results(&self) -> HashMap<BodyId, (TypeId, Option<String>)> {
        let mut results = HashMap::new();
        for item in &self.ctx.krate.items {
            if let Item::Function(function) = item
                && let Some(body) = function.body
            {
                let name = self.source_symbol(function.name);
                results.insert(body, (function.return_ty, Some(name)));
            }
        }
        for body in &self.ctx.krate.bodies {
            for expr in &body.exprs {
                match &expr.kind {
                    ExprKind::Closure(closure) => {
                        results
                            .entry(closure.body)
                            .or_insert((closure.return_ty, None));
                    }
                    ExprKind::Lambda {
                        body: lambda,
                        return_ty,
                    } => {
                        results.entry(*lambda).or_insert((*return_ty, None));
                    }
                    _ => {}
                }
            }
        }
        results
    }

    /// The source spelling of a symbol.
    fn source_symbol(&self, symbol: Symbol) -> String {
        self.ctx
            .krate
            .symbols
            .source(symbol)
            .or_else(|| self.ctx.krate.symbols.get(symbol))
            .unwrap_or("<anonymous>")
            .to_owned()
    }

    /// Proves and converts the int32 stores of one body.
    fn finish_int32_body(
        &mut self,
        body: &mut Body,
        records: &Records,
        result: Option<&(TypeId, Option<String>)>,
    ) -> Result<(), SmeltError> {
        self.check_int32_function_values(body)?;
        self.int32_arithmetic_as_number(body);
        let root = body.root;
        let mut walk = StoreWalk {
            result,
            records,
            guards: Vec::new(),
            statement: None,
            depth: 0,
            constants: HashMap::new(),
            visited: HashSet::new(),
        };
        let written = body.exprs.len();
        self.walk_int32_block(body, root, &mut walk)?;
        if let Some((return_ty, name)) = result
            && let Some(tail) = body.blocks[root.0 as usize].tail
        {
            let slot = Slot::Of(*return_ty, Int32Place::Result(name.clone()));
            let converted = self.store(body, tail, &slot, &walk)?;
            body.blocks[root.0 as usize].tail = Some(converted);
        }
        // An expression no statement reaches is checked too, with no test to
        // help it, so that the walk cannot leave a store out.
        for index in 0..written {
            let id = ExprId(u32::try_from(index).unwrap_or(u32::MAX));
            self.walk_int32_expr(body, id, &mut walk)?;
        }
        self.wrap_unconverted_int32_reads(body);
        Ok(())
    }

    /// Stores `value` in `slot`: the one place every store passes through.
    ///
    /// An int32 slot takes a proven value, converted. Any other slot takes the
    /// value as it is, once what it carries into the slot's records is proven.
    /// Returns the expression to store.
    fn store(
        &mut self,
        body: &mut Body,
        value: ExprId,
        slot: &Slot,
        walk: &StoreWalk<'_>,
    ) -> Result<ExprId, SmeltError> {
        match slot {
            Slot::Of(ty, place) => {
                let refined = self.refinements(body, walk);
                if int32_slot(&self.ctx.krate.types, *ty).is_some() {
                    return self.int32_store(body, value, place, &refined);
                }
                self.check_int32_flow(body, value, *ty, walk.records, &refined)?;
                self.type_int32_literal(body, value, *ty, walk.records, &refined)?;
            }
            Slot::CopiedInto(ty) => {
                let refined = self.refinements(body, walk);
                if let ExprKind::DictLit(_) = body.exprs[value.0 as usize].kind {
                    self.check_int32_flow(body, value, *ty, walk.records, &refined)?;
                } else {
                    let value_ty = body.exprs[value.0 as usize].ty;
                    walk.records
                        .agree(&self.ctx.krate.types, value_ty, *ty, Extent::Copied)
                        .map_err(|differs| {
                            self.int32_differs(&differs, body.exprs[value.0 as usize].span)
                        })?;
                }
            }
            Slot::Among(ty) => self.check_int32_among(body, value, &[*ty], walk)?,
            Slot::Gives { parts, into } => {
                let expr = expr_at(body, value);
                if is_followed(&expr.kind) {
                    self.check_int32_among(body, value, &[*into], walk)?;
                } else {
                    let types = &self.ctx.krate.types;
                    parts
                        .iter()
                        .try_for_each(|part| walk.records.agree_as_part(types, *part, *into))
                        .map_err(|differs| self.int32_differs(&differs, expr.span))?;
                }
            }
            Slot::Callback { given, returned } => {
                self.check_int32_callback(body, value, given, *returned, walk)?;
            }
            Slot::Read | Slot::Unstated => {}
        }
        Ok(value)
    }

    /// Walks a block's statements, storing what each stores.
    fn walk_int32_block(
        &mut self,
        body: &mut Body,
        block: BlockId,
        walk: &mut StoreWalk<'_>,
    ) -> Result<(), SmeltError> {
        let outer = walk.statement;
        for statement in body.blocks[block.0 as usize].stmts.clone() {
            walk.statement = Some(statement);
            self.walk_int32_statement(body, statement, walk)?;
        }
        walk.statement = outer;
        if let Some(tail) = body.blocks[block.0 as usize].tail {
            self.walk_int32_expr(body, tail, walk)?;
        }
        Ok(())
    }

    /// Runs `inside`, the walk over what `guard` governs, under that test.
    fn walk_int32_guarded(
        &mut self,
        body: &mut Body,
        guard: Guard,
        walk: &mut StoreWalk<'_>,
        inside: impl FnOnce(&mut Self, &mut Body, &mut StoreWalk<'_>) -> Result<(), SmeltError>,
    ) -> Result<(), SmeltError> {
        let outer = std::mem::replace(&mut walk.depth, guard.depth);
        walk.guards.push(guard);
        inside(self, body, walk)?;
        walk.guards.pop();
        walk.depth = outer;
        Ok(())
    }

    /// Walks one statement; see [`Self::walk_int32_block`].
    fn walk_int32_statement(
        &mut self,
        body: &mut Body,
        statement: StmtId,
        walk: &mut StoreWalk<'_>,
    ) -> Result<(), SmeltError> {
        let index = statement.0 as usize;
        let depth = walk.depth;
        let guard = |cond, sense, blocks: &[BlockId], inside| Guard {
            cond,
            sense,
            blocks: blocks.to_vec(),
            exprs: Vec::new(),
            depth: inside,
        };
        match body.stmts[index].clone() {
            Stmt::Let {
                pat,
                value: Some(value),
                ..
            } => {
                self.walk_int32_expr(body, value, walk)?;
                if let Pattern::Binding(local) = body.patterns[pat.0 as usize]
                    && let Some(decl) = body.locals.get(local.0 as usize)
                {
                    let name = decl
                        .name
                        .map_or_else(|| "it".to_owned(), |name| self.source_symbol(name));
                    let types = &self.ctx.krate.types;
                    let number = matches!(types.get(decl.ty), Some(Type::Float))
                        || int32_slot(types, decl.ty) == Some(false);
                    let slot = Slot::Of(decl.ty, Int32Place::Variable(name));
                    let steps = if decl.mutable {
                        Self::int32_counter_steps(body, local)
                    } else {
                        Some((false, false))
                    };
                    if number && let Some((up, down)) = steps {
                        let refined = self.refinements(body, walk);
                        let prover = Int32Prover {
                            body,
                            types: &self.ctx.krate.types,
                            refined: &refined,
                        };
                        if let Ok(range) = prover.interval(value) {
                            walk.constants.insert(local, counter_range(range, up, down));
                        }
                    }
                    let converted = self.store(body, value, &slot, walk)?;
                    if let Stmt::Let { value: stored, .. } = &mut body.stmts[index] {
                        *stored = Some(converted);
                    }
                }
            }
            Stmt::Assign { target, value } => {
                let target = Self::int32_unwrapped_target(body, target);
                if let Stmt::Assign { target: slot, .. } = &mut body.stmts[index] {
                    *slot = target;
                }
                self.walk_int32_target(body, target, walk)?;
                self.walk_int32_expr(body, value, walk)?;
                let slot = self.int32_target_slot(body, target, walk.records);
                let converted = self.store(body, value, &slot, walk)?;
                if let Stmt::Assign { value: stored, .. } = &mut body.stmts[index] {
                    *stored = converted;
                }
            }
            Stmt::Return(Some(value)) => {
                self.walk_int32_expr(body, value, walk)?;
                if let Some((return_ty, name)) = walk.result {
                    let slot = Slot::Of(*return_ty, Int32Place::Result(name.clone()));
                    let converted = self.store(body, value, &slot, walk)?;
                    body.stmts[index] = Stmt::Return(Some(converted));
                }
            }
            Stmt::Expr(value) | Stmt::Throw(value) => self.walk_int32_expr(body, value, walk)?,
            Stmt::If {
                cond,
                then_block,
                else_block,
            } => {
                self.walk_int32_expr(body, cond, walk)?;
                for (block, sense) in [(Some(then_block), true), (else_block, false)] {
                    if let Some(block) = block {
                        self.walk_int32_guarded(
                            body,
                            guard(cond, sense, &[block], depth),
                            walk,
                            |this, body, walk| this.walk_int32_block(body, block, walk),
                        )?;
                    }
                }
            }
            Stmt::While { cond, body: inner } => {
                self.walk_int32_loop_test(body, cond, walk)?;
                self.walk_int32_guarded(
                    body,
                    guard(cond, true, &[inner], depth + 1),
                    walk,
                    |this, body, walk| this.walk_int32_block(body, inner, walk),
                )?;
            }
            Stmt::WhileUpdate {
                cond,
                body: inner,
                update_target,
                update_value,
            } => {
                self.walk_int32_loop_test(body, cond, walk)?;
                // The update runs after the body, so it is one of the writes
                // the test governs only where the update itself stands.
                self.walk_int32_guarded(
                    body,
                    guard(cond, true, &[inner], depth + 1),
                    walk,
                    |this, body, walk| this.walk_int32_block(body, inner, walk),
                )?;
                let target = Self::int32_unwrapped_target(body, update_target);
                let mut converted = update_value;
                let mut updating = guard(cond, true, &[inner], depth + 1);
                updating.exprs.push(update_value);
                self.walk_int32_guarded(body, updating, walk, |this, body, walk| {
                    this.walk_int32_target(body, target, walk)?;
                    this.walk_int32_expr(body, update_value, walk)?;
                    // The body's writes void the test, the update's own is not
                    // among the ones counted.
                    let slot = this.int32_target_slot(body, target, walk.records);
                    let outer = walk.statement.take();
                    converted = this.store(body, update_value, &slot, walk)?;
                    walk.statement = outer;
                    Ok(())
                })?;
                if let Stmt::WhileUpdate {
                    update_target: written,
                    update_value: stored,
                    ..
                } = &mut body.stmts[index]
                {
                    *written = target;
                    *stored = converted;
                }
            }
            Stmt::WhileUpdateBlock {
                cond,
                body: inner,
                update,
            } => {
                self.walk_int32_loop_test(body, cond, walk)?;
                // The body runs between the test and the update, so a write in
                // the update does not invalidate the test there; the update
                // itself sees the test only if the body never writes the
                // counter.
                self.walk_int32_guarded(
                    body,
                    guard(cond, true, &[inner], depth + 1),
                    walk,
                    |this, body, walk| this.walk_int32_block(body, inner, walk),
                )?;
                self.walk_int32_guarded(
                    body,
                    guard(cond, true, &[inner, update], depth + 1),
                    walk,
                    |this, body, walk| this.walk_int32_block(body, update, walk),
                )?;
            }
            Stmt::For {
                pat,
                iter,
                body: inner,
                walk: _,
            } => {
                self.walk_int32_expr(body, iter, walk)?;
                if let Some((name, span)) = body.pattern_locals(pat).into_iter().find_map(|local| {
                    let decl = body.locals.get(local.0 as usize)?;
                    int32_slot(&self.ctx.krate.types, decl.ty)?;
                    let name = decl
                        .name
                        .map_or_else(|| "it".to_owned(), |name| self.source_symbol(name));
                    Some((name, decl.span))
                }) {
                    return Err(int32_error(
                        UNPROVEN_CODE,
                        span,
                        format!(
                            "'{name}' is an 'int32', and the compiler cannot prove that what is assigned to '{name}' is one: the compiler does not follow a value through destructuring, the head of a loop or an assertion on the target. Assign it to a 'number' first, and store that with '| 0'."
                        ),
                    ));
                }
                walk.depth += 1;
                self.walk_int32_block(body, inner, walk)?;
                walk.depth = depth;
            }
            Stmt::Match {
                scrutinee,
                arms,
                default,
            } => {
                self.walk_int32_expr(body, scrutinee, walk)?;
                for block in arms.iter().map(|arm| arm.body).chain(default) {
                    self.walk_int32_block(body, block, walk)?;
                }
            }
            Stmt::TryCatch {
                body: inner,
                catch_body,
                finally_body,
                ..
            } => {
                for block in std::iter::once(inner).chain(catch_body).chain(finally_body) {
                    self.walk_int32_block(body, block, walk)?;
                }
            }
            Stmt::Managed {
                body: inner,
                catch_body,
                leave_body,
                ..
            } => {
                for block in [inner, catch_body, leave_body] {
                    self.walk_int32_block(body, block, walk)?;
                }
            }
            Stmt::Let { value: None, .. }
            | Stmt::Return(None)
            | Stmt::Break
            | Stmt::Continue
            | Stmt::LabelStart { .. }
            | Stmt::LabelEnd(_)
            | Stmt::BreakLabel(_)
            | Stmt::ContinueLabel(_) => {}
        }
        Ok(())
    }

    /// Walks a loop's test, which runs once per turn.
    fn walk_int32_loop_test(
        &mut self,
        body: &mut Body,
        cond: ExprId,
        walk: &mut StoreWalk<'_>,
    ) -> Result<(), SmeltError> {
        walk.depth += 1;
        self.walk_int32_expr(body, cond, walk)?;
        walk.depth -= 1;
        Ok(())
    }

    /// Walks the parts of an assignment target; the target itself is the slot.
    fn walk_int32_target(
        &mut self,
        body: &mut Body,
        target: ExprId,
        walk: &mut StoreWalk<'_>,
    ) -> Result<(), SmeltError> {
        walk.visited.insert(target);
        for child in body.exprs[target.0 as usize].kind.child_exprs() {
            self.walk_int32_expr(body, child, walk)?;
        }
        Ok(())
    }

    /// Walks an expression, storing what it and its operands store: an
    /// argument, a property, an element, the assignment inside `f(i++)`.
    fn walk_int32_expr(
        &mut self,
        body: &mut Body,
        id: ExprId,
        walk: &mut StoreWalk<'_>,
    ) -> Result<(), SmeltError> {
        if !walk.visited.insert(id) {
            return Ok(());
        }
        // `test ? a : b`, `a && b` and `a || b` evaluate an operand only where
        // the test came out one way.
        let guarded: Vec<(ExprId, ExprId, bool)> = match body.exprs[id.0 as usize].kind {
            ExprKind::Block(block) => return self.walk_int32_block(body, block, walk),
            ExprKind::Conditional {
                cond,
                then_expr,
                else_expr,
            } => vec![(cond, then_expr, true), (cond, else_expr, false)],
            ExprKind::BinOp {
                op: op @ (BinOp::And | BinOp::Or),
                lhs,
                rhs,
            } => vec![(lhs, rhs, op == BinOp::And)],
            _ => Vec::new(),
        };
        if let Some((cond, ..)) = guarded.first() {
            self.walk_int32_expr(body, *cond, walk)?;
        }
        for (cond, operand, sense) in guarded {
            let guard = Guard {
                cond,
                sense,
                blocks: Vec::new(),
                exprs: vec![operand],
                depth: walk.depth,
            };
            self.walk_int32_guarded(body, guard, walk, |this, body, walk| {
                this.walk_int32_expr(body, operand, walk)
            })?;
        }
        for child in body.exprs[id.0 as usize].kind.child_exprs() {
            self.walk_int32_expr(body, child, walk)?;
        }
        self.store_int32_operands(body, id, walk)
    }

    /// The raw slot behind an assignment target that expression lowering
    /// already converted to a `number` read.
    fn int32_unwrapped_target(body: &Body, target: ExprId) -> ExprId {
        match &body.exprs[target.0 as usize].kind {
            ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToFloat,
                operand,
            } if is_slot_read(&body.exprs[operand.0 as usize].kind) => *operand,
            _ => target,
        }
    }

    /// Checks a value that lands in a slot of type `slot`, which is no int32
    /// itself, for the int32 members it reaches.
    ///
    /// A literal is followed part by part, so each property that becomes an
    /// int32 member is proven like any other store. Any other value was stored
    /// under its own type, and has to agree with the slot's ([`Records`]).
    fn check_int32_flow(
        &self,
        body: &Body,
        value: ExprId,
        slot: TypeId,
        records: &Records,
        refined: &HashMap<LocalId, (i128, i128)>,
    ) -> Result<(), SmeltError> {
        let types = &self.ctx.krate.types;
        let expr = &body.exprs[value.0 as usize];
        if expr.ty == slot || !(records.holds(types, slot) || records.holds(types, expr.ty)) {
            return Ok(());
        }
        let follow =
            |part: ExprId, into: TypeId| self.check_int32_flow(body, part, into, records, refined);
        match (&expr.kind, types.get(slot)) {
            // An `async` function returns the promised value.
            (_, Some(Type::Future(inner)))
                if !matches!(types.get(expr.ty), Some(Type::Future(_))) =>
            {
                follow(value, *inner)
            }
            (
                ExprKind::Conditional {
                    then_expr: first,
                    else_expr: second,
                    ..
                }
                | ExprKind::OptionalCoalesce {
                    optional: first,
                    fallback: second,
                }
                | ExprKind::OptionalDefault {
                    optional: first,
                    fallback: second,
                },
                _,
            ) => {
                follow(*first, slot)?;
                follow(*second, slot)
            }
            (ExprKind::Block(block), _) => body.blocks[block.0 as usize]
                .tail
                .map_or(Ok(()), |tail| follow(tail, slot)),
            (
                ExprKind::DictLit(_)
                | ExprKind::ListLit(_)
                | ExprKind::SetLit(_)
                | ExprKind::TupleLit(_),
                Some(Type::Optional(inner, _)),
            ) => follow(value, *inner),
            // A value whose own type is an arm is held as that arm, as in
            // [`Records::agree`]: `f(up ? cursor : { column: 1.5 })`.
            (_, Some(Type::Union(arms))) if arms.contains(&expr.ty) => Ok(()),
            (ExprKind::DictLit(entries), Some(Type::Union(arms))) => {
                let written = |member: Symbol| {
                    entries.iter().any(|(key, _)| {
                        Self::int32_key_text(body, *key).as_deref()
                            == Some(self.source_symbol(member).as_str())
                    })
                };
                arms.iter()
                    .filter(|arm| match types.get(**arm) {
                        Some(Type::Class { name, .. }) => {
                            records.int32_fields(types, *name).into_iter().all(written)
                        }
                        _ => true,
                    })
                    .try_for_each(|arm| follow(value, *arm))
            }
            (ExprKind::ListLit(_) | ExprKind::TupleLit(_), Some(Type::Union(arms))) => arms
                .iter()
                .filter(|arm| matches!(types.get(**arm), Some(Type::List(_) | Type::Tuple(_))))
                .try_for_each(|arm| follow(value, *arm)),
            (
                ExprKind::ListLit(items) | ExprKind::SetLit(items) | ExprKind::TupleLit(items),
                Some(Type::List(item) | Type::Set(item)),
            ) => items.iter().try_for_each(|part| follow(*part, *item)),
            (ExprKind::ListLit(items) | ExprKind::TupleLit(items), Some(Type::Tuple(slots))) => {
                items
                    .iter()
                    .zip(slots)
                    .try_for_each(|(part, into)| follow(*part, *into))
            }
            (ExprKind::DictLit(entries), Some(Type::Dict(_, item) | Type::JsMap(_, item))) => {
                entries
                    .iter()
                    .try_for_each(|(_, part)| follow(*part, *item))
            }
            (ExprKind::DictLit(entries), Some(Type::Class { name, .. })) => {
                entries.iter().try_for_each(|(key, part)| {
                    self.check_int32_property(body, *key, *part, *name, records, refined)
                })
            }
            _ => records
                .agree(types, expr.ty, slot, Extent::Seen)
                .map_err(|differs| self.int32_differs(&differs, expr.span)),
        }
    }

    /// Checks one property of a literal that becomes a `record`.
    fn check_int32_property(
        &self,
        body: &Body,
        key: ExprId,
        value: ExprId,
        record: Symbol,
        records: &Records,
        refined: &HashMap<LocalId, (i128, i128)>,
    ) -> Result<(), SmeltError> {
        let types = &self.ctx.krate.types;
        let Some(name) = Self::int32_key_text(body, key) else {
            return Ok(());
        };
        let Some((symbol, member)) = records
            .members(record)
            .iter()
            .find(|(symbol, _)| self.source_symbol(*symbol) == name)
        else {
            return Ok(());
        };
        let expr = &body.exprs[value.0 as usize];
        match (member, types.get(expr.ty)) {
            (_, Some(Type::None(_))) => Ok(()),
            (Member::Field(ty), _) if int32_slot(types, *ty).is_some() => {
                let place = Int32Place::Property {
                    name,
                    container: Some(self.source_symbol(record)),
                };
                self.prove_int32(body, value, &place, refined)
            }
            (Member::Field(ty), _) => self.check_int32_flow(body, value, *ty, records, refined),
            (Member::Method { .. }, Some(Type::Function(function))) => {
                let differs = Differs {
                    value: None,
                    slot: record,
                    member: *symbol,
                };
                records
                    .function_agrees(types, function, member, &differs)
                    .map_err(|found| {
                        if found == differs {
                            self.int32_signature_differs(expr.span)
                        } else {
                            self.int32_differs(&found, expr.span)
                        }
                    })
            }
            (Member::Method { .. }, _) => Ok(()),
        }
    }

    /// The property a literal's key names, when it is written out.
    fn int32_key_text(body: &Body, key: ExprId) -> Option<String> {
        match &body.exprs[key.0 as usize].kind {
            ExprKind::Literal(Literal::String(text)) => Some(text.clone()),
            _ => None,
        }
    }

    /// The diagnostic for a value used as a record it does not agree with.
    fn int32_differs(&self, differs: &Differs, span: Span) -> SmeltError {
        let slot = self.source_symbol(differs.slot);
        let member = self.source_symbol(differs.member);
        let message = differs.value.map_or_else(
            || format!(
                "This value is used as a '{slot}', whose '{member}' takes an 'int32', and the compiler does not see what was stored in it: its own type is not '{slot}'. Declare it a '{slot}' where it is written."
            ),
            |value| format!(
                "A '{}' is used as a '{slot}', and '{member}' is an 'int32' in only one of the two. Declare it 'int32' in both, or in neither.",
                self.source_symbol(value)
            ),
        );
        int32_error(DIFFERS_CODE, span, message)
    }

    /// The diagnostic for a function whose own signature and the type it is
    /// used as disagree about a parameter or the result.
    fn int32_signature_differs(&self, span: Span) -> SmeltError {
        let what = self
            .int32_quoted_source(span)
            .unwrap_or_else(|| "This function".to_owned());
        int32_error(
            DIFFERS_CODE,
            span,
            format!(
                "{what} has a parameter or a result that is an 'int32' in only one of its own declaration and the type it is used as. Declare it 'int32' in both, or in neither."
            ),
        )
    }

    /// The slot an assignment to `target` stores into.
    fn int32_target_slot(&self, body: &Body, target: ExprId, records: &Records) -> Slot {
        let expr = &body.exprs[target.0 as usize];
        let types = &self.ctx.krate.types;
        let record_of = |receiver: ExprId| {
            let ty = body.exprs[receiver.0 as usize].ty;
            match types.get(peel_optional(types, ty).0) {
                Some(Type::Class { name, .. }) => Some(*name),
                _ => None,
            }
        };
        let property = |record: Symbol, name: Symbol, ty: TypeId| {
            Slot::Of(
                ty,
                Int32Place::Property {
                    name: self.source_symbol(name),
                    container: Some(self.source_symbol(record)),
                },
            )
        };
        match &expr.kind {
            ExprKind::Field { receiver, field } => {
                if let Some(record) = record_of(*receiver)
                    && let Some(ty) = records.setter(record, *field)
                {
                    return property(record, *field, ty);
                }
            }
            // `c["column"] = v`, and `c[key] = v`, which can be any field.
            ExprKind::Index { receiver, index } => {
                if let Some(record) = record_of(*receiver) {
                    let key = Self::int32_key_text(body, *index);
                    let field = records
                        .int32_fields(types, record)
                        .into_iter()
                        .find(|field| {
                            key.as_ref()
                                .is_none_or(|key| *key == self.source_symbol(*field))
                        });
                    if let Some(field) = field
                        && let Some(Member::Field(ty)) = records.member(record, field)
                    {
                        return property(record, field, *ty);
                    }
                }
            }
            _ => {}
        }
        Slot::Of(expr.ty, self.int32_target_place(body, target))
    }

    /// The diagnostic subject for an assignment target.
    fn int32_target_place(&self, body: &Body, target: ExprId) -> Int32Place {
        match &body.exprs[target.0 as usize].kind {
            ExprKind::Local(local) => Int32Place::Variable(
                body.locals
                    .get(local.0 as usize)
                    .and_then(|decl| decl.name)
                    .map_or_else(|| "it".to_owned(), |name| self.source_symbol(name)),
            ),
            ExprKind::Field { receiver, field } => Int32Place::Property {
                name: self.source_symbol(*field),
                container: match self.ctx.krate.types.get(body.exprs[receiver.0 as usize].ty) {
                    Some(Type::Class { name, .. }) => Some(self.source_symbol(*name)),
                    _ => None,
                },
            },
            _ => Int32Place::Variable("it".to_owned()),
        }
    }

    /// The ranges known of locals where the walk stands: those of the
    /// constants bound so far, and those the active guards give.
    ///
    /// A guard narrows a local only when nothing the test governs writes it,
    /// nor the test itself, except the statement being walked, and no closure
    /// captures it: then the local still holds the value the test saw.
    fn refinements(&self, body: &Body, walk: &StoreWalk<'_>) -> HashMap<LocalId, (i128, i128)> {
        let mut refined = walk.constants.clone();
        let tests = Int32Prover {
            body,
            types: &self.ctx.krate.types,
            refined: &walk.constants,
        };
        for guard in &walk.guards {
            let mut candidate = HashMap::new();
            tests.refine_from(guard.cond, guard.sense, &mut candidate);
            #[expect(
                clippy::iter_over_hash_type,
                reason = "intersecting ranges per local commutes"
            )]
            for (local, range) in candidate {
                let own_write = walk.statement.is_some_and(|statement| {
                    Self::int32_assigns(body, &body.stmts[statement.0 as usize], local)
                });
                let mut exprs = guard.exprs.clone();
                exprs.push(guard.cond);
                let writes = Self::assignments_to(body, guard.blocks.clone(), exprs, local);
                let allowed = usize::from(own_write && guard.depth == walk.depth);
                if writes <= allowed && !Self::captured_in(body, local) {
                    refined
                        .entry(local)
                        .and_modify(|current: &mut (i128, i128)| {
                            current.0 = current.0.max(range.0);
                            current.1 = current.1.min(range.1);
                        })
                        .or_insert(range);
                }
            }
        }
        refined
    }

    /// Whether the variable `local` is a counter, and whether it goes up and
    /// down: it is declared once, no closure has it, and every write adds one to
    /// it or takes one from it.
    fn int32_counter_steps(body: &Body, local: LocalId) -> Option<(bool, bool)> {
        if Self::captured_in(body, local) {
            return None;
        }
        let (mut declared, mut up, mut down) = (0_usize, false, false);
        for stmt in &body.stmts {
            match stmt {
                Stmt::Let { pat, .. } | Stmt::For { pat, .. }
                    if body.pattern_locals(*pat).contains(&local) =>
                {
                    declared += 1;
                }
                Stmt::Assign { value, .. }
                | Stmt::WhileUpdate {
                    update_value: value,
                    ..
                } if Self::int32_assigns(body, stmt, local) => {
                    let ExprKind::BinOp { op, lhs, rhs } = expr_at(body, *value).kind else {
                        return None;
                    };
                    let itself =
                        matches!(expr_at(body, lhs).kind, ExprKind::Local(read) if read == local);
                    let one = matches!(expr_at(body, rhs).kind, ExprKind::Literal(Literal::Float(step)) if whole_number(step) == Some(1));
                    match op {
                        BinOp::Add if itself && one => up = true,
                        BinOp::Sub if itself && one => down = true,
                        _ => return None,
                    }
                }
                _ => {}
            }
        }
        (declared == 1).then_some((up, down))
    }

    /// Whether `stmt` itself assigns `local`.
    fn int32_assigns(body: &Body, stmt: &Stmt, local: LocalId) -> bool {
        let (Stmt::Assign { target, .. }
        | Stmt::WhileUpdate {
            update_target: target,
            ..
        }) = stmt
        else {
            return false;
        };
        let target = Self::int32_unwrapped_target(body, *target);
        matches!(body.exprs[target.0 as usize].kind, ExprKind::Local(written) if written == local)
    }

    /// Number of statements that assign `local` where `blocks` run and `exprs`
    /// are evaluated, at any depth.
    fn assignments_to(
        body: &Body,
        blocks: Vec<BlockId>,
        exprs: Vec<ExprId>,
        local: LocalId,
    ) -> usize {
        let mut count = 0;
        body.visit_statements(blocks, exprs, |stmt| {
            count += usize::from(Self::int32_assigns(body, stmt, local));
        });
        count
    }

    /// Whether a closure in `body` captures `local` (and could write it unseen).
    fn captured_in(body: &Body, local: LocalId) -> bool {
        body.exprs.iter().any(|expr| match &expr.kind {
            ExprKind::Closure(closure) => closure
                .captures
                .iter()
                .any(|capture| capture.source_local == local),
            _ => false,
        })
    }

    /// Proves `value` an int32 and returns the exact conversion stored into a slot of type `slot`.
    fn int32_store(
        &mut self,
        body: &mut Body,
        value: ExprId,
        place: &Int32Place,
        refined: &HashMap<LocalId, (i128, i128)>,
    ) -> Result<ExprId, SmeltError> {
        let value_ty = expr_at(body, value).ty;
        // An absent value stored into an optional slot is not a number at all.
        if matches!(self.ctx.krate.types.get(value_ty), Some(Type::None(_))) {
            return Ok(value);
        }
        // Already converted (a store reached twice through a shared expression).
        if matches!(
            expr_at(body, value).kind,
            ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToInt32,
                ..
            }
        ) {
            return Ok(value);
        }
        // A raw read of an int32 slot (built by a desugaring that bypassed
        // expression lowering) is read as a `number` first, like every read.
        let value = if int32_slot(&self.ctx.krate.types, value_ty).is_some() {
            self.int32_read_as_number(value, body)
        } else {
            value
        };
        let value_ty = expr_at(body, value).ty;
        let optional_value = matches!(self.ctx.krate.types.get(value_ty), Some(Type::Optional(..)));
        let proven_value = match &expr_at(body, value).kind {
            // An optional slot copied from an optional int32 slot.
            ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToFloat,
                operand,
            } if optional_value
                && int32_slot(&self.ctx.krate.types, expr_at(body, *operand).ty) == Some(true) =>
            {
                true
            }
            _ => false,
        };
        if !proven_value {
            self.prove_int32(body, value, place, refined)?;
        }
        let int32 = self.ctx.krate.types.intern(Type::FixedInt(IntWidth::I32));
        let converted_ty = if optional_value {
            self.ctx
                .krate
                .types
                .intern(Type::Optional(int32, Absence::Undefined))
        } else {
            int32
        };
        let span = expr_at(body, value).span;
        Ok(body.push_expr(Expr {
            kind: ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToInt32,
                operand: value,
            },
            ty: converted_ty,
            span,
        }))
    }

    /// Reports TS100031/TS100032 unless `value` is provably an int32.
    fn prove_int32(
        &self,
        body: &Body,
        value: ExprId,
        place: &Int32Place,
        refined: &HashMap<LocalId, (i128, i128)>,
    ) -> Result<(), SmeltError> {
        let prover = Int32Prover {
            body,
            types: &self.ctx.krate.types,
            refined,
        };
        let span = expr_at(body, value).span;
        let text = self.int32_quoted_source(span);
        let what = place.describe();
        if let Some(constant) = prover.constant(value) {
            let why = if constant.is_nan() {
                Some("it is NaN")
            } else if constant.is_infinite() || constant.fract() != 0.0_f64 {
                Some("it has a fraction")
            } else if constant == 0.0_f64 && constant.is_sign_negative() {
                Some("it is -0")
            } else if !(-2_147_483_648.0_f64..=2_147_483_647.0_f64).contains(&constant) {
                Some("an int32 is a whole number from -2147483648 to 2147483647")
            } else {
                None
            };
            return why.map_or(Ok(()), |why| {
                Err(int32_error(
                    NOT_AN_INT32_CODE,
                    span,
                    format!(
                        "{what} is an 'int32', and {} is not: {why}.",
                        text.unwrap_or_else(|| "this value".to_owned())
                    ),
                ))
            });
        }
        let reason = match prover.interval(value) {
            Ok((lo, hi)) if lo >= INT32_MIN && hi <= INT32_MAX => return Ok(()),
            Ok((lo, hi)) => Unproven::Range(lo, hi),
            Err(reason) => reason,
        };
        let fix = self.int32_fix(body, value, text.as_deref());
        Err(int32_error(
            UNPROVEN_CODE,
            span,
            format!(
                "{what} is an 'int32', and the compiler cannot prove that {} is one: {}. {fix}",
                text.unwrap_or_else(|| "this value".to_owned()),
                reason.describe()
            ),
        ))
    }

    /// The quoted source text of a span, when it is short and on one line.
    fn int32_quoted_source(&self, span: Span) -> Option<String> {
        let text = self.source.get(span.start as usize..span.end as usize)?;
        (text.len() <= MAX_QUOTED_LENGTH && !text.contains('\n')).then(|| format!("'{text}'"))
    }

    /// The suggested rewrite for an unproven store.
    fn int32_fix(&self, body: &Body, value: ExprId, quoted: Option<&str>) -> String {
        let Some(quoted) = quoted else {
            return "Convert it with '| 0'.".to_owned();
        };
        let text = &quoted[1..quoted.len() - 1];
        // `x++`, `x--`, `x += e`: the value's span is the whole update.
        for (operator, sign) in [("++", "+"), ("--", "-")] {
            if let Some(target) = text
                .strip_suffix(operator)
                .or_else(|| text.strip_prefix(operator))
            {
                let target = target.trim();
                return format!("Write '{target} = ({target} {sign} 1) | 0'.");
            }
        }
        for sign in ["+", "-", "/", "%", "**", ">>>"] {
            if let Some((target, operand)) = text.split_once(&format!(" {sign}= ")) {
                return format!("Write '{target} = ({target} {sign} {operand}) | 0'.");
            }
        }
        if let Some((target, operand)) = text.split_once(" *= ") {
            return format!("Write '{target} = Math.imul({target}, {operand})'.");
        }
        match &body.exprs[value.0 as usize].kind {
            ExprKind::BinOp {
                op: BinOp::Mul,
                lhs,
                rhs,
            } => {
                let side = |id: &ExprId| {
                    let span = body.exprs[id.0 as usize].span;
                    self.source
                        .get(span.start as usize..span.end as usize)
                        .map(str::to_owned)
                };
                match (side(lhs), side(rhs)) {
                    (Some(lhs), Some(rhs)) => format!("Write 'Math.imul({lhs}, {rhs})'."),
                    _ => format!("Write '({text}) | 0'."),
                }
            }
            ExprKind::BinOp { .. } | ExprKind::Conditional { .. } | ExprKind::Await(_) => {
                format!("Write '({text}) | 0'.")
            }
            _ => format!("Write '{text} | 0'."),
        }
    }

    /// Stores the operands of the expression `id` where it puts them.
    fn store_int32_operands(
        &mut self,
        body: &mut Body,
        id: ExprId,
        walk: &StoreWalk<'_>,
    ) -> Result<(), SmeltError> {
        let kind = body.exprs[id.0 as usize].kind.clone();
        let operands = kind.child_exprs();
        if operands.is_empty() {
            return Ok(());
        }
        let mut stored = Vec::with_capacity(operands.len());
        for (operand, slot) in operands
            .iter()
            .zip(self.int32_operand_slots(body, id, walk))
        {
            if matches!(slot, Slot::Unstated) {
                let others: Vec<TypeId> = operands
                    .iter()
                    .filter(|other| *other != operand)
                    .chain([&id])
                    .map(|other| expr_at(body, *other).ty)
                    .collect();
                self.check_int32_among(body, *operand, &others, walk)?;
            }
            stored.push(self.store(body, *operand, &slot, walk)?);
        }
        if stored != operands {
            let mut stored = stored.into_iter();
            let rebuilt = kind.try_map_child_exprs(&mut |child| {
                Ok::<_, std::convert::Infallible>(stored.next().unwrap_or(child))
            });
            let Ok(rebuilt) = rebuilt;
            body.exprs[id.0 as usize].kind = rebuilt;
        }
        Ok(())
    }

    /// Where the expression `id` puts each of its operands, in the order of
    /// [`ExprKind::child_exprs`].
    fn int32_operand_slots(&self, body: &Body, id: ExprId, walk: &StoreWalk<'_>) -> Vec<Slot> {
        let records = walk.records;
        let expr = &body.exprs[id.0 as usize];
        let types = &self.ctx.krate.types;
        let ty_of = |operand: ExprId| body.exprs[operand.0 as usize].ty;
        let itself = |ty: TypeId| Slot::Of(ty, Int32Place::Variable("it".to_owned()));
        let called = |receiver: usize, function: Option<&smelt_hir::Function>, count: usize| {
            let mut slots = vec![Slot::Read; receiver];
            slots.extend((0..count).map(|index| {
                function
                    .and_then(|function| Some((function, function.params.get(index)?)))
                    .map_or(Slot::Unstated, |(function, param)| {
                        self.int32_parameter_slot(
                            param.ty,
                            self.source_symbol(param.name),
                            Some(self.source_symbol(function.name)),
                        )
                    })
            }));
            slots
        };
        // A constructor goes by its class's name.
        let constructed = |receiver: usize, class: Symbol, count: usize| {
            let mut slots = called(receiver, self.int32_constructor(class), count);
            for slot in &mut slots {
                if let Slot::Of(_, Int32Place::Parameter { function, .. }) = slot {
                    *function = Some(self.source_symbol(class));
                }
            }
            slots
        };
        let count = expr.kind.child_exprs().len();
        match &expr.kind {
            ExprKind::Call { callee, args } => {
                let function = match body.exprs[callee.0 as usize].kind {
                    ExprKind::Item(item, _) => self.item_function(item),
                    _ => None,
                };
                match (function, types.get(ty_of(*callee))) {
                    (Some(_), _) => called(1, function, args.len()),
                    (None, Some(Type::Function(function))) => std::iter::once(Slot::Read)
                        .chain((0..args.len()).map(|index| {
                            function.params.get(index).map_or(Slot::Unstated, |ty| {
                                self.int32_parameter_slot(*ty, "it".to_owned(), None)
                            })
                        }))
                        .collect(),
                    // A host function (`console.log`) stores nothing.
                    _ => vec![Slot::Read; count],
                }
            }
            ExprKind::Method {
                receiver,
                method,
                args,
                ..
            }
            | ExprKind::OptionalMethod {
                receiver,
                method,
                args,
                ..
            } => {
                let receiver = peel_optional(types, ty_of(*receiver)).0;
                let Some((params, names, name)) = self.method_parameters(receiver, *method) else {
                    return vec![Slot::Unstated; count];
                };
                std::iter::once(Slot::Read)
                    .chain((0..args.len()).map(|index| {
                        params.get(index).map_or(Slot::Unstated, |ty| {
                            self.int32_parameter_slot(
                                *ty,
                                names.get(index).cloned().unwrap_or_else(|| "it".to_owned()),
                                Some(name.clone()),
                            )
                        })
                    }))
                    .collect()
            }
            ExprKind::New { class, args, .. } => constructed(0, *class, args.len()),
            ExprKind::BaseConstructorInit { base, args, .. } => constructed(1, *base, args.len()),
            // `v?.take(..)` on an interface calls an optional function.
            ExprKind::ClosureCall { callee, args } => {
                match types.get(peel_optional(types, ty_of(*callee)).0) {
                    Some(Type::Function(function)) => std::iter::once(Slot::Read)
                        .chain((0..args.len()).map(|index| {
                            function.params.get(index).map_or(Slot::Unstated, |ty| {
                                self.int32_parameter_slot(*ty, "it".to_owned(), None)
                            })
                        }))
                        .collect(),
                    _ => vec![Slot::Unstated; count],
                }
            }
            ExprKind::GlobalSet { item, .. } => match self.ctx.krate.items.get(item.0 as usize) {
                Some(Item::MutableGlobal(global)) => vec![Slot::Of(
                    global.ty,
                    Int32Place::Variable(self.source_symbol(global.name)),
                )],
                _ => vec![Slot::Unstated],
            },
            ExprKind::ListLit(_) | ExprKind::SetLit(_) => match types.get(expr.ty) {
                Some(Type::List(item) | Type::Set(item)) => vec![itself(*item); count],
                Some(Type::Tuple(items)) => items.iter().map(|item| itself(*item)).collect(),
                _ => vec![Slot::Unstated; count],
            },
            ExprKind::TupleLit(_) => match types.get(expr.ty) {
                Some(Type::Tuple(items)) if items.len() == count => {
                    items.iter().map(|item| itself(*item)).collect()
                }
                _ => vec![Slot::Unstated; count],
            },
            ExprKind::DictLit(entries) => entries
                .iter()
                .flat_map(|(key, _)| {
                    let slot = match types.get(expr.ty) {
                        Some(Type::Class { name, .. }) => Self::int32_key_text(body, *key)
                            .and_then(|key| self.int32_field_slot(records, *name, &key))
                            .unwrap_or(Slot::Read),
                        Some(Type::Dict(_, item) | Type::JsMap(_, item)) => itself(*item),
                        _ => Slot::Unstated,
                    };
                    [Slot::Read, slot]
                })
                .collect(),
            ExprKind::RecordSpread {
                entries,
                copies,
                sources,
                written: _,
            } => {
                let field = |name: Symbol| match types.get(expr.ty) {
                    Some(Type::Class { name: record, .. }) => self
                        .int32_field_slot(records, *record, &self.source_symbol(name))
                        .unwrap_or(Slot::Read),
                    _ => Slot::Unstated,
                };
                entries
                    .iter()
                    .map(|(name, _)| field(*name))
                    .chain(copies.iter().map(|_| Slot::CopiedInto(expr.ty)))
                    .chain(sources.iter().map(|_| Slot::Read))
                    .collect()
            }
            ExprKind::DictAssign {
                target, sources, ..
            } => {
                // `Object.assign` writes the record behind its erased view.
                let mut written = *target;
                while let ExprKind::TypeAssert { value } = body.exprs[written.0 as usize].kind {
                    written = value;
                }
                std::iter::once(Slot::Read)
                    .chain(sources.iter().map(|_| Slot::CopiedInto(ty_of(written))))
                    .collect()
            }
            ExprKind::TypeAssert { value } => {
                let (from, to) = (ty_of(*value), expr.ty);
                // An erased value is converted by a check; one narrowed to a
                // part of its own type is what it was.
                if matches!(
                    types.get(from),
                    Some(Type::Unknown | Type::TypeParam { .. })
                ) || records::parts(types, from).contains(&to)
                {
                    vec![Slot::Read]
                } else {
                    vec![itself(to)]
                }
            }
            ExprKind::Conditional { .. } => vec![Slot::Read, itself(expr.ty), itself(expr.ty)],
            ExprKind::OptionalCoalesce { .. } | ExprKind::OptionalDefault { .. } => {
                vec![itself(expr.ty); count]
            }
            ExprKind::BinOp { .. }
            | ExprKind::UnaryOp { .. }
            | ExprKind::PrimitiveCast { .. }
            | ExprKind::Field { .. }
            | ExprKind::Index { .. }
            | ExprKind::Await(_) => vec![Slot::Read; count],
            _ => self
                .int32_container_slots(body, id)
                .unwrap_or_else(|| vec![Slot::Unstated; count]),
        }
    }

    /// The slot of a parameter. One whose type names a type parameter does not
    /// say what the call stores in it.
    fn int32_parameter_slot(&self, ty: TypeId, name: String, function: Option<String>) -> Slot {
        let types = &self.ctx.krate.types;
        let generic = records::parts(types, ty)
            .into_iter()
            .any(|part| matches!(types.get(part), Some(Type::TypeParam { .. })));
        if generic {
            return Slot::Unstated;
        }
        Slot::Of(ty, Int32Place::Parameter { name, function })
    }

    /// The slot of the field of `record` spelled `name`.
    fn int32_field_slot(&self, records: &Records, record: Symbol, name: &str) -> Option<Slot> {
        records
            .members(record)
            .iter()
            .find(|(symbol, _)| self.source_symbol(*symbol) == name)
            .and_then(|(_, member)| match member {
                Member::Field(ty) => Some(Slot::Of(
                    *ty,
                    Int32Place::Property {
                        name: name.to_owned(),
                        container: Some(self.source_symbol(record)),
                    },
                )),
                Member::Method { .. } => None,
            })
    }

    /// Checks a function that an operation calls with arguments of the types
    /// `given`, and whose results go into a value of type `returned`.
    fn check_int32_callback(
        &self,
        body: &Body,
        callback: ExprId,
        given: &[Option<TypeId>],
        returned: Option<TypeId>,
        walk: &StoreWalk<'_>,
    ) -> Result<(), SmeltError> {
        let types = &self.ctx.krate.types;
        let expr = expr_at(body, callback);
        let Some(Type::Function(function)) = types.get(expr.ty) else {
            let others: Vec<TypeId> = given.iter().copied().flatten().chain(returned).collect();
            return self.check_int32_among(body, callback, &others, walk);
        };
        given
            .iter()
            .zip(&function.params)
            .filter_map(|(argument, param)| Some(((*argument)?, *param)))
            .try_for_each(|(argument, param)| {
                walk.records.agree(types, argument, param, Extent::Seen)
            })
            .and_then(|()| {
                returned.map_or(Ok(()), |returned| {
                    // What it returns goes into the result as it is.
                    walk.records
                        .agree_as_part(types, function.return_ty, returned)
                })
            })
            .map_err(|differs| self.int32_differs(&differs, expr.span))
    }

    /// Checks a value that may land in any part of the types `others` that it
    /// can be.
    fn check_int32_among(
        &self,
        body: &Body,
        operand: ExprId,
        others: &[TypeId],
        walk: &StoreWalk<'_>,
    ) -> Result<(), SmeltError> {
        let types = &self.ctx.krate.types;
        let value = expr_at(body, operand);
        for other in others.iter().copied() {
            if !(walk.records.holds(types, other) || walk.records.holds(types, value.ty)) {
                continue;
            }
            if is_followed(&value.kind) {
                let refined = self.refinements(body, walk);
                for part in records::parts(types, other) {
                    let fits = match (types.get(value.ty), types.get(part)) {
                        (Some(Type::Dict(..)), Some(Type::Class { name, .. })) => {
                            !walk.records.int32_fields(types, *name).is_empty()
                                || walk.records.holds(types, part)
                        }
                        (Some(own), Some(part)) => {
                            std::mem::discriminant(own) == std::mem::discriminant(part)
                        }
                        _ => false,
                    };
                    if fits {
                        self.check_int32_flow(body, operand, part, walk.records, &refined)?;
                    }
                }
            } else {
                walk.records
                    .agree_with_parts(types, value.ty, other)
                    .map_err(|differs| self.int32_differs(&differs, value.span))?;
            }
        }
        Ok(())
    }

    /// The constructor a `new class(..)` or a `super(..)` to it runs: its own,
    /// or the nearest inherited one.
    fn int32_constructor(&self, class: Symbol) -> Option<&smelt_hir::Function> {
        let mut seen = HashSet::new();
        let mut class = self.class_item(class)?;
        loop {
            if let Some(constructor) = class.constructor {
                return self.item_function(constructor);
            }
            if !seen.insert(class.name) {
                return None;
            }
            class = self.class_item(class.base?)?;
        }
    }

    /// The function item `item`, when it is one.
    fn item_function(&self, item: ItemId) -> Option<&smelt_hir::Function> {
        match self.ctx.krate.items.get(item.0 as usize)? {
            Item::Function(function) => Some(function),
            _ => None,
        }
    }

    /// The class item named `name`.
    fn class_item(&self, name: Symbol) -> Option<&smelt_hir::Class> {
        self.ctx.krate.items.iter().find_map(|item| match item {
            Item::Class(class) if class.name == name => Some(class.as_ref()),
            _ => None,
        })
    }

    /// Parameter types, names and the method's display name of `method` on a receiver of type `receiver`.
    fn method_parameters(
        &self,
        receiver: TypeId,
        method: Symbol,
    ) -> Option<(Vec<TypeId>, Vec<String>, String)> {
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(receiver) else {
            return None;
        };
        let mut pending = vec![*name];
        let mut seen = HashSet::new();
        while let Some(name) = pending.pop() {
            if !seen.insert(name) {
                continue;
            }
            for item in &self.ctx.krate.items {
                match item {
                    Item::Class(class) if class.name == name => {
                        for id in &class.methods {
                            if let Some(function) = self.item_function(*id)
                                && matches!(function.owner, smelt_hir::FunctionOwner::ClassMethod { method: m, .. } if m == method)
                            {
                                let params = records::written_params(function);
                                return Some((
                                    params.iter().map(|param| param.ty).collect(),
                                    params
                                        .iter()
                                        .map(|param| self.source_symbol(param.name))
                                        .collect(),
                                    self.source_symbol(method),
                                ));
                            }
                        }
                        pending.extend(class.base);
                    }
                    Item::Interface(interface) if interface.name == name => {
                        if let Some(signature) = interface
                            .methods
                            .iter()
                            .find(|signature| signature.name == method)
                        {
                            return Some((
                                signature.params.iter().map(|param| param.ty).collect(),
                                signature
                                    .params
                                    .iter()
                                    .map(|param| self.source_symbol(param.name))
                                    .collect(),
                                self.source_symbol(method),
                            ));
                        }
                        pending.extend(interface.extends.iter().map(|parent| parent.parent));
                    }
                    _ => {}
                }
            }
        }
        None
    }

    /// Reports TS100033: a function with an int32 parameter used as a value.
    ///
    /// A direct call is the only use the compiler can see every store of; a
    /// reference to the function that is not a call's callee, and a function
    /// expression or arrow with an int32 parameter (which is a value by
    /// construction), are errors. So is a closure used as a function type that
    /// disagrees with its own signature ([`DIFFERS_CODE`]).
    fn check_int32_function_values(&self, body: &Body) -> Result<(), SmeltError> {
        let callees: HashSet<ExprId> = body
            .exprs
            .iter()
            .filter_map(|expr| match &expr.kind {
                ExprKind::Call { callee, .. } => Some(*callee),
                _ => None,
            })
            .collect();
        let types = &self.ctx.krate.types;
        for (index, expr) in body.exprs.iter().enumerate() {
            // An expression's type can be the one its context asks for
            // (`{ get(): number { .. } }` as an `{ get(): int32 }`), so the
            // signature the closure itself declares is compared with it.
            if let (ExprKind::Closure(closure), Some(Type::Function(used_as))) =
                (&expr.kind, types.get(expr.ty))
                && closure
                    .params
                    .iter()
                    .map(|param| param.ty)
                    .zip(used_as.params.iter().copied())
                    .chain([(closure.return_ty, used_as.return_ty)])
                    .any(|(own, used)| {
                        int32_slot(types, own).is_some() != int32_slot(types, used).is_some()
                    })
            {
                return Err(self.int32_signature_differs(expr.span));
            }
            let (params, function, used_at): (Vec<(String, TypeId)>, Option<String>, Span) =
                match &expr.kind {
                    ExprKind::Item(item, _)
                        if !callees.contains(&ExprId(u32::try_from(index).unwrap_or(u32::MAX))) =>
                    {
                        let Some(function) = self.item_function(*item) else {
                            continue;
                        };
                        (
                            function
                                .params
                                .iter()
                                .map(|param| (self.source_symbol(param.name), param.ty))
                                .collect(),
                            Some(self.source_symbol(function.name)),
                            expr.span,
                        )
                    }
                    ExprKind::Closure(closure) => {
                        let function = closure
                            .function_item
                            .and_then(|item| self.item_function(item))
                            .map(|function| self.source_symbol(function.name));
                        (
                            closure
                                .params
                                .iter()
                                .map(|param| (self.source_symbol(param.name), param.ty))
                                .collect(),
                            function,
                            expr.span,
                        )
                    }
                    _ => continue,
                };
            if let Some((name, _)) = params
                .iter()
                .find(|(_, ty)| int32_slot(&self.ctx.krate.types, *ty).is_some())
            {
                let subject = Int32Place::Parameter {
                    name: name.clone(),
                    function,
                }
                .describe();
                return Err(int32_error(
                    USED_AS_A_VALUE_CODE,
                    used_at,
                    format!(
                        "{subject} is an 'int32', and the function is used as a value here, so the compiler cannot see every call. Call the function directly, or declare the parameter 'number' and convert it inside with '| 0'."
                    ),
                ));
            }
        }
        Ok(())
    }

    /// Reports [`DIFFERS_CODE`] for the classes and interfaces this module
    /// declared.
    ///
    /// A class is used as the interfaces it implements and as its base class,
    /// and an interface as the ones it extends: a store through one
    /// declaration reaches the other, so a field, a parameter and a result
    /// must be an int32 in both or in neither.
    fn check_int32_members_agree(
        &self,
        records: &Records,
        module_items: &[ItemId],
    ) -> Result<(), SmeltError> {
        for item in module_items {
            let (name, span, parents): (Symbol, Span, Vec<Symbol>) =
                match self.ctx.krate.items.get(item.0 as usize) {
                    Some(Item::Class(class)) => (
                        class.name,
                        class.span,
                        class
                            .implements
                            .iter()
                            .map(|heritage| heritage.parent)
                            .chain(class.program_bases())
                            .collect(),
                    ),
                    Some(Item::Interface(interface)) => (
                        interface.name,
                        interface.span,
                        interface
                            .extends
                            .iter()
                            .map(|heritage| heritage.parent)
                            .collect(),
                    ),
                    _ => continue,
                };
            for parent in parents {
                records
                    .overrides_agree(&self.ctx.krate.types, name, parent)
                    .map_err(|differs| {
                        let span = self
                            .int32_member_span(*item, differs.member)
                            .unwrap_or(span);
                        self.int32_differs(&differs, span)
                    })?;
            }
        }
        Ok(())
    }

    /// Where the class or interface `item` declares `member`.
    fn int32_member_span(&self, item: ItemId, member: Symbol) -> Option<Span> {
        match self.ctx.krate.items.get(item.0 as usize)? {
            Item::Class(class) => class
                .fields
                .iter()
                .find(|field| field.name == member)
                .map(|field| field.span)
                .or_else(|| {
                    class
                        .methods
                        .iter()
                        .filter_map(|id| self.item_function(*id))
                        .find(|function| {
                            matches!(function.owner, smelt_hir::FunctionOwner::ClassMethod { method, .. } if method == member)
                        })
                        .map(|function| function.span)
                }),
            Item::Interface(interface) => interface
                .fields
                .iter()
                .find(|field| field.name == member)
                .map(|field| field.span),
            _ => None,
        }
    }

    /// Makes arithmetic that a desugaring typed as an int32 slot `number` arithmetic.
    ///
    /// An update such as `i++` is built from the slot's own read and type, so
    /// it can come out as `i + 1` typed int32 with a raw `i32` operand. That
    /// would be `i32` arithmetic, which wraps or panics where JavaScript does
    /// not, and would claim an int32 range nobody proved. Each such operation is
    /// retyped to `number`, and each int32 operand is read through a fresh
    /// `ToFloat` (a fresh id: the raw read may be shared with the assignment
    /// target, which must stay the slot).
    fn int32_arithmetic_as_number(&mut self, body: &mut Body) {
        let float = self.ctx.krate.types.intern(Type::Float);
        for index in 0..body.exprs.len() {
            if int32_slot(&self.ctx.krate.types, body.exprs[index].ty).is_none() {
                continue;
            }
            let operands: Vec<ExprId> = match &body.exprs[index].kind {
                ExprKind::BinOp { lhs, rhs, .. } => vec![*lhs, *rhs],
                ExprKind::UnaryOp { operand, .. } => vec![*operand],
                // `a: int32 = 1` is the argument or the default, both numbers.
                ExprKind::OptionalCoalesce { optional, fallback }
                | ExprKind::OptionalDefault { optional, fallback } => vec![*optional, *fallback],
                // `1.5 as Count` with `type Count = int32` converts, as `as
                // int32` does.
                ExprKind::TypeAssert { value }
                    if int32_slot(&self.ctx.krate.types, body.exprs[value.0 as usize].ty)
                        .is_none()
                        && int32_slot(&self.ctx.krate.types, body.exprs[index].ty)
                            == Some(false) =>
                {
                    let (value, span) = (*value, body.exprs[index].span);
                    let operand = self.int32_bit_or_zero(value, span, body);
                    body.exprs[index].kind = ExprKind::PrimitiveCast {
                        op: PrimitiveCastOp::ToInt32,
                        operand,
                    };
                    continue;
                }
                _ => continue,
            };
            let converted: Vec<ExprId> = operands
                .into_iter()
                .map(|operand| {
                    // A literal the desugaring typed as the slot is a number.
                    if matches!(body.exprs[operand.0 as usize].kind, ExprKind::Literal(_)) {
                        body.exprs[operand.0 as usize].ty = float;
                        return operand;
                    }
                    self.int32_read_as_number(operand, body)
                })
                .collect();
            match &mut body.exprs[index].kind {
                ExprKind::BinOp { lhs, rhs, .. } => {
                    *lhs = converted[0];
                    *rhs = converted[1];
                }
                ExprKind::UnaryOp { operand, .. } => *operand = converted[0],
                ExprKind::OptionalCoalesce { optional, fallback }
                | ExprKind::OptionalDefault { optional, fallback } => {
                    *optional = converted[0];
                    *fallback = converted[1];
                }
                _ => {}
            }
            body.exprs[index].ty = float;
        }
    }

    /// Converts any int32 slot read that expression lowering did not see
    /// (a read built directly by a desugaring) into its `number` value.
    ///
    /// The expression is rewritten in place — its id now holds the `ToFloat`
    /// conversion and the raw read moves to a fresh id — so every parent sees a
    /// `number` without being visited. Assignment targets, conversions' own
    /// operands, and store conversions are left alone.
    fn wrap_unconverted_int32_reads(&mut self, body: &mut Body) {
        let mut keep: HashSet<ExprId> = HashSet::new();
        for stmt in &body.stmts {
            match stmt {
                Stmt::Assign { target, .. } => {
                    keep.insert(*target);
                }
                Stmt::WhileUpdate { update_target, .. } => {
                    keep.insert(*update_target);
                }
                _ => {}
            }
        }
        for (index, expr) in body.exprs.iter().enumerate() {
            if let ExprKind::PrimitiveCast { op, operand } = &expr.kind
                && matches!(op, PrimitiveCastOp::ToFloat | PrimitiveCastOp::ToInt32)
            {
                keep.insert(*operand);
                if *op == PrimitiveCastOp::ToInt32 {
                    keep.insert(ExprId(u32::try_from(index).unwrap_or(u32::MAX)));
                }
            }
            // What answers with one of its parts converts as a whole: its parts
            // are not read here.
            if int32_slot(&self.ctx.krate.types, expr.ty).is_some() {
                match expr.kind {
                    ExprKind::Conditional {
                        then_expr,
                        else_expr,
                        ..
                    } => keep.extend([then_expr, else_expr]),
                    ExprKind::Block(block) => {
                        keep.extend(body.blocks.get(block.0 as usize).and_then(|held| held.tail));
                    }
                    _ => {}
                }
            }
        }
        let count = body.exprs.len();
        for index in 0..count {
            let id = ExprId(u32::try_from(index).unwrap_or(u32::MAX));
            if keep.contains(&id) {
                continue;
            }
            let ty = body.exprs[index].ty;
            if int32_slot(&self.ctx.krate.types, ty).is_none() {
                continue;
            }
            let raw = body.exprs[index].clone();
            let span = raw.span;
            let moved = body.push_expr(raw);
            let number = self.int32_read_as_number(moved, body);
            let converted = body.exprs[number.0 as usize].clone();
            body.exprs[index] = Expr { span, ..converted };
        }
    }
}
