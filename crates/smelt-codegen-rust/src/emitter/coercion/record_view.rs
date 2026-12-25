//! A record read at another value type is the same object.
//!
//! `Record<string, string> | Record<string, string[]>` is one record of
//! `string | string[]`, and a cast to one arm reads that record: a write
//! through either name is a write to both. The record with the widest values
//! is the storage and every other type it is read at is a view of it
//! (`SmeltSeenRecord` in the runtime), which converts one value as it is read
//! or written. A copy, which this replaces, lost the writes.
//!
//! The rule holds for two records of which one's value type has every arm of
//! the other's, the arms themselves unchanged: what a read hands out is then
//! the stored value itself (`view.k.push(x)` reaches the storage), not a
//! conversion of it.

use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{Absence, Type, TypeId};
use smelt_mir::Operand;

use super::record::type_round_trips_unknown;
use crate::EmitError;
use crate::emitter::{FunctionEmitter, RenderScope};
use crate::generic_bindings::collect_type_param_occurrences;
use crate::runtime_demand::Need;
use crate::rust::RustExpr;

/// Which of two record types has the values of both.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Widest {
    /// The record as it is held: the other type is a view of it.
    Source,
    /// The type it is read at: the entries move to a record of that type.
    Target,
}

/// The absences and the types a value type is a union of.
struct ValueArms {
    /// Whether `undefined` is one.
    undefined: bool,
    /// Whether `null` is one.
    null: bool,
    /// The types.
    arms: Vec<TypeId>,
}

impl ValueArms {
    /// Whether every value of `other` is one of these.
    fn has_all_of(&self, other: &Self) -> bool {
        (self.undefined || !other.undefined)
            && (self.null || !other.null)
            && other.arms.iter().all(|arm| self.arms.contains(arm))
    }
}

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
        let Some((widest, held, seen)) = self
            .record_view_values(source, target)
            // A parameter of the callee has no name here, so the view's own
            // type could not be written.
            .filter(|(_, held, seen)| {
                self.is_spelled(*held, scope) && self.is_spelled(*seen, scope)
            })
        else {
            return Ok(None);
        };
        let read = self.record_value_at(held, seen, scope)?;
        let write = self.record_value_at(seen, held, scope)?;
        let (method, storage) = match widest {
            Widest::Source => ("smelt_seen_as", held),
            Widest::Target => ("smelt_widened", seen),
        };
        let conversions = format!("move |smelt_value| {read}, move |smelt_value| {write}");
        let call = if self.context.demand().has(Need::Unknown)
            && type_round_trips_unknown(self.mir, self.context, storage)
        {
            let erased = self.erase_rendered(&RustExpr::path("smelt_value"), storage)?;
            format!(
                ".{method}_data({conversions}, {})",
                Self::dict_live_erase_closure(&erased)
            )
        } else {
            format!(".{method}({conversions})")
        };
        self.context.note_emitted_need(Need::RecordViews);
        let handle = if self.is_property_keyed(source) {
            value_text.postfix(".smelt_storage()")
        } else {
            value_text.clone()
        };
        let view = match widest {
            Widest::Source => handle.postfix(call),
            Widest::Target => self.widened_record(&handle, &call, (held, seen), scope)?,
        };
        if self.is_property_keyed(target) {
            return Ok(Some(RustExpr::chain(format!(
                "SmeltPropKeyRecord::smelt_over({})",
                view.delimited()
            ))));
        }
        Ok(Some(view))
    }

    /// The record `handle` of `held` values widened to `seen` by `call`, unless
    /// it was widened to a type that has more than `seen` before.
    fn widened_record(
        &self,
        handle: &RustExpr,
        call: &str,
        (held, seen): (TypeId, TypeId),
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let stored = self.wider_storages(held, seen, scope)?;
        if stored.is_empty() {
            return Ok(handle.postfix(call));
        }
        Ok(RustExpr::atom(format!(
            "{{ let smelt_record = &{handle}; None{stored}.unwrap_or_else(|| smelt_record{call}) }}",
            handle = handle.delimited(),
            stored = stored.concat()
        )))
    }

    /// For each value type of the program that has every value of `seen` and
    /// more, the `Option` that is the view of a storage of it. A record of
    /// `held` values that is a view already may have been widened to that type,
    /// and is then widened to `seen` over the storage.
    fn wider_storages(
        &self,
        held: TypeId,
        seen: TypeId,
        scope: &RenderScope,
    ) -> Result<Vec<String>, EmitError> {
        let Some(wanted) = self.value_arms(seen) else {
            return Ok(Vec::new());
        };
        let mut values = Vec::new();
        for ty in self.mir.types.all() {
            let Type::Dict(key, value) = ty else { continue };
            let more = *value != held
                && *value != seen
                && self.is_named_key(*key)
                && !values.contains(value)
                && self.is_spelled(*value, scope)
                && self
                    .value_arms(*value)
                    .is_some_and(|arms| arms.has_all_of(&wanted));
            if more {
                values.push(*value);
            }
        }
        values
            .into_iter()
            .map(|value| {
                let read = self.record_value_at(value, seen, scope)?;
                let write = self.record_value_at(seen, value, scope)?;
                Ok(format!(
                    ".or_else(|| smelt_record.smelt_stored_at::<{stored}, _>(move |smelt_value| {read}, move |smelt_value| {write}))",
                    stored = self.rust_type(value, false, &scope.substitution())?
                ))
            })
            .collect()
    }

    /// Whether every type parameter in `ty` has a name in `scope`.
    fn is_spelled(&self, ty: TypeId, scope: &RenderScope) -> bool {
        let mut params = std::collections::HashSet::new();
        collect_type_param_occurrences(self.mir, ty, &mut params);
        params.into_iter().all(|param| scope.spells(param))
    }

    /// Whether `key` is the key type of a record whose entries are kept by text.
    fn is_named_key(&self, key: TypeId) -> bool {
        matches!(self.mir.types.get(key), Some(Type::String | Type::PropKey))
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
    /// of the other, and which has the values of both.
    fn record_view_values(
        &self,
        source: TypeId,
        target: TypeId,
    ) -> Option<(Widest, TypeId, TypeId)> {
        let types = &self.mir.types;
        let (Type::Dict(source_key, held), Type::Dict(target_key, seen)) =
            (types.get(source)?, types.get(target)?)
        else {
            return None;
        };
        if !self.is_named_key(*source_key)
            || !self.is_named_key(*target_key)
            || held == seen
            || self.call_rebinds(source)
        {
            return None;
        }
        let (own, wanted) = (self.value_arms(*held)?, self.value_arms(*seen)?);
        let widest = if own.has_all_of(&wanted) {
            Widest::Source
        } else if wanted.has_all_of(&own) {
            Widest::Target
        } else {
            return None;
        };
        Some((widest, *held, *seen))
    }

    /// The arms of the value type `ty`; `None` for one stored as the erased
    /// carrier, whose records have views of their own.
    fn value_arms(&self, ty: TypeId) -> Option<ValueArms> {
        let (base, undefined, null) = peel_optional(&self.mir.types, ty);
        let held = self.mir.types.get(base)?;
        if matches!(held, Type::Unknown) {
            return None;
        }
        let arms = if matches!(held, Type::Union(_)) {
            self.concrete_union_members(base)?.to_vec()
        } else {
            vec![base]
        };
        Some(ValueArms {
            undefined,
            null,
            arms,
        })
    }

    /// Whether `ty` is a record keyed by JavaScript property keys.
    fn is_property_keyed(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::Dict(key, _)) if self.is_prop_key_record_key(*key))
    }
}
