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

/// How `smelt_value`, an entry of a record, is read at another value type: as an
/// `Option`, `None` for an `undefined` that type does not have.
struct EntryRead {
    /// What becomes of each absent value the entry may be, outermost first.
    absences: Vec<AbsentEntry>,
    /// The type of an entry that is none of them.
    from: TypeId,
    /// The type it is converted to.
    to: TypeId,
}

/// What becomes of an absent value of an entry read at another type.
#[derive(Clone, Copy)]
enum AbsentEntry {
    /// An `undefined` the type does not have: there is no entry.
    Missing,
    /// An `undefined` the type has.
    Undefined,
    /// A `null` the type does not have, which throws.
    Refused,
}

impl EntryRead {
    /// This read of `smelt_value`, as an `Option`.
    fn write(
        &self,
        emitter: &FunctionEmitter<'_>,
        scope: &RenderScope,
    ) -> Result<String, EmitError> {
        let entry = RustExpr::bound("smelt_value");
        let present = emitter.rendered_at_type(&entry, self.from, self.to, scope)?;
        let read = format!("Some({})", present.delimited());
        Ok(self.absences.iter().rev().fold(read, |read, absence| match absence {
            AbsentEntry::Missing => format!("smelt_value.and_then(|smelt_value| {read})"),
            AbsentEntry::Undefined => {
                format!("Some(smelt_value.and_then(|smelt_value| {read}))")
            }
            AbsentEntry::Refused => {
                emitter.context.note_emitted_need(Need::UnionArmExcluded);
                format!(
                    "match smelt_value {{ Some(smelt_value) => {read}, None => smelt_throw_union_arm(\"a value\", \"null\") }}"
                )
            }
        }))
    }
}

impl FunctionEmitter<'_> {
    /// Whether the dictionaries `source` and `target` are one object read at two
    /// value types: records of the same arms, whose values need no new record. A
    /// parameter of the callee has no name here, so the view's own type could not
    /// be written.
    pub(super) fn is_viewed_dict(
        &self,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> bool {
        self.record_view_values(source, target)
            .is_some_and(|(own, wanted)| {
                self.is_spelled(own, scope) && self.is_spelled(wanted, scope)
            })
            && !self.call_rebinds(source, scope)
    }

    /// The record `value_text` of the type `source` at the record type
    /// `target`, as the one object it is ([`Self::is_viewed_dict`]).
    pub(super) fn dict_view(
        &self,
        value_text: &RustExpr,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let (held, seen) = self
            .record_view_values(source, target)
            .ok_or_else(|| EmitError::new("internal: a view of no record"))?;
        let storage = self.record_storage(held, seen);
        let handle = if self.is_property_keyed(source) {
            value_text.read_in_place().postfix(".smelt_storage()")
        } else {
            value_text.clone()
        };
        let mut view = handle;
        if held != storage {
            view = view.read_in_place().postfix(self.view_call(
                "smelt_stored",
                (held, storage),
                storage,
                scope,
            )?);
        }
        if seen != storage {
            view = view.read_in_place().postfix(self.view_call(
                "smelt_seen_as",
                (storage, seen),
                storage,
                scope,
            )?);
        }
        self.context.note_emitted_need(Need::RecordViews);
        if self.is_property_keyed(target) {
            return Ok(RustExpr::chain(format!(
                "SmeltPropKeyRecord::smelt_over({})",
                view.delimited()
            )));
        }
        Ok(view)
    }

    /// Whether `stored` is a dictionary of erased values and `own` a typed one over
    /// the same keys.
    pub(in crate::emitter) fn is_erased_dictionary_of(&self, stored: TypeId, own: TypeId) -> bool {
        let types = &self.mir.types;
        let (Some(Type::Dict(key, held)), Some(Type::Dict(own_key, seen))) =
            (types.get(stored), types.get(own))
        else {
            return false;
        };
        key == own_key
            && is_named_key(types, *key)
            && types.get(*held) == Some(&Type::Unknown)
            && types.get(*seen) != Some(&Type::Unknown)
            && !self.is_erased_union(*seen)
    }

    /// The dictionary of erased values `value_text` at the typed dictionary `own`,
    /// as the one object it is ([`Self::is_erased_dictionary_of`]).
    pub(in crate::emitter) fn erased_dict_view(
        &self,
        value_text: &RustExpr,
        own: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let (read, write) = self.erased_entry_conversions(own, scope)?;
        Ok(self.erased_dict_call(
            value_text,
            own,
            &format!("smelt_seen_as_data({read}, {write}"),
        ))
    }

    /// The dictionary of erased values that stores the typed dictionary
    /// `value_text` of the type `own`, the inverse of [`Self::erased_dict_view`].
    pub(in crate::emitter) fn erased_dict_storage(
        &self,
        value_text: &RustExpr,
        own: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let (read, write) = self.erased_entry_conversions(own, scope)?;
        Ok(self.erased_dict_call(
            value_text,
            own,
            &format!("smelt_stored_data({write}, {read}"),
        ))
    }

    /// The closures that take an entry of a dictionary of erased values to one of
    /// the typed dictionary `own`, and back.
    fn erased_entry_conversions(
        &self,
        own: TypeId,
        scope: &RenderScope,
    ) -> Result<(String, String), EmitError> {
        let Some(&Type::Dict(_, seen)) = self.mir.types.get(own) else {
            return Err(EmitError::new("internal: a view of no record"));
        };
        let unknown = self.type_id(Type::Unknown)?;
        let entry = RustExpr::bound("smelt_value");
        let converted = |from, to| {
            self.rendered_at_type(&entry, from, to, scope)
                .map(|text| format!("move |smelt_value| Some({})", text.delimited()))
        };
        Ok((converted(unknown, seen)?, converted(seen, unknown)?))
    }

    /// `call`, still open, on the storage of `value_text`, a dictionary with the
    /// keys of `own`. The entries stored are erased values already.
    fn erased_dict_call(&self, value_text: &RustExpr, own: TypeId, call: &str) -> RustExpr {
        self.context.note_emitted_need(Need::RecordViews);
        let keyed = self.is_property_keyed(own);
        let handle = if keyed { ".smelt_storage()" } else { "" };
        let view = format!(
            "{}{handle}.{call}, |smelt_value| ::std::clone::Clone::clone(smelt_value))",
            value_text.read_in_place().tight()
        );
        RustExpr::chain(if keyed {
            format!("SmeltPropKeyRecord::smelt_over({view})")
        } else {
            view
        })
    }

    /// What [`Self::dict_view`] converts: every entry that is read or written, to
    /// and from the type the record stores.
    pub(in crate::emitter) fn dict_view_moves(
        &self,
        source: TypeId,
        target: TypeId,
    ) -> Option<Vec<(TypeId, TypeId)>> {
        let (held, seen) = self.record_view_values(source, target)?;
        let storage = self.record_storage(held, seen);
        Some(
            [held, seen]
                .into_iter()
                .filter(|end| *end != storage)
                .flat_map(|end| [(end, storage), (storage, end)])
                .map(|(from, to)| self.entry_read(from, to))
                .map(|read| (read.from, read.to))
                .collect(),
        )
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
    fn view_call(
        &self,
        method: &str,
        (from, to): (TypeId, TypeId),
        storage: TypeId,
        scope: &RenderScope,
    ) -> Result<String, EmitError> {
        let read = self.entry_read(from, to).write(self, scope)?;
        let write = self.entry_read(to, from).write(self, scope)?;
        let conversions = format!("move |smelt_value| {read}, move |smelt_value| {write}");
        if !self.context.demand().has(Need::Unknown) {
            return Ok(format!(".{method}({conversions})"));
        }
        let both_ways = if type_round_trips_unknown(self.mir, self.context, storage) {
            "_data"
        } else {
            ""
        };
        let erased = self.erase_rendered(&RustExpr::bound("smelt_value"), storage)?;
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

    /// How an entry of the type `from` is read as one of the type `to`.
    fn entry_read(&self, from: TypeId, to: TypeId) -> EntryRead {
        let layer = |ty| match self.mir.types.get(ty) {
            Some(Type::Optional(inner, absence)) => Some((*inner, *absence)),
            _ => None,
        };
        let mut read = EntryRead {
            absences: Vec::new(),
            from,
            to,
        };
        while let Some((present, absence)) = layer(read.from) {
            let (_, has_undefined, has_null) = peel_optional(&self.mir.types, read.to);
            read.absences.push(match absence {
                Absence::Undefined if !has_undefined => AbsentEntry::Missing,
                Absence::Undefined if !has_null => {
                    read.to = layer(read.to).map_or(read.to, |(wanted, _)| wanted);
                    AbsentEntry::Undefined
                }
                Absence::Null if !has_null => AbsentEntry::Refused,
                Absence::Undefined | Absence::Null | Absence::Declined => break,
            });
            read.from = present;
        }
        read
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
        if !is_named_key(types, *source_key) || !is_named_key(types, *target_key) || held == seen {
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
