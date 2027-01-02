//! A computed-key read of a declared record with a `keyof` key: `s[k]`.
//!
//! ```ts
//! interface S { volume: number; name: string }
//! function get<K extends keyof S>(s: S, k: K): S[K] { return s[k]; }
//! ```
//!
//! TypeScript accepts a computed read of a record without an index signature
//! only when the key is typed as the record's keys (`keyof S`, or a parameter
//! `K extends keyof S`). The frontend types such a read as the base constraint
//! `S[keyof S]`, the union of the record's property types
//! (`deferred_index::keyof_record_read_type`). A record is a struct here, so
//! the read is a dispatch on the key over its fields, what a hand port would
//! write as `match k { "volume" => V::Number(s.volume), "name" => V::String(s.name.clone()) }`.
//!
//! # Requirements
//!
//! - Behaviour: the read yields the value of the property the key names, as
//!   JavaScript does. Before this rule a key typed by a type parameter read
//!   `undefined` unconditionally (`get(s, "volume")` printed `undefined`).
//! - Type preservation: the read is typed as the union of the field types
//!   (one field type when they agree), each arm injected into it; no erased
//!   value is involved when the key is a `string`.
//!
//! # Scope
//!
//! The frontend states the read's type for each record it types such a read of
//! (`smelt_hir::Crate::keyed_record_reads`): `S[keyof S]`, optional and union
//! properties joined in. It states none for a record with a method, an index
//! signature, or an erased or generic property, and every such receiver keeps
//! the existing index-read lowering, as does one with an accessor.
//!
//! A record that may own a property its type does not declare has one only for a key that
//! is an enum (`added_properties.rs`, `prepared::open_records`): any other text can name
//! that property, and the read answers what the object holds. A key that still names no
//! field here answers `undefined` where the read type has room for it, and throws a
//! `TypeError` with the key where it has none. Where the program writes a record at a
//! text key (`Need::KeptKeys`), a live object may have kept a property under it, and the
//! read asks the object first.
//!
//! # A key that is an enum
//!
//! A key that is one of some texts is an enum (`smelt_mir::literal_variants`), and stays
//! one here where each of them names a field: the match is then over those fields only,
//! and has no other arm. Where those fields have one type, so has the read.
//!
//! ```ts
//! function get(s: S, k: "volume" | "name") { return s[k]; }
//! // match k { VolumeOrName::Volume => .., VolumeOrName::Name => .. }
//! ```

use crate::rust::RustExpr;
use smelt_hir::literal_texts::TextUnion;
use smelt_hir::{Absence, Type, TypeId};
use smelt_mir::{LocalId, MirField, Operand, Place};

use super::{EmitError, FunctionEmitter};
use crate::runtime_demand::Need;

/// The decided read: the type it yields and the fields it dispatches over.
pub(super) struct ClassKeyedRead {
    /// The type the read yields: the join of the field types.
    pub(super) read_ty: TypeId,
    /// The data fields a key can name, in declaration order.
    fields: Vec<MirField>,
}

/// The key of a record, bound as `smelt_key` for a `match`.
pub(super) struct RecordKey {
    /// The statement that binds it.
    pub(super) bound: String,
    /// What the `match` is on.
    pub(super) matched: &'static str,
    /// The literal union it is the enum of, if it is one.
    pub(super) union: Option<u32>,
}

impl FunctionEmitter<'_> {
    /// The keyed read of `base_ty` by `index`, when the module's rule applies.
    /// Decided once for both the read's type (`place_type::index_place_ty`) and
    /// its rendering ([`Self::class_keyed_read_expr`]).
    pub(super) fn class_keyed_read(
        &self,
        base_ty: TypeId,
        index: &Operand,
    ) -> Result<Option<ClassKeyedRead>, EmitError> {
        let Some(Type::Class { name, .. }) = self.mir.types.get(base_ty) else {
            return Ok(None);
        };
        let class_name = *name;
        let key_ty = self.operand_ty(index)?;
        let union = self.key_union(key_ty);
        if !(union.is_some() || self.keyof_key(key_ty))
            || self.is_match_class_symbol(class_name)?
            || self.has_open_part(base_ty)
            || self.is_typed_array_view_class_type(base_ty)?
            // The texts of an enum name fields, whatever else the record has.
            || union.is_none()
                && (self.record_has_non_field_members(class_name)
                    || self.mir.open_keyed_records.contains(&class_name))
        {
            return Ok(None);
        }
        let Some(record_fields) = self.structural_record_fields(base_ty) else {
            return Ok(None);
        };
        let Some(whole_ty) = self
            .mir
            .keyed_record_reads
            .iter()
            .find_map(|(record, read)| (*record == base_ty).then_some(*read))
        else {
            return Ok(None);
        };
        let mut fields = Vec::new();
        for field in record_fields {
            let key = self.symbol_source_name(field.name)?;
            if self.key_can_be(union, key) {
                fields.push(field);
            }
        }
        if union.is_some_and(|own| fields.len() != self.key_texts(own).len()) {
            return Ok(None);
        }
        let read_ty = match union {
            Some(_) => self.named_read_type(&fields, whole_ty),
            None => whole_ty,
        };
        Ok(Some(ClassKeyedRead { read_ty, fields }))
    }

    /// What a read of one of `fields`, some of those that `whole` is the join of, gives: the
    /// one type they have, where all but an absence is alike, and else `whole`, which is
    /// absent only where one of them may be.
    fn named_read_type(&self, fields: &[MirField], whole: TypeId) -> TypeId {
        let present = |ty| smelt_hir::type_normalize::peel_optional(&self.mir.types, ty).0;
        let may_be_absent = |ty: &TypeId| present(*ty) != *ty;
        let mut types = fields.iter().map(|field| field.ty);
        let Some(widest) = types.clone().max_by_key(may_be_absent) else {
            return whole;
        };
        if types.all(|ty| ty == widest || ty == present(widest)) {
            widest
        } else if may_be_absent(&widest) {
            whole
        } else {
            present(whole)
        }
    }

    /// Render the decided read of `base[index]`: a match on the key over the record's
    /// fields, each field injected into the read type.
    pub(super) fn class_keyed_read_expr(
        &self,
        read: &ClassKeyedRead,
        base: LocalId,
        index: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let scope = self.render_scope();
        let key = self.bound_key(index)?;
        let mut arms = Vec::new();
        for field in &read.fields {
            let value = self.place_expr(&Place::Field {
                base,
                field: field.name,
            })?;
            let injected =
                self.rendered_at_type(&value.cloned_value(), field.ty, read.read_ty, &scope)?;
            let arm = self.key_arm(key.union, self.symbol_source_name(field.name)?)?;
            arms.push(format!("{arm} => {},", injected.delimited()));
        }
        if key.union.is_none() {
            let absent = if self.admits_absence(read.read_ty, Absence::Undefined) {
                let absent = self.absent_value_at(read.read_ty, Absence::Undefined)?;
                absent.delimited().to_owned()
            } else {
                "smelt_throw_builtin_error(\"TypeError\", format!(\"`{smelt_key}` is not a declared key\"))".to_owned()
            };
            let base_ty = self.local_decl(base)?.ty;
            arms.push(if self.context.demand().has(Need::KeptKeys)
                && self.keeps_undeclared_keys(base_ty)
            {
                let view = self.erase_rendered(&self.local_value(base)?.cloned_value(), base_ty)?;
                let present = RustExpr::atom("smelt_present");
                let taken = self.extract_rendered(&present, read.read_ty, &scope)?;
                let kept = crate::stray_storage::kept_at_text(
                    self.mir,
                    "&smelt_key",
                    "smelt_kept",
                    read.read_ty,
                    taken.delimited(),
                );
                format!(
                    "_ => match smelt_get_unknown_field(&{}, &smelt_key) {{ SmeltUnknown::Undefined => {absent}, smelt_kept => {kept} }},",
                    view.tight()
                )
            } else {
                format!("_ => {absent},")
            });
        }
        Ok(RustExpr::atom(format!(
            "{{ {} match {} {{ {} }} }}",
            key.bound,
            key.matched,
            arms.join(" ")
        )))
    }

    /// The key `index` of a record, for a `match`: the enum it is, or its text.
    pub(super) fn bound_key(&self, index: &Operand) -> Result<RecordKey, EmitError> {
        let union = self.key_union(self.operand_ty(index)?);
        let (key, matched) = if union.is_some() {
            let own = self.operand_expr(index)?;
            (own.delimited().to_owned(), "smelt_key")
        } else {
            (self.record_key_text(index)?, "smelt_key.as_str()")
        };
        Ok(RecordKey {
            bound: format!("let smelt_key = {key};"),
            matched,
            union,
        })
    }

    /// The pattern of the property `key` in a `match` on a key that is the enum of
    /// `union`, or text.
    pub(super) fn key_arm(&self, union: Option<u32>, key: &str) -> Result<String, EmitError> {
        let Some(number) = union else {
            return Ok(format!("{key:?}"));
        };
        self.context
            .names()
            .variants(number)?
            .arm(key)
            .ok_or_else(|| EmitError::new("internal: a property outside the keys of its enum"))
    }

    /// Whether a key that is the enum of `union`, or text, can be the property `key`.
    pub(super) fn key_can_be(&self, union: Option<u32>, key: &str) -> bool {
        match union {
            Some(number) => self.key_texts(number).iter().any(|text| text == key),
            None => !key.starts_with('#') && !key.starts_with("__smelt"),
        }
    }

    /// The texts of the literal union `union`.
    pub(super) fn key_texts(&self, union: u32) -> &[String] {
        usize::try_from(union)
            .ok()
            .and_then(|number| self.mir.variants.get(number))
            .map_or(&[], TextUnion::texts)
    }

    /// The literal union a key of type `key` is the enum of.
    fn key_union(&self, key: TypeId) -> Option<u32> {
        match self.mir.types.get(key) {
            Some(Type::Variants(union)) => Some(*union),
            _ => None,
        }
    }

    /// The property-key text of a computed record key, as an owned
    /// `String` expression a `match` on `.as_str()` reads.
    fn record_key_text(&self, index: &Operand) -> Result<String, EmitError> {
        let index_ty = self.operand_ty(index)?;
        let index_text = self.operand_expr(index)?;
        // A key typed by a type parameter the signature erased arrives as the
        // runtime carrier; its property-key text is `smelt_property_key`.
        if self.renders_erased(index_ty)? {
            return Ok(format!(
                "smelt_property_key({})",
                index_text.cloned_value().looked_at().delimited()
            ));
        }
        Ok(format!(
            "({}).to_string()",
            self.property_key_to_string_expr(&index_text, index_ty)?
                .read_in_place()
                .delimited()
        ))
    }

    /// Whether a key of type `key` is typed as a record's keys: a `string`
    /// (or property key), or a type parameter constrained by one, which is
    /// how `keyof S` and `K extends keyof S` reach the backend.
    fn keyof_key(&self, key: TypeId) -> bool {
        let key_ty = match self.mir.types.get(key) {
            Some(Type::TypeParam { name }) => {
                match self
                    .function
                    .type_params
                    .iter()
                    .find(|param| param.name == *name)
                    .and_then(|param| param.constraint)
                {
                    Some(constraint) => constraint,
                    None => return false,
                }
            }
            _ => key,
        };
        matches!(
            self.mir.types.get(key_ty),
            Some(Type::String | Type::PropKey)
        )
    }

    /// Whether the class or interface `name` (or one it extends) declares a
    /// member `keyof` names that is not a data field: a method, an accessor.
    fn record_has_non_field_members(&self, name: smelt_hir::Symbol) -> bool {
        if let Some(class) = crate::classes::find_class(self.mir, name) {
            return !class.methods.is_empty()
                || !class.abstract_methods.is_empty()
                || !class.descriptors.is_empty()
                || class
                    .base
                    .is_some_and(|base| self.record_has_non_field_members(base));
        }
        match self
            .mir
            .interfaces
            .iter()
            .find(|interface| interface.name == name)
        {
            Some(interface) => {
                !interface.methods.is_empty()
                    || interface
                        .extends
                        .iter()
                        .any(|parent| self.record_has_non_field_members(parent.parent))
            }
            None => true,
        }
    }
}
