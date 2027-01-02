//! Equality by contents (`toEqual`, `isDeepEqual`), leaf by leaf.
//!
//! Rust's derived `PartialEq` compares two values as JavaScript's deep equality
//! does, except at the leaves [`ContentsRule`] names: a function is equal to
//! itself only, `NaN` is equal to `NaN` (`Object.is`), and a record compares by
//! its properties where the `PartialEq` of its handle asks for one object. A
//! value that holds such a leaf is compared by walking down to it, at its own
//! type.
//!
//! A bare number never comes here: `a == b` of two numbers is IEEE equality in
//! JavaScript too.

use smelt_hir::{Language, Type, TypeId};

use super::super::{FunctionEmitter, list_read_expr};
use crate::EmitError;
use crate::deep_equality::Scope;
use crate::rust::RustExpr;

/// How two values of one type compare by their contents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ContentsRule {
    /// By Rust's own `==`.
    Native,
    /// Two functions, by the function they are.
    Function,
    /// Two live records, by their properties (`smelt_live_deep_eq`).
    LiveRecord,
    /// Two records through their `impl SmeltDeepEq` ([`crate::deep_equality`]).
    Record,
    /// Two numbers, `NaN` being equal to `NaN`.
    Number,
    /// Two tuples, item by item, of these types.
    Tuple(Vec<TypeId>),
    /// Two lists, item by item, of this type.
    List(TypeId),
    /// Two dictionaries, by the values of this type under each key.
    Dict(TypeId),
    /// Two values of this type, either of which may be absent.
    Optional(TypeId),
    /// Two containers of Python's library, by their items of this type.
    Collection(TypeId),
}

impl FunctionEmitter<'_> {
    /// How two values of type `ty` compare by their contents in `scope`.
    pub(super) fn contents_rule(&self, ty: TypeId, scope: Scope) -> ContentsRule {
        match self.mir.types.get(ty) {
            Some(Type::Function(_)) => ContentsRule::Function,
            Some(Type::Class { .. }) if self.is_live_record_type(ty) => ContentsRule::LiveRecord,
            Some(Type::Class { .. })
                if self
                    .context
                    .deep_equality()
                    .compares_through_trait(self.mir, ty, scope) =>
            {
                ContentsRule::Record
            }
            Some(Type::TypeParam { .. }) if scope == Scope::Impl => ContentsRule::Record,
            Some(Type::Float) => ContentsRule::Number,
            Some(Type::Tuple(items)) => ContentsRule::Tuple(items.clone()),
            Some(Type::List(item)) => ContentsRule::List(*item),
            // A property-key record answers the same `len`/`iter`/`get`.
            Some(Type::Dict(key, value)) if self.has_property_keys(*key) => {
                ContentsRule::Dict(*value)
            }
            Some(Type::Dict(_, value)) if self.nests_function(*value) => ContentsRule::Dict(*value),
            Some(Type::Optional(inner, _)) => ContentsRule::Optional(*inner),
            Some(Type::Class { .. }) => match self.compared_collection_item(ty) {
                Some(item) if self.nests_function(item) => ContentsRule::Collection(item),
                _ => ContentsRule::Native,
            },
            _ => ContentsRule::Native,
        }
    }

    /// The test that `left` and `right`, references to two Python values of type
    /// `ty`, are one item of a container, for a type Rust has no `==` for: a type
    /// parameter asks its argument, and a function is equal to itself only.
    pub(in crate::emitter) fn item_test(
        &self,
        ty: TypeId,
        left: &RustExpr,
        right: &RustExpr,
    ) -> Result<Option<String>, EmitError> {
        if self.asks_argument_equality(ty) {
            let method = if self
                .context
                .demand()
                .has(crate::runtime_demand::Need::PyEqualParams)
            {
                "eq"
            } else {
                "smelt_is_or_eq"
            };
            return Ok(Some(format!(
                "{}.{method}({})",
                left.tight(),
                right.delimited()
            )));
        }
        if self.function.language != Language::Python || !self.nests_function(ty) {
            return Ok(None);
        }
        let test = self.structural_leaf_equality_in(left, right, ty, Scope::Body)?;
        Ok(Some(test.delimited().to_owned()))
    }

    /// Whether `ty` is a function, or holds one where [`ContentsRule`] walks
    /// down to it.
    fn nests_function(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::Function(_)) => true,
            Some(Type::List(item) | Type::Optional(item, _) | Type::Dict(_, item)) => {
                self.nests_function(*item)
            }
            Some(Type::Tuple(items)) => items.iter().any(|item| self.nests_function(*item)),
            Some(Type::Class { .. }) => self
                .compared_collection_item(ty)
                .is_some_and(|item| self.nests_function(item)),
            _ => false,
        }
    }

    /// Whether a dictionary with keys of type `key` is keyed by properties.
    fn has_property_keys(&self, key: TypeId) -> bool {
        self.mir.types.get(key).is_some_and(Type::is_text) || self.is_prop_key_record_key(key)
    }

    /// Whether a value of `ty` holds a leaf that Rust's `PartialEq` compares
    /// otherwise than JavaScript's deep equality: a number (`NaN`), or a record
    /// compared by its own properties.
    pub(in crate::emitter) fn has_js_equality_leaf(&self, ty: TypeId) -> bool {
        self.type_nests_float(ty)
            || self.type_holds_live_record(ty, 0)
            || self
                .context
                .deep_equality()
                .holds_trait_record(self.mir, ty, 0)
    }

    /// Whether `ty` holds a number inside a structure compared item by item. A
    /// bare number answers `false`: see the module documentation.
    fn type_nests_float(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::List(item) | Type::Optional(item, _)) => self.type_holds_float(*item),
            Some(Type::Tuple(items)) => items.iter().any(|item| self.type_holds_float(*item)),
            Some(Type::Dict(key, value)) if self.mir.types.get(*key).is_some_and(Type::is_text) => {
                self.type_holds_float(*value)
            }
            _ => false,
        }
    }

    /// Whether `ty` is a number or holds one.
    fn type_holds_float(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::Float)) || self.type_nests_float(ty)
    }

    /// Whether `ty` is a live record or holds one inside a structure compared
    /// item by item.
    fn type_holds_live_record(&self, ty: TypeId, depth: u8) -> bool {
        if depth > 16 {
            return false;
        }
        let deeper = depth.saturating_add(1);
        match self.mir.types.get(ty) {
            Some(Type::Class { .. }) => self.is_live_record_type(ty),
            Some(Type::List(item) | Type::Optional(item, _)) => {
                self.type_holds_live_record(*item, deeper)
            }
            Some(Type::Tuple(items)) => items
                .iter()
                .any(|item| self.type_holds_live_record(*item, deeper)),
            Some(Type::Dict(key, value)) if self.has_property_keys(*key) => {
                self.type_holds_live_record(*value, deeper)
            }
            _ => false,
        }
    }

    /// Whether two values of type `ty` are compared by their contents without an
    /// erased copy of either.
    pub(in crate::emitter) fn contents_stay_typed(&self, ty: TypeId) -> bool {
        match self.contents_rule(ty, Scope::Body) {
            ContentsRule::Native => !matches!(self.mir.types.get(ty), Some(Type::TypeParam { .. })),
            ContentsRule::Record | ContentsRule::Number => true,
            ContentsRule::Function | ContentsRule::LiveRecord => false,
            ContentsRule::Tuple(items) => items.iter().all(|item| self.contents_stay_typed(*item)),
            ContentsRule::List(item)
            | ContentsRule::Dict(item)
            | ContentsRule::Optional(item)
            | ContentsRule::Collection(item) => self.contents_stay_typed(item),
        }
    }

    /// The equality by contents of `left` and `right`, two values of type `ty`,
    /// written in `scope`: a function body, or a record's own `impl SmeltDeepEq`
    /// (`emitter::deep_equality`), where it continues the comparison it is part
    /// of and a field of the record's type parameter goes through the bound.
    pub(in crate::emitter) fn structural_leaf_equality_in(
        &self,
        left: &RustExpr,
        right: &RustExpr,
        ty: TypeId,
        scope: Scope,
    ) -> Result<RustExpr, EmitError> {
        let (left_operand, right_operand) = (left.as_binary_operand(), right.as_binary_operand());
        let (left_receiver, right_receiver) = (
            left.parenthesized_if_needed(),
            right.parenthesized_if_needed(),
        );
        let inside = |one: &str, other: &str, item: TypeId| {
            self.structural_leaf_equality_in(
                &RustExpr::path(one),
                &RustExpr::path(other),
                item,
                scope,
            )
        };
        Ok(match self.contents_rule(ty, scope) {
            ContentsRule::Native => RustExpr::loose(format!("{left_operand} == {right_operand}")),
            ContentsRule::Function => self.write_function_handles_equality(left, right, ty)?,
            // `.clone()` copies the handle (an `Rc`), and reads through a
            // borrowed item of a container walk as well as an owned operand.
            ContentsRule::LiveRecord => RustExpr::atom(format!(
                "smelt_live_deep_eq({}, {})",
                left.cloned_value().delimited(),
                right.cloned_value().delimited()
            )),
            ContentsRule::Record => Self::trait_deep_equality_expr(left, right, scope),
            ContentsRule::Number => RustExpr::atom(format!(
                "({left_operand} == {right_operand} || ({left_receiver}.is_nan() && {right_receiver}.is_nan()))"
            )),
            ContentsRule::Tuple(items) => {
                let mut parts = Vec::with_capacity(items.len());
                for (index, item) in items.into_iter().enumerate() {
                    let part = self.structural_leaf_equality_in(
                        &RustExpr::tuple_field(left, index),
                        &RustExpr::tuple_field(right, index),
                        item,
                        scope,
                    )?;
                    parts.push(part.as_binary_operand());
                }
                if parts.is_empty() {
                    RustExpr::path("true")
                } else {
                    RustExpr::loose(parts.join(" && "))
                }
            }
            ContentsRule::List(item) => {
                let item_equal = inside("smelt_left_item", "smelt_right_item", item)?;
                // `.len()` and `.iter()` are shared borrows, so comparing a
                // list with itself is fine.
                RustExpr::loose(format!(
                    "{left_receiver}.len() == {right_receiver}.len() && {}.iter().zip({}.iter()).all(|(smelt_left_item, smelt_right_item)| {item_equal})",
                    list_read_expr(left).parenthesized_if_needed(),
                    list_read_expr(right).parenthesized_if_needed(),
                    item_equal = item_equal.delimited(),
                ))
            }
            ContentsRule::Dict(value) => {
                let value_equal = inside("smelt_left_value", "smelt_right_value", value)?;
                RustExpr::loose(format!(
                    "{left_receiver}.len() == {right_receiver}.len() && {left_receiver}.iter().all(|(smelt_key, smelt_left_value)| {right_receiver}.get(&smelt_key).is_some_and(|smelt_right_value| {value_equal}))",
                    value_equal = value_equal.delimited()
                ))
            }
            ContentsRule::Collection(item) => {
                let item_equal = inside("smelt_left_item", "smelt_right_item", item)?;
                RustExpr::loose(format!(
                    "{left_receiver}.equals_by({}, |smelt_left_item, smelt_right_item| {})",
                    right.looked_at().delimited(),
                    item_equal.delimited()
                ))
            }
            ContentsRule::Optional(inner) => {
                let item_equal = inside("smelt_left_value", "smelt_right_value", inner)?;
                RustExpr::atom(format!(
                    "match ({left_receiver}.as_ref(), {right_receiver}.as_ref()) {{ (Some(smelt_left_value), Some(smelt_right_value)) => {item_equal}, (None, None) => true, _ => false }}",
                    item_equal = item_equal.delimited()
                ))
            }
        })
    }
}
