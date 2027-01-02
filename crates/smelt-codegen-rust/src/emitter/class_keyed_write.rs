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
//! `match key { "get" => self.get = f, "post" => self.post = f, .. }`. A property with an
//! accessor is none of these: its write was handled before (`store_by_accessor` in
//! `smelt_mir::lower`).
//!
//! No write is dropped. A key that names no field (`JSON.parse(text) as keyof Row`) adds a
//! property in JavaScript. A live object (`emitter::live_view`) keeps it beside its
//! fields, where its views and a read at a computed key find it. Any other object has no
//! place for it, and the write throws a `TypeError`.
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
//! that union named, unless the value can be called as the field is
//! (`() => void` for a `(n: number) => void`). Private (`#name`) fields are not reachable by a computed
//! key and are never candidates.
//!
//! A member of a union has no lowered test of its accessors, so its arms call the setter
//! here, and throw where there is only a getter ([`FunctionEmitter::keyed_accessor_arms`]).
//!
//! A key that is an enum (`class_keyed_read`) names fields only, so each of its texts has
//! an arm, and the write there is the one `row.name = value` makes. A field that can hold
//! no such value throws, whatever the key is: TypeScript admits none
//! (`row[key] = text as never`).

use crate::emitter::local_binding::PlaceTarget;
use crate::rust::RustExpr;
use smelt_hir::{FunctionType, Symbol, Type, TypeId};
use smelt_mir::{LocalId, Operand, Rvalue};
use smelt_stdlib::runtime_symbols::markers::SMELT_CALL;

use super::class_keyed_read::RecordKey;
use super::{EmitError, FunctionEmitter};
use smelt_mir::Place;

impl FunctionEmitter<'_> {
    /// Emit `base[index] = value` for a class-typed `base` as a match on the
    /// runtime key over the candidate fields (module docs). Returns `None`
    /// when the value is not a plain operand or `base` declares no fields, leaving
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
        if self.structural_record_fields(base_ty).is_none() {
            return Ok(None);
        }
        let key = self.bound_key(index)?;
        let object = self.local_value(base)?;
        let to_field = self.keyed_field_write_match(
            (base_ty, &object),
            value_operand,
            &key,
            Vec::new(),
            |field| self.assignment_place_target(&Place::Field { base, field }),
        )?;
        let write = match to_field {
            Some(stored) => stored,
            None => {
                self.undeclared_key_write((base_ty, &object), self.operand_ty(value_operand)?)?
            }
        };
        Ok(Some(RustExpr::atom(format!(
            "{{ let smelt_keyed_value = {}; {} {write} }}",
            self.operand_expr(value_operand)?.delimited(),
            key.bound,
        ))))
    }

    /// The `match` on `key` that stores `smelt_keyed_value`, the value of
    /// `value_operand`, in the property of `object`, a `record_ty`, the key names. `place`
    /// spells a property for writing, and `accessors` are the arms of those that are none.
    /// `None` when no property can hold it.
    pub(super) fn keyed_field_write_match(
        &self,
        (record_ty, object): (TypeId, &RustExpr),
        value_operand: &Operand,
        record_key: &RecordKey,
        accessors: Vec<String>,
        place: impl Fn(Symbol) -> Result<PlaceTarget, EmitError>,
    ) -> Result<Option<String>, EmitError> {
        let Some(fields) = self.structural_record_fields(record_ty) else {
            return Ok(None);
        };
        let value_ty = self.operand_ty(value_operand)?;
        let scope = self.render_scope();
        let mut takes_value = !accessors.is_empty();
        let mut arms = accessors;
        for field in fields {
            let key = self.symbol_source_name(field.name)?;
            if !self.key_can_be(record_key.union, key) {
                continue;
            }
            let arm = self.key_arm(record_key.union, key)?;
            if !self.slot_takes(value_ty, field.ty) {
                let converts = match (self.mir.types.get(value_ty), self.mir.types.get(field.ty)) {
                    // TypeScript checked the value against each text of the enum.
                    (Some(Type::Function(_)), Some(Type::Function(_)))
                        if record_key.union.is_some() =>
                    {
                        true
                    }
                    (Some(Type::Function(given)), Some(Type::Function(asked))) => {
                        self.is_called_as(given, asked)
                    }
                    _ => false,
                };
                if !converts {
                    let refused = format!("`{key}` cannot hold this value");
                    arms.push(format!(
                        "{arm} => smelt_throw_builtin_error(\"TypeError\", {refused:?}.to_owned()),"
                    ));
                    continue;
                }
            }
            takes_value = true;
            let target = place(field.name)?;
            let converted = self.rendered_at_type(
                &RustExpr::path("smelt_keyed_value").given_up(),
                value_ty,
                field.ty,
                &scope,
            )?;
            arms.push(format!("{arm} => {{ {}; }}", target.assign(&converted)));
        }
        if record_key.union.is_none() {
            if !takes_value {
                return Ok(None);
            }
            let undeclared = self.undeclared_key_write((record_ty, object), value_ty)?;
            arms.push(format!("_ => {undeclared}"));
        }
        Ok(Some(format!(
            "match {} {{ {} }}",
            record_key.matched,
            arms.join(" ")
        )))
    }

    /// The arms of a `match` on `key` for the properties of `object`, a member `class` of a
    /// union, that have an accessor: the store of `smelt_keyed_value`, of type `value_ty`,
    /// runs the setter, and throws where there is none or it takes no such value.
    pub(super) fn keyed_accessor_arms(
        &self,
        (class, object): (TypeId, &RustExpr),
        value_ty: TypeId,
        record_key: &RecordKey,
    ) -> Result<Vec<String>, EmitError> {
        let scope = self.render_scope();
        let given = RustExpr::path("smelt_keyed_value").given_up();
        let mut arms = Vec::new();
        for name in self.accessor_names_of(class) {
            let key = self.symbol_source_name(name)?;
            let Some((owner, descriptor)) = self.descriptor_for_field(class, name) else {
                continue;
            };
            if !self.key_can_be(record_key.union, key) {
                continue;
            }
            let arm = self.key_arm(record_key.union, key)?;
            let taken = self.setter_ty(class, descriptor);
            let write = match taken.filter(|slot| self.slot_takes(value_ty, *slot)) {
                Some(slot) => {
                    let converted = self.rendered_at_type(&given, value_ty, slot, &scope)?;
                    self.descriptor_setter_on(
                        (object, class),
                        (owner, descriptor),
                        &converted,
                        self.function.can_throw,
                    )?
                }
                None => {
                    let refused = if taken.is_some() {
                        format!("`{key}` cannot hold this value")
                    } else {
                        let made = match self.mir.types.get(class) {
                            Some(Type::Class { name: of, .. }) => self.symbol_source_name(*of)?,
                            _ => self.symbol_source_name(owner.name)?,
                        };
                        format!("Cannot set property {key} of #<{made}> which has only a getter")
                    };
                    format!("smelt_throw_builtin_error(\"TypeError\", {refused:?}.to_owned())")
                }
            };
            arms.push(format!("{arm} => {{ {write} }}"));
        }
        Ok(arms)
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

    /// The write of `smelt_keyed_value`, of type `value_ty`, at the text `smelt_key`, which
    /// names no field of `object`, a `record_ty` (module docs).
    fn undeclared_key_write(
        &self,
        (record_ty, object): (TypeId, &RustExpr),
        value_ty: TypeId,
    ) -> Result<String, EmitError> {
        if !self.keeps_undeclared_keys(record_ty) {
            return Ok("smelt_throw_builtin_error(\"TypeError\", format!(\"cannot add property `{smelt_key}`: the type of the object has no place for it\"))".to_owned());
        }
        let view = self.erase_rendered(&object.cloned_value(), record_ty)?;
        let value =
            self.erase_rendered(&RustExpr::path("smelt_keyed_value").given_up(), value_ty)?;
        Ok(format!(
            "{{ let smelt_kept = {}; smelt_index_assign(&mut {}, smelt_key, smelt_kept); }}",
            value.delimited(),
            view.tight()
        ))
    }

    /// Whether an object of type `record` keeps a property its type does not declare.
    pub(super) fn keeps_undeclared_keys(&self, record: TypeId) -> bool {
        matches!(
            self.mir.types.get(record),
            Some(Type::Class { name, .. })
                if self.context.is_live_record(*name) || self.context.is_live_class(*name)
        )
    }

    /// Whether a function of type `given` can be called as one of type `asked`: it takes
    /// the first of its parameters, and what it returns is not looked at or is the same.
    fn is_called_as(&self, given: &FunctionType, asked: &FunctionType) -> bool {
        given.rest.is_none()
            && asked.rest.is_none()
            && given.is_async == asked.is_async
            && asked.params.starts_with(&given.params)
            && (given.return_ty == asked.return_ty
                || matches!(self.mir.types.get(asked.return_ty), Some(Type::None(_))))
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
