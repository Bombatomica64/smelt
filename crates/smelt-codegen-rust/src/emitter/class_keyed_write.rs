//! A computed-key write into a class instance: `obj[key] = value`.
//!
//! JavaScript does not distinguish `obj.get = f` from `obj[name] = f` with
//! `name === 'get'`; the key is simply a runtime string. Hono's `HonoBase`
//! constructor installs every HTTP-verb handler that way:
//!
//! ```ts
//! allMethods.forEach((method) => { this[method] = (args1, ...args) => { .. } })
//! ```
//!
//! A class instance in generated Rust is a struct with one field per member,
//! so the write is a dispatch on the key over the fields the value can be
//! stored in — what a hand port would write as
//! `match key { "get" => self.get = f, "post" => self.post = f, .. }`. A key
//! that names no such field is an expando property the struct has no slot for,
//! and is discarded.
//!
//! A field is a candidate when the value can be one the field holds: the same
//! type, a function value stored into a callable-interface field (a record
//! whose `__smelt_call` slot holds the call, which is how
//! `HandlerInterface`-typed members are emitted), or a value whose type shares
//! an arm with the field's. The last covers a value typed by the union of the
//! record's property types (`v: S[K]` with `K extends keyof S`, whose base
//! constraint is that union) and an optional or union field: TypeScript ties the
//! value's type to the key's, so the value holds an arm of the field the key
//! selects, and is projected to it. An erased value can be any field's. A
//! function field of a DIFFERENT signature is not a candidate: the key's
//! static type (a union of member names in the source) is erased to `string`
//! here, and only the fields the value's own signature fits can be the ones
//! that union named. Private (`#name`) fields are not reachable by a computed
//! key and are never candidates.
//!
//! A property with a setter is a candidate by the type the setter takes, and its arm
//! calls the setter.

use crate::rust::RustExpr;
use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{LocalId, Operand, Rvalue};
use smelt_stdlib::runtime_symbols::markers::SMELT_CALL;

use super::{EmitError, FunctionEmitter};
use smelt_mir::Place;

impl FunctionEmitter<'_> {
    /// Emit `base[index] = value` for a class-typed `base` as a match on the
    /// runtime key over the candidate fields (module docs). Returns `None`
    /// when the value is not a plain operand or no field can hold it, leaving
    /// the caller's existing fallback.
    pub(super) fn class_keyed_field_write_expr(
        &self,
        base: LocalId,
        base_ty: TypeId,
        index: &Operand,
        value: &Rvalue,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Rvalue::Use(value_operand) = value else {
            return Ok(None);
        };
        let object = self.local_mut_value(base)?;
        let Some(write) =
            self.keyed_field_write_match(base_ty, &object, value_operand, |field| {
                let place = self.assignment_place_expr(&Place::Field { base, field })?;
                Ok(place.delimited().to_owned())
            })?
        else {
            return Ok(None);
        };
        let key_text = self.record_key_text(index)?;
        Ok(Some(RustExpr::atom(format!(
            "{{ let smelt_keyed_value = {}; let smelt_key = {key_text}; {write} }}",
            self.operand_expr(value_operand)?.delimited(),
        ))))
    }

    /// The `match` on `smelt_key` that stores `smelt_keyed_value`, the value of
    /// `value_operand`, in the property of `object`, a `record_ty`, the key names.
    /// `place` spells a field for writing. `None` when no property can hold it.
    pub(super) fn keyed_field_write_match(
        &self,
        record_ty: TypeId,
        object: &RustExpr,
        value_operand: &Operand,
        place: impl Fn(Symbol) -> Result<String, EmitError>,
    ) -> Result<Option<String>, EmitError> {
        let Some(fields) = self.structural_record_fields(record_ty) else {
            return Ok(None);
        };
        let value_ty = self.operand_ty(value_operand)?;
        let scope = self.render_scope();
        let given = RustExpr::path("smelt_keyed_value").given_up();
        let mut arms = Vec::new();
        for name in self.accessor_names_of(record_ty) {
            let key = self.symbol_source_name(name)?;
            let Some((owner, descriptor)) = self.descriptor_for_field(record_ty, name) else {
                continue;
            };
            let Some(taken) = self.setter_ty(record_ty, descriptor) else {
                continue;
            };
            if is_reserved(key) || !self.slot_takes(value_ty, taken) {
                continue;
            }
            let converted = self.rendered_at_type(&given, value_ty, taken, &scope)?;
            let write = self.descriptor_setter_on(
                (object, record_ty),
                (owner, descriptor),
                &converted,
                self.function.can_throw,
            )?;
            arms.push(format!("{key:?} => {{ {write} }}"));
        }
        for field in fields {
            let key = self.symbol_source_name(field.name)?;
            if is_reserved(key) {
                continue;
            }
            if !self.slot_takes(value_ty, field.ty) {
                continue;
            }
            let lvalue = place(field.name)?;
            let converted = self.rendered_at_type(&given, value_ty, field.ty, &scope)?;
            arms.push(format!(
                "{key:?} => {{ {lvalue} = {converted}; }}",
                converted = converted.delimited()
            ));
        }
        if arms.is_empty() {
            return Ok(None);
        }
        Ok(Some(format!(
            "match smelt_key.as_str() {{ {} _ => {{}} }}",
            arms.join(" ")
        )))
    }

    /// The names of the accessors an instance of the class type `ty` has or inherits.
    fn accessor_names_of(&self, ty: TypeId) -> Vec<Symbol> {
        let class_named = |name| crate::classes::find_class(self.mir, name);
        let mut next = match self.mir.types.get(ty) {
            Some(Type::Class { name, .. }) => class_named(*name),
            _ => None,
        };
        let mut names = Vec::new();
        while let Some(class) = next {
            let own = class.descriptors.iter().filter(|it| !it.is_static);
            for name in own.map(|it| it.name) {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
            next = class.base.and_then(class_named);
        }
        names
    }

    /// The store of `smelt_keyed_value`, the value of `value_operand`, under
    /// `smelt_key` in the dictionary `smelt_union_arm` of type `dictionary`.
    /// `None` when the dictionary's values cannot be it.
    pub(super) fn keyed_entry_write(
        &self,
        dictionary: TypeId,
        (key_ty, item_ty): (TypeId, TypeId),
        value_operand: &Operand,
    ) -> Result<Option<String>, EmitError> {
        let value_ty = self.operand_ty(value_operand)?;
        if !self.slot_takes(value_ty, item_ty) {
            return Ok(None);
        }
        let stored = self.rendered_at_type(
            &RustExpr::path("smelt_keyed_value").given_up(),
            value_ty,
            item_ty,
            &self.render_scope(),
        )?;
        let store = self.dict_store_text(
            &RustExpr::path("smelt_union_arm"),
            dictionary,
            key_ty,
            &RustExpr::atom("smelt_key.clone().into()"),
            &stored,
        );
        Ok(Some(format!("{{ {store}; }}")))
    }

    /// Whether a computed write stores a value of type `value` in a slot of type
    /// `slot`.
    fn slot_takes(&self, value: TypeId, slot: TypeId) -> bool {
        slot == value
            || (matches!(self.mir.types.get(value), Some(Type::Function(_)))
                && self.is_callable_interface_record(slot))
            || self.same_call_signature(value, slot)
            || self.shares_arm(value, slot)
    }

    /// Whether a value of type `value` can be one a slot of type `slot` holds
    /// because both admit one same type, or `value` is erased and may hold any.
    fn shares_arm(&self, value: TypeId, slot: TypeId) -> bool {
        let slot_arms = self.present_arms(slot);
        self.present_arms(value).iter().any(|arm| {
            matches!(self.mir.types.get(*arm), Some(Type::Unknown)) || slot_arms.contains(arm)
        })
    }

    /// The types a present value of type `ty` can have: `ty` without its
    /// optional layers, a union as its arms.
    fn present_arms(&self, ty: TypeId) -> Vec<TypeId> {
        let (base, _, _) = smelt_hir::type_normalize::peel_optional(&self.mir.types, ty);
        match self.mir.types.get(base) {
            Some(Type::Union(arms)) => arms
                .iter()
                .flat_map(|arm| self.present_arms(*arm))
                .collect(),
            _ => vec![base],
        }
    }

    /// Whether two function types take the same parameters and return the
    /// same type (their throw/arity metadata may differ: a closure literal
    /// records what its body does, a field annotation what it declares).
    fn same_call_signature(&self, value: TypeId, field: TypeId) -> bool {
        match (self.mir.types.get(value), self.mir.types.get(field)) {
            (Some(Type::Function(value_fn)), Some(Type::Function(field_fn))) => {
                value_fn.params == field_fn.params
                    && value_fn.return_ty == field_fn.return_ty
                    && value_fn.is_async == field_fn.is_async
            }
            _ => false,
        }
    }

    /// Whether `ty` is a callable interface: a record with a `__smelt_call`
    /// slot.
    fn is_callable_interface_record(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::Class { .. }) => self.structural_record_fields(ty).is_some_and(|fields| {
                fields.iter().any(|field| {
                    self.symbol_source_name(field.name)
                        .is_ok_and(|name| name == SMELT_CALL)
                })
            }),
            _ => false,
        }
    }
}

/// Whether a computed key cannot name the property `key`: it is private, or Smelt's own.
fn is_reserved(key: &str) -> bool {
    key.starts_with('#') || key.starts_with("__smelt")
}
