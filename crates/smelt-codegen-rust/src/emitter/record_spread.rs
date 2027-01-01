//! A record built by an object literal with typed spreads
//! (`Rvalue::RecordSpread`, lowered by the TypeScript frontend's
//! `typed_spread`).
//!
//! `{ ...defaults, ...options, origin: "*" }` at a record type is one struct
//! literal. A field some property always writes takes that property's value;
//! an optional field written only by spread sources that may lack the key is
//! folded over those sources in source order, the last source carrying the
//! key winning, as JavaScript's spread copies only a source's own keys:
//!
//! * a target and a source both stored with their presence
//!   (`crate::presence_storage`): `src.f.clone().or(earlier)`, so the record
//!   carries the key exactly when some source does (`{ ...{} }` leaves it
//!   absent, `{ ...{ f: undefined } }` holds a present `undefined`);
//! * a plain `Option` source cannot tell an absent key from `undefined`: its
//!   `None` is absent (`from_option`), the hand-port reading of `T |
//!   undefined`, and the `Option` fold is `src.f.clone().or(earlier)`;
//! * a presence source over an `Option` target writes when the key is present
//!   (a present `undefined` overrides an earlier value, as in JavaScript).
//!
//! A target that keeps undeclared properties (`crate::json_extras`) also takes
//! the sources' undeclared ones it does not declare, the later source winning
//! a key.
//!
//! Requirements: the result holds, for every declared field, the value and
//! (for a presence field) the key presence JavaScript's spread gives it, and
//! every source key the target type does not declare when the target keeps
//! them; the record type is the destination's, nothing is erased.

use super::*;
use crate::presence_storage;
use crate::rust::{FieldInit, RustExpr};

impl FunctionEmitter<'_> {
    /// The record `dest_ty` built from `entries` (fields some property always
    /// writes) and `copies` (`(field, source)` pairs written when the source
    /// carries the key, in source order); `sources` are the spread sources, and
    /// `properties` the literal's properties in source order, `None` for the next
    /// source.
    pub(super) fn record_spread_expr(
        &self,
        entries: &[(Symbol, Operand)],
        copies: &[(Symbol, Operand)],
        (sources, properties): (&[Operand], &[Option<Symbol>]),
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let Some(Type::Class { name, args }) = self.mir.types.get(dest_ty) else {
            return Err(EmitError::new("record spread at a non-record type"));
        };
        let fields = self
            .structural_record_fields(dest_ty)
            .ok_or_else(|| EmitError::new("record spread at a type with no record fields"))?;
        let mut field_text = Vec::new();
        for field in fields {
            let field_name = self.context.names().field_text(self.mir, field.name);
            let presence = presence_storage::is_presence_field(self.mir, *name, field.name);
            let written = entries
                .iter()
                .find(|(entry, _)| *entry == field.name)
                .map(|(_, operand)| operand);
            let mut value = match written {
                Some(operand) => {
                    let value = self.record_field_value_at_slot_abi(
                        self.value_at_type(operand, field.ty)?.into_string(),
                        dest_ty,
                        &field,
                    )?;
                    if presence {
                        presence_storage::present_expr(&value)
                    } else {
                        value
                    }
                }
                None if presence => RustExpr::path(presence_storage::ABSENT),
                None => {
                    let scope = self.current_function_type_params();
                    match self.inherited_member_value(
                        field.name,
                        field.ty,
                        &TypeSubstitution::lexical(&scope),
                    )? {
                        Some(inherited) => inherited,
                        None => self.default_value(field.ty)?,
                    }
                }
            };
            for (_, source) in copies.iter().filter(|(copied, _)| *copied == field.name) {
                value = self.spread_copy_expr(source, (&field, dest_ty), presence, &value)?;
            }
            // A spread defines a data property: the record answers the value
            // its source had, also at a field another record computes.
            if crate::accessor_prelude::is_accessor_field(self.mir, *name, field.name) {
                value = if written.is_some() {
                    crate::accessor_prelude::constant_expr(&value)
                } else {
                    crate::accessor_prelude::stored_expr(self.mir, &field, &value)
                };
            }
            field_text.push(FieldInit::new(field_name, value.delimited()));
        }
        let extras = match crate::json_extras::storage(self.mir, self.context, *name) {
            Some(crate::json_extras::ExtrasStorage::OpenShape) => {
                self.spread_parts(sources, properties)?
            }
            Some(crate::json_extras::ExtrasStorage::Field) => {
                self.spread_json_extras(sources, *name)?
            }
            None => None,
        };
        self.finish_record_literal_with_extras(
            *name,
            args.len(),
            dest_ty,
            field_text,
            extras.as_ref(),
        )
    }

    /// What each property of the literal writes, in source order (the runtime's
    /// `SmeltSpreadParts`), from which a live record takes its own keys, their
    /// order and the undeclared ones. `None` when no source keeps undeclared
    /// properties: the record then lists its declared keys as declared.
    fn spread_parts(
        &self,
        sources: &[Operand],
        written: &[Option<Symbol>],
    ) -> Result<Option<RustExpr>, EmitError> {
        let mut parts = Vec::new();
        let mut kept = false;
        let mut remaining = sources.iter();
        for property in written {
            let Some(source) = (match property {
                Some(name) => {
                    parts.push(format!(
                        "SmeltSpreadPart::key({:?})",
                        self.symbol_source_name(*name)?
                    ));
                    continue;
                }
                None => remaining.next(),
            }) else {
                return Err(EmitError::new("a record spread lists a source it lacks"));
            };
            let source_ty = self.operand_ty(source)?;
            let receiver = self.operand_borrow_expr(source)?;
            let storage = crate::json_extras::storage_of_type(self.mir, self.context, source_ty);
            kept |= storage.is_some();
            if storage == Some(crate::json_extras::ExtrasStorage::OpenShape) {
                parts.push(format!(
                    "SmeltSpreadPart::of_live({})",
                    receiver.lent().delimited()
                ));
                continue;
            }
            let keys = self.present_keys(&receiver, source_ty)?;
            let extras = storage.map_or_else(
                || RustExpr::path("::std::default::Default::default()"),
                |held| crate::json_extras::extras_of(&receiver, held),
            );
            parts.push(format!(
                "SmeltSpreadPart::of(&[{keys}], {})",
                extras.delimited()
            ));
        }
        Ok(kept.then(|| RustExpr::atom(format!("SmeltSpreadParts(vec![{}])", parts.join(", ")))))
    }

    /// The declared properties of the record `value` of type `ty`, each with
    /// whether the record carries it, as `(name, present)` pairs.
    fn present_keys(&self, value: &RustExpr, ty: TypeId) -> Result<String, EmitError> {
        let Some(Type::Class { name, .. }) = self.mir.types.get(ty) else {
            return Err(EmitError::new("record spread of a non-record value"));
        };
        let mut keys = Vec::new();
        for field in self.structural_record_fields(ty).unwrap_or_default() {
            let key = self.symbol_source_name(field.name)?;
            let place = if self.is_reference_class_type(ty) {
                RustExpr::atom(self.reference_field_read_place(&value.tight(), ty, field.name)?)
            } else {
                value.postfix(format!(
                    ".{}",
                    self.context.names().field_text(self.mir, field.name)
                ))
            };
            let present = if presence_storage::is_presence_field(self.mir, *name, field.name) {
                presence_storage::is_present_expr(&place).into_string()
            } else if matches!(
                self.mir.types.get(field.ty),
                Some(Type::Optional(_, smelt_hir::Absence::Undefined))
            ) {
                format!("{}.is_some()", place.tight())
            } else {
                "true".to_owned()
            };
            keys.push(format!("({key:?}, {present})"));
        }
        Ok(keys.join(", "))
    }

    /// The undeclared properties the by-value record `target` takes from the
    /// spread `sources` (`crate::json_extras`): `None` when no source holds any.
    fn spread_json_extras(
        &self,
        sources: &[Operand],
        target: Symbol,
    ) -> Result<Option<RustExpr>, EmitError> {
        let mut held = Vec::new();
        for source in sources {
            let source_ty = self.operand_ty(source)?;
            if let Some(storage) =
                crate::json_extras::storage_of_type(self.mir, self.context, source_ty)
            {
                let receiver = self.operand_borrow_expr(source)?;
                held.push(crate::json_extras::extras_of(&receiver, storage).into_string());
            }
        }
        if held.is_empty() {
            return Ok(None);
        }
        Ok(Some(RustExpr::atom(format!(
            "{}::spread([{}], {})",
            crate::json_extras::EXTRAS_TYPE,
            held.join(", "),
            crate::json_extras::declared_keys(self.mir, target)
        ))))
    }

    /// `earlier` overwritten by field `field` of the spread source `source`, for a
    /// record of type `target`, when the source carries the key; `presence` says
    /// whether the target field stores its presence.
    fn spread_copy_expr(
        &self,
        source: &Operand,
        (field, target): (&MirField, TypeId),
        presence: bool,
        earlier: &RustExpr,
    ) -> Result<RustExpr, EmitError> {
        let source_ty = self.operand_ty(source)?;
        let source_field = self
            .structural_record_fields(source_ty)
            .and_then(|fields| {
                fields
                    .into_iter()
                    .find(|candidate| candidate.name == field.name)
            })
            .ok_or_else(|| EmitError::new("record spread source lacks the copied field"))?;
        let receiver = self.operand_borrow_expr(source)?;
        let storage = self.presence_storage_place(
            &receiver,
            crate::missing_elements::whole_local(source),
            source_ty,
            field.name,
            false,
        )?;
        // What the source's field holds; an accessor runs its getter.
        let held = if crate::accessor_prelude::is_accessor_field_of_type(
            self.mir, source_ty, field.name,
        ) {
            crate::accessor_prelude::read_shared_expr(&storage)
        } else {
            storage.cloned_value()
        };
        let source_presence =
            presence_storage::is_presence_field_of_type(self.mir, source_ty, field.name);
        // Whether one of the two slots takes a function in another form than its type says.
        let is_adapted = source_ty != target
            && (self
                .record_slot_read_at_substituted_abi(&held, source_ty, &source_field)?
                .is_some()
                || self
                    .record_slot_abi_adapter(&held, target, field)?
                    .is_some());
        // The source's value at the target field's type, a function in the form the
        // target's slot declares.
        let source_value = |value: &RustExpr| -> Result<RustExpr, EmitError> {
            let read = if is_adapted {
                self.slot_read_at_substituted_abi(value.clone(), source_ty, field.name)?
            } else {
                value.clone()
            };
            let converted = if source_field.ty == field.ty {
                read
            } else {
                self.rendered_at_type(&read, source_field.ty, field.ty, &self.render_scope())?
            };
            if !is_adapted {
                return Ok(converted);
            }
            self.record_field_value_at_slot_abi(converted.into_string(), target, field)
        };
        Ok(match (source_presence, presence) {
            (true, true) if source_field.ty == field.ty && !is_adapted => RustExpr::chain(format!(
                "{}.or({})",
                storage.cloned_value().tight(),
                earlier.delimited()
            )),
            (true, true) => {
                let value = source_value(&presence_storage::read_place(&storage).cloned_value())?;
                RustExpr::atom(format!(
                    "if {} {{ {} }} else {{ {} }}",
                    presence_storage::is_present_expr(&storage).delimited(),
                    presence_storage::present_expr(&value).delimited(),
                    earlier.delimited()
                ))
            }
            (true, false) => {
                let value = source_value(&presence_storage::read_place(&storage).cloned_value())?;
                RustExpr::atom(format!(
                    "if {} {{ {} }} else {{ {} }}",
                    presence_storage::is_present_expr(&storage).delimited(),
                    value.delimited(),
                    earlier.delimited()
                ))
            }
            (false, true) => {
                let value = source_value(&held)?;
                RustExpr::chain(format!(
                    "{}.or({})",
                    presence_storage::from_option_expr(&value).tight(),
                    earlier.delimited()
                ))
            }
            (false, false) => {
                let value = source_value(&held)?;
                RustExpr::chain(format!("{}.or({})", value.tight(), earlier.delimited()))
            }
        })
    }
}
