//! Map emission helpers.
//!
//! Several projections here inline the same own-string-key predicate:
//! `__smelt_symbol:` names a symbol-keyed property (never a string key),
//! `__smelt_proto:` / `__smelt_method:` carry inherited members, and
//! `__smelt_class` records which prototype an instance came from. JavaScript
//! exposes none of the four as an own string-keyed property, so `Object.keys` /
//! `values` / `entries` must skip every one of them. Keep the list in sync with
//! `smelt_is_for_in_object_key` and `smelt_is_own_structural_key` in the runtime
//! prelude when a marker is added.

use super::early_argument::{EarlyArgument, in_block};
use super::representation::DictStorage;
use super::*;
use crate::rust::RustExpr;
use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{Absence, Language, RecordMerge};

/// A kind of scalar no value of another kind is equal to as a key. A Python
/// `bool` is a number.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ScalarKind {
    /// A string.
    Text,
    /// A number.
    Number,
    /// A boolean.
    Bool,
    /// `None`, `null` or `undefined`.
    Absent(Absence),
}

impl FunctionEmitter<'_> {
    /// The test that an entry `(smelt_key, _)` of `dict` is one JavaScript lists:
    /// the one `Object.keys` asks, so its values and entries are of the same
    /// properties (an error's `message` is not enumerable).
    fn own_enumerable_entry_test(
        &self,
        dict_text: &RustExpr,
        dict_ty: TypeId,
        key_ty: TypeId,
    ) -> String {
        if self.map_op_uses_smelt_record(dict_ty, key_ty) {
            format!(
                "!smelt_key.starts_with(\"{SMELT_SYMBOL}\") && smelt_is_for_in_record_key(&{dict_text}, smelt_key)",
                dict_text = dict_text.tight()
            )
        } else {
            format!(
                "!smelt_key.starts_with(\"{SMELT_SYMBOL}\") && !smelt_key.starts_with(\"{SMELT_PROTO}:\") && !smelt_key.starts_with(\"{SMELT_METHOD}:\") && smelt_key != \"{SMELT_CLASS}\" && smelt_key != \"{SMELT_CALL}\""
            )
        }
    }

    /// Converts a dictionary key containment operation to Rust text.
    pub(super) fn dict_contains_key_expr(
        &self,
        dict: &Operand,
        key: &Operand,
        lookup: PropertyLookup,
    ) -> Result<RustExpr, EmitError> {
        let dict_ty = self.operand_ty(dict)?;
        // A Python value of no static type is a key when some value of the key
        // type equals it, as for a set (`Self::set_contains_expr`).
        if let Some(&Type::Dict(key_ty, _)) = self.mir.types.get(dict_ty)
            && self.is_untyped_key_of(key, key_ty)?
        {
            return Ok(RustExpr::atom(format!(
                "{{ match {}.as_key::<{}>(\"a dict key\") {{ Some(smelt_needle) => {}.contains_key(&smelt_needle), None => false }} }}",
                self.operand_borrow_expr(key)?.tight(),
                self.rendered_type(key_ty)?,
                self.operand_borrow_expr(dict)?.tight()
            )));
        }
        // A `"field" in value` test over a concrete union projects to a static
        // discriminant check instead of a runtime object lookup. The frontend
        // keeps such receivers at their union type precisely so this fast path
        // can fire; `concrete_union_field_check` returns `None` when the union is
        // not fully concrete, leaving the erased fallback below to run.
        if matches!(self.mir.types.get(dict_ty), Some(Type::Union(_)))
            && let Some(field) = self.operand_string_literal(key)
            && let Some(check) =
                self.concrete_union_field_check(&self.operand_expr(dict)?, dict_ty, &field)
        {
            return Ok(RustExpr::from(check));
        }
        // The one-arm case: a concrete (non-erased) class instance answers a
        // literal key from its declared instance surface, the same rule a
        // union arm uses. An erased class is a runtime object and keeps the
        // live lookup below.
        if matches!(self.mir.types.get(dict_ty), Some(Type::Class { .. }))
            && !self.dict_contains_key_uses_erased_object(dict_ty)
            && let Some(field) = self.operand_string_literal(key)
        {
            // An OPTIONAL data field is a property the value may not carry:
            // `"era" in flags` on a `{}` typed `{ era?: number }` is `false`.
            // Its `Option` slot is `None` exactly when the property is absent
            // (an explicit `undefined` is the same slot; see
            // docs/design: `Option<T>` stands for `T | undefined`).
            let live = self.live_record_presence(dict, dict_ty, &field)?;
            if let Some(symbol) = self.optional_data_field_symbol(dict_ty, &field) {
                let receiver = self.operand_borrow_expr(dict)?;
                // A property holding what its field cannot is there, whatever
                // the field says (`crate::stray_storage`).
                if let Some(test) = self.stray_presence(&receiver, dict_ty, symbol)? {
                    return Ok(test);
                }
                // An accessor field tells an absent key from a computed
                // `undefined`.
                if crate::accessor_prelude::is_accessor_field_of_type(self.mir, dict_ty, symbol) {
                    let slot = if self.is_reference_class_type(dict_ty) {
                        self.reference_field_read_expr(&receiver, dict_ty, symbol)?
                    } else {
                        receiver.postfix(format!(
                            ".{}",
                            self.context.names().field_text(self.mir, symbol)
                        ))
                    };
                    return Ok(Self::and_live(slot.postfix(".is_present()"), live));
                }
                // A field stored with its presence answers from the key, so
                // `{ era: undefined }` has it and `{}` does not.
                if crate::presence_storage::is_presence_field_of_type(self.mir, dict_ty, symbol) {
                    let storage = self.presence_storage_place(
                        &receiver,
                        crate::missing_elements::whole_local(dict),
                        dict_ty,
                        symbol,
                        false,
                    )?;
                    return Ok(Self::and_live(
                        crate::presence_storage::is_present_expr(&storage),
                        live,
                    ));
                }
                let read = self.field_access_expr(&receiver, dict_ty, symbol)?;
                return Ok(Self::and_live(read.postfix(".is_some()"), live));
            }
            if let Some(check) = live {
                return Ok(check);
            }
            let receiver = self.operand_borrow_expr(dict)?;
            if let Some(test) = self.instance_presence(&receiver, dict_ty, &field) {
                return Ok(test);
            }
            return Ok(RustExpr::path(
                self.type_has_property_statically(dict_ty, &field)
                    .to_string(),
            ));
        }
        let Some(Type::Dict(key_ty, _) | Type::JsMap(key_ty, _)) = self.mir.types.get(dict_ty)
        else {
            if self.dict_contains_key_uses_erased_object(dict_ty) {
                // Read by borrow: the emitted helper takes its receiver by
                // reference, so cloning here copied the whole record for a
                // membership test.
                let mut dict_text = self.operand_borrow_expr(dict)?;
                if self.is_object_handle_type(dict_ty) {
                    dict_text = RustExpr::loose(format!("*{}.value()", dict_text.tight()));
                }
                let key_text = self.operand_expr(key)?;
                let key_value = match self.mir.types.get(self.operand_ty(key)?) {
                    Some(Type::String | Type::PyStr) => key_text,
                    // A symbol is probed under its reserved storage key.
                    Some(Type::Symbol | Type::PropKey) => {
                        self.property_key_to_string_expr(&key_text, self.operand_ty(key)?)?
                    }
                    Some(Type::Bool) => key_text.postfix(".to_string()"),
                    // The same number rule as every other property key.
                    Some(Type::Int | Type::Float) => {
                        self.property_key_to_string_expr(&key_text, self.operand_ty(key)?)?
                    }
                    Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_)) => {
                        self.property_key_to_string_expr(&key_text, self.operand_ty(key)?)?
                    }
                    _ => return Ok(RustExpr::path("false")),
                };
                // The two JavaScript presence tests over an erased value are two
                // different helpers, not one: `Object.hasOwn` stops at the
                // value's own properties while `in` continues onto the prototype
                // chain, so `Object.hasOwn({}, 'toString')` is `false` where
                // `'toString' in {}` is `true`. Emitting a single disjunction for
                // both spellings made whichever reach it picked wrong for the
                // other -- and before `Rvalue::DictContainsKey` carried `lookup`
                // there was nothing here to pick with. Both helpers live in the
                // prelude beside the property-READ chain they must agree with,
                // which is what keeps a synthesized own property (a boxed
                // string's `length` and character indices, a byte view's
                // elements) visible to the presence tests and not only to reads.
                let helper = match lookup {
                    PropertyLookup::Enumerable
                        if self.context.demand().has(Need::DefineProperties) =>
                    {
                        "smelt_lists_property"
                    }
                    PropertyLookup::Own | PropertyLookup::Enumerable => "smelt_has_own_property",
                    PropertyLookup::PrototypeChain => "smelt_has_property",
                };
                let present = RustExpr::chain(format!(
                    "{helper}(&({dict_text}), &({key_value}))",
                    dict_text = dict_text.delimited(),
                    key_value = key_value.delimited()
                ));
                let markers = match (lookup, self.operand_string_literal(key)) {
                    (PropertyLookup::PrototypeChain, Some(member)) => {
                        self.context.host_classes.markers_with(&member)
                    }
                    _ => Vec::new(),
                };
                return if markers.is_empty() {
                    Ok(present)
                } else {
                    self.host_member_expr(&present, &dict_text, &markers)
                };
            }
            return Ok(RustExpr::path("false"));
        };
        // A concrete key flowing into a `SmeltUnknown`-keyed Map (`key_ty`
        // erased) must be erased to its runtime `SmeltUnknown` form here, exactly
        // as `set`/`get` do via `dict_key_operand_expr`. Comparing the concrete
        // key type against the erased `key_ty` for exact equality would fold this
        // to the literal `false`, silently corrupting the lookup for object keys.
        // An erased key probing a string-keyed record goes through
        // `ToPropertyKey` there, as JavaScript's `in` does.
        if !self.may_be_key(key, dict_ty, *key_ty)? {
            return Ok(RustExpr::path("false"));
        }
        // `contains_key` takes `&self`, so read the receiver by borrow. Cloning it
        // copied the whole map for a membership test; in es-toolkit's `groupBy` that
        // ran once per element (`result.clone().contains_key(..)` inside the loop),
        // making an O(n) pass O(n^2) in the accumulated map.
        if lookup == PropertyLookup::Enumerable && self.context.demand().has(Need::DefineProperties)
        {
            return self.reflect_expr("smelt_listed", &[dict, key], &[], "");
        }
        Ok({
            let receiver = self.operand_borrow_expr(dict)?;
            receiver.postfix(format!(
                ".contains_key({})",
                self.dict_key_reference_expr(key, *key_ty)?.delimited()
            ))
        })
    }

    /// Emits whether a key `for...in` listed is still there
    /// (`Rvalue::EnumeratedKeyKept`): an own property, or one inherited from a
    /// plain prototype, which `for...in` lists too, unlike those of
    /// `Object.prototype`.
    pub(super) fn enumerated_key_kept_expr(
        &self,
        object: &Operand,
        key: &Operand,
        since: Option<&Operand>,
    ) -> Result<RustExpr, EmitError> {
        let object_ty = self.operand_ty(object)?;
        let receiver = self.operand_borrow_expr(object)?;
        let key_text = self.operand_expr(key)?;
        let inherited = format!(
            "&JsString::from(format!(\"{SMELT_PROTO}:{{}}\", {}))",
            key_text.delimited()
        );
        let found = if let Some(Type::Dict(key_ty, _)) = self.mir.types.get(object_ty) {
            let own = self.dict_contains_key_expr(object, key, PropertyLookup::Own)?;
            if self.mir.types.get(*key_ty).is_some_and(Type::is_text)
                && self.records_may_hold_markers(*key_ty)
            {
                format!(
                    "{} || {}.contains_key({inherited})",
                    own.as_binary_operand(),
                    receiver.tight()
                )
            } else {
                own.as_binary_operand()
            }
        } else {
            format!(
                "smelt_has_own_property(&{receiver}, {key_text}) || matches!(&{receiver}, SmeltUnknown::Object(smelt_map) if smelt_map.contains_key({inherited}))",
                receiver = receiver.tight(),
                key_text = key_text.looked_at().delimited()
            )
        };
        Ok(RustExpr::loose(match since {
            Some(count) => format!(
                "{}.kept_every_key({}) || {found}",
                receiver.tight(),
                self.operand_expr(count)?.delimited()
            ),
            None => found,
        }))
    }

    /// The declared data field of interface/shape `ty` whose JavaScript key is
    /// `key`, when it is optional (a property the value may lack).
    ///
    /// A CLASS field is not one: its declaration defines the property on every
    /// instance (as `undefined` when nothing initializes it), so `"label" in
    /// point` is `true` for `class Point { label?: string }`, unless the
    /// program can delete it, when it is stored with its presence.
    fn optional_data_field_symbol(&self, ty: TypeId, key: &str) -> Option<Symbol> {
        let Some(Type::Class { name, .. }) = self.mir.types.get(ty) else {
            return None;
        };
        if let Some(class) = crate::classes::find_class(self.mir, *name) {
            return crate::classes::effective_class_fields(self.mir, class)
                .iter()
                .map(|field| field.name)
                .find(|field| {
                    crate::presence_storage::is_presence_field(self.mir, *name, *field)
                        && self.symbol_source_name(*field) == Ok(key)
                });
        }
        let fields = self
            .mir
            .interfaces
            .iter()
            .find(|interface| interface.name == *name)
            .map(|interface| crate::classes::effective_interface_fields(self.mir, interface))?;
        fields
            .iter()
            .find(|field| self.symbol_source_name(field.name) == Ok(key))
            .filter(|field| crate::presence_storage::omits_empty(self.mir, *name, field))
            .map(|field| field.name)
    }

    /// Whether a string-keyed dict's values are the erased dynamic type.
    ///
    /// The byte-buffer record helpers are defined over
    /// `SmeltRecord<JsString, SmeltUnknown>` only — that is the sole shape a
    /// marker-bearing host record can arrive as through the structural ABI — so the
    /// projections consult this before delegating to them, and keep their ordinary
    /// key/value filters for every concretely-typed record.
    pub(super) fn dict_holds_erased_values(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(Type::Dict(_, value_ty) | Type::JsMap(_, value_ty))
                if self.mir.types.get(*value_ty) == Some(&Type::Unknown)
        )
    }

    /// Return the string value when an operand is a constant string literal.
    ///
    /// Used to recognize a static discriminant key in `"field" in value` so the
    /// concrete-union field check can be emitted from a literal property name.
    pub(super) fn operand_string_literal(&self, operand: &Operand) -> Option<String> {
        let Operand::Const(Constant::String(value)) = operand else {
            return None;
        };
        Some(value.clone())
    }

    /// Return whether a dictionary containment check must inspect an erased
    /// JavaScript object value at runtime.
    ///
    /// Class-shaped types without a local declaration (ambient interfaces such
    /// as `IArguments`) are represented as `SmeltUnknown` at runtime — see
    /// [`Self::is_erased_class_type`] — so their containment checks go through
    /// the same live-object inspection as `unknown` values.
    fn dict_contains_key_uses_erased_object(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::Unknown | Type::Union(_)) => true,
            Some(Type::TypeParam { name }) => !self.current_function_has_type_param(*name),
            Some(Type::Class { .. }) => {
                self.is_erased_class_type(ty) || self.is_object_handle_type(ty)
            }
            _ => false,
        }
    }

    /// Converts a dictionary get operation to Rust text.
    pub(super) fn dict_get_expr(
        &self,
        dict: &Operand,
        key: &Operand,
        default: Option<&Operand>,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let dict_ty = self.operand_ty(dict)?;
        let Some(Type::Dict(key_ty, value_ty) | Type::JsMap(key_ty, value_ty)) =
            self.mir.types.get(dict_ty)
        else {
            return Err(EmitError::new("dict get receiver must be a dict"));
        };
        if !self.may_be_key(key, dict_ty, *key_ty)? {
            return Err(EmitError::new("dict key does not fit the receiver"));
        }
        if self.is_untyped_key_of(key, *key_ty)? {
            return self.dict_get_untyped_expr(dict, key, default, dest_ty);
        }
        // Every `get` below hands the key to a `&K` parameter and keeps nothing,
        // so borrow the place where no coercion is needed.
        let key_text = self.dict_key_reference_expr(key, *key_ty)?;
        if let Some(default_operand) = default {
            if dest_ty != *value_ty {
                return Err(EmitError::new(
                    "dict get destination with default must match the dict value type",
                ));
            }
            let get_text = if self.map_op_uses_smelt_record(self.operand_ty(dict)?, *key_ty)
                || self.map_op_uses_js_key_map(self.operand_ty(dict)?, *key_ty)
            {
                RustExpr::postfix_on(
                    &self.operand_borrow_expr(dict)?,
                    format!(
                        "{}.get({})",
                        self.operand_borrow_expr(dict)?.tight(),
                        key_text.delimited()
                    ),
                )
            } else {
                RustExpr::postfix_on(
                    &self.operand_borrow_expr(dict)?,
                    format!(
                        "{}.get({}).cloned()",
                        self.operand_borrow_expr(dict)?.tight(),
                        key_text.delimited()
                    ),
                )
            };
            return Ok(get_text.postfix(format!(
                ".unwrap_or({})",
                self.value_at_type(default_operand, *value_ty)?.delimited()
            )));
        }
        if dest_ty == *value_ty
            && self.mir.types.get(*key_ty).is_some_and(Type::is_text)
            && self.renders_erased(*value_ty)?
        {
            // An absent key reads as `undefined`, matching JavaScript's
            // dynamic property semantics; `null` is a value only a store puts
            // there, and the two differ under `===`.
            return Ok(RustExpr::postfix_on(
                &self.operand_borrow_expr(dict)?,
                self.carrier_format(
                    self.carrier()?,
                    format_args!(
                        "{}.get({}).unwrap_or(SmeltUnknown::Undefined)",
                        self.operand_borrow_expr(dict)?.tight(),
                        key_text.delimited()
                    ),
                ),
            ));
        }
        match (self.mir.types.get(*value_ty), self.mir.types.get(dest_ty)) {
            (Some(Type::Optional(value_inner, _)), Some(Type::Optional(dest_inner, _)))
                if value_inner == dest_inner =>
            {
                let get_text = if self.map_op_uses_smelt_record(self.operand_ty(dict)?, *key_ty)
                    || self.map_op_uses_js_key_map(self.operand_ty(dict)?, *key_ty)
                {
                    RustExpr::postfix_on(
                        &self.operand_borrow_expr(dict)?,
                        format!(
                            "{}.get({})",
                            self.operand_borrow_expr(dict)?.tight(),
                            key_text.delimited()
                        ),
                    )
                } else {
                    RustExpr::postfix_on(
                        &self.operand_borrow_expr(dict)?,
                        format!(
                            "{}.get({}).cloned()",
                            self.operand_borrow_expr(dict)?.tight(),
                            key_text.delimited()
                        ),
                    )
                };
                Ok(get_text.postfix(".flatten()"))
            }
            (_, Some(Type::Optional(dest_inner, _))) if dest_inner == value_ty => {
                if self.map_op_uses_smelt_record(self.operand_ty(dict)?, *key_ty)
                    || self.map_op_uses_js_key_map(self.operand_ty(dict)?, *key_ty)
                {
                    Ok({
                        let receiver = self.operand_borrow_expr(dict)?;
                        receiver
                            .postfix(format!(".get({key_text})", key_text = key_text.delimited()))
                    })
                } else {
                    Ok({
                        let receiver = self.operand_expr(dict)?;
                        receiver.postfix(format!(
                            ".get({key_text}).cloned()",
                            key_text = key_text.delimited()
                        ))
                    })
                }
            }
            // A missing key answers Python's one `None`, which a value of no
            // static type already holds.
            (Some(Type::PyValue), Some(Type::PyValue)) => {
                let receiver = self.operand_borrow_expr(dict)?;
                let found = if self.map_op_uses_smelt_record(self.operand_ty(dict)?, *key_ty)
                    || self.map_op_uses_js_key_map(self.operand_ty(dict)?, *key_ty)
                {
                    ""
                } else {
                    ".cloned()"
                };
                Ok(receiver.postfix(format!(
                    ".get({key_text}){found}.unwrap_or_default()",
                    key_text = key_text.delimited()
                )))
            }
            _ => Err(EmitError::new(
                "dict get destination without default must be optional value",
            )),
        }
    }

    /// Whether the program has containers of the type `container` that hold their entries
    /// at another type.
    fn may_hold_elsewhere(&self, container: TypeId) -> bool {
        match self.mir.types.get(container) {
            Some(Type::JsMap(..)) => {
                crate::runtime_prelude::has_live_containers(self.context.demand())
            }
            Some(Type::Dict(key_ty, _)) => {
                self.dict_uses_smelt_record(*key_ty)
                    && crate::runtime_prelude::flag(self.context, "live_views") == Some(true)
            }
            _ => false,
        }
    }

    /// Whether `container`, which may be absent, holds its entries at another type than
    /// its own ([`smelt_mir::Rvalue::EntriesKept`]).
    pub(super) fn entries_kept(&self, container: &Operand) -> Result<RustExpr, EmitError> {
        let (held_ty, undefined, null) =
            peel_optional(&self.mir.types, self.operand_ty(container)?);
        if !self.may_hold_elsewhere(held_ty) {
            return Ok(RustExpr::atom("false"));
        }
        self.context.note_emitted_need(Need::HeldEntries);
        let receiver = self.operand_borrow_expr(container)?;
        Ok(RustExpr::chain(if undefined || null {
            format!(
                "{}.as_ref().is_some_and(|smelt_own| smelt_own.holds_elsewhere())",
                receiver.tight()
            )
        } else {
            format!("{}.holds_elsewhere()", receiver.tight())
        }))
    }

    /// The entry of `container`, which may be absent, at `key` where the destination
    /// `dest_ty` takes more than a lookup answers (`smelt_mir::read_kept_values`): what
    /// the container holds, as it is where its entries are held at another type. `read`
    /// is the lookup, for a destination of the type given. `None` for any other read.
    pub(super) fn held_entry_expr(
        &self,
        container: &Operand,
        key: &Operand,
        dest_ty: TypeId,
        read: impl FnOnce(TypeId) -> Result<RustExpr, EmitError>,
    ) -> Result<Option<RustExpr>, EmitError> {
        let types = &self.mir.types;
        let (held_ty, undefined, null) = peel_optional(types, self.operand_ty(container)?);
        let (Some(Type::Dict(key_ty, value_ty) | Type::JsMap(key_ty, value_ty)), false) =
            (types.get(held_ty), crate::stdlib::is_python(self.mir))
        else {
            return Ok(None);
        };
        let lookup_ty = if peel_optional(types, *value_ty).1 {
            Some(*value_ty)
        } else {
            types.lookup(&Type::Optional(*value_ty, Absence::Undefined))
        };
        let is_typed = lookup_ty == Some(dest_ty) || dest_ty == *value_ty;
        // A `Map`, and a dictionary written through an untyped name, throw themselves for
        // a value of another type.
        let asks_object = matches!(types.get(held_ty), Some(Type::Dict(..)))
            && self.context.demand().has(Need::SeenObjects)
            && !self.may_mix_entries(held_ty)
            && self.held_value_fits(*value_ty).is_some();
        let scope = self.render_scope();
        let looked_up = match lookup_ty {
            _ if is_typed && asks_object => read(dest_ty)?,
            Some(found_ty) if !is_typed => {
                self.rendered_at_type(&read(found_ty)?, found_ty, dest_ty, &scope)?
            }
            _ => return Ok(None),
        };
        if !self.may_hold_elsewhere(held_ty) || self.is_untyped_key_of(key, *key_ty)? {
            return Ok(Some(looked_up));
        }
        self.context.note_emitted_need(Need::HeldEntries);
        let held = self.held_entry_at(dest_ty, held_ty, &scope)?;
        let receiver = self.operand_borrow_expr(container)?;
        // The lookup takes the key after this one looked at it.
        let looked_at = key.place().cloned().map(Operand::Copy);
        let key_text = self.dict_key_reference_expr(looked_at.as_ref().unwrap_or(key), *key_ty)?;
        let found = if undefined || null {
            format!(
                "{}.as_ref().and_then(|smelt_own| smelt_own.held_elsewhere({}))",
                receiver.tight(),
                key_text.delimited()
            )
        } else {
            format!(
                "{}.held_elsewhere({})",
                receiver.tight(),
                key_text.delimited()
            )
        };
        Ok(Some(RustExpr::atom(format!(
            "match {found} {{ Some(smelt_held) => {held}, None => {plain} }}",
            plain = looked_up.delimited()
        ))))
    }

    /// The untyped `smelt_held`, an entry of a container of the type `container`, at the
    /// type `dest_ty`: a value that type does not have throws.
    fn held_entry_at(
        &self,
        dest_ty: TypeId,
        container: TypeId,
        scope: &RenderScope,
    ) -> Result<String, EmitError> {
        if self.renders_erased(dest_ty)? {
            return Ok("smelt_held".to_owned());
        }
        let taken = self.extract_rendered(&RustExpr::path("smelt_value"), dest_ty, scope)?;
        let is_map = matches!(self.mir.types.get(container), Some(Type::JsMap(..)));
        if !is_map && !self.may_mix_entries(container) {
            let held = RustExpr::path("smelt_held");
            let taken = self.extract_rendered(&held, dest_ty, scope)?;
            let Some((fits, name)) = self.held_value_fits(dest_ty) else {
                return Ok(taken.delimited().to_owned());
            };
            self.context.note_emitted_need(Need::UnionArmExcluded);
            self.context.note_emitted_need(Need::Typeof);
            return Ok(format!(
                "if {fits} {{ {} }} else {{ smelt_throw_union_arm({name:?}, smelt_typeof(&smelt_held)) }}",
                taken.delimited()
            ));
        }
        let typed = RustExpr::atom(if is_map {
            "smelt_typed"
        } else {
            "smelt_typed.clone()"
        });
        let erased = self.erase_rendered(&typed, dest_ty)?;
        let (from_held, to_held) = (taken.delimited(), erased.delimited());
        let own = self.rendered_type(dest_ty)?;
        Ok(if is_map {
            format!(
                "SmeltSeenCrossing::<{own}>::new(|smelt_typed| {to_held}, |smelt_value| {from_held}).read(&smelt_held)"
            )
        } else {
            format!(
                "smelt_entry_as::<{own}>(&smelt_held, |smelt_value| {from_held}, |smelt_typed| {to_held})"
            )
        })
    }

    /// The test of `smelt_held`, an entry, for being a value that code reading it at the
    /// scalar type `ty` can take, and what JavaScript calls that type. The text of a number
    /// or a boolean will do for a string, which prints the same, and `null` for `false`.
    /// An absent entry is never refused. `None` for any other type, whose conversion says
    /// itself what it takes.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only a scalar has a tag to ask for"
    )]
    fn held_value_fits(&self, ty: TypeId) -> Option<(String, &'static str)> {
        let types = &self.mir.types;
        let (held_ty, _, null) = peel_optional(types, ty);
        let (tags, name) = match types.get(held_ty)? {
            Type::Float | Type::Int | Type::FixedInt(_) => ("SmeltUnknown::Number(_)", "number"),
            Type::String => (
                "SmeltUnknown::String(_) | SmeltUnknown::Number(_) | SmeltUnknown::Bool(_)",
                "string",
            ),
            Type::Bool => ("SmeltUnknown::Bool(_) | SmeltUnknown::Null", "boolean"),
            _ => return None,
        };
        let absent = if null && name != "boolean" {
            "SmeltUnknown::Undefined | SmeltUnknown::Null"
        } else {
            "SmeltUnknown::Undefined"
        };
        Some((format!("matches!(smelt_held, {tags} | {absent})"), name))
    }

    /// Converts a dictionary setdefault operation to Rust text.
    ///
    /// This mapping supports the explicit-default form only, so generated Rust
    /// can preserve the dictionary value type without inventing a `None`
    /// default for non-optional values.
    pub(super) fn dict_setdefault_expr(
        &self,
        dict: &Operand,
        key: &Operand,
        default: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let dict_ty = self.operand_ty(dict)?;
        let Some(Type::Dict(key_ty, value_ty) | Type::JsMap(key_ty, value_ty)) =
            self.mir.types.get(dict_ty)
        else {
            return Err(EmitError::new("dict setdefault receiver must be a dict"));
        };
        if dest_ty != *value_ty {
            return Err(EmitError::new(
                "dict setdefault destination must match the dict value type",
            ));
        }
        let place = Self::changed_dict_place(dict)?;
        let dict_text = self.assignment_place_expr(place)?;
        let key_at_type = self.value_at_type(key, *key_ty)?;
        // The lookup and the insertion both read the key: one that is converted
        // to the type of the keys is converted once.
        let given_key = if self.operand_ty(key)? == *key_ty {
            Self::argument_before_guard(place, key, key_at_type, "smelt_key")
        } else {
            EarlyArgument::bound("smelt_key", &key_at_type)
        };
        let given_default = Self::argument_before_guard(
            place,
            default,
            self.value_at_type(default, *value_ty)?,
            "smelt_given",
        );
        let bindings = format!("{}{}", given_key.binding, given_default.binding);
        let (key_text, default_text) = (given_key.text, given_default.text);
        if self.map_op_uses_smelt_record(self.operand_ty(dict)?, *key_ty)
            || self.map_op_uses_js_key_map(self.operand_ty(dict)?, *key_ty)
        {
            Ok(RustExpr::atom(format!(
                "{{ {bindings}if let Some(smelt_value) = {dict_text}.get(&{key_text}) {{ smelt_value }} else {{ let smelt_default = {default_text}; {dict_text}.insert({key_text}, smelt_default.clone()); smelt_default }} }}",
                dict_text = dict_text.tight(),
                key_text = key_text.delimited(),
                default_text = default_text.delimited()
            )))
        } else {
            Ok(RustExpr::atom(format!(
                "{{ {bindings}{dict_text}.entry({key_text}).or_insert({default_text}).clone() }}",
                dict_text = dict_text.tight(),
                key_text = key_text.delimited(),
                default_text = default_text.delimited()
            )))
        }
    }

    /// Converts a dictionary insertion operation to Rust text.
    pub(super) fn dict_set_expr(
        &self,
        dict: &Operand,
        key: &Operand,
        value: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let (insert, receiver) = self.dict_insert(dict, key, value, dest_ty)?;
        Ok(RustExpr::atom(format!(
            "{{ {}; {} }}",
            insert.delimited(),
            receiver.cloned_value().tight()
        )))
    }

    /// The mutation and its receiver. A statement needs just the mutation,
    /// while an expression like `m.set(k, v).set(j, w)` also returns the map.
    ///
    /// The key and the value are converted to the types of the entry, as the
    /// store `d[k] = v` converts them: a store is never left out.
    pub(super) fn dict_insert(
        &self,
        dict: &Operand,
        key: &Operand,
        value: &Operand,
        dest_ty: TypeId,
    ) -> Result<(RustExpr, RustExpr), EmitError> {
        let dict_ty = self.operand_ty(dict)?;
        let Some(Type::Dict(key_ty, value_ty) | Type::JsMap(key_ty, value_ty)) =
            self.mir.types.get(dict_ty)
        else {
            return Err(EmitError::new("dict merge receiver must be a dict"));
        };
        if dest_ty != dict_ty {
            return Err(EmitError::new(
                "dict set destination must match the receiver dict type",
            ));
        }
        // The receiver may be a plain local or a place rooted in one (a class
        // field holding a `Map`, e.g. `this.__data.set(k, v)`). Render the
        // assignable lvalue for the place so the insertion mutates the stored
        // dict in place rather than a temporary copy.
        let (Operand::Copy(dict_place) | Operand::Move(dict_place)) = dict else {
            return Err(EmitError::new("dict set receiver must be a place operand"));
        };
        let dict_text = self.assignment_place_expr(dict_place)?;
        // A record is keyed by the text of any value, `"null"` included. A `Map`
        // holds the key itself.
        let is_map = matches!(self.mir.types.get(dict_ty), Some(Type::JsMap(..)));
        let key_text = if is_map && self.renders_erased(self.operand_ty(key)?)? {
            self.value_at_type(key, *key_ty)?
        } else {
            self.dict_key_operand_expr(key, *key_ty)?
        };
        let early_key = Self::argument_before_guard(dict_place, key, key_text, "smelt_key");
        let early_value = Self::argument_before_guard(
            dict_place,
            value,
            self.value_at_type(value, *value_ty)?,
            "smelt_entry",
        );
        let insert = in_block(
            &format!("{}{}", early_key.binding, early_value.binding),
            dict_text.postfix(format!(
                ".insert({}, {})",
                early_key.text.delimited(),
                early_value.text.delimited()
            )),
        );
        Ok((insert, dict_text))
    }

    /// Whether a key of the type of `key` may be in the dictionary of type
    /// `dict_ty`, whose keys have type `key_ty`. A lookup or a removal of any
    /// other finds nothing: no value has both types.
    fn may_be_key(
        &self,
        key: &Operand,
        dict_ty: TypeId,
        key_ty: TypeId,
    ) -> Result<bool, EmitError> {
        // A property is found by the text of whatever names it.
        let names_property = matches!(self.mir.types.get(dict_ty), Some(Type::Dict(..)))
            && self.mir.types.get(key_ty) == Some(&Type::String);
        let mut kinds = (Vec::new(), Vec::new());
        self.push_scalar_kinds(self.operand_ty(key)?, &mut kinds.0);
        self.push_scalar_kinds(key_ty, &mut kinds.1);
        Ok(names_property
            || kinds.0.iter().any(|kind| {
                kinds
                    .1
                    .iter()
                    .any(|own| kind.is_none() || own.is_none() || kind == own)
            }))
    }

    /// The kinds of scalar a value of type `ty` may be, `None` for one that is
    /// no scalar or that only running tells.
    fn push_scalar_kinds(&self, ty: TypeId, kinds: &mut Vec<Option<ScalarKind>>) {
        match self.mir.types.get(ty) {
            Some(Type::Union(members)) => {
                for member in members {
                    self.push_scalar_kinds(*member, kinds);
                }
            }
            Some(Type::Optional(inner, absence)) => {
                self.push_scalar_kinds(*inner, kinds);
                kinds.push(Some(ScalarKind::Absent(*absence)));
            }
            Some(Type::None(absence)) => kinds.push(Some(ScalarKind::Absent(*absence))),
            Some(Type::String | Type::PyStr) => kinds.push(Some(ScalarKind::Text)),
            Some(Type::Bool) if self.function.language != Language::Python => {
                kinds.push(Some(ScalarKind::Bool));
            }
            Some(Type::Int | Type::Float | Type::Bool) => kinds.push(Some(ScalarKind::Number)),
            _ => kinds.push(None),
        }
    }

    /// Render a dictionary key, unwrapping optional keys after frontend narrowing.
    fn dict_key_operand_expr(&self, key: &Operand, key_ty: TypeId) -> Result<RustExpr, EmitError> {
        let operand_ty = self.operand_ty(key)?;
        if matches!(self.mir.types.get(operand_ty), Some(Type::Optional(inner, _)) if *inner == key_ty)
        {
            let key_text = self.operand_expr(key)?;
            let default = self.default_value(key_ty)?;
            return Ok(key_text.cloned_value().postfix(format!(
                ".unwrap_or({default})",
                default = default.delimited()
            )));
        }
        if operand_ty == key_ty {
            return self.value_at_type(key, key_ty);
        }
        if self.mir.types.get(key_ty).is_some_and(Type::is_text) {
            let key_text = self.operand_expr(key)?;
            return self.property_key_to_string_expr(&key_text, operand_ty);
        }
        self.value_at_type(key, key_ty)
    }

    /// Render a dictionary key for an argument position spelled `&K`.
    ///
    /// `remove`/`get`/`contains_key` only read the key, so where no coercion is
    /// needed the caller hands over the place rather than a copy of it. Every
    /// other key shape — an optional unwrapped after narrowing, a property key
    /// coerced to `String` — genuinely builds a value, and a borrow of that
    /// temporary lives to the end of the statement.
    pub(super) fn dict_key_reference_expr(
        &self,
        key: &Operand,
        key_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if self.operand_ty(key)? == key_ty {
            return self.shared_reference_argument_expr(key, key_ty);
        }
        Ok(RustExpr::loose(format!(
            "&({})",
            self.dict_key_operand_expr(key, key_ty)?.delimited()
        )))
    }

    /// `delete record.key` on a reference record whose type declares `key` as
    /// an optional property: the property becomes absent, which is what an
    /// optional field holding `None` is (its reads are `undefined`, and key
    /// enumeration, `in` and `JSON.stringify` skip it). TypeScript only
    /// allows `delete` of an optional property. `None` for any other receiver
    /// or key.
    fn record_optional_field_delete_expr(
        &self,
        record: &Operand,
        key: &Operand,
        record_ty: TypeId,
        dest_ty: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let (Some(Type::Class { name, .. }), Some(key_text)) = (
            self.mir.types.get(record_ty),
            self.operand_string_literal(key),
        ) else {
            return Ok(None);
        };
        if !self.context.is_reference_class(*name)
            || !matches!(self.mir.types.get(dest_ty), Some(Type::Bool))
        {
            return Ok(None);
        }
        let Some(field) = self.deletable_field(*name, &key_text)? else {
            return Ok(None);
        };
        let record_text = self.operand_expr(record)?.read_in_place().into_string();
        let local = match record {
            Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => Some(*local),
            Operand::Copy(_) | Operand::Move(_) | Operand::Const(_) => None,
        };
        let removed = self.record_property_removal(&record_text, local, record_ty, field)?;
        Ok(Some(RustExpr::atom(format!("{{ {removed}; true }}"))))
    }

    /// The statement that removes the optional property `field` from the record
    /// handle `record_text`, of type `record_ty`, read from `local` when it is
    /// one.
    ///
    /// The handle may be a structural view or a widened class's view: the write
    /// goes through the same place a field assignment uses.
    pub(super) fn record_property_removal(
        &self,
        record_text: &str,
        local: Option<LocalId>,
        record_ty: TypeId,
        field: Symbol,
    ) -> Result<String, EmitError> {
        let Some(Type::Class { name, .. }) = self.mir.types.get(record_ty) else {
            return Err(EmitError::new("a property is removed from a record"));
        };
        // A view of a record whose field cannot be empty deletes it from the
        // object (`crate::stray_storage`).
        if self.context.strays().leaves(*name, field) {
            let accessors = self.view_accessors(*name, field)?;
            return Ok(format!(
                "let smelt_deleted = &{record_text}; smelt_deleted.0.{}(smelt_deleted.0.clone().smelt_any(), None)",
                crate::stray_storage::store_method(&accessors.get_mut)
            ));
        }
        // `delete` leaves a field stored with its presence absent.
        if crate::presence_storage::is_presence_field(self.mir, *name, field) {
            let storage = match local {
                Some(held)
                    if !self.is_view_target_type(record_ty)
                        && !self.context.strays().stores(*name, field) =>
                {
                    self.reference_field_write_text(record_text, held, record_ty, field)
                }
                Some(_) | None => self
                    .presence_storage_place(
                        &RustExpr::path(record_text),
                        local,
                        record_ty,
                        field,
                        true,
                    )?
                    .into_string(),
            };
            return Ok(format!("{storage} = {}", crate::presence_storage::ABSENT));
        }
        Ok(self
            .reference_field_write_target(record_text, local, record_ty, field)?
            .assign(&RustExpr::path("None")))
    }

    /// The property `key` of the record `name` when `delete` can remove it: only
    /// an optional property (`x?: T`, whose outer layer is the `undefined`
    /// absence) can be deleted; its `None` is "absent".
    pub(super) fn deletable_field(
        &self,
        name: Symbol,
        key: &str,
    ) -> Result<Option<Symbol>, EmitError> {
        for field in self.class_or_interface_fields(name) {
            if self.symbol_source_name(field.name)? == key
                && matches!(
                    self.mir.types.get(field.ty),
                    Some(Type::Optional(_, Absence::Undefined))
                )
            {
                return Ok(Some(field.name));
            }
        }
        Ok(None)
    }

    /// Converts a dictionary key removal operation to Rust text.
    pub(super) fn dict_remove_key_expr(
        &self,
        dict: &Operand,
        key: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let dict_ty = self.operand_ty(dict)?;
        let Some(Type::Dict(key_ty, _) | Type::JsMap(key_ty, _)) = self.mir.types.get(dict_ty)
        else {
            if matches!(
                self.mir.types.get(dict_ty),
                Some(Type::Unknown | Type::TypeParam { .. } | Type::Never | Type::Union(_))
            ) || self.is_erased_class_type(dict_ty)
            {
                if !matches!(self.mir.types.get(dest_ty), Some(Type::Bool)) {
                    return Err(EmitError::new("dict remove destination must be bool"));
                }
                if let Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) =
                    dict
                    && let Some(name) = self.operand_string_literal(key)
                    && let Some(deleted) = self.concrete_union_delete_expr(*local, &name)?
                {
                    return Ok(deleted);
                }
                let rendered_key = self.operand_expr(key)?;
                let key_text =
                    self.property_key_to_string_expr(&rendered_key, self.operand_ty(key)?)?;
                // The receiver is a handle on the object the property leaves,
                // whether a variable, a captured one or another object holds it.
                let receiver = self.erase(dict)?.looked_at();
                // The instance an erased view stands for loses the key too
                // (`emitter::view_write_through`).
                let through_named = if self.context.erased_view_write_through() {
                    "smelt_object_delete_through(smelt_map, &smelt_delete_key); "
                } else {
                    ""
                };
                // A `String` object keeps its characters and its `length`.
                let kept_characters = if self.context.demand().has(Need::BoxedPrimitives) {
                    "SmeltUnknown::Object(smelt_map) if smelt_boxed_string_own_property(smelt_map, &smelt_delete_key.to_string_lossy()) => false, "
                } else {
                    ""
                };
                // A proxy can be behind any erased receiver: its
                // `deleteProperty` trap decides.
                if self.context.demand().has(Need::Construct) {
                    return Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                        "{{ let smelt_delete_from = {receiver}; let smelt_delete_key = {key_text}; match smelt_proxy_delete(smelt_delete_from, &smelt_delete_key) {{ Some(smelt_answer) => smelt_answer, None => match smelt_delete_from {{ {kept_characters}SmeltUnknown::Object(smelt_map) => {{ {through_named}smelt_map.remove(&smelt_delete_key); true }}, SmeltUnknown::Undefined | SmeltUnknown::Null => smelt_throw_absent_object(), smelt_other => smelt_delete_item(smelt_other, &smelt_delete_key) }} }} }}",
                        receiver = receiver.delimited(),
                        key_text = key_text.tight()
                    ))));
                }
                return Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "{{ let smelt_delete_from = {receiver}; let smelt_delete_key = {key_text}; match smelt_delete_from {{ {kept_characters}SmeltUnknown::Object(smelt_map) => {{ {through_named}smelt_map.remove(&smelt_delete_key); true }}, SmeltUnknown::Undefined | SmeltUnknown::Null => smelt_throw_absent_object(), smelt_other => smelt_delete_item(smelt_other, &smelt_delete_key) }} }}",
                    receiver = receiver.delimited(),
                        key_text = key_text.tight()
                ))));
            }
            // `delete tuple[i]` keeps the element: only a tuple held as a list
            // (`Rvalue::ListVacate`) has a value for an emptied slot.
            if matches!(self.mir.types.get(dict_ty), Some(Type::Tuple(_))) {
                if !matches!(self.mir.types.get(dest_ty), Some(Type::Bool)) {
                    return Err(EmitError::new("dict remove destination must be bool"));
                }
                return Ok(RustExpr::path("true"));
            }
            if let Some(removed) =
                self.record_optional_field_delete_expr(dict, key, dict_ty, dest_ty)?
            {
                return Ok(removed);
            }
            return Err(EmitError::new(format!(
                "dict remove receiver must be a dict, got {}",
                Self::type_text_for(self.mir, dict_ty)
                    .unwrap_or_else(|_error| format!("{dict_ty:?}"))
            )));
        };
        // Coerce a dynamically-typed (`Unknown`/optional/union) key to the dict's
        // key type instead of dropping the removal — mirrors `dict_set_expr`.
        // `delete out[key]` lowers here with `key` erased even though `out` is
        // keyed by `String` (omit) or a union (intersection's `Map.delete`).
        if !self.may_be_key(key, dict_ty, *key_ty)? {
            return Ok(RustExpr::path("false"));
        }
        if !matches!(self.mir.types.get(dest_ty), Some(Type::Bool)) {
            return Err(EmitError::new("dict remove destination must be bool"));
        }
        // Accept a place-rooted receiver (a class field holding a `Map`, e.g.
        // `this.__data.delete(k)`) as well as a plain local, rendering the
        // assignable lvalue so the removal mutates the stored dict in place.
        let (Operand::Copy(dict_place) | Operand::Move(dict_place)) = dict else {
            return Err(EmitError::new(
                "dict remove receiver must be a place operand",
            ));
        };
        Ok({
            let receiver = self.assignment_place_expr(dict_place)?;
            let (binding, key_text) = if Self::is_read_early(dict_place, key) {
                let owned = self.dict_key_operand_expr(key, *key_ty)?;
                EarlyArgument::bound("smelt_key", &owned).by_reference()
            } else {
                (String::new(), self.dict_key_reference_expr(key, *key_ty)?)
            };
            // `Map.delete` says whether the key was there; `delete` answers
            // `true` for a key the object never had too.
            let answer = if matches!(self.mir.types.get(dict_ty), Some(Type::JsMap(..))) {
                receiver.postfix(format!(".delete({})", key_text.delimited()))
            } else {
                let removed = receiver.postfix(format!(
                    ".{}({})",
                    self.dict_remove_method(dict_ty, *key_ty),
                    key_text.delimited()
                ));
                RustExpr::atom(format!("{{ {}; true }}", removed.tight()))
            };
            in_block(&binding, answer)
        })
    }

    /// The method that removes one key from a dict of type `dict_ty` while
    /// keeping the remaining entries in insertion order.
    ///
    /// `IndexMap::remove` is a `swap_remove`, which moves the last entry into
    /// the hole; `shift_remove` keeps the order, so a key deleted and inserted
    /// again iterates last, as in Python and JavaScript. `SmeltRecord` and
    /// `SmeltJsMap` already keep order under their own `remove`.
    pub(super) fn dict_remove_method(&self, dict_ty: TypeId, key_ty: TypeId) -> &'static str {
        if matches!(self.mir.types.get(dict_ty), Some(Type::Dict(_, _)))
            && smelt_mir::shared_storage::dict_renders_as_index_map(&self.mir.types, key_ty)
        {
            "shift_remove"
        } else {
            "remove"
        }
    }

    /// Whether a string-keyed record may hold the runtime's `__smelt` marker
    /// keys, which only the erased carrier ever writes: without the carrier a
    /// record's keys are exactly the program's own keys.
    fn records_may_hold_markers(&self, key_ty: TypeId) -> bool {
        // Markers are JavaScript object representation, spelled as text: a
        // Python `str`-keyed dict never holds them, and no other key can.
        self.mir
            .types
            .get(key_ty)
            .is_some_and(|key| key.is_text() && *key != Type::PyStr)
            && self.context.demand().has(Need::Unknown)
    }

    /// The entry that `method` answers for a key of `dict` equal to `key`, a
    /// Python value of no static type: an `Option`, with nothing when no value of
    /// the key type equals it.
    pub(super) fn entry_of_untyped_key(
        &self,
        dict: &Operand,
        key: &RustExpr,
        method: &str,
    ) -> Result<RustExpr, EmitError> {
        let dict_ty = self.operand_ty(dict)?;
        let Some(&Type::Dict(key_ty, _)) = self.mir.types.get(dict_ty) else {
            return Err(EmitError::new("a Python lookup needs a dict"));
        };
        // A map of the standard library lends what it reads.
        let is_lent = method == "get"
            && !self.map_op_uses_smelt_record(dict_ty, key_ty)
            && !self.map_op_uses_js_key_map(dict_ty, key_ty);
        let receiver = if method == "get" {
            self.operand_borrow_expr(dict)?
        } else {
            self.assignment_place_expr(Self::changed_dict_place(dict)?)?
        };
        Ok(RustExpr::chain(format!(
            "{key}.as_key::<{key_rust}>(\"a dict key\").and_then(|smelt_key| {receiver}.{method}(&smelt_key){copied})",
            key = key.tight(),
            key_rust = self.rendered_type(key_ty)?,
            receiver = receiver.tight(),
            copied = if is_lent { ".cloned()" } else { "" },
        )))
    }

    /// [`Self::dict_get_expr`] for a key of no static type.
    fn dict_get_untyped_expr(
        &self,
        dict: &Operand,
        key: &Operand,
        default: Option<&Operand>,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let found = self.entry_of_untyped_key(dict, &self.operand_borrow_expr(key)?, "get")?;
        let dict_ty = self.operand_ty(dict)?;
        let Some(&Type::Dict(_, value_ty)) = self.mir.types.get(dict_ty) else {
            return Err(EmitError::new("a Python lookup needs a dict"));
        };
        Ok(match default {
            Some(given) => found.postfix(format!(
                ".unwrap_or({})",
                self.value_at_type(given, value_ty)?.delimited()
            )),
            None if dest_ty != value_ty => found,
            // The value type holds the `None` of a missing key.
            None if self.mir.types.get(value_ty) == Some(&Type::PyValue) => {
                found.postfix(".unwrap_or_default()")
            }
            None => found.postfix(".flatten()"),
        })
    }

    /// Converts a dictionary pop operation to Rust text.
    pub(super) fn dict_pop_expr(
        &self,
        dict: &Operand,
        key: &Operand,
        default: Option<&Operand>,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let dict_ty = self.operand_ty(dict)?;
        let Some(Type::Dict(key_ty, value_ty) | Type::JsMap(key_ty, value_ty)) =
            self.mir.types.get(dict_ty)
        else {
            return Err(EmitError::new("dict pop receiver must be a dict"));
        };
        let is_untyped = self.is_untyped_key_of(key, *key_ty)?;
        if self.operand_ty(key)? != *key_ty && !is_untyped {
            return Err(EmitError::new("dict pop key must match the dict key type"));
        }
        if dest_ty != *value_ty {
            return Err(EmitError::new(
                "dict pop destination must match the dict value type",
            ));
        }
        if is_untyped && let Some(given) = default {
            let remove = self.dict_remove_method(dict_ty, *key_ty);
            let removed =
                self.entry_of_untyped_key(dict, &self.operand_borrow_expr(key)?, remove)?;
            return Ok(removed.postfix(format!(
                ".unwrap_or({})",
                self.value_at_type(given, *value_ty)?.delimited()
            )));
        }
        let place = Self::changed_dict_place(dict)?;
        let dict_text = self.assignment_place_expr(place)?;
        let given_key =
            Self::argument_before_guard(place, key, self.operand_expr(key)?, "smelt_key");
        let key_text = given_key.text;
        let remove = self.dict_remove_method(dict_ty, *key_ty);
        let Some(default_operand) = default else {
            let removed = dict_text.postfix(format!(
                ".{remove}(&{key_text}).expect(\"dict pop missing key\")",
                key_text = key_text.tight()
            ));
            return Ok(in_block(&given_key.binding, removed));
        };
        let given_default = Self::argument_before_guard(
            place,
            default_operand,
            self.value_at_type(default_operand, *value_ty)?,
            "smelt_default",
        );
        let popped = dict_text.postfix(format!(
            ".{remove}(&{key_text}).unwrap_or({default_text})",
            key_text = key_text.tight(),
            default_text = given_default.text.delimited()
        ));
        Ok(in_block(
            &format!("{}{}", given_key.binding, given_default.binding),
            popped,
        ))
    }

    /// The place of the dict an operation changes: a local, a field of an
    /// object, or an entry of another container.
    pub(super) fn changed_dict_place(dict: &Operand) -> Result<&Place, EmitError> {
        dict.place()
            .ok_or_else(|| EmitError::new("a dict that changes must be a place operand"))
    }

    /// The entries of `dict`, a dictionary of type `dict_ty`, each a value of
    /// its own.
    ///
    /// Only an `IndexMap` lends its entries: the dictionaries of the runtime
    /// answer copies.
    fn owned_entries(&self, dict: &RustExpr, dict_ty: TypeId) -> RustExpr {
        let lends = matches!(
            self.mir.types.get(dict_ty),
            Some(Type::Dict(key, _)) if self.dict_storage(*key) == DictStorage::IndexMap
        );
        dict.postfix(if lends {
            ".iter().map(|(smelt_key, smelt_value)| (smelt_key.clone(), smelt_value.clone()))"
        } else {
            ".iter()"
        })
    }

    /// Converts a dictionary update operation to Rust text.
    pub(super) fn dict_update_expr(
        &self,
        dict: &Operand,
        other: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let dict_ty = self.operand_ty(dict)?;
        if !matches!(self.mir.types.get(dict_ty), Some(Type::Dict(_, _))) {
            return Err(EmitError::new("dict update receiver must be a dict"));
        }
        if self.operand_ty(other)? != dict_ty {
            return Err(EmitError::new(
                "dict update argument must match the receiver dict type",
            ));
        }
        if !matches!(self.mir.types.get(dest_ty), Some(Type::None(_))) {
            return Err(EmitError::new("dict update destination must be None"));
        }
        let place = Self::changed_dict_place(dict)?;
        let dict_text = match place {
            Place::Local(local) => self.local_mut_value(*local)?,
            Place::Field { .. } | Place::Index { .. } | Place::Global { .. } => {
                self.assignment_place_expr(place)?
            }
        };
        let given =
            Self::argument_before_guard(place, other, self.operand_expr(other)?, "smelt_added");
        Ok(RustExpr::atom(format!(
            "{{ {binding}{dict_text}.extend({entries}); () }}",
            binding = given.binding,
            dict_text = dict_text.tight(),
            entries = self.owned_entries(&given.text, dict_ty).tight()
        )))
    }

    /// Emit `Object.assign(target, ...sources)` onto an ERASED target.
    ///
    /// The target is a shared erased object, so each source (erased at this
    /// boundary) is copied onto the SAME object by the runtime helper and the
    /// call evaluates to that object, as JavaScript's does. The frontend only
    /// builds this shape for a target whose static type is `unknown` — the
    /// global object above all — where there is no typed record to merge into.
    fn unknown_assign_expr(
        &self,
        target: &RustExpr,
        sources: &[Operand],
    ) -> Result<RustExpr, EmitError> {
        let mut steps = Vec::with_capacity(sources.len());
        for source in sources {
            steps.push(format!(
                "{}(&mut smelt_target, &{});",
                crate::thrown::UNKNOWN_ASSIGN_FN,
                self.erase(source)?.tight()
            ));
        }
        Ok(RustExpr::atom(format!(
            "{{ let mut smelt_target = {}; {} smelt_target }}",
            target.delimited(),
            steps.join(" ")
        )))
    }

    /// Converts a dictionary assign operation to Rust text.
    pub(super) fn dict_assign_expr(
        &self,
        target: &Operand,
        sources: &[Operand],
        merge: &RecordMerge,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let target_ty = self.operand_ty(target)?;
        // An erased target (`unknown`, or a type parameter this scope spells
        // as the carrier) is the shared object itself: merge into it in place.
        // A type parameter spelled as a real Rust generic crosses into the
        // carrier through its `IntoSmeltUnknown` bound first.
        if matches!(self.mir.types.get(target_ty), Some(Type::Unknown)) {
            return self.unknown_assign_expr(&self.operand_expr(target)?, sources);
        }
        if matches!(self.mir.types.get(target_ty), Some(Type::TypeParam { .. })) {
            let target_text = if self.renders_erased(target_ty)? {
                self.operand_expr(target)?
            } else {
                self.erase(target)?
            };
            return self.unknown_assign_expr(&target_text, sources);
        }
        if !matches!(self.mir.types.get(target_ty), Some(Type::Dict(_, _))) {
            return Err(EmitError::new("dict assign target must be a dict"));
        }
        if !self.answers_target_or_nothing(dest_ty, target_ty) {
            return Err(EmitError::new(
                "dict assign destination must match the target dict type",
            ));
        }
        // JavaScript `Object.assign(target, ...sources)` mutates `target` in
        // place and returns it. When `target` is a mutable local, extend that
        // local directly so the caller's binding observes the merge (a plain
        // discarded `Object.assign(result, src)` must still update `result`),
        // then evaluate to the mutated dict. When `target` is not a place
        // (e.g. `Object.assign({}, a, b)`), fall back to merging into a fresh
        // clone since there is nothing to write back.
        //
        // A dictionary closures share lives in a cell. It is merged into through a
        // handle of its own, so that no guard of the cell is open while a source is
        // read or a key asked about: either may name the same variable.
        let shares_cell = match target.local() {
            Some(local) => {
                self.local_shared_cell(local)?.is_some()
                    && matches!(self.mir.types.get(target_ty), Some(Type::Dict(key, _))
                        if self.map_op_uses_smelt_record(target_ty, *key))
            }
            None => false,
        };
        let target_place = target.local().filter(|_| !shares_cell);
        let (accumulator, mut steps, final_value) = if let Some(local) = target_place {
            let target_text = self.local_mut_value(local)?;
            // The answer is the record itself, which a last use gives up.
            let answer = self.changed_in_place(target, &target_text, dest_ty)?;
            let final_value = answer.tight().into_owned();
            (target_text.into_string(), Vec::new(), final_value)
        } else {
            let target_text = self.operand_expr(target)?;
            (
                "smelt_assigned".to_owned(),
                vec![format!(
                    "let mut smelt_assigned = {target_text};",
                    target_text = target_text.cloned_value().tight()
                )],
                "smelt_assigned".to_owned(),
            )
        };
        // Accessors live in a string-keyed record of erased values.
        let holds_accessors = matches!(self.mir.types.get(target_ty), Some(Type::Dict(key_ty, _))
            if self.map_op_uses_smelt_record(target_ty, *key_ty))
            && self.dict_holds_erased_values(target_ty);
        for (position, source) in sources.iter().enumerate() {
            let source_ty = self.operand_ty(source)?;
            if source_ty == target_ty && self.may_mix_entries(target_ty) {
                let refusal = if *merge == RecordMerge::Assign {
                    self.refused_copy_text(&accumulator, target_ty)?
                } else {
                    None
                };
                let admit = refusal.map_or_else(
                    || "|_| ()".to_owned(),
                    |check| format!("|smelt_key| {{ {check} }}"),
                );
                let source_text = self.operand_expr(source)?;
                // A read of the source may run a getter, which may write the cell
                // the source is in.
                let from = if let Operand::Copy(place) | Operand::Move(place) = source
                    && self.place_is_in_cell(place)?
                {
                    steps.push(format!(
                        "let smelt_source = {handle};",
                        handle = source_text.cloned_value().tight()
                    ));
                    RustExpr::path("smelt_source")
                } else {
                    source_text
                };
                steps.push(format!(
                    "{accumulator}.smelt_assign({source}, {admit});",
                    source = from.looked_at().delimited()
                ));
                continue;
            }
            let own_properties =
                matches!(merge, RecordMerge::Literal { own } if own.contains(&position));
            // The pairs to copy, as an iterator.
            let pairs = if source_ty == target_ty {
                let source_text = self.operand_expr(source)?.read_in_place();
                // A property is read as any read of it: a getter runs, with
                // the source as its `this`.
                if holds_accessors && !own_properties {
                    RustExpr::chain(format!(
                        "smelt_copied_entries(&{}.shared_object())",
                        source_text.tight()
                    ))
                } else {
                    self.owned_entries(&source_text, source_ty)
                }
            } else if matches!(self.mir.types.get(source_ty), Some(Type::Dict(_, _)))
                && let Some(converted) =
                    self.dict_spread_value_conversion_expr(source, target_ty)?
            {
                // A record whose VALUE type differs from the target's (a
                // `{ weight: number }` spread into an erased merge) is still
                // copied, each value converted to the target value type.
                converted
            } else if let Some(items) = self.list_spread_expr(source, target_ty)? {
                items
            } else {
                // No record, or two records whose keys do not convert into each
                // other's (a number-keyed source into a string-keyed target):
                // the source still contributes its own keys, through its erased
                // object form.
                self.object_spread_unknown_source_expr(source, target_ty)?
            };
            let refused_copy = if *merge == RecordMerge::Assign {
                self.refused_copy_text(&accumulator, target_ty)?
            } else {
                None
            };
            steps.push(if let Some(refusal) = refused_copy {
                let put = if holds_accessors {
                    format!("smelt_record_put(&{accumulator}, smelt_key, smelt_value);")
                } else {
                    format!("{accumulator}.insert(smelt_key, smelt_value);")
                };
                format!(
                    "for (smelt_key, smelt_value) in {pairs}.into_iter().collect::<Vec<_>>() {{ {refusal} {put} }}",
                    pairs = pairs.delimited()
                )
            } else if holds_accessors && *merge == RecordMerge::Assign {
                // An assignment to a property the target has a setter for runs
                // the setter.
                format!(
                    "for (smelt_key, smelt_value) in {pairs} {{ smelt_record_put(&{accumulator}, smelt_key, smelt_value); }}",
                    pairs = pairs.delimited()
                )
            } else {
                format!("{accumulator}.extend({pairs});", pairs = pairs.delimited())
            });
        }
        steps.push(final_value);
        Ok(RustExpr::atom(format!("{{ {} }}", steps.join(" "))))
    }

    /// Converts a string-keyed record source into `(key, value)` pairs of the
    /// target record's value type, for an object spread whose source and
    /// target records differ only in value type.
    ///
    /// Returns `None` when either side is not a string-keyed `Dict`, leaving
    /// the caller's other arms to decide.
    fn dict_spread_value_conversion_expr(
        &self,
        source: &Operand,
        target_ty: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let source_ty = self.operand_ty(source)?;
        let (
            Some(Type::Dict(source_key, source_value)),
            Some(Type::Dict(target_key, target_value)),
        ) = (self.mir.types.get(source_ty), self.mir.types.get(target_ty))
        else {
            return Ok(None);
        };
        let is_object_key = |key: TypeId| {
            self.is_prop_key_record_key(key) || self.mir.types.get(key).is_some_and(Type::is_text)
        };
        if !is_object_key(*source_key) || !is_object_key(*target_key) {
            return Ok(None);
        }
        let scope = self.render_scope();
        let kept = self.kept_entry_at(*source_key, *source_value, *target_value, &scope)?;
        let key = Self::entry_key(kept.as_ref());
        let key_text = self.object_key_at_key(&key, *source_key, *target_key)?;
        let value = RustExpr::bound("smelt_value");
        let value_text = self.rendered_at_type(&value, *source_value, *target_value, &scope)?;
        let receiver = self.operand_expr(source)?.read_in_place();
        if let Some(stray) = kept {
            return Ok(Some(receiver.postfix(format!(
                ".smelt_carried().map(|(smelt_key, smelt_value)| ({key_text}, match smelt_value {{ Ok(smelt_value) => {value_text}, Err(smelt_stray) => {kept} }}))",
                key_text = key_text.delimited(),
                value_text = value_text.delimited(),
                kept = stray.delimited()
            ))));
        }
        Ok(Some(receiver.postfix(format!(
            ".iter().map(|(smelt_key, smelt_value)| ({key_text}, {value_text}))",
            key_text = key_text.delimited(),
            value_text = value_text.delimited()
        ))))
    }

    /// The own properties of a list, as `(index, item)` pairs of the record type
    /// `target_ty`, or `None` for another source or a record not keyed by text.
    fn list_spread_expr(
        &self,
        source: &Operand,
        target_ty: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let (Some(Type::List(item)), Some(Type::Dict(key, value))) = (
            self.mir.types.get(self.operand_ty(source)?),
            self.mir.types.get(target_ty),
        ) else {
            return Ok(None);
        };
        if !self.mir.types.get(*key).is_some_and(Type::is_text) {
            return Ok(None);
        }
        let value_text = self.rendered_at_type(
            &RustExpr::bound("smelt_value"),
            *item,
            *value,
            &self.render_scope(),
        )?;
        let items = list_read_expr(&self.operand_expr(source)?);
        Ok(Some(items.postfix(format!(
            ".iter().cloned().enumerate().map(|(smelt_index, smelt_value)| ({key_text}, {value_text}))",
            key_text = self.text_from_string("smelt_index.to_string()"),
            value_text = value_text.delimited()
        ))))
    }

    /// The key `smelt_key` of an entry a dictionary hands out, taken from the entry.
    /// Where the entry may hold another type's value, `kept` names the key again.
    pub(super) fn entry_key(kept: Option<&RustExpr>) -> RustExpr {
        let key = RustExpr::path("smelt_key");
        if kept.is_some() { key } else { key.given_up() }
    }

    /// The value `smelt_stray`, kept for the property `smelt_key` of a
    /// dictionary whose value type `source` does not have it
    /// (`crate::stray_storage`), at the value type `target` it is copied to: a
    /// type that does not have it either throws.
    ///
    /// `None` when no entry of such a dictionary is one: no property of the
    /// program can hold another type's value, or only a dictionary with text
    /// keys is a view of the object that holds it.
    pub(super) fn kept_entry_at(
        &self,
        key: TypeId,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !self.context.strays().mistypes()
            || self.mir.types.get(key) != Some(&Type::String)
            || source == target
            || matches!(self.mir.types.get(source), Some(Type::Unknown))
        {
            return Ok(None);
        }
        if matches!(self.mir.types.get(target), Some(Type::Unknown)) {
            return Ok(Some(RustExpr::path("smelt_stray")));
        }
        let taken = self.extract_rendered(&RustExpr::path("smelt_present"), target, scope)?;
        Ok(Some(RustExpr::atom(crate::stray_storage::carried_text(
            self.mir,
            target,
            &taken.into_string(),
        ))))
    }

    /// One object key (`key`, borrowed) converted from a record keyed by
    /// `source_key` to one keyed by `target_key`, both object keys: a string
    /// or a property key.
    ///
    /// A spread copies every own key, symbols included, so a property-key
    /// record spread into a string-keyed one stores a symbol key under its
    /// reserved spelling, the form a string-keyed record (an object literal)
    /// holds a computed symbol key in; a string key spread into a
    /// property-key record goes through `ToPropertyKey`, which reads that
    /// spelling back as the symbol.
    fn object_key_at_key(
        &self,
        key: &RustExpr,
        source_key: TypeId,
        target_key: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if source_key == target_key {
            return Ok(key.cloned_value());
        }
        if self.is_prop_key_record_key(target_key) {
            return Ok(RustExpr::chain(format!(
                "SmeltToPropKey::smelt_to_prop_key({key})",
                key = key.delimited()
            )));
        }
        self.property_key_to_string_expr(key, source_key)
    }

    /// Converts an unknown object-spread source into the typed record target.
    ///
    /// JavaScript object spread copies enumerable object fields at runtime even
    /// when the source is statically opaque. The resulting object can still
    /// have a narrower static surface from later explicit properties, so each
    /// copied value is converted to the target record value type as it is
    /// inserted.
    fn object_spread_unknown_source_expr(
        &self,
        source: &Operand,
        target_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let Some(Type::Dict(key_ty, value_ty)) = self.mir.types.get(target_ty) else {
            return self.rendered_at_type(
                &self.operand_expr(source)?,
                self.operand_ty(source)?,
                target_ty,
                &self.render_scope(),
            );
        };
        if self
            .mir
            .types
            .get(*key_ty)
            .is_none_or(|candidate| !candidate.is_text())
        {
            return self.rendered_at_type(
                &self.operand_expr(source)?,
                self.operand_ty(source)?,
                target_ty,
                &self.render_scope(),
            );
        }
        let value_text = self.extract_rendered(
            &RustExpr::bound("smelt_value"),
            *value_ty,
            &self.render_scope(),
        )?;
        let source_text = self.operand_expr(source)?;
        // The spread-merge match inspects a dynamic `SmeltUnknown::Object`, so a
        // source that still carries a concrete static shape (a typed options
        // struct, an `Option<Struct>`, a type parameter, etc.) must first be
        // erased to `SmeltUnknown` through its boundary adapter. Sources already
        // typed as `unknown` are left untouched so the common dynamic spread
        // keeps its previous byte-identical emission.
        let source_ty = self.operand_ty(source)?;
        let scrutinee_text = if matches!(self.mir.types.get(source_ty), Some(Type::Unknown)) {
            self.operand_borrow_expr(source)?.tight().to_string()
        } else {
            self.carrier_format(
                self.carrier()?,
                format_args!(
                    "IntoSmeltUnknown::into_smelt_unknown({source_text})",
                    source_text = source_text.cloned_value().tight()
                ),
            )
        };
        Ok(RustExpr::chain(self.carrier_format(self.carrier()?, format_args!(
            "smelt_copied_properties(&{scrutinee_text}).into_iter().map(|(smelt_key, smelt_value)| (smelt_key, {value_text}))",
            value_text = value_text.delimited()
        ))))
    }

    /// Converts a dictionary copy operation to Rust text.
    pub(super) fn dict_copy_expr(
        &self,
        dict: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let dict_ty = self.operand_ty(dict)?;
        if !matches!(
            self.mir.types.get(dict_ty),
            Some(Type::Dict(..) | Type::JsMap(..))
        ) {
            // An object rest pattern (`const { a, ...rest } = source`) lowers the
            // `...rest` copy to `DictCopy` of the source. When the source is not a
            // native `Dict` but an object-like value that erases to `SmeltUnknown`
            // — a bare `unknown`, a type parameter, a union, or a named object
            // type / interface / type alias such as a library's `Funnel<Args>` —
            // route the copy through its erased `SmeltUnknown::Object` form so the
            // remaining fields survive. Otherwise the rest object would be empty
            // and any spread-out members (e.g. `cancel`/`flush`) would be lost.
            //
            // A NOMINAL record (an interface or object-alias struct, a class)
            // takes the same route: its `IntoSmeltUnknown` view is the object
            // of its own enumerable properties, with an absent optional field
            // left out, which is exactly what `...rest` copies. Without it the
            // rest of `const { strict, ...rest } = options` was empty once
            // `type Options = { .. }` became a struct.
            let source_is_unknown_like = self.renders_erased(dict_ty)?;
            let source_is_record = matches!(self.mir.types.get(dict_ty), Some(Type::Class { .. }));
            if (source_is_unknown_like || source_is_record)
                && matches!(
                    self.mir.types.get(dest_ty),
                    Some(Type::Dict(key_ty, value_ty))
                        if self.mir.types.get(*key_ty).is_some_and(Type::is_text)
                            && self.mir.types.get(*value_ty) == Some(&Type::Unknown)
                )
            {
                // Read by borrow: the emitted expression appends its own
                // `.clone()`, so cloning here made it `x.clone().clone()`.
                let dict_text = self.operand_borrow_expr(dict)?;
                // A nominal record erases through the emitter's own field-wise
                // object builder, not its generic `IntoSmeltUnknown` impl: that
                // impl has no ABI for a callable field and renders it `null`,
                // so `const { strict, ...rest } = options` dropped Hono's
                // `options.router` methods and every route `app.route(..)`
                // mounted was added to a router that answered nothing.
                let erased = if source_is_record {
                    self.erase_rendered(&dict_text.cloned_value(), dict_ty)?
                } else {
                    RustExpr::atom(self.carrier_format(
                        self.carrier()?,
                        format_args!(
                            "({dict_text}).into_smelt_unknown()",
                            dict_text = dict_text.cloned_value().tight()
                        ),
                    ))
                };
                return Ok(RustExpr::chain(format!(
                    "smelt_copied_properties(&{erased}).into_iter().collect::<SmeltRecord<_, _>>()",
                    erased = erased.tight()
                )));
            }
            return Err(EmitError::new("dict copy receiver must be a dict"));
        }
        if dest_ty != dict_ty {
            return Err(EmitError::new(
                "dict copy destination must match the receiver dict type",
            ));
        }
        // A shared dict's `clone` is another handle on the same container, so
        // a copy collects its entries into a new one. That holds for the
        // object-keyed backings too (`SmeltJsMap`, a property-key record): an
        // object rest `const { [k]: v, ...rest } = record` that cloned the
        // handle then deleted `k` from the source it was destructured from.
        if matches!(self.mir.types.get(dict_ty), Some(Type::JsMap(..))) {
            return Ok(self.operand_borrow_expr(dict)?.postfix(".fresh_copy()"));
        }
        if let Some(Type::Dict(key_ty, _)) = self.mir.types.get(dict_ty) {
            if self.may_mix_entries(dict_ty) {
                return Ok(self.operand_borrow_expr(dict)?.postfix(".smelt_copy()"));
            }
            if self.dict_uses_smelt_record(*key_ty) {
                let receiver = self.operand_borrow_expr(dict)?;
                // `...rest` reads the properties it copies.
                if self.dict_holds_erased_values(dict_ty) {
                    return Ok(RustExpr::chain(format!(
                        "smelt_copied_entries(&{}.shared_object()).into_iter().collect::<SmeltRecord<_, _>>()",
                        receiver.tight()
                    )));
                }
                if self.mir.types.get(*key_ty).is_some_and(Type::is_text)
                    && self.context.demand().has(Need::DefineProperties)
                {
                    return Ok(receiver.postfix(format!(
                        ".iter().filter(|(smelt_key, _)| !smelt_is_hidden_property({}.id, smelt_key.as_js_str())).collect::<SmeltRecord<_, _>>()",
                        receiver.tight()
                    )));
                }
                return Ok(receiver.postfix(".iter().collect::<SmeltRecord<_, _>>()"));
            }
            if self.dict_uses_js_key_map(*key_ty) {
                let receiver = self.operand_borrow_expr(dict)?;
                let container = self.rendered_type(dict_ty)?;
                return Ok(receiver.postfix(format!(".iter().collect::<{container}>()")));
            }
        }
        // The copy itself is the clone; reading by borrow keeps it at one.
        Ok(self.operand_borrow_expr(dict)?.cloned_value())
    }

    /// Emit a live collection iterator (`Rvalue::CollectionIterator`): a
    /// `smelt_live_iterator` generator stepping over the collection's positions
    /// (`smelt_next_position`) and reading each through its typed accessor
    /// (`smelt_key_at`, `smelt_value_at`, `smelt_entry_at`, `smelt_member_at`).
    /// The generator holds a handle on the collection, so it reads it live. A
    /// `checked` one is Python's, which raises when the collection changed size
    /// since it was made (`smelt_py_collection_iterator`).
    ///
    /// # Dynamic boundary
    ///
    /// The generator yields the collection's own element type, so it is
    /// `SmeltGenerator<K, (), ()>` with `K` as concrete as the source makes it.
    /// When the source collection is `Map<any, any>` or `Set<any>`, its
    /// elements ARE `any`: each `next()` on the iterator is then a resume whose
    /// result carries `SmeltUnknown`, and the typedness report counts the call
    /// as erased. That is the source's own erasure, not one this lowering adds:
    /// the step is a real, live iterator step (Node re-reads the collection at
    /// every `next()`, so an entry added after the iterator was made is
    /// yielded), and no concrete type, union or scoped generic can type an
    /// `any` element. es-toolkit's `compat/_internal/mapToEntries.ts` and
    /// `setToEntries.ts` call `next()` by hand this way; before this lowering
    /// the iterator was a copied list whose `next()` was emulated by removing
    /// its first element, which was no call at all (and not live). Their
    /// typedness records were raised for exactly this, with the user's
    /// approval (docs/design/class-prototypes.md, gap 5).
    pub(super) fn collection_iterator_expr(
        &self,
        op: smelt_hir::DictProjectionOp,
        set: bool,
        checked: bool,
        collection: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let accessor = collection_accessor(op, set);
        let collection_text = self.operand_expr(collection)?.cloned_value();
        let source = collection_text.delimited();
        Ok(RustExpr::chain(if checked {
            let (mark, step) = if self.steps_itself(collection)? {
                (
                    "smelt_walk_mark",
                    "smelt_source.smelt_walk_on(smelt_from, smelt_mark, smelt_seen)".to_owned(),
                )
            } else {
                (
                    "len",
                    format!(
                        "smelt_py_next_position({set}, smelt_source.smelt_next_position(smelt_from), smelt_source.len(), smelt_mark, smelt_seen)"
                    ),
                )
            };
            format!(
                "{{ let smelt_source = {source}; let smelt_read = smelt_source.clone(); let smelt_mark = smelt_source.{mark}(); smelt_py_collection_iterator(move |smelt_from, smelt_seen| {step}, move |smelt_at| smelt_read.{accessor}(smelt_at)) }}"
            )
        } else {
            format!(
                "smelt_live_iterator({{ let smelt_source = {source}; move |smelt_from| {{ let smelt_at = smelt_source.smelt_next_position(smelt_from); smelt_source.{accessor}(smelt_at).map(|smelt_item| (smelt_at, smelt_item)) }} }})"
            )
        }))
    }

    /// Emit a live array iterator (`Rvalue::ListIterator`): a
    /// `smelt_live_iterator` generator reading the list's shared buffer by
    /// position, so it sees elements pushed after it was made. A step answers
    /// what `op` names: the position, the element, or both.
    pub(super) fn list_iterator_expr(
        &self,
        op: smelt_hir::ListProjectionOp,
        list: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let Some(Type::Generator { yield_ty, .. }) = self.mir.types.get(dest_ty) else {
            return Err(EmitError::new(
                "array iterator destination must be an iterator",
            ));
        };
        let list_expr = self.operand_expr(list)?;
        // The array an erased receiver holds is read through its own handle,
        // each element converted to the type the iterator yields.
        let erased = !matches!(
            self.mir.types.get(self.operand_ty(list)?),
            Some(Type::List(_))
        );
        let element = if erased {
            let element_ty = match (op, self.mir.types.get(*yield_ty)) {
                (smelt_hir::ListProjectionOp::Entries, Some(Type::Tuple(parts))) => {
                    parts.last().copied().unwrap_or(*yield_ty)
                }
                _ => *yield_ty,
            };
            self.extract_rendered(
                &RustExpr::path("smelt_item"),
                element_ty,
                &self.render_scope(),
            )?
        } else {
            RustExpr::path("smelt_item")
        };
        let step = match op {
            smelt_hir::ListProjectionOp::Keys => {
                let number = self.position_type(*yield_ty)?;
                format!(
                    "(smelt_at < smelt_source.len()).then_some((smelt_at, smelt_at as {number}))"
                )
            }
            smelt_hir::ListProjectionOp::Values | smelt_hir::ListProjectionOp::Entries => {
                let read = if erased { "get" } else { "get_index" };
                let element_text = element.delimited();
                let item = if op == smelt_hir::ListProjectionOp::Entries {
                    let number = self.position_type(*yield_ty)?;
                    format!("(smelt_at as {number}, {element_text})")
                } else {
                    element_text.to_owned()
                };
                format!("smelt_source.{read}(smelt_at).map(|smelt_item| (smelt_at, {item}))")
            }
        };
        let source = if erased {
            self.carrier_format(
                self.carrier()?,
                format_args!(
                    "match {} {{ SmeltUnknown::Array(smelt_values) => smelt_values, _ => SmeltArray::new(Vec::new()) }}",
                    list_expr.cloned_value().delimited()
                ),
            )
        } else {
            list_expr.cloned_value().delimited().to_owned()
        };
        Ok(RustExpr::chain(format!(
            "smelt_live_iterator({{ let smelt_source = {source}; move |smelt_at| {step} }})"
        )))
    }

    /// Emit `Rvalue::CollectionNext`: the first position at or after the start,
    /// or after `after`, that holds an entry; `usize::MAX` when none does. An
    /// `unwritten` walk steps over the slots of the storage.
    pub(super) fn collection_next_expr(
        &self,
        collection: &Operand,
        after: Option<&Operand>,
        unwritten: bool,
    ) -> Result<RustExpr, EmitError> {
        let from = match after {
            Some(position) => format!("{} + 1", self.operand_expr(position)?.delimited()),
            None => "0".to_owned(),
        };
        Ok(self.operand_borrow_expr(collection)?.postfix(if unwritten {
            format!(".smelt_next_slot({from})")
        } else {
            format!(".smelt_next_position({from})")
        }))
    }

    /// Emit `Rvalue::CheckedCollectionNext`: [`Self::collection_next_expr`],
    /// raising Python's `RuntimeError` when the collection changed size.
    pub(super) fn checked_collection_next_expr(
        &self,
        set: bool,
        collection: &Operand,
        after: &Operand,
        size: &Operand,
        seen: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let source = self.operand_borrow_expr(collection)?;
        let size_text = self.operand_expr(size)?;
        let seen_text = self.operand_expr(seen)?;
        if self.steps_itself(collection)? {
            return Ok(source.postfix(format!(
                ".smelt_walk_on({} + 1, {}, {})",
                self.operand_expr(after)?.delimited(),
                size_text.delimited(),
                seen_text.delimited()
            )));
        }
        let next = self.collection_next_expr(collection, Some(after), false)?;
        Ok(RustExpr::chain(format!(
            "smelt_py_next_position({set}, {next}, {len}, {size}, {seen})",
            next = next.delimited(),
            len = source.postfix(".len()").delimited(),
            size = size_text.delimited(),
            seen = seen_text.delimited(),
        )))
    }

    /// Emit `Rvalue::CollectionAt`: the item at a position a walk is at, through
    /// the collection's typed accessor (see [`Self::collection_iterator_expr`]).
    /// The loop reads it only where the walk goes on (`Rvalue::WalkGoesOn`).
    pub(super) fn collection_at_expr(
        &self,
        op: smelt_hir::DictProjectionOp,
        set: bool,
        collection: &Operand,
        index: &Operand,
        unwritten: bool,
    ) -> Result<RustExpr, EmitError> {
        let accessor = accessor_of(op, set, unwritten);
        let collection_text = self.operand_borrow_expr(collection)?;
        let index_text = self.operand_expr(index)?;
        Ok(RustExpr::chain(format!(
            "{collection}.{accessor}({index}).expect(\"a loop reads a position that holds an entry\")",
            collection = collection_text.delimited(),
            index = index_text.tight()
        )))
    }

    /// Converts a dictionary projection operation to Rust text.
    pub(super) fn dict_projection_expr(
        &self,
        op: smelt_hir::DictProjectionOp,
        dict: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let dict_ty = self.operand_ty(dict)?;
        if matches!(
            self.mir.types.get(dict_ty),
            Some(Type::Unknown | Type::Union(_) | Type::TypeParam { .. })
        ) {
            let dict_text = self.erased_to_inspect(&self.operand_expr(dict)?, dict_ty)?;
            return match op {
                smelt_hir::DictProjectionOp::FromEntries => Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "match {dict_text} {{ SmeltUnknown::Array(smelt_entries) => smelt_entries.into_iter().filter_map(|smelt_entry| match smelt_entry {{ SmeltUnknown::Array(smelt_values) if smelt_values.len() >= 2 => {{ let mut smelt_values = smelt_values.into_iter(); let smelt_key = match smelt_values.next()? {{ SmeltUnknown::String(smelt_value) => smelt_value, SmeltUnknown::Number(smelt_value) => JsString::from(smelt_number_to_string(smelt_value)), SmeltUnknown::Bool(smelt_value) => JsString::from(smelt_value.to_string()), _ => return None }}; Some((smelt_key, smelt_values.next()?)) }}, _ => None }}).collect::<SmeltRecord<JsString, SmeltUnknown>>(), _ => SmeltRecord::new() }}", dict_text = dict_text.delimited()
                )))),
                // A byte-backed host record's own enumerable properties are its
                // *element indices*: `Object.keys(new Uint8Array(1))` is `['0']`,
                // and `bytes`/`byteLength`/`length`/`byteOffset`/`buffer` are
                // internal storage or prototype accessors that never enumerate.
                // Leaking them would make a deep-equality walk over two views
                // compare storage keys instead of elements, and would recurse
                // through `buffer` back into the view.
                // An erased ARRAY's own enumerable keys are its element indices
                // followed by the named properties in its side table, which is
                // the order `Object.keys(['a'])` -> `["0"]` and
                // `Object.keys(withNamedProp)` -> `["0", "x"]` report.
                smelt_hir::DictProjectionOp::Keys => Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "match {dict_text} {{ SmeltUnknown::Object(smelt_map) => {index_keys}(&SmeltUnknown::Object(smelt_map.clone())).unwrap_or_else(|| smelt_map.keys().into_iter().filter(|smelt_key| !smelt_key.starts_with(\"{SMELT_SYMBOL}\") && smelt_is_for_in_object_key(&smelt_map, &smelt_key.to_string_lossy())).collect()), SmeltUnknown::Array(smelt_values) => smelt_values.own_keys().into_iter().map(Into::into).collect(), _ => Vec::new() }}",
                    index_keys = smelt_stdlib::runtime_symbols::byte_buffer::INDEX_KEYS, dict_text = dict_text.delimited(),
                )))),
                smelt_hir::DictProjectionOp::ForInKeys => Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "match {dict_text} {{ SmeltUnknown::Object(smelt_map) => {index_keys}(&SmeltUnknown::Object(smelt_map.clone())).unwrap_or_else(|| smelt_for_in_object_keys(&smelt_map)), SmeltUnknown::Array(smelt_values) => smelt_values.own_keys().into_iter().map(Into::into).collect(), _ => Vec::new() }}",
                    index_keys = smelt_stdlib::runtime_symbols::byte_buffer::INDEX_KEYS, dict_text = dict_text.delimited(),
                )))),
                // The keys a value owns without listing them are its kind's: an
                // array's `length`, a class's statics.
                smelt_hir::DictProjectionOp::OwnKeys => Ok(RustExpr::chain(format!(
                    "smelt_reflect_own_keys({})", self.operand_borrow_expr(dict)?.looked_at().delimited()
                ))),
                smelt_hir::DictProjectionOp::OwnNames => Ok(RustExpr::chain(format!(
                    "smelt_own_property_names({})", self.operand_borrow_expr(dict)?.looked_at().delimited()
                ))),
                // `Object.getOwnPropertySymbols` yields symbol VALUES. The stored
                // key is `__smelt_symbol:<description>`; handing back the bare
                // description (a `String`) made the caller lose the symbol tag, so
                // `source[symbols[i]]` read the *string* key and missed, and
                // `target[symbols[i]] = v` wrote a plain string key. Re-tagging the
                // description as `SmeltUnknown::Symbol` keeps the round trip: the
                // property-key mapping turns that tag back into the prefixed key.
                smelt_hir::DictProjectionOp::Symbols => Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "match {dict_text} {{ SmeltUnknown::Object(smelt_map) => smelt_map.keys().into_iter().filter_map(smelt_key_symbol_value).collect(), _ => Vec::new() }}", dict_text = dict_text.delimited()
                )))),
                // `Object.values`/`Object.entries` of a byte-backed view are its
                // decoded elements, paired with their index keys — the same own-key
                // set `Object.keys` reports above.
                smelt_hir::DictProjectionOp::Values => Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "match {dict_text} {{ SmeltUnknown::Object(smelt_map) => {elements}(&SmeltUnknown::Object(smelt_map.clone())).unwrap_or_else(|| smelt_map.iter().filter(|(smelt_key, _)| !smelt_key.starts_with(\"{SMELT_SYMBOL}\") && smelt_is_for_in_object_key(&smelt_map, &smelt_key.to_string_lossy())).map(|(_, smelt_value)| smelt_value).collect()), SmeltUnknown::Array(smelt_values) => smelt_values.own_entries().into_iter().map(|(_, smelt_value)| smelt_value).collect(), _ => Vec::new() }}",
                    elements = smelt_stdlib::runtime_symbols::byte_buffer::OWN_ELEMENTS, dict_text = dict_text.delimited(),
                )))),
                smelt_hir::DictProjectionOp::Entries => Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "match {dict_text} {{ SmeltUnknown::Object(smelt_map) => {elements}(&SmeltUnknown::Object(smelt_map.clone())).map_or_else(|| smelt_map.clone().into_iter().filter(|(smelt_key, _)| !smelt_key.starts_with(\"{SMELT_SYMBOL}\") && smelt_is_for_in_object_key(&smelt_map, &smelt_key.to_string_lossy())).collect::<Vec<_>>(), |smelt_values| smelt_values.into_iter().enumerate().map(|(smelt_index, smelt_value)| (JsString::from(smelt_index.to_string()), smelt_value)).collect::<Vec<_>>()), SmeltUnknown::Array(smelt_values) => smelt_values.own_entries().into_iter().map(|(smelt_key, smelt_value)| (smelt_key.into(), smelt_value)).collect(), _ => Vec::new() }}",
                    elements = smelt_stdlib::runtime_symbols::byte_buffer::OWN_ELEMENTS, dict_text = dict_text.delimited(),
                )))),
            };
        }
        if !matches!(
            self.mir.types.get(self.operand_ty(dict)?),
            Some(Type::Dict(_, _) | Type::JsMap(_, _))
        ) {
            return Err(EmitError::new("dict projection receiver must be a dict"));
        }
        // Every projection below only reads the dictionary.
        let dict_text = self.operand_expr(dict)?.read_in_place();
        // A property-key record enumerates in JavaScript's own-key order
        // (array indices ascending, then strings, then symbols, each in
        // insertion order), which its insertion-ordered backing does not keep.
        if let Some(Type::Dict(key_ty, _)) = self.mir.types.get(self.operand_ty(dict)?)
            && self.mir.types.get(*key_ty) == Some(&Type::PropKey)
        {
            let projected = self.prop_key_projection_expr(op, &self.operand_borrow_expr(dict)?)?;
            return self.stored_getters_run(op, projected, dict);
        }
        // A record that holds no `__smelt` markers projects its own entries,
        // whatever its key type.
        if let Some(Type::Dict(key_ty, _)) = self.mir.types.get(self.operand_ty(dict)?)
            && self.dict_uses_smelt_record(*key_ty)
            && !self.records_may_hold_markers(*key_ty)
        {
            let projection = match op {
                smelt_hir::DictProjectionOp::Keys | smelt_hir::DictProjectionOp::ForInKeys => {
                    Some("keys")
                }
                smelt_hir::DictProjectionOp::Values => Some("values"),
                smelt_hir::DictProjectionOp::Entries => Some("iter"),
                // No single own-entry iterator answers these; they take the
                // general path below.
                smelt_hir::DictProjectionOp::FromEntries
                | smelt_hir::DictProjectionOp::OwnKeys
                | smelt_hir::DictProjectionOp::OwnNames
                | smelt_hir::DictProjectionOp::Symbols => None,
            };
            if let Some(method) = projection {
                return Ok(RustExpr::atom_on(
                    &dict_text,
                    format!(
                        "{dict_text}.{method}().collect::<Vec<_>>()",
                        dict_text = dict_text.tight()
                    ),
                ));
            }
        }
        match op {
            smelt_hir::DictProjectionOp::FromEntries | smelt_hir::DictProjectionOp::OwnNames => {
                Err(EmitError::new(format!(
                    "the receiver of {op} must be erased"
                )))
            }
            smelt_hir::DictProjectionOp::Keys => {
                let Some(Type::Dict(key_ty, _) | Type::JsMap(key_ty, _)) =
                    self.mir.types.get(self.operand_ty(dict)?)
                else {
                    return Err(EmitError::new("dict projection receiver must be a dict"));
                };
                if self.mir.types.get(*key_ty).is_some_and(Type::is_text) {
                    // `Object.keys` returns own enumerable string keys; exclude
                    // both symbol keys and Smelt's internal marker keys
                    // (`__smelt_date`, `__smelt_regexp`/`source`/`flags`, ...),
                    // which are representation details, not real JS properties.
                    // This is why e.g. `isShallowEqual(/a/, /b/)` (no own keys) is
                    // equal. `SmeltRecord` gets the filter through
                    // `smelt_is_for_in_record_key`, which is defined over that
                    // backing; a `SmeltUnknown`-keyed `SmeltJsMap` gets the same
                    // rule from `smelt_own_js_map_entries` in the non-`String`
                    // key branch below. A `SmeltJsMap` DOES carry the markers: the
                    // erased-object coercion copies them in verbatim.
                    if self.map_op_uses_smelt_record(self.operand_ty(dict)?, *key_ty)
                        && !self.records_may_hold_markers(*key_ty)
                    {
                        Ok(RustExpr::atom_on(
                            &dict_text,
                            format!(
                                "{dict_text}.keys().collect::<Vec<_>>()",
                                dict_text = dict_text.tight()
                            ),
                        ))
                    } else if self.map_op_uses_smelt_record(self.operand_ty(dict)?, *key_ty) {
                        // A byte-backed host record's own keys are its element
                        // indices, not the storage keys the marker filter hides.
                        if self.dict_holds_erased_values(self.operand_ty(dict)?) {
                            return Ok(RustExpr::chain(format!(
                                "{helper}(&{dict_text}).unwrap_or_else(|| {dict_text}.keys().filter(|smelt_key| !smelt_key.starts_with(\"{SMELT_SYMBOL}\") && smelt_is_for_in_record_key(&{dict_text}, smelt_key)).collect::<Vec<_>>())",
                                helper =
                                    smelt_stdlib::runtime_symbols::byte_buffer::RECORD_INDEX_KEYS,
                                dict_text = dict_text.tight(),
                            )));
                        }
                        Ok(RustExpr::atom_on(
                            &dict_text,
                            format!(
                                "{dict_text}.keys().filter(|smelt_key| !smelt_key.starts_with(\"{SMELT_SYMBOL}\") && smelt_is_for_in_record_key(&{dict_text}, smelt_key)).collect::<Vec<_>>()",
                                dict_text = dict_text.tight()
                            ),
                        ))
                    } else if self.map_op_uses_js_key_map(self.operand_ty(dict)?, *key_ty) {
                        Ok(RustExpr::atom_on(
                            &dict_text,
                            format!(
                                "{dict_text}.keys().filter(|smelt_key| !smelt_key.starts_with(\"{SMELT_SYMBOL}\")).collect::<Vec<_>>()",
                                dict_text = dict_text.tight()
                            ),
                        ))
                    } else {
                        Ok(RustExpr::atom_on(
                            &dict_text,
                            format!(
                                "{dict_text}.keys().filter(|smelt_key| !smelt_key.starts_with(\"{SMELT_SYMBOL}\")).cloned().collect::<Vec<_>>()",
                                dict_text = dict_text.tight()
                            ),
                        ))
                    }
                } else if self.map_op_uses_js_key_map(self.operand_ty(dict)?, *key_ty)
                    && !self.renders_erased(*key_ty)?
                {
                    // A key that is not the erased carrier (a scalar, as in
                    // `Record<K, V>` with `K := number`, or a generic `K` in
                    // scope, as in a `Map<K, V>` field of a generic class) cannot
                    // hold the representation markers or a symbol, which only a
                    // key rendered as `SmeltUnknown` can spell, so the entries
                    // are read directly.
                    Ok(dict_text.postfix(".keys().collect::<Vec<_>>()"))
                } else if self.map_op_uses_js_key_map(self.operand_ty(dict)?, *key_ty) {
                    // Own string keys only: the prelude helper strips the
                    // representation markers and restores symbol tags, then the
                    // symbol filter drops the symbol-keyed properties
                    // `Object.keys` never reports.
                    Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                        "smelt_own_js_map_entries(&{dict_text}).into_iter().filter(|(smelt_key, _)| !matches!(smelt_key, SmeltUnknown::Symbol(_))).map(|(smelt_key, _)| smelt_key).collect::<Vec<_>>()", dict_text = dict_text.tight()
                    ))))
                } else if self.map_op_uses_smelt_record(self.operand_ty(dict)?, *key_ty) {
                    // A record of another primitive key (`dict[int, V]`) holds
                    // no marker, and yields its keys owned.
                    Ok(dict_text.postfix(".keys().collect::<Vec<_>>()"))
                } else {
                    Ok(RustExpr::atom_on(
                        &dict_text,
                        format!(
                            "{dict_text}.keys().cloned().collect::<Vec<_>>()",
                            dict_text = dict_text.tight()
                        ),
                    ))
                }
            }
            // `Reflect.ownKeys`: the string keys in own-key order, then the
            // symbol keys. One helper per backing, mirroring the `ForInKeys`
            // split -- every string-keyed backing derefs to
            // `&SmeltRecord<String, _>`, and a `SmeltUnknown`-keyed one goes
            // through the own-entry helper that restores symbol tags.
            smelt_hir::DictProjectionOp::OwnKeys => {
                let Some(Type::Dict(key_ty, _) | Type::JsMap(key_ty, _)) =
                    self.mir.types.get(self.operand_ty(dict)?)
                else {
                    return Err(EmitError::new("dict projection receiver must be a dict"));
                };
                if self.mir.types.get(*key_ty).is_some_and(Type::is_text) {
                    Ok(RustExpr::chain(format!(
                        "smelt_own_keys(&{dict_text})",
                        dict_text = dict_text.tight()
                    )))
                } else if self.map_op_uses_js_key_map(self.operand_ty(dict)?, *key_ty) {
                    Ok(RustExpr::chain(format!(
                        "smelt_own_js_map_keys(&{dict_text})",
                        dict_text = dict_text.tight()
                    )))
                } else {
                    Err(EmitError::new(
                        "own-key projection needs a string-keyed or erased-keyed record",
                    ))
                }
            }
            smelt_hir::DictProjectionOp::ForInKeys => {
                let Some(Type::Dict(key_ty, _) | Type::JsMap(key_ty, _)) =
                    self.mir.types.get(self.operand_ty(dict)?)
                else {
                    return Err(EmitError::new("dict projection receiver must be a dict"));
                };
                if self.mir.types.get(*key_ty).is_some_and(Type::is_text) {
                    // Every string-keyed backing goes through the same helper: it
                    // takes `&SmeltRecord<String, _>`, which each of them derefs to,
                    // and it owns the own-key filtering plus the prototype-chain
                    // walk that `for...in` needs (see `smelt_for_in_record_keys`).
                    // The `SmeltRecord` / `SmeltJsMap` / plain-dict split the
                    // sibling `Keys` arm needs therefore does not apply here, so
                    // this is one branch rather than three identical ones.
                    // A typed array's keys are its element indices, as for `Keys`.
                    if self.records_may_hold_markers(*key_ty) {
                        let keys = format!(
                            "smelt_for_in_record_keys(&{dict_text})",
                            dict_text = dict_text.tight()
                        );
                        Ok(RustExpr::chain(
                            if self.dict_holds_erased_values(self.operand_ty(dict)?) {
                                format!(
                                    "{helper}(&{dict_text}).unwrap_or_else(|| {keys})",
                                    helper =
                                        smelt_stdlib::runtime_symbols::byte_buffer::RECORD_INDEX_KEYS,
                                    dict_text = dict_text.tight()
                                )
                            } else {
                                keys
                            },
                        ))
                    } else {
                        Ok(RustExpr::atom_on(
                            &dict_text,
                            format!(
                                "{dict_text}.keys().collect::<Vec<_>>()",
                                dict_text = dict_text.tight()
                            ),
                        ))
                    }
                } else if self.map_op_uses_js_key_map(self.operand_ty(dict)?, *key_ty) {
                    // `for...in` also walks the enumerable `__smelt_proto:`
                    // members, so it uses the prototype-chain helper rather than
                    // the own-entries one; see `smelt_for_in_js_map_keys`.
                    Ok(RustExpr::chain(format!(
                        "smelt_for_in_js_map_keys(&{dict_text})",
                        dict_text = dict_text.tight()
                    )))
                } else {
                    Ok(RustExpr::atom_on(
                        &dict_text,
                        format!(
                            "{dict_text}.keys().cloned().collect::<Vec<_>>()",
                            dict_text = dict_text.tight()
                        ),
                    ))
                }
            }
            smelt_hir::DictProjectionOp::Symbols => {
                let Some(Type::Dict(key_ty, _) | Type::JsMap(key_ty, _)) =
                    self.mir.types.get(self.operand_ty(dict)?)
                else {
                    return Err(EmitError::new("dict projection receiver must be a dict"));
                };
                // Symbol VALUES, not descriptions — see the erased arm above. A
                // `String`-keyed backing stores them prefixed, a `SmeltUnknown`-keyed
                // one stores the tag directly, and both hand back the tag.
                if self.mir.types.get(*key_ty).is_some_and(Type::is_text) {
                    let key_text = self.host_utf8_text(RustExpr::path("smelt_key"));
                    Ok(RustExpr::atom_on(
                        &dict_text,
                        format!(
                            "{dict_text}.keys().filter_map(|smelt_key| smelt_own_symbol_key_value(&{key_text})).collect::<Vec<_>>()",
                            dict_text = dict_text.tight(),
                            key_text = key_text.tight()
                        ),
                    ))
                } else if self.map_op_uses_js_key_map(self.operand_ty(dict)?, *key_ty)
                    && !self.renders_erased(*key_ty)?
                {
                    // A key that is not the erased carrier (a scalar, as in
                    // `Record<K, V>` with `K := number`, or a generic `K` in
                    // scope, as in a `Map<K, V>` field of a generic class) cannot
                    // hold the representation markers or a symbol, which only a
                    // key rendered as `SmeltUnknown` can spell, so the entries
                    // are read directly.
                    Ok(RustExpr::atom("Vec::new()".to_owned()))
                } else if self.map_op_uses_js_key_map(self.operand_ty(dict)?, *key_ty) {
                    // The mirror image of the `Keys` arm: the same own-entry
                    // helper restores a `__smelt_symbol:` storage key to its tag,
                    // and this arm keeps exactly the keys that filter drops.
                    Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                        "smelt_own_js_map_entries(&{dict_text}).into_iter().map(|(smelt_key, _)| smelt_key).filter(|smelt_key| matches!(smelt_key, SmeltUnknown::Symbol(_))).collect::<Vec<_>>()", dict_text = dict_text.tight()
                    ))))
                } else {
                    Ok(self.carrier_expr(
                        self.carrier()?,
                        &RustExpr::atom("Vec::<SmeltUnknown>::new()"),
                    ))
                }
            }
            smelt_hir::DictProjectionOp::Values => {
                let Some(Type::Dict(key_ty, _) | Type::JsMap(key_ty, _)) =
                    self.mir.types.get(self.operand_ty(dict)?)
                else {
                    return Err(EmitError::new("dict projection receiver must be a dict"));
                };
                if self.mir.types.get(*key_ty).is_some_and(Type::is_text) {
                    if self.map_op_uses_smelt_record(self.operand_ty(dict)?, *key_ty)
                        && !self.records_may_hold_markers(*key_ty)
                    {
                        Ok(RustExpr::atom_on(
                            &dict_text,
                            format!(
                                "{dict_text}.values().collect::<Vec<_>>()",
                                dict_text = dict_text.tight()
                            ),
                        ))
                    } else if self.map_op_uses_smelt_record(self.operand_ty(dict)?, *key_ty)
                        || self.map_op_uses_js_key_map(self.operand_ty(dict)?, *key_ty)
                    {
                        let own = self.own_enumerable_entry_test(
                            &dict_text,
                            self.operand_ty(dict)?,
                            *key_ty,
                        );
                        // A byte-backed view's values are its decoded elements, not
                        // its internal storage fields; see the `Keys` arm above.
                        // A `Map` is no such view.
                        if self.dict_holds_erased_values(self.operand_ty(dict)?)
                            && self.map_op_uses_smelt_record(self.operand_ty(dict)?, *key_ty)
                        {
                            // A value is read as a property read reads it: a
                            // stored accessor (an object literal's `get`) runs.
                            let value = format!(
                                "smelt_record_own_value(&{dict_text}, smelt_value)",
                                dict_text = dict_text.tight()
                            );
                            return Ok(RustExpr::chain(format!(
                                "{helper}(&{dict_text}).unwrap_or_else(|| {dict_text}.iter().filter(|(smelt_key, _)| {own}).map(|(_, smelt_value)| {value}).collect::<Vec<_>>())",
                                helper =
                                    smelt_stdlib::runtime_symbols::byte_buffer::RECORD_ELEMENTS,
                                dict_text = dict_text.tight(),
                            )));
                        }
                        Ok(RustExpr::atom_on(
                            &dict_text,
                            format!(
                                "{dict_text}.iter().filter(|(smelt_key, _)| {own}).map(|(_, smelt_value)| smelt_value).collect::<Vec<_>>()",
                                dict_text = dict_text.tight()
                            ),
                        ))
                    } else {
                        Ok(RustExpr::atom_on(
                            &dict_text,
                            format!(
                                "{dict_text}.iter().filter(|(smelt_key, _)| !smelt_key.starts_with(\"{SMELT_SYMBOL}\") && !smelt_key.starts_with(\"{SMELT_PROTO}:\") && !smelt_key.starts_with(\"{SMELT_METHOD}:\") && *smelt_key != \"{SMELT_CLASS}\" && *smelt_key != \"{SMELT_CALL}\").map(|(_, smelt_value)| smelt_value.clone()).collect::<Vec<_>>()",
                                dict_text = dict_text.tight()
                            ),
                        ))
                    }
                } else if self.map_op_uses_js_key_map(self.operand_ty(dict)?, *key_ty)
                    && !self.renders_erased(*key_ty)?
                {
                    // A key that is not the erased carrier (a scalar, as in
                    // `Record<K, V>` with `K := number`, or a generic `K` in
                    // scope, as in a `Map<K, V>` field of a generic class) cannot
                    // hold the representation markers or a symbol, which only a
                    // key rendered as `SmeltUnknown` can spell, so the entries
                    // are read directly.
                    if let Operand::Move(place @ Place::Local(_)) = dict
                        && !self.move_reads_through_reference(place)?
                        && !self.operand_renders_as_shared_reference(dict)
                        && matches!(
                            self.mir.types.get(self.operand_ty(dict)?),
                            Some(Type::JsMap(..))
                        )
                    {
                        return Ok(dict_text.postfix(".into_values()"));
                    }
                    Ok(dict_text.postfix(".values().collect::<Vec<_>>()"))
                } else if self.map_op_uses_js_key_map(self.operand_ty(dict)?, *key_ty) {
                    // Own, non-symbol entries only -- same rule as the `Keys` arm.
                    Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                        "smelt_own_js_map_entries(&{dict_text}).into_iter().filter(|(smelt_key, _)| !matches!(smelt_key, SmeltUnknown::Symbol(_))).map(|(_, smelt_value)| smelt_value).collect::<Vec<_>>()", dict_text = dict_text.tight()
                    ))))
                } else {
                    Ok(RustExpr::atom_on(
                        &dict_text,
                        format!(
                            "{dict_text}.values().cloned().collect::<Vec<_>>()",
                            dict_text = dict_text.tight()
                        ),
                    ))
                }
            }
            smelt_hir::DictProjectionOp::Entries => {
                let Some(Type::Dict(key_ty, _) | Type::JsMap(key_ty, _)) =
                    self.mir.types.get(self.operand_ty(dict)?)
                else {
                    return Err(EmitError::new("dict projection receiver must be a dict"));
                };
                if self.mir.types.get(*key_ty).is_some_and(Type::is_text) {
                    if self.map_op_uses_smelt_record(self.operand_ty(dict)?, *key_ty)
                        && !self.records_may_hold_markers(*key_ty)
                    {
                        Ok(RustExpr::atom_on(
                            &dict_text,
                            format!(
                                "{dict_text}.iter().collect::<Vec<_>>()",
                                dict_text = dict_text.tight()
                            ),
                        ))
                    } else if self.map_op_uses_smelt_record(self.operand_ty(dict)?, *key_ty)
                        || self.map_op_uses_js_key_map(self.operand_ty(dict)?, *key_ty)
                    {
                        let own = self.own_enumerable_entry_test(
                            &dict_text,
                            self.operand_ty(dict)?,
                            *key_ty,
                        );
                        // A byte-backed view's entries pair its element indices with
                        // its decoded elements; see the `Keys` arm above.
                        // A `Map` is no such view.
                        if self.dict_holds_erased_values(self.operand_ty(dict)?)
                            && self.map_op_uses_smelt_record(self.operand_ty(dict)?, *key_ty)
                        {
                            // As `Values`: a stored accessor runs.
                            let resolve = format!(
                                ".into_iter().map(|(smelt_key, smelt_value)| (smelt_key, smelt_record_own_value(&{dict_text}, smelt_value)))",
                                dict_text = dict_text.tight()
                            );
                            return Ok(RustExpr::chain(format!(
                                "{helper}(&{dict_text}).map_or_else(|| {dict_text}.iter().filter(|(smelt_key, _)| {own}){resolve}.collect::<Vec<_>>(), |smelt_values| smelt_values.into_iter().enumerate().map(|(smelt_index, smelt_value)| (JsString::from(smelt_index.to_string()), smelt_value)).collect::<Vec<_>>())",
                                helper =
                                    smelt_stdlib::runtime_symbols::byte_buffer::RECORD_ELEMENTS,
                                dict_text = dict_text.tight(),
                            )));
                        }
                        Ok(RustExpr::atom_on(
                            &dict_text,
                            format!(
                                "{dict_text}.iter().filter(|(smelt_key, _)| {own}).collect::<Vec<_>>()",
                                dict_text = dict_text.tight()
                            ),
                        ))
                    } else {
                        Ok(RustExpr::atom_on(
                            &dict_text,
                            format!(
                                "{dict_text}.iter().filter(|(smelt_key, _)| !smelt_key.starts_with(\"{SMELT_SYMBOL}\") && !smelt_key.starts_with(\"{SMELT_PROTO}:\") && !smelt_key.starts_with(\"{SMELT_METHOD}:\") && *smelt_key != \"{SMELT_CLASS}\" && *smelt_key != \"{SMELT_CALL}\").map(|(smelt_key, smelt_value)| (smelt_key.clone(), smelt_value.clone())).collect::<Vec<_>>()",
                                dict_text = dict_text.tight()
                            ),
                        ))
                    }
                } else if self.map_op_uses_js_key_map(self.operand_ty(dict)?, *key_ty)
                    && !self.renders_erased(*key_ty)?
                {
                    // A key that is not the erased carrier (a scalar, as in
                    // `Record<K, V>` with `K := number`, or a generic `K` in
                    // scope, as in a `Map<K, V>` field of a generic class) cannot
                    // hold the representation markers or a symbol, which only a
                    // key rendered as `SmeltUnknown` can spell, so the entries
                    // are read directly.
                    Ok(dict_text.postfix(".iter().collect::<Vec<_>>()"))
                } else if self.map_op_uses_js_key_map(self.operand_ty(dict)?, *key_ty) {
                    // Own, non-symbol entries only -- same rule as the `Keys` arm.
                    Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                        "smelt_own_js_map_entries(&{dict_text}).into_iter().filter(|(smelt_key, _)| !matches!(smelt_key, SmeltUnknown::Symbol(_))).collect::<Vec<_>>()", dict_text = dict_text.tight()
                    ))))
                } else {
                    Ok(RustExpr::atom_on(
                        &dict_text,
                        format!(
                            "{dict_text}.iter().map(|(smelt_key, smelt_value)| (smelt_key.clone(), smelt_value.clone())).collect::<Vec<_>>()",
                            dict_text = dict_text.tight()
                        ),
                    ))
                }
            }
        }
    }

    /// A projection of a property-key record (`SmeltPropKeyRecord<_>`).
    ///
    /// `Object.keys`/`values`/`entries` and `for...in` see the string keys only,
    /// `Object.getOwnPropertySymbols` the symbol keys only (typed `symbol`s) and
    /// `Reflect.ownKeys` both; every one of them in own-key order
    /// (`SmeltPropKeyRecord::iter`). `Reflect.ownKeys` answers the erased element
    /// type the frontend gives it on every record (`string | symbol` mixes two
    /// kinds a consumer tells apart at run time).
    fn prop_key_projection_expr(
        &self,
        op: smelt_hir::DictProjectionOp,
        dict_ref: &RustExpr,
    ) -> Result<RustExpr, EmitError> {
        let receiver = dict_ref.parenthesized_if_needed();
        let text = match op {
            smelt_hir::DictProjectionOp::FromEntries | smelt_hir::DictProjectionOp::OwnNames => {
                return Err(EmitError::new(format!(
                    "the receiver of {op} must be erased"
                )));
            }
            // The keys read no value: a getter does not run, and an entry of
            // another type is not converted.
            smelt_hir::DictProjectionOp::Keys => {
                format!(
                    "{receiver}.keys().filter_map(|key| key.as_string().cloned()).collect::<Vec<_>>()"
                )
            }
            // `for...in` also walks the inherited members (see the runtime helper).
            smelt_hir::DictProjectionOp::ForInKeys => format!("{receiver}.for_in_keys()"),
            smelt_hir::DictProjectionOp::Values => {
                format!(
                    "{receiver}.string_entries().into_iter().map(|(_, value)| value).collect::<Vec<_>>()"
                )
            }
            smelt_hir::DictProjectionOp::Entries => format!("{receiver}.string_entries()"),
            smelt_hir::DictProjectionOp::Symbols => format!("{receiver}.symbols()"),
            smelt_hir::DictProjectionOp::OwnKeys => {
                format!("{receiver}.iter().map(|(key, _)| key.to_unknown()).collect::<Vec<_>>()")
            }
        };
        Ok(RustExpr::chain(text))
    }

    /// `projected`, the values or entries of the property-key record `record`,
    /// as property reads answer them: a getter stored in a record of erased
    /// values is called, with the record as its `this`.
    fn stored_getters_run(
        &self,
        op: smelt_hir::DictProjectionOp,
        projected: RustExpr,
        record: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let holds_erased = matches!(
            self.mir.types.get(self.operand_ty(record)?),
            Some(Type::Dict(_, value)) if self.mir.types.get(*value) == Some(&Type::Unknown)
        );
        if !holds_erased || !self.context.demand().has(Need::StoredGetters) {
            return Ok(projected);
        }
        let receiver = self.operand_borrow_expr(record)?;
        let read = format!(
            "smelt_resolve_accessor(smelt_value, || {}.share_unknown())",
            receiver.parenthesized_if_needed()
        );
        let run = match op {
            smelt_hir::DictProjectionOp::Values => format!("|smelt_value| {read}"),
            smelt_hir::DictProjectionOp::Entries => {
                format!("|(smelt_key, smelt_value)| (smelt_key, {read})")
            }
            smelt_hir::DictProjectionOp::Keys
            | smelt_hir::DictProjectionOp::ForInKeys
            | smelt_hir::DictProjectionOp::Symbols
            | smelt_hir::DictProjectionOp::OwnKeys
            | smelt_hir::DictProjectionOp::OwnNames
            | smelt_hir::DictProjectionOp::FromEntries => return Ok(projected),
        };
        Ok(projected.postfix(self.carrier_format(
            self.carrier()?,
            format_args!(".into_iter().map({run}).collect::<Vec<_>>()"),
        )))
    }

    /// Converts a JSON serialization operation to Rust text.
    ///
    /// The Serde JSON backend is intentionally confined to this helper and
    /// Cargo dependency injection, making it replaceable without changing HIR
    /// or frontend lowering.
    pub(super) fn json_stringify_expr(
        &self,
        value: &Operand,
        replacer: Option<&Operand>,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        // `JSON.stringify` answers `undefined` for a top-level `undefined`,
        // function or symbol; the frontend types such a call `string |
        // undefined` (an `Optional<String>` destination).
        let optional_text = match self.mir.types.get(dest_ty) {
            Some(Type::String | Type::PyStr) => false,
            Some(Type::Optional(inner, _))
                if matches!(self.mir.types.get(*inner), Some(Type::String | Type::PyStr)) =>
            {
                true
            }
            _ => return Err(EmitError::new("JSON stringify destination must be string")),
        };
        // Every value has a JSON answer in JavaScript (a function or symbol
        // property is omitted, `null` in an array; a bigint throws), and the
        // runtime serializer implements those ECMA-262 rules, so nothing is
        // rejected here; a value whose erasure cannot be rendered still fails
        // at `erase_rendered`.
        //
        // One rule decides the text of every shape: the erased writer
        // (`smelt_json_stringify`: an integral number has no fraction, a
        // non-finite one is `null`, an `undefined` property is omitted, key
        // order is insertion order, a string is quoted over its code units).
        // A value whose type `crate::json_typed` accepts writes ITSELF through
        // `IntoSmeltUnknown::smelt_json_write`, whose overrides produce exactly
        // the text its erasure would, without building the erased object; any
        // other value (a union, a dictionary, a constant, a call with a
        // replacer) is erased and written by that writer.
        //
        // Serializing a concretely typed value with serde was serde's format,
        // not JavaScript's: `JSON.stringify({a: 1})` printed `{"a":1.0}`.
        // A value whose JSON text follows from its static type writes itself
        // (`crate::json_typed`): the same text, without erasing it first. A
        // constant keeps the erased path below, which reads its own value.
        let value_ty = self.operand_ty(value)?;
        if replacer.is_none()
            && !matches!(value, Operand::Const(_))
            // Its Rust type would write a policy's `null` as an absent value.
            && !self.mentions_absence_param(value_ty)
            && crate::json_typed::writes_json(
                self.mir,
                self.context,
                value_ty,
                crate::json_typed::JsonPosition::Top,
            )
        {
            let typed = self.operand_expr(value)?.looked_at();
            // The absent value of a `T | null` has a text, `null`.
            let always_has_text = matches!(
                self.mir.types.get(value_ty),
                Some(Type::Optional(_, Absence::Null))
            );
            if optional_text && !always_has_text {
                let text = self.text_from_string("smelt_text");
                return Ok(RustExpr::chain(format!(
                    "smelt_json_text_value({typed}).expect(\"JSON serialization failed\").map(|smelt_text| {text})",
                    typed = typed.delimited()
                )));
            }
            let text = self.text_from_string(&format!(
                "smelt_json_text({typed}).expect(\"JSON serialization failed\")",
                typed = typed.delimited()
            ));
            return Ok(RustExpr::chain(if optional_text {
                format!("Some({text})")
            } else {
                text
            }));
        }
        // The operand-based erasure keeps a constant's own value (`undefined`
        // stays `undefined`, where its `None` type alone would say `null`).
        let value_text = self.erase(value)?;
        // A replacer (a function or a key array) is read by the runtime at
        // its erased form; see `smelt_json_stringify_with`.
        if let Some(replacer_operand) = replacer {
            let replacer_text = self.erase(replacer_operand)?;
            if optional_text {
                let text = self.text_from_string("smelt_text");
                return Ok(RustExpr::chain(format!(
                    "smelt_json_stringify_value_with(&{value_text}, &{replacer_text}).expect(\"JSON serialization failed\").map(|smelt_text| {text})",
                    value_text = value_text.delimited(),
                    replacer_text = replacer_text.delimited()
                )));
            }
            return Ok(RustExpr::chain(self.text_from_string(&format!(
                "smelt_json_stringify_with(&{value_text}, &{replacer_text}).expect(\"JSON serialization failed\")",
                value_text = value_text.delimited(),
                replacer_text = replacer_text.delimited()
            ))));
        }
        if optional_text {
            let text = self.text_from_string("smelt_text");
            return Ok(RustExpr::chain(format!(
                "smelt_json_stringify_value(&{value_text}).expect(\"JSON serialization failed\").map(|smelt_text| {text})",
                value_text = value_text.delimited()
            )));
        }
        Ok(RustExpr::chain(self.text_from_string(&format!(
            "{json}{value_text}).expect(\"JSON serialization failed\")",
            json = smelt_stdlib::runtime_symbols::boundary::JSON_TO_STRING,
            value_text = value_text.delimited()
        ))))
    }
}

/// The typed accessor a collection read goes through for `op`: a Map's
/// `smelt_key_at`/`smelt_value_at`/`smelt_entry_at`, a Set's `smelt_member_at`
/// or (for its `[value, value]` entries) `smelt_entry_at`.
fn collection_accessor(op: smelt_hir::DictProjectionOp, set: bool) -> &'static str {
    match (set, op) {
        (_, smelt_hir::DictProjectionOp::Entries) => "smelt_entry_at",
        (true, _) => "smelt_member_at",
        (false, smelt_hir::DictProjectionOp::Values) => "smelt_value_at",
        (false, _) => "smelt_key_at",
    }
}

/// The runtime method that reads the part `op` of an entry where a walk is; of
/// one `unwritten` while it runs, by slot.
pub(super) fn accessor_of(
    op: smelt_hir::DictProjectionOp,
    set: bool,
    unwritten: bool,
) -> &'static str {
    if unwritten {
        slot_accessor(op, set)
    } else {
        collection_accessor(op, set)
    }
}

/// [`collection_accessor`] for a walk over the slots of the storage.
fn slot_accessor(op: smelt_hir::DictProjectionOp, set: bool) -> &'static str {
    match (set, op) {
        (_, smelt_hir::DictProjectionOp::Entries) => "smelt_entry_in",
        (true, _) => "smelt_member_in",
        (false, smelt_hir::DictProjectionOp::Values) => "smelt_value_in",
        (false, _) => "smelt_key_in",
    }
}
