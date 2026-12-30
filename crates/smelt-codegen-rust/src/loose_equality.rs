//! Typed JavaScript loose equality (`==` / `!=`) between primitive operands.
//!
//! ECMA-262 `IsLooselyEqual` converts across kinds: `2n == 2`, `"1" == 1` and
//! `true == 1` all hold. The runtime implements it over two erased values
//! (`smelt_js_loose_eq`), which needs both operands converted to the
//! `SmeltUnknown` carrier first. When every value either operand can hold is a
//! `number`, `bigint`, `string`, `boolean` or `symbol` (a scalar of one of those
//! types, or a generated union whose arms are all of them), the kind of each operand
//! is known per union arm, so each pair of arms is compared by its own rule
//! with no carrier at all. That is what a hand port writes: a `match` over the
//! two operands' arms.
//!
//! The rules, one per pair of kinds (ECMA-262 `IsLooselyEqual` steps):
//! - the same kind: strict equality (`NaN` is unequal to itself);
//! - `boolean` against anything: the boolean as the number `1`/`0`, then again;
//! - `number` against `string`: the string through `StringToNumber`;
//! - `bigint` against `number`: mathematical equality
//!   (`smelt_bigint_compare_number`, `NaN` and infinities unequal);
//! - `bigint` against `string`: `StringToBigInt`, unequal when it fails;
//! - `symbol` against any other kind: unequal, nothing converts a symbol.
//!
//! The runtime-demand scan ([`crate::runtime_demand`]) and the emitter ask the
//! same [`operand_kinds`], so a comparison the emitter types never demands
//! the carrier, and one it erases always does.
#![expect(
    clippy::redundant_pub_crate,
    reason = "the operand kinds are shared by the binary-operator emitter and the runtime-demand scan"
)]

use smelt_hir::{Type, TypeId};
use smelt_mir::{Constant, Mir};

/// The primitive kind of one value an operand of a typed loose comparison can
/// hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LooseKind {
    /// A JavaScript `number` (`f64`).
    Number,
    /// A JavaScript `bigint` (`::num_bigint::BigInt`).
    BigInt,
    /// A JavaScript `string` (`JsString`).
    String,
    /// A JavaScript `boolean` (`bool`).
    Bool,
    /// A JavaScript `symbol` (`SmeltSymbol`).
    Symbol,
}

/// The kind of a scalar type, if it is one [`LooseKind`] covers.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "classifier: the five primitive types are the covered kinds; every other type is not one"
)]
fn scalar_kind(mir: &Mir, ty: TypeId) -> Option<LooseKind> {
    match mir.types.get(ty)? {
        Type::Float => Some(LooseKind::Number),
        Type::BigInt => Some(LooseKind::BigInt),
        Type::String => Some(LooseKind::String),
        Type::Bool => Some(LooseKind::Bool),
        Type::Symbol => Some(LooseKind::Symbol),
        _ => None,
    }
}

/// The kinds a value of type `ty` can hold, in the order of its union arms
/// (`M0`, `M1`, ..), or one kind for a scalar; `None` when any value of the
/// type is not a [`LooseKind`] (an object, `null`, an erased value, ..).
pub(crate) fn operand_kinds(mir: &Mir, ty: TypeId) -> Option<Vec<LooseKind>> {
    if let Some(kind) = scalar_kind(mir, ty) {
        return Some(vec![kind]);
    }
    let Some(Type::Union(items)) = mir.types.get(ty) else {
        return None;
    };
    if items.len() < 2 {
        return None;
    }
    items.iter().map(|item| scalar_kind(mir, *item)).collect()
}

/// Whether `left` and `right` are one scalar type under the absences either may
/// have, and at least one may be absent: `==` then compares the present values,
/// and `null` equals `undefined`.
pub(crate) fn is_optional_scalar_pair(mir: &Mir, left: TypeId, right: TypeId) -> bool {
    let peel = |ty| smelt_hir::type_normalize::peel_optional(&mir.types, ty).0;
    let base = peel(left);
    base == peel(right) && (base != left || base != right) && scalar_kind(mir, base).is_some()
}

/// Whether `left` and `right` hold nothing but objects under absences both may
/// have: `==` then compares the present ones by reference, as `===` does, and
/// `null` equals `undefined`.
pub(crate) fn is_optional_object_pair(mir: &Mir, left: TypeId, right: TypeId) -> bool {
    let holds = |ty| {
        let base = smelt_hir::type_normalize::peel_optional(&mir.types, ty).0;
        base != ty && holds_only_objects(mir, base)
    };
    holds(left) && holds(right)
}

/// Whether every present value of `ty` is an object.
fn holds_only_objects(mir: &Mir, ty: TypeId) -> bool {
    match mir.types.get(ty) {
        Some(Type::Union(members)) => members.iter().all(|arm| holds_only_objects(mir, *arm)),
        Some(
            Type::List(_)
            | Type::Set(_)
            | Type::Dict(..)
            | Type::JsMap(..)
            | Type::Tuple(_)
            | Type::Class { .. }
            | Type::Function(_)
            | Type::Future(_)
            | Type::Generator { .. }
            | Type::GeneratorResult { .. },
        ) => true,
        _ => false,
    }
}

/// The kind of a literal operand, if it is one [`LooseKind`] covers.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "classifier: the primitive literals are the covered kinds; every other constant is not one"
)]
pub(crate) const fn constant_kind(constant: &Constant) -> Option<LooseKind> {
    match constant {
        Constant::Int(_) | Constant::Float(_) => Some(LooseKind::Number),
        Constant::BigInt(_) => Some(LooseKind::BigInt),
        Constant::String(_) | Constant::StringUnits(_) | Constant::Variant(..) => {
            Some(LooseKind::String)
        }
        Constant::Bool(_) => Some(LooseKind::Bool),
        Constant::Symbol(_) => Some(LooseKind::Symbol),
        _ => None,
    }
}

/// The value expression of a matched arm binding `name` (bound by reference):
/// a number or boolean by value, the others by reference.
pub(crate) fn arm_value(kind: LooseKind, name: &str) -> String {
    match kind {
        LooseKind::Number | LooseKind::Bool => format!("*{name}"),
        LooseKind::BigInt | LooseKind::String | LooseKind::Symbol => name.to_owned(),
    }
}

/// `IsLooselyEqual(left, right)` for one pair of kinds, over the value
/// expressions [`arm_value`] gives.
pub(crate) fn pair_equality(
    left: LooseKind,
    left_text: &str,
    right: LooseKind,
    right_text: &str,
) -> String {
    use LooseKind as K;
    match (left, right) {
        (K::Bool, K::Bool)
        | (K::Number, K::Number)
        | (K::BigInt, K::BigInt)
        | (K::String, K::String)
        | (K::Symbol, K::Symbol) => {
            format!("{left_text} == {right_text}")
        }
        (K::Symbol, _) | (_, K::Symbol) => "false".to_owned(),
        (K::Bool, _) => pair_equality(K::Number, &bool_as_number(left_text), right, right_text),
        (_, K::Bool) => pair_equality(left, left_text, K::Number, &bool_as_number(right_text)),
        (K::Number, K::String) => format!("{left_text} == smelt_js_string_to_number({right_text})"),
        (K::String, K::Number) => format!("smelt_js_string_to_number({left_text}) == {right_text}"),
        (K::BigInt, K::Number) => format!(
            "smelt_bigint_compare_number({left_text}, {right_text}) == Some(::std::cmp::Ordering::Equal)"
        ),
        (K::Number, K::BigInt) => format!(
            "smelt_bigint_compare_number({right_text}, {left_text}) == Some(::std::cmp::Ordering::Equal)"
        ),
        (K::BigInt, K::String) => format!(
            "smelt_bigint_from_string({right_text}).is_ok_and(|smelt_parsed| &smelt_parsed == {left_text})"
        ),
        (K::String, K::BigInt) => format!(
            "smelt_bigint_from_string({left_text}).is_ok_and(|smelt_parsed| &smelt_parsed == {right_text})"
        ),
    }
}

/// A boolean value expression as the number JavaScript converts it to.
fn bool_as_number(text: &str) -> String {
    format!("(if {text} {{ 1.0 }} else {{ 0.0 }})")
}
