//! What defines the text in each followed property of a record
//! ([`crate::text_fields`]).
//!
//! A property takes a value where it is written, and where an object is made: by a
//! literal, by a spread, or by a constructor, which writes them. Any other way an object
//! is made or changed gives its properties any text. One is not seen here: an object
//! that comes from a value of no type, whose record has no followed property.

use smelt_hir::{RecordMerge, Symbol, Type, TypeId};

use super::{Definitions, Made, Reader, Slot, of_slot};
use crate::int_bools::{declared_field, operand_ty, place_ty};
use crate::lower::settled_fields;
use crate::stray_properties::{PropertyKey, receiver_types};
use crate::text_fields::record_name;
use crate::{BodyOwner, LocalId, Operand, Place, Rvalue};

impl<'mir> Reader<'mir> {
    /// Where the text of the property `field` of an object of type `ty` comes from.
    pub(super) fn property(&self, ty: Option<TypeId>, field: Symbol) -> Made<'mir> {
        self.fields
            .zip(ty)
            .and_then(|(fields, object)| fields.of_object(self.mir, object, field))
            .map_or(Made::Anything, |variables| {
                variables
                    .into_iter()
                    .fold(Made::NO_TEXT, |made, (record, name)| {
                        made.with(of_slot(Slot::Field(record, name)))
                    })
            })
    }

    /// The type of `local`.
    pub(super) fn local_ty(&self, local: LocalId) -> Option<TypeId> {
        self.body.local_decl(local).map(|decl| decl.ty)
    }

    /// The followed properties that `key` names of an object of type `ty`.
    fn named(&self, ty: Option<TypeId>, key: PropertyKey<'_>) -> Vec<Slot> {
        let Some((fields, object)) = self.fields.zip(ty) else {
            return Vec::new();
        };
        let records = receiver_types(&self.mir.types, object).into_iter();
        records
            .filter_map(|held| record_name(self.mir, held))
            .flat_map(|record| fields.of_record(record))
            .filter(|(field, _)| key.names(self.mir, *field))
            .map(|(_, (record, field))| Slot::Field(record, field))
            .collect()
    }

    /// The definitions that storing `value` at `place` makes.
    pub(super) fn write(&self, place: &Place, value: &'mir Rvalue, found: &mut Definitions<'mir>) {
        let Some((object, key)) = PropertyKey::of_place(self.mir, self.body, place) else {
            return;
        };
        for slot in self.named(Some(object), key) {
            found.add(slot, self.value(value));
        }
        self.make(value, place_ty(self.mir, self.body, place), found);
    }

    /// The definitions that `value` makes of the properties of the object it gives, of
    /// type `ty`, or of one it changes.
    pub(super) fn make(
        &self,
        value: &'mir Rvalue,
        ty: Option<TypeId>,
        found: &mut Definitions<'mir>,
    ) {
        if self.fields.is_none() {
            return;
        }
        if let Some(changed) = value.mutated_receiver() {
            self.change(operand_ty(self.mir, self.body, changed), found);
        }
        if let Rvalue::Use(operand) = value {
            self.hand(operand, ty, found);
        } else if let Rvalue::Dict(entries) = value {
            self.fill(entries, ty, found);
        } else if let Rvalue::Struct { class, fields } = value {
            self.set(fields, ty, found);
            for slot in self.unset(*class, fields) {
                found.add(slot, Made::Anything);
            }
        } else if let Rvalue::RecordSpread {
            entries, copies, ..
        } = value
        {
            self.set(entries, ty, found);
            for (field, source) in copies {
                let object = operand_ty(self.mir, self.body, source);
                for slot in self.named(ty, PropertyKey::Field(*field)) {
                    found.add(slot, self.property(object, *field));
                }
            }
        } else if let Rvalue::DictAssign {
            merge: RecordMerge::Literal { .. },
            ..
        } = value
        {
            self.change(ty, found);
        }
    }

    /// The followed properties that an object of `class` can be seen without, when it is
    /// made with `entries`. One that may be left out is `undefined` there, which is no
    /// text; any other shows what is made up for it.
    ///
    /// A constructor stores the rest after it makes the object, before anything sees
    /// it, and the constructor of the class it extends answers for what it inherits.
    fn unset(&self, class: Symbol, entries: &[(Symbol, Operand)]) -> Vec<Slot> {
        let Some(fields) = self.fields else {
            return Vec::new();
        };
        let function = match self.body.owner {
            BodyOwner::Function(id) => self.mir.function(id),
            BodyOwner::Closure(_) => None,
        };
        let settled = function
            .and_then(|constructor| settled_fields(self.mir, constructor))
            .filter(|(own, _)| *own == class)
            .map(|(_, stored)| stored);
        let own = self.mir.class_named(class).map(|found| &found.fields);
        let is_own = |name| own.is_some_and(|all| all.iter().any(|field| field.name == name));
        let is_optional = |name| {
            let declared = declared_field(self.mir, class, name);
            declared.is_some_and(|field| {
                matches!(self.mir.types.get(field.ty), Some(Type::Optional(..)))
            })
        };
        let missing = fields.of_record(class).filter(|(name, _)| {
            let is_given = entries.iter().any(|(given, _)| given == name);
            let is_stored = settled
                .as_ref()
                .is_some_and(|stored| stored.contains(name) || !is_own(*name));
            !is_given && !is_stored && !is_optional(*name)
        });
        missing
            .map(|(_, (record, field))| Slot::Field(record, field))
            .collect()
    }

    /// The definitions of the properties of an object of type `ty` that `entries` give.
    fn set(
        &self,
        entries: &'mir [(Symbol, Operand)],
        ty: Option<TypeId>,
        found: &mut Definitions<'mir>,
    ) {
        for (field, value) in entries {
            for slot in self.named(ty, PropertyKey::Field(*field)) {
                found.add(slot, self.operand(value));
            }
        }
    }

    /// The definitions of the properties of an object of type `ty` that the entries of
    /// a literal give.
    fn fill(
        &self,
        entries: &'mir [(Operand, Operand)],
        ty: Option<TypeId>,
        found: &mut Definitions<'mir>,
    ) {
        for (key, value) in entries {
            for slot in self.named(ty, PropertyKey::of_index(key)) {
                found.add(slot, self.operand(value));
            }
        }
    }

    /// Any property of an object of type `ty` may be given any text.
    pub(super) fn change(&self, ty: Option<TypeId>, found: &mut Definitions<'mir>) {
        for slot in self.named(ty, PropertyKey::Computed) {
            found.add(slot, Made::Anything);
        }
    }

    /// The definitions that giving `operand` to something of type `ty` makes. An object
    /// of a record is one already; a literal is a dictionary until it is given.
    pub(super) fn hand(
        &self,
        operand: &'mir Operand,
        ty: Option<TypeId>,
        found: &mut Definitions<'mir>,
    ) {
        if self.named(ty, PropertyKey::Computed).is_empty() {
            return;
        }
        let types = &self.mir.types;
        let given = operand_ty(self.mir, self.body, operand);
        let is_dictionary = given.is_some_and(|own| {
            let mut held = receiver_types(types, own).into_iter();
            held.any(|one| matches!(types.get(one), Some(Type::Dict(..))))
        });
        if !is_dictionary {
            return;
        }
        match operand.local().and_then(|local| self.temps.get(&local)) {
            Some(Rvalue::Dict(entries)) => self.fill(entries, ty, found),
            _ => self.change(ty, found),
        }
    }
}
