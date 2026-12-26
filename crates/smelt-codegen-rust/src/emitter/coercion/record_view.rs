//! A record read at another value type is the same object.
//!
//! `Record<string, string> | Record<string, string[]>` is one record of
//! `string | string[]`, and a cast to one arm reads that record: a write
//! through either name is a write to both. One value type has the values of
//! every type the record can be read at ([`crate::record_storage`]): a record of
//! it is the storage, and every other type is a view of that (`SmeltSeenRecord`
//! in the runtime), which converts one value as it is read or written. A copy,
//! which this replaces, lost the writes.
//!
//! The rule holds for two records of which one's value type has every arm of
//! the other's, the arms themselves unchanged: what a read hands out is then
//! the stored value itself (`view.k.push(x)` reaches the storage), not a
//! conversion of it.

use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{Absence, Type, TypeId};
use smelt_mir::Operand;
use smelt_mir::record_storage::{ValueArms, is_named_key};

use super::record::type_round_trips_unknown;
use crate::EmitError;
use crate::emitter::{FunctionEmitter, RenderScope};
use crate::generic_bindings::collect_type_param_occurrences;
use crate::runtime_demand::Need;
use crate::rust::RustExpr;

impl FunctionEmitter<'_> {
    /// The record `value_text` of the type `source` at the record type
    /// `target`, as the one object it is. `None` for two types that are not
    /// records of the same arms, whose values convert into a new record.
    pub(super) fn record_view(
        &self,
        value_text: &RustExpr,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some((held, seen)) = self
            .record_view_values(source, target)
            // A parameter of the callee has no name here, so the view's own
            // type could not be written.
            .filter(|(own, wanted)| {
                self.is_spelled(*own, scope) && self.is_spelled(*wanted, scope)
            })
        else {
            return Ok(None);
        };
        let storage = self.record_storage(held, seen);
        let handle = if self.is_property_keyed(source) {
            value_text.postfix(".smelt_storage()")
        } else {
            value_text.clone()
        };
        let mut view = handle;
        if held != storage {
            view =
                view.postfix(self.record_step("smelt_stored", (held, storage), storage, scope)?);
        }
        if seen != storage {
            view =
                view.postfix(self.record_step("smelt_seen_as", (storage, seen), storage, scope)?);
        }
        self.context.note_emitted_need(Need::RecordViews);
        if self.is_property_keyed(target) {
            return Ok(Some(RustExpr::chain(format!(
                "SmeltPropKeyRecord::smelt_over({})",
                view.delimited()
            ))));
        }
        Ok(Some(view))
    }

    /// The value type of the storage of a record read at `held` and at `seen`:
    /// the one all types of the record share, or the wider of the two where they
    /// name a type parameter and share none.
    fn record_storage(&self, held: TypeId, seen: TypeId) -> TypeId {
        let shared = |value| self.context.record_storage(self.mir, value);
        if let Some(storage) = shared(held)
            && shared(seen) == Some(storage)
        {
            return storage;
        }
        let holds_both = self
            .value_arms(held)
            .zip(self.value_arms(seen))
            .is_some_and(|(own, wanted)| own.has_all_of(&wanted));
        if holds_both { held } else { seen }
    }

    /// The call of the runtime's `method` that takes a record of `from` values to
    /// one of `to` values, `storage` the one of the two that stores them.
    fn record_step(
        &self,
        method: &str,
        (from, to): (TypeId, TypeId),
        storage: TypeId,
        scope: &RenderScope,
    ) -> Result<String, EmitError> {
        let read = self.record_value_at(from, to, scope)?;
        let write = self.record_value_at(to, from, scope)?;
        let conversions = format!("move |smelt_value| {read}, move |smelt_value| {write}");
        if !self.context.demand().has(Need::Unknown) {
            return Ok(format!(".{method}({conversions})"));
        }
        let both_ways = if type_round_trips_unknown(self.mir, self.context, storage) {
            "_data"
        } else {
            ""
        };
        let erased = self.erase_rendered(&RustExpr::path("smelt_value"), storage)?;
        Ok(format!(
            ".{method}{both_ways}({conversions}, {})",
            Self::dict_live_erase_closure(&erased)
        ))
    }

    /// Whether every type parameter in `ty` has a name in `scope`.
    fn is_spelled(&self, ty: TypeId, scope: &RenderScope) -> bool {
        let mut params = std::collections::HashSet::new();
        collect_type_param_occurrences(self.mir, ty, &mut params);
        params.into_iter().all(|param| scope.spells(param))
    }

    /// `smelt_value`, an entry of the type `from`, as an entry of the type
    /// `to`: an `Option`, `None` for an `undefined` that `to` does not have. Any
    /// other value `to` does not have throws.
    fn record_value_at(
        &self,
        from: TypeId,
        to: TypeId,
        scope: &RenderScope,
    ) -> Result<String, EmitError> {
        let layer = |ty| match self.mir.types.get(ty) {
            Some(Type::Optional(inner, absence)) => Some((*inner, *absence)),
            _ => None,
        };
        let (_, to_undefined, to_null) = peel_optional(&self.mir.types, to);
        match layer(from) {
            Some((present, Absence::Undefined)) if !to_undefined => {
                let read = self.record_value_at(present, to, scope)?;
                Ok(format!("smelt_value.and_then(|smelt_value| {read})"))
            }
            Some((present, Absence::Undefined)) if !to_null => {
                let (wanted, _) = layer(to).unwrap_or((to, Absence::Undefined));
                let read = self.record_value_at(present, wanted, scope)?;
                Ok(format!("Some(smelt_value.and_then(|smelt_value| {read}))"))
            }
            Some((present, Absence::Null)) if !to_null => {
                self.context.note_emitted_need(Need::UnionArmExcluded);
                let read = self.record_value_at(present, to, scope)?;
                Ok(format!(
                    "match smelt_value {{ Some(smelt_value) => {read}, None => smelt_throw_union_arm(\"a value\", \"null\") }}"
                ))
            }
            _ => {
                let value =
                    self.rendered_at_type(&RustExpr::path("smelt_value"), from, to, scope)?;
                Ok(format!("Some({})", value.delimited()))
            }
        }
    }

    /// Whether `operand` is a record literal built for this one use and
    /// `target` another type it could be a view at: no other name can see the
    /// record, so its entries are converted instead.
    pub(super) fn is_fresh_record_at(
        &self,
        operand: &Operand,
        source: TypeId,
        target: TypeId,
    ) -> bool {
        self.fresh_dict_entries(operand).is_some()
            && self.record_view_values(source, target).is_some()
    }

    /// The value types of the records `source` and `target` when one is a view
    /// of the other: one of them has every value of the other.
    fn record_view_values(&self, source: TypeId, target: TypeId) -> Option<(TypeId, TypeId)> {
        let types = &self.mir.types;
        let (Type::Dict(source_key, held), Type::Dict(target_key, seen)) =
            (types.get(source)?, types.get(target)?)
        else {
            return None;
        };
        if !is_named_key(types, *source_key)
            || !is_named_key(types, *target_key)
            || held == seen
            || self.call_rebinds(source)
        {
            return None;
        }
        let (own, wanted) = (self.value_arms(*held)?, self.value_arms(*seen)?);
        (own.has_all_of(&wanted) || wanted.has_all_of(&own)).then_some((*held, *seen))
    }

    /// The arms of the value type `ty`; `None` for one stored as the erased
    /// carrier, whose records have views of their own.
    fn value_arms(&self, ty: TypeId) -> Option<ValueArms> {
        let (base, ..) = peel_optional(&self.mir.types, ty);
        if matches!(self.mir.types.get(base), Some(Type::Union(_)))
            && !self.context.is_stored_union(self.mir, base)
        {
            return None;
        }
        ValueArms::of(&self.mir.types, ty)
    }

    /// Whether `ty` is a record keyed by JavaScript property keys.
    fn is_property_keyed(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::Dict(key, _)) if self.is_prop_key_record_key(*key))
    }
}
