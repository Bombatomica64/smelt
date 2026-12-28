//! Where each property of a new record comes from, decided before anything is
//! written.
//!
//! [`FunctionEmitter::record_copy`] decides it for a record built from another
//! record, [`FunctionEmitter::entries_record`] for one built from the entries of a
//! dictionary or an erased object. A plan names properties and types and holds no
//! Rust text; [`super::record_adapter`] writes it. A property may name its own
//! record, so a plan never holds another one: converting a property is
//! [`FunctionEmitter::convert`]'s question.

use smelt_hir::{Type, TypeId};
use smelt_mir::MirField;

use super::super::polymorphic_cast::Downcast;
use super::super::render_scope::RenderScope;
use super::super::structural_view::ViewedRecords;
use super::super::{FunctionEmitter, SMELT_CALL};
use super::conversion::{CallableStep, Conversion};
use super::record_coercion;
use super::record_step::{RecordStep, SharedObject};
use crate::EmitError;

/// How a record is built from another one.
#[derive(Debug)]
pub(super) struct RecordCopy {
    /// Its properties, in the order it declares them.
    pub(super) properties: Vec<CopiedProperty>,
    /// The instances that are kept instead of copied.
    pub(super) kept: KeptInstance,
}

/// One property of a record built from another one.
#[derive(Debug)]
pub(super) struct CopiedProperty {
    /// The property.
    pub(super) field: MirField,
    /// Where its value comes from.
    pub(super) from: PropertySource,
    /// Whether the other record has the property, whatever it holds.
    pub(super) has_key: bool,
}

/// Where a property of a record built from another one comes from.
#[derive(Debug)]
pub(super) enum PropertySource {
    /// It is stored with its presence (`crate::presence_storage`).
    WithPresence(PresenceSource),
    /// The getter of the instance, run on every read
    /// (`crate::class_getter_slots`).
    Getter,
    /// The getter the other record stores for this property.
    SameAccessor(MirField),
    /// The method of the instance, as a function bound to it.
    Method,
    /// The function in this property of the instance, looked up and given the
    /// instance as `this` on every call.
    BoundCallable(MirField),
    /// The value of this property.
    Value {
        /// The property.
        field: MirField,
        /// Whether the function in it stays as its declaration stores it.
        at_slot_abi: bool,
        /// Whether it is the function the object is called through.
        is_call: bool,
    },
    /// Nothing: a plain `None`.
    Nothing,
    /// What an object without the property has, as the target spells it.
    Absent,
}

/// Where a property stored with its presence comes from.
#[derive(Debug)]
pub(super) enum PresenceSource {
    /// Nowhere: the key is absent.
    NoKey,
    /// The key of the other record and what it holds.
    Key(MirField),
    /// The key of the other record, what it holds converted.
    KeyConverted(MirField),
    /// An optional value, whose `None` is an absent key.
    OfOption(MirField),
    /// A value whose key is always present.
    Always(MirField),
}

/// The instances a conversion to a record type keeps: only one of another class
/// is copied.
#[derive(Debug)]
pub(super) enum KeptInstance {
    /// None.
    None,
    /// Those of a class below the source's.
    Below(Downcast),
    /// The records a view stands for.
    Viewed(ViewedRecords),
}

/// How a record is built from the entries of a dictionary.
#[derive(Debug)]
pub(super) struct EntriesRecord {
    /// Its properties, in the order it declares them.
    pub(super) properties: Vec<EntryProperty>,
    /// Whether the dictionary is the view of an erased object.
    pub(super) is_erased: bool,
    /// What the record is stored as.
    pub(super) object: BuiltObject,
}

/// One property of a record built from the entries of a dictionary.
#[derive(Debug)]
pub(super) struct EntryProperty {
    /// The property.
    pub(super) field: MirField,
    /// Whether an erased object has it under a key of its own: a `#private` one.
    pub(super) is_hidden: bool,
    /// Whether the entry is read as what it holds when it holds something: an entry
    /// of `number | undefined` is no `number`, though this one may be.
    pub(super) is_unwrapped: bool,
    /// How the entry becomes its value.
    pub(super) value: EntryValue,
}

/// How the entry of a property becomes its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EntryValue {
    /// A function that reads the entry and is given the object as `this` on every
    /// call.
    BoundCallable,
    /// The entry converted to what the optional property holds when present.
    Payload {
        /// Whether an entry that is `null` or `undefined` is the absent one.
        nullish_is_absent: bool,
    },
    /// The entry, optional itself, converted to the optional property.
    Whole,
    /// No entry can hold the property: it is absent.
    Never,
    /// The entry converted, which has to be there.
    Required {
        /// Whether a missing one throws; otherwise the property takes what an
        /// object without it has.
        throws: bool,
    },
    /// The entry does not convert, so the property takes what an object without it
    /// has.
    Unconverted,
}

/// What a record built from the entries of a dictionary is stored as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BuiltObject {
    /// A struct.
    Struct,
    /// A new shared cell.
    NewCell,
    /// The instance the erased object is the view of, or a new cell
    /// (`crate::reference_origin`).
    Restored,
    /// The record the dictionary stands for, or a new one the dictionary becomes
    /// the view of (`crate::dict_adoption`).
    Adopted,
}

impl FunctionEmitter<'_> {
    /// How a record of type `target` is built from one of type `source`.
    ///
    /// # Errors
    /// Two types that are no records of paired properties.
    pub(super) fn record_copy(
        &self,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<RecordCopy, EmitError> {
        let pairs = self
            .structural_record_adapter_fields(source, target)
            .ok_or_else(|| EmitError::new("internal: a copy between no two records"))?;
        let properties = pairs
            .into_iter()
            .map(|(held, field)| {
                let has_key = held.as_ref().is_some_and(|own| {
                    !crate::presence_storage::omits_empty_of_type(self.mir, source, own)
                });
                let from = self.property_source(source, target, (held, &field), scope)?;
                Ok(CopiedProperty {
                    field,
                    from,
                    has_key,
                })
            })
            .collect::<Result<_, EmitError>>()?;
        let kept = if !self.is_reference_class_type(target) {
            KeptInstance::None
        } else if let Some(below) = self.downcast(source, target) {
            KeptInstance::Below(below)
        } else {
            // A view cast to another record type is the object it stands for when
            // that is one of the target's records (`crate::structural_views`).
            self.viewed_records(source, target)
                .map_or(KeptInstance::None, KeptInstance::Viewed)
        };
        Ok(RecordCopy { properties, kept })
    }

    /// The values a copy of a record of type `source` as one of type `target`
    /// moves; `None` when a property of it is not known to stay typed.
    pub(in crate::emitter) fn record_copy_moves(
        &self,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<Vec<(TypeId, TypeId)>>, EmitError> {
        let copy = self.record_copy(source, target, scope)?;
        if matches!(copy.kept, KeptInstance::Viewed(_)) {
            return Ok(None);
        }
        let mut moves = Vec::new();
        for property in &copy.properties {
            let field = &property.field;
            if !self.slot_abi_stays_typed(target, field)? {
                return Ok(None);
            }
            match &property.from {
                PropertySource::WithPresence(PresenceSource::NoKey | PresenceSource::Key(_))
                | PropertySource::SameAccessor(_)
                | PropertySource::Nothing => {}
                PropertySource::WithPresence(
                    PresenceSource::KeyConverted(own)
                    | PresenceSource::OfOption(own)
                    | PresenceSource::Always(own),
                ) => moves.push((own.ty, field.ty)),
                PropertySource::Value {
                    field: own,
                    is_call: false,
                    ..
                } if self.slot_abi_stays_typed(source, own)? => moves.push((own.ty, field.ty)),
                PropertySource::Method => match self.method_slot_moves(source, field)? {
                    Some(crossing) => moves.extend(crossing),
                    None => return Ok(None),
                },
                PropertySource::Getter => match self.getter_slot_moves(source, field) {
                    Some(crossing) => moves.extend(crossing),
                    None => return Ok(None),
                },
                // A plain `None`, or the empty value of a type of its own.
                PropertySource::Absent
                    if self.is_optional_data(field.ty) || !self.is_generic(field.ty) => {}
                PropertySource::Value { .. }
                | PropertySource::BoundCallable(_)
                | PropertySource::Absent => return Ok(None),
            }
        }
        Ok(Some(moves))
    }

    /// Where the property `field` of the record `target` comes from in a record of
    /// type `source`, whose property of that name is `held`.
    fn property_source(
        &self,
        source: TypeId,
        target: TypeId,
        (held, field): (Option<MirField>, &MirField),
        scope: &RenderScope,
    ) -> Result<PropertySource, EmitError> {
        let Some(Type::Class { name, args }) = self.mir.types.get(target) else {
            return Err(EmitError::new("internal: a copy of no record"));
        };
        if crate::presence_storage::is_presence_field(self.mir, *name, field.name) {
            let presence = self.presence_source(source, held, field, scope)?;
            return Ok(PropertySource::WithPresence(presence));
        }
        if self.class_getter_answers(source, target, field.name) {
            return Ok(PropertySource::Getter);
        }
        let is_accessor = crate::accessor_prelude::is_accessor_field(self.mir, *name, field.name);
        let held = match held {
            // The getter is shared, so the property stays live.
            Some(own)
                if is_accessor && own.ty == field.ty && self.reads_accessor(source, own.name) =>
            {
                return Ok(PropertySource::SameAccessor(own));
            }
            other => other,
        };
        if self.is_method_slot(source, target, field.name) {
            return Ok(PropertySource::Method);
        }
        let Some(own) = held else {
            // The struct names the type of a `None`. A generic record may take its
            // argument from this value, and a function goes on to its declared
            // form: both need the type spelled.
            return Ok(if args.is_empty() && self.is_optional_data(field.ty) {
                PropertySource::Nothing
            } else {
                PropertySource::Absent
            });
        };
        if self.is_bound_callable(source, target, &own, field) {
            return Ok(PropertySource::BoundCallable(own));
        }
        let at_slot_abi = self.record_slot_read_keeps_slot_abi(source, &own, target, field)
            && self.stays_itself(own.ty, field.ty, scope)?;
        Ok(PropertySource::Value {
            field: own,
            at_slot_abi,
            is_call: self.symbol_source_name(field.name)? == SMELT_CALL,
        })
    }

    /// Where the property `field`, stored with its presence, comes from in a
    /// record of type `source` that has `held` for it.
    fn presence_source(
        &self,
        source: TypeId,
        held: Option<MirField>,
        field: &MirField,
        scope: &RenderScope,
    ) -> Result<PresenceSource, EmitError> {
        let Some(own) = held else {
            return Ok(PresenceSource::NoKey);
        };
        Ok(
            if crate::presence_storage::is_presence_field_of_type(self.mir, source, own.name) {
                if self.stays_itself(own.ty, field.ty, scope)? {
                    PresenceSource::Key(own)
                } else {
                    PresenceSource::KeyConverted(own)
                }
            } else if crate::presence_storage::omits_empty_of_type(self.mir, source, &own) {
                PresenceSource::OfOption(own)
            } else {
                PresenceSource::Always(own)
            },
        )
    }

    /// Whether an owned value of type `source` is one of type `target` as it is.
    fn stays_itself(
        &self,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<bool, EmitError> {
        let types = &self.mir.types;
        let (held, wanted) = (types.stored(source), types.stored(target));
        if (held, wanted) != (source, target) && self.union_step(source, target, scope)?.is_some() {
            return Ok(false);
        }
        Ok(matches!(
            self.convert(held, wanted, scope)?,
            Conversion::Same
                | Conversion::Callable(CallableStep::Handle)
                | Conversion::Record(RecordStep::Handle | RecordStep::Shared(SharedObject::Handle))
        ))
    }

    /// Whether `ty` may be missing and holds no function.
    fn is_optional_data(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(Type::Optional(inner, _))
                if !matches!(self.mir.types.get(*inner), Some(Type::Function(_)))
        )
    }

    /// How a record of type `target` is built from the entries of a dictionary of
    /// `key` and `value`.
    ///
    /// # Errors
    /// A target that is no record.
    pub(super) fn entries_record(
        &self,
        (key, value): (TypeId, TypeId),
        target: TypeId,
    ) -> Result<EntriesRecord, EmitError> {
        let (Some(Type::Class { name, .. }), Some(fields)) = (
            self.mir.types.get(target),
            self.structural_record_fields(target),
        ) else {
            return Err(EmitError::new("internal: entries at no record"));
        };
        let is_erased = self.mir.types.get(value) == Some(&Type::Unknown);
        // One keyed by symbols too is stored under their spelling.
        let has_store = self.dict_uses_smelt_record(key) || self.is_prop_key_record_key(key);
        let held = match self.mir.types.get(value) {
            Some(Type::Optional(inner, _)) => Some(*inner),
            _ => None,
        };
        let properties = fields
            .into_iter()
            .map(|field| {
                let is_hidden = !field.visibility.is_own_property();
                let is_bound = is_erased
                    && has_store
                    && self.can_render_dict_value_as(value, field.ty)
                    && self.is_bound_slot(target, &field);
                let how = if is_bound {
                    EntryValue::BoundCallable
                } else {
                    self.entry_value(value, &field, is_erased && !is_hidden)?
                };
                let nothing = |found| matches!(found, EntryValue::Unconverted | EntryValue::Never);
                let within = match held {
                    Some(present) if nothing(how) => {
                        Some(self.entry_value(present, &field, false)?)
                            .filter(|found| !nothing(*found))
                    }
                    _ => None,
                };
                Ok(EntryProperty {
                    field,
                    is_hidden,
                    is_unwrapped: within.is_some(),
                    value: within.unwrap_or(how),
                })
            })
            .collect::<Result<_, EmitError>>()?;
        let object = if !self.context.is_reference_class(*name) {
            BuiltObject::Struct
        } else if is_erased && has_store {
            BuiltObject::Restored
        } else if !is_erased
            && has_store
            && self.is_live_record_type(target)
            && crate::runtime_prelude::flag(self.context, "live_views") == Some(true)
        {
            BuiltObject::Adopted
        } else {
            BuiltObject::NewCell
        };
        Ok(EntriesRecord {
            properties,
            is_erased,
            object,
        })
    }

    /// The entries a new record of type `target` takes from a dictionary of type
    /// `source`; `None` when one of them, or the record itself, needs the erased
    /// runtime.
    pub(in crate::emitter) fn record_of_entries_moves(
        &self,
        source: TypeId,
        target: TypeId,
    ) -> Result<Option<Vec<(TypeId, TypeId)>>, EmitError> {
        let Some(Type::Dict(key, value)) = self.mir.types.get(source) else {
            return Ok(None);
        };
        let record = self.entries_record((*key, *value), target)?;
        let is_own_object = match record.object {
            BuiltObject::Struct | BuiltObject::NewCell => true,
            BuiltObject::Restored | BuiltObject::Adopted => false,
        };
        if record.is_erased || !is_own_object {
            return Ok(None);
        }
        let mut moves = Vec::new();
        for property in &record.properties {
            let field = &property.field;
            if property.is_unwrapped || !self.slot_abi_stays_typed(target, field)? {
                return Ok(None);
            }
            match (property.value, self.mir.types.get(field.ty)) {
                (EntryValue::Never, _) => {}
                (
                    EntryValue::Payload {
                        nullish_is_absent: false,
                    },
                    Some(Type::Optional(inner, _)),
                ) => moves.push((*value, *inner)),
                (EntryValue::Whole, _) => moves.push((*value, field.ty)),
                (EntryValue::Required { throws: false }, _) if self.default_is_typed(field.ty) => {
                    moves.push((*value, field.ty));
                }
                (
                    EntryValue::BoundCallable
                    | EntryValue::Payload { .. }
                    | EntryValue::Required { .. }
                    | EntryValue::Unconverted,
                    _,
                ) => return Ok(None),
            }
        }
        Ok(Some(moves))
    }

    /// How an entry of type `value` becomes the property `field`; `is_member` says
    /// that the entry is a property an erased object shows.
    fn entry_value(
        &self,
        value: TypeId,
        field: &MirField,
        is_member: bool,
    ) -> Result<EntryValue, EmitError> {
        // The keys the record does not name are given to the finished object, in
        // the order the entries have (`smelt_live_shape` in the runtime).
        if self.mir.is_index_store(field) {
            return Ok(EntryValue::Unconverted);
        }
        let types = &self.mir.types;
        let converts = |ty| self.can_render_dict_value_as(value, ty);
        let Some(Type::Optional(inner, _)) = types.get(field.ty) else {
            return Ok(if converts(field.ty) {
                let key = self.symbol_source_name(field.name)?;
                EntryValue::Required {
                    throws: is_member
                        && record_coercion::is_required_field(self.mir, key, field.ty),
                }
            } else {
                EntryValue::Unconverted
            });
        };
        Ok(if self.record_value_misses_concrete_union(value, *inner) {
            EntryValue::Never
        } else if converts(*inner) {
            EntryValue::Payload {
                // `score: number | null` read off `{ score: null }` is absent;
                // converted as a number it would be `NaN`.
                nullish_is_absent: types.get(value) == Some(&Type::Unknown)
                    && !matches!(types.get(*inner), Some(Type::Unknown | Type::None(_))),
            }
        } else if converts(field.ty) {
            EntryValue::Whole
        } else {
            EntryValue::Never
        })
    }
}
