//! The `extract` verbs: pulling a typed value back out of `SmeltUnknown`, per
//! type, and the record and call-argument conversions that needs.

use super::*;
use smelt_hir::type_normalize::{is_checked_at_once, peel_optional};

impl FunctionEmitter<'_> {
    /// The erased-record-to-class conversion of `text`, spelled inline.
    ///
    /// Rebuilds the class from the erased object's record (or recovers the
    /// live instance a reference record's view carries), converting each
    /// field with its own nested conversion. `extract_rendered` either
    /// inlines this or, for an outermost conversion, hoists it into one
    /// generated helper per type (`hoisted_record_conversion`).
    fn inline_record_conversion(
        &self,
        text: &RustExpr,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<String>, EmitError> {
        // The string-dict record adapter needs the prelude `String` and
        // `SmeltUnknown` types interned in this program's type table. A
        // program that never uses them (e.g. a concrete class union whose
        // generated `from_smelt_unknown` reconstruction reaches this class
        // member) has neither interned, so fall back to the same default
        // the no-adapter arm below produces rather than failing emission.
        let (Some(string_ty), Some(unknown_ty)) = (
            self.find_type_id(&Type::String),
            self.find_type_id(&Type::Unknown),
        ) else {
            return Ok(None);
        };
        let conversion_entry =
            helper_reservation::push_entry(&self.conversions.record_conversion_stack, target);
        let adapted = self
            .can_extract_unknown_object_record(target)
            .then(|| {
                self.record_of_entries(
                    &RustExpr::bound("smelt_record_map"),
                    (string_ty, unknown_ty),
                    target,
                    scope,
                )
            })
            .transpose();
        drop(conversion_entry);
        if let Some(adapter) = adapted? {
            // The adapter reads the erased object's fields through a record
            // view that SHARES its store: each field is one keyed read of
            // the object, as JavaScript reads it (a getter's `this` is the
            // object itself), where a copied entry list cloned every entry
            // first -- and re-synced a live view whole -- for reads that
            // then looked one key up each. A reference record's adapter
            // also needs the share: it asks the view for the live instance
            // it stands for (`reference_origin`). Only a live record that
            // is not one keeps the copy: its adapter adopts the view it is
            // handed (`SmeltObject::smelt_adopt`), and adopting the source
            // object would make the two one object, which this conversion
            // has never done.
            let record_view =
                if self.is_reference_class_type(target) || !self.is_live_record_type(target) {
                    "smelt_values.smelt_shared_record()"
                } else {
                    "SmeltRecord::with_id_from_entries(smelt_values.id, smelt_values.into_iter())"
                };
            let record_text = json_decode::ts_type_text(self.mir, target);
            let fields = self.structural_record_fields(target).unwrap_or_default();
            // A string, a number, an array or a function has members too, so
            // it is a value of a record type that declares only members it
            // has: the record is rebuilt from the value's own member reads and
            // the adapter judges what is missing (`smelt_record_source`). A
            // callable-object struct (`LazyMeta & ((...args) => LazyFn)`,
            // stored as `{ single, __smelt_call }`) is in JavaScript a
            // FUNCTION carrying own properties, so a plain function fills its
            // `__smelt_call` with itself (remeda's `purryFromLazy` hands every
            // `lazy` through this path). The members carry the function's
            // identity, by which one that is its own property is found open
            // (`crate::self_holding`).
            if let Some(keys) = record::builtin_member_keys(self.mir, &fields) {
                let source = record::record_source_expr(
                    self.context,
                    &record_text,
                    &format!("&({text}).into_smelt_unknown()", text = text.delimited()),
                    &keys,
                );
                return Ok(Some(self.carrier_format(self.carrier()?, format_args!(
                    "{{ let smelt_values = {source}; let smelt_record_map = {record_view}; {adapter} }}", adapter = adapter.delimited()
                ))));
            }
            let not_a_record = format!("smelt_throw_not_a_record({record_text:?}, &smelt_other)");
            return Ok(Some(self.carrier_format(self.carrier()?, format_args!(
                "match ({text}).into_smelt_unknown() {{ SmeltUnknown::Object(smelt_values) => {{ let smelt_record_map = {record_view}; {adapter} }}, smelt_other => {not_a_record} }}", text = text.delimited(), adapter = adapter.delimited()
            ))));
        }
        Ok(None)
    }

    /// Rebuilds generated record `target` from erased `text` through its own
    /// `SmeltFromUnknown` impl. This is the conversion for a program whose type
    /// table lacks what the string-dict adapter needs; a record default in its
    /// place would drop every field the value holds.
    pub(super) fn generated_record_from_unknown_expr(
        &self,
        text: &RustExpr,
        target: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let target_text = self.rendered_type(target)?;
        Ok(RustExpr::loose(self.carrier_format(self.carrier()?, format_args!(
            "<{target_text} as SmeltFromUnknown>::smelt_from_unknown(({text}).into_smelt_unknown())", text = text.delimited()
        ))))
    }

    /// `__smelt_from_unknown_record_<n>((text).into_smelt_unknown())`, the call
    /// to the hoisted conversion for `target`, registering its body on first use.
    ///
    /// Returns `None` (keep the inline spelling) when the type's Rust spelling
    /// at this position differs from its module-level spelling (it mentions a
    /// type parameter in scope, which a module-level `fn` cannot name). The
    /// body is rendered in the module-level scope with the conversion stack
    /// holding only `target`, exactly the state an outermost inline
    /// conversion is rendered in, so hoisting changes where the text lives
    /// and not what it does.
    pub(in crate::emitter) fn hoisted_record_conversion(
        &self,
        text: &RustExpr,
        target: TypeId,
    ) -> Result<Option<String>, EmitError> {
        let scoped_text = self.rendered_type(target)?.into_string();
        let hoisted = HoistedModuleItemScope::enter(self);
        let module_text = self.rendered_type(target)?.into_string();
        if module_text != scoped_text {
            return Ok(None);
        }
        let existing = self
            .context
            .minted
            .record_conversion_helpers
            .borrow()
            .get(&module_text)
            .map(|(ordinal, _)| *ordinal);
        let ordinal = if let Some(ordinal) = existing {
            ordinal
        } else {
            // Reserve the helper BEFORE rendering its body: a record that
            // reaches its own type again (`swap(): Pair<T>` inside `Pair<T>`)
            // converts that inner value by calling this same helper, and the
            // recursion guard in `extract_rendered` needs the ordinal to name
            // it. The call is lazy (it runs when `swap` is called), so the
            // generated recursion is finite. The reservation is released on
            // every path that does not commit a body (see `helper_reservation`).
            let reservation = helper_reservation::reserve(
                &self.context.minted,
                &self.context.minted.record_conversion_helpers,
                module_text,
            );
            let module_scope = self.render_scope();
            let Some(body) = self.inline_record_conversion(
                &RustExpr::path("smelt_value"),
                target,
                &module_scope,
            )?
            else {
                // Nothing to hoist, and the caller's fallback cannot have
                // called this reservation.
                drop(reservation);
                return Ok(None);
            };
            reservation.commit(body)
        };
        drop(hoisted);
        Ok(Some(self.carrier_format(
            self.carrier()?,
            format_args!(
                "{}{ordinal}(({text}).into_smelt_unknown())",
                crate::RECORD_CONVERSION_HELPER_PREFIX,
                text = text.delimited()
            ),
        )))
    }

    /// Render the erased argument vector used when a `SmeltUnknown::Function`
    /// is called through a concrete function type.
    ///
    /// Explicit rest metadata controls whether a packed list parameter is spread.
    fn unknown_function_call_args_expr(
        &self,
        function: &FunctionType,
        substitution: &TypeSubstitution<'_>,
    ) -> Result<RustExpr, EmitError> {
        // The parameters are spelled at what `substitution` binds (`string[]`
        // for the `T[]` a subclass inherits), so they erase at it.
        let bound = |ty: TypeId| {
            substitution
                .bindings()
                .and_then(|bindings| {
                    crate::generic_bindings::substituted_type_id_interning(self.mir, ty, bindings)
                })
                .unwrap_or(ty)
        };
        let mut statements = Vec::new();
        for (index, param_ty) in function.params.iter().enumerate() {
            if function.rest == Some(index)
                && let Some(Type::List(item)) = self.mir.types.get(*param_ty)
            {
                let item_ty = &bound(*item);
                let item_text = if matches!(
                    self.mir.types.get(*item_ty),
                    Some(Type::Unknown | Type::Never | Type::None(_))
                ) {
                    "smelt_value".to_owned()
                } else {
                    self.erase_rendered(&RustExpr::bound("smelt_value"), *item_ty)?
                        .into_string()
                };
                statements.push(format!(
                    "smelt_call_args.extend(smelt_arg{index}.clone().into_iter().map(|smelt_value| {item_text}));"
                ));
            } else {
                // `arg{index}` is a binding in the adapter closure, and the
                // erased vector owns its elements. A `&mut T` parameter binds a
                // reference, and so does a by-shared-reference parameter
                // (`callback_param_is_shared_reference`) — both have to be
                // cloned out before they can be pushed, or the vector infers
                // `Vec<&SmeltUnknown>` and every later push mismatches (E0308).
                let arg_text = if self.param_passed_by_mut_ref(function, index)
                    || self.callback_param_is_shared_reference(function, index, *param_ty)
                {
                    RustExpr::path(format!("smelt_arg{index}")).cloned_value()
                } else {
                    RustExpr::path(format!("smelt_arg{index}")).given_up()
                };
                // A list parameter whose elements are already `SmeltUnknown`
                // here erases by ALIASING the array, not by rebuilding it. In
                // JavaScript, passing an array where `unknown` is expected hands
                // over the same object: the erased value the callee sees must be
                // the array the caller holds, so a write through either is
                // visible through the other. `From<SmeltList<SmeltUnknown>> for
                // SmeltArray` is exactly that re-wrap — it carries both halves
                // of the reference (the `id` and the shared buffer) — whereas
                // the generic `erase_rendered` path walks the elements and
                // builds a detached copy.
                //
                // `erase_rendered` cannot reach that conclusion on its own:
                // it is handed the raw MIR type, sees a `Type::TypeParam` it
                // cannot prove is `Unknown`, and misses its own
                // `List<Unknown>` fast path. The predicate below is sound only
                // because these `arg{index}` bindings were declared under
                // `TypeSubstitution::erased()` (see `callback_arg_decls` at the
                // caller), which renders every type parameter as
                // `SmeltUnknown`.
                let given_ty = bound(*param_ty);
                let item_text = if self.erased_param_is_unknown_list(given_ty) {
                    self.carrier_format(
                        self.carrier()?,
                        format_args!(
                            "SmeltUnknown::Array(({arg_text}).into())",
                            arg_text = arg_text.delimited()
                        ),
                    )
                } else {
                    self.erase_rendered(&arg_text, given_ty)?.into_string()
                };
                statements.push(format!("smelt_call_args.push({item_text});"));
            }
        }
        Ok(RustExpr::atom(format!(
            "{{ let mut smelt_call_args = Vec::new(); {} smelt_call_args }}",
            statements.join(" ")
        )))
    }

    /// Whether `param_ty` is a list whose elements are `SmeltUnknown` once the
    /// erased substitution is applied.
    ///
    /// `Type::Unknown` is that outright; a `Type::TypeParam` is too, because
    /// `TypeSubstitution::erased()` renders every type parameter as
    /// `SmeltUnknown` regardless of what the enclosing item declares. Only use
    /// this where the surrounding declaration was itself rendered under that
    /// substitution — elsewhere a type parameter may stand for a concrete Rust
    /// generic, and treating it as `Unknown` would be wrong. The scope-aware
    /// question is [`Self::list_items_render_as_unknown`].
    fn erased_param_is_unknown_list(&self, param_ty: TypeId) -> bool {
        let Some(Type::List(item)) = self.mir.types.get(param_ty) else {
            return false;
        };
        match self.mir.types.get(*item) {
            Some(Type::Unknown) => true,
            // A type parameter the current function carries as a real Rust
            // generic is NOT erased in its bindings: an owned generic callback
            // (`Rc<dyn Fn(&T, f64, &SmeltList<T>) -> ..>` of a lifted async
            // function) hands its adapter `SmeltList<T>`, which has no
            // `Into<SmeltArray>`; `erase_rendered` erases it generically.
            Some(Type::TypeParam { name }) => !self.current_function_type_params().contains(name),
            _ => false,
        }
    }

    /// Return whether `Option<T>` stores erased values that can carry explicit
    /// JavaScript singleton tags.
    ///
    /// This is only true when the `Option`'s payload is still stored as an erased
    /// `SmeltUnknown` (a bare `unknown`, an unscoped type parameter, or an erased
    /// host union), because such a payload can itself hold a `SmeltUnknown::Null`
    /// / `SmeltUnknown::Undefined` singleton without collapsing the `Option`. A
    /// *concrete* union inner (`Optional(string | RegExp)` lowered to
    /// `Option<SmeltUnion…>`) does **not** qualify: the tagged enum has no arm for
    /// `undefined`, so wrapping an erased `undefined` in `Some(from_smelt_unknown(…))`
    /// would fabricate a bogus member and lose the `undefined`. Those must fall
    /// through to the nullish-guarded extraction so `null`/`undefined` become
    /// `None` (fixes remeda `truncate`'s `separator?: string | RegExp` default).
    /// Convert an `Option<source>` to an `Option<target>` inner value by inner
    /// value.
    ///
    /// A present ERASED value can itself be `null` or `undefined` (an element
    /// read off an `unknown[]` holding `null`), and in JavaScript that value
    /// is the absent case of a `T | null | undefined` slot. Mapping it through
    /// the inner conversion instead made `null` the empty string and an
    /// `undefined` record an empty record. So an erased source collapses its
    /// nullish values to `None`, unless the target's inner type keeps the
    /// erased singletons itself.
    pub(in crate::emitter) fn optional_value_map_expr(
        &self,
        value_text: &RustExpr,
        source_inner: TypeId,
        target_inner: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let mapped_value = self.rendered_at_type(
            &RustExpr::bound("smelt_value"),
            source_inner,
            target_inner,
            scope,
        )?;
        let is_erased = self.inner_holds_erased_nullish(source_inner);
        // `T | null | undefined`: the inner layer is the one that holds `null`,
        // so only `undefined` is the outer absence.
        if is_erased && matches!(self.mir.types.get(target_inner), Some(Type::Optional(..))) {
            return Ok(value_text.postfix(self.carrier_format(self.carrier()?, format_args!(
                ".and_then(|smelt_value| match smelt_value {{ SmeltUnknown::Undefined => None, smelt_value => Some({mapped_value}) }})", mapped_value = mapped_value.delimited()
            ))));
        }
        if is_erased && !self.optional_inner_preserves_erased_singletons(target_inner) {
            return Ok(value_text.postfix(self.carrier_format(self.carrier()?, format_args!(
                ".and_then(|smelt_value| match smelt_value {{ SmeltUnknown::Null | SmeltUnknown::Undefined => None, smelt_value => Some({mapped_value}) }})", mapped_value = mapped_value.delimited()
            ))));
        }
        Ok(value_text.postfix(format!(
            ".map(|smelt_value| {mapped_value})",
            mapped_value = mapped_value.delimited()
        )))
    }

    /// Whether a value of `ty` is stored erased (`SmeltUnknown`), and so can be
    /// a run-time `null` or `undefined`: `unknown`, an erased type parameter,
    /// or a union kept on the dynamic carrier. A concrete `SmeltUnion…` enum
    /// has no such arm.
    ///
    /// A type parameter that renders as a real Rust generic (a lifted `T`)
    /// is no carrier: its values are matched by type, not by tag.
    fn inner_holds_erased_nullish(&self, ty: TypeId) -> bool {
        self.concrete_union_members(ty).is_none()
            && self.has_dynamic_shape(ty)
            && self.renders_erased(ty).unwrap_or(true)
    }

    pub(in crate::emitter) fn optional_inner_preserves_erased_singletons(
        &self,
        inner: TypeId,
    ) -> bool {
        if self.concrete_union_members(inner).is_some() {
            return false;
        }
        self.has_dynamic_shape(inner)
    }

    /// Whether an optional's payload holds `null` as one of its own values: a
    /// bare `null`, or a union with a bare `null` arm.
    fn payload_admits_null(&self, inner: TypeId) -> bool {
        match self.mir.types.get(inner) {
            Some(Type::None(smelt_hir::Absence::Null)) => true,
            Some(Type::Union(items)) => items.iter().any(|item| {
                matches!(
                    self.mir.types.get(*item),
                    Some(Type::None(smelt_hir::Absence::Null))
                )
            }),
            _ => false,
        }
    }

    /// The cast of a union, or of one that may be absent, to an optional
    /// `target` over one of its arms: the arm, present, and an absent value as
    /// it is. `None` when the union has no such arm, or `target` tells other
    /// absences apart than the source does.
    pub(super) fn optional_union_cast_expr(
        &self,
        value: &RustExpr,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<RustExpr>, EmitError> {
        let peel = |ty| smelt_hir::type_normalize::peel_optional(&self.mir.types, ty);
        let (union, source_undefined, source_null) = peel(source);
        let (arm, undefined, null) = peel(target);
        if arm == target || self.concrete_union_members(union).is_none() {
            return Ok(None);
        }
        let absent = source_undefined || source_null;
        if absent && (source_undefined && source_null) != (undefined && null) {
            return Ok(None);
        }
        let held = if absent {
            RustExpr::bound("smelt_value")
        } else {
            value.clone()
        };
        let Some(arm_value) = self.project_union_value(&held, union, arm, scope)? else {
            return Ok(None);
        };
        let projected = arm_value.delimited();
        let both = undefined && null;
        Ok(Some(match (absent, both) {
            (false, false) => RustExpr::atom(format!("Some({projected})")),
            (false, true) => RustExpr::atom(format!("Some(Some({projected}))")),
            (true, false) => value
                .cloned_value()
                .postfix(format!(".map(|smelt_value| {projected})")),
            (true, true) => value.cloned_value().postfix(format!(
                ".map(|smelt_value| smelt_value.map(|smelt_value| {projected}))"
            )),
        }))
    }

    /// The cast of a value that can be absent in two ways to the same value
    /// that can be absent in one: what is left after a test rules out `null` or
    /// `undefined` (`v === null ? .. : v` for a `string | null | undefined`).
    /// `None` for any other pair of types, or when the payload is stored erased
    /// and may hold an absent value as a tag.
    fn single_absence_cast(
        &self,
        value: &RustExpr,
        source: TypeId,
        target: TypeId,
    ) -> Option<RustExpr> {
        let peel = |ty| smelt_hir::type_normalize::peel_optional(&self.mir.types, ty);
        let (payload, source_undefined, source_null) = peel(source);
        let (kept, undefined, null) = peel(target);
        let ruled_out = source_undefined && source_null && undefined != null;
        (ruled_out && payload == kept && !self.is_carrier_payload(payload, &self.render_scope()))
            .then(|| value.cloned_value().postfix(".flatten()"))
    }

    /// `value`, of a polymorphic class or absent, as its descendant `target` or
    /// absent: the same object, whose class is checked. `None` for any other pair
    /// of types.
    fn checked_downcast_expr(
        &self,
        value: &RustExpr,
        source: TypeId,
        target: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let peel = |ty| smelt_hir::type_normalize::peel_optional(&self.mir.types, ty);
        let (held, source_undefined, source_null) = peel(source);
        let (asked, undefined, null) = peel(target);
        let absences = (undefined, null);
        if (source_undefined, source_null) != absences || absences == (true, true) {
            return Ok(None);
        }
        let Some(classes) = self.downcast(held, asked) else {
            return Ok(None);
        };
        let downcast = self.write_downcast(&classes, asked)?;
        let checked = format!(
            "match {downcast} {{ Some(smelt_downcast) => smelt_downcast, None => panic!(\"a narrowed value is not an instance of its narrowed class\") }}"
        );
        Ok(Some(if undefined || null {
            value
                .cloned_value()
                .postfix(format!(".map(|smelt_struct_value| {checked})"))
        } else {
            RustExpr::atom(format!(
                "{{ let smelt_struct_value = {value_text}; {checked} }}",
                value_text = value.cloned_value().tight()
            ))
        }))
    }

    /// Whether `source` is a class above the class `target` and instances of both
    /// are plain values: one held as the base has every field there is.
    fn is_value_of_a_base(&self, source: TypeId, target: TypeId) -> bool {
        match (self.mir.types.get(source), self.mir.types.get(target)) {
            (Some(Type::Class { name: base, .. }), Some(Type::Class { name, .. })) => {
                base != name
                    && self.mir.has_class(*base)
                    && !self.is_reference_class_type(source)
                    && !self.is_reference_class_type(target)
                    && crate::classes::class_chain_contains(self.mir, *name, *base)
            }
            _ => false,
        }
    }

    /// `read`, what an object holds under its property `field`, at the type `target`: a value `target` does not have throws
    /// ([`smelt_mir::Rvalue::PropertyReadAt`]).
    pub(in crate::emitter) fn property_read_at(
        &self,
        read: &Operand,
        field: Symbol,
        target: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let held = self.operand_expr(read)?;
        if self.renders_erased(target)? {
            return Ok(held);
        }
        let present = RustExpr::path("smelt_present");
        let taken = self.extract_rendered(&present, target, &self.render_scope())?;
        Ok(RustExpr::atom(crate::stray_storage::held_text(
            self.mir,
            field,
            held.delimited(),
            target,
            taken.as_str(),
        )))
    }

    /// `value`, what a call answered, at the type `target` the checker claims for it
    /// ([`smelt_mir::Rvalue::ClaimedRead`]): an arm for each kind of value the type
    /// has, and a `TypeError` for the others. What `adds` to a number converts too.
    pub(in crate::emitter) fn claimed_read(
        &self,
        value: &Operand,
        target: TypeId,
        missing: Option<&str>,
        adds: bool,
    ) -> Result<RustExpr, EmitError> {
        let types = &self.mir.types;
        let (present, undefined, null) = peel_optional(types, target);
        let members = match types.get(present) {
            Some(Type::Union(members)) => members.as_slice(),
            _ => &[present],
        };
        let scope = self.render_scope();
        let (answer, is_owned) = self.claimed_answer(value)?;
        let mut arms = String::new();
        for member in members {
            let Some(kind) = self.primitive_kind(*member) else {
                return Err(EmitError::new("a claimed type is made of primitives"));
            };
            let held = match kind {
                _ if is_owned => "smelt_value",
                "Number" | "Bool" => "*smelt_value",
                _ => "smelt_value.clone()",
            };
            let read = RustExpr::atom(held);
            let taken = self.rendered_at_type(&read, *member, target, &scope)?;
            arms.push_str(&format!(
                "SmeltUnknown::{kind}(smelt_value) => {}, ",
                taken.delimited()
            ));
        }
        for (admitted, absence) in [
            (undefined, smelt_hir::Absence::Undefined),
            (null, smelt_hir::Absence::Null),
        ] {
            if admitted {
                let absent = self.absent_value_at(target, absence)?;
                arms.push_str(&format!(
                    "SmeltUnknown::{absence:?} => {}, ",
                    absent.delimited()
                ));
            }
        }
        if types.get(target) == Some(&Type::Bool) {
            // Most places that ask for a boolean only test it: `filter((o) => get(o, k))`.
            arms.push_str("SmeltUnknown::Null | SmeltUnknown::Undefined => false, ");
        } else if adds {
            let held = if is_owned {
                "smelt_value"
            } else {
                "*smelt_value"
            };
            arms.push_str(&format!("SmeltUnknown::Null => 0.0, SmeltUnknown::Undefined => f64::NAN, SmeltUnknown::Bool(smelt_value) => f64::from(u8::from({held})), "));
        } else if let Some(message) = missing.filter(|_| !undefined) {
            arms.push_str(&format!(
                "SmeltUnknown::Undefined => smelt_throw_builtin_error(\"TypeError\", {message:?}.to_owned()), "
            ));
        }
        Ok(RustExpr::atom(format!(
            "match {} {{ {arms}smelt_other => smelt_refuse_claim({:?}, {}smelt_other) }}",
            answer.delimited(),
            self.js_type_name(target),
            if is_owned { "&" } else { "" },
        )))
    }

    /// The variant of the erased value that holds a primitive of type `ty`.
    fn primitive_kind(&self, ty: TypeId) -> Option<&'static str> {
        let held = self.mir.types.get(ty)?;
        [
            (Type::Float, "Number"),
            (Type::Bool, "Bool"),
            (Type::String, "String"),
            (Type::BigInt, "BigInt"),
        ]
        .into_iter()
        .find_map(|(primitive, kind)| (primitive == *held).then_some(kind))
    }

    /// `found`, what looking for `sought` among the items or the keys of `collection`
    /// answers, and `absent` where `sought` is an erased value of none of their types:
    /// converted to one of them, `undefined` would be found as the `NaN` of a list.
    pub(in crate::emitter) fn where_sought(
        &self,
        collection: &Operand,
        sought: &Operand,
        found: RustExpr,
        absent: &RustExpr,
    ) -> Result<RustExpr, EmitError> {
        let types = &self.mir.types;
        let own = match types.get(self.operand_ty(collection)?) {
            // A property is found by the text of whatever names it.
            Some(Type::Dict(key, _)) if types.get(*key) == Some(&Type::String) => return Ok(found),
            Some(Type::List(own) | Type::Set(own) | Type::Dict(own, _) | Type::JsMap(own, _)) => {
                *own
            }
            _ => return Ok(found),
        };
        if !is_checked_at_once(types, own) || !self.renders_erased(self.operand_ty(sought)?)? {
            return Ok(found);
        }
        let (present, undefined, null) = peel_optional(types, own);
        let members = match types.get(present) {
            Some(Type::Union(members)) => members.as_slice(),
            _ => &[present],
        };
        let kinds = members
            .iter()
            .filter_map(|member| self.primitive_kind(*member));
        let absences = [(undefined, "Undefined"), (null, "Null")]
            .into_iter()
            .filter(|(is_held, _)| *is_held);
        let patterns = kinds
            .map(|kind| format!("SmeltUnknown::{kind}(_)"))
            .chain(absences.map(|(_, kind)| format!("SmeltUnknown::{kind}")))
            .collect::<Vec<_>>();
        Ok(RustExpr::atom(format!(
            "{{ if matches!({}, {}) {{ {} }} else {{ {} }} }}",
            self.operand_borrow_expr(sought)?.looked_at().delimited(),
            patterns.join(" | "),
            found.tight(),
            absent.tight()
        )))
    }

    /// An asserted cast of an erased value to `target`, then to the destination.
    pub(in crate::emitter) fn unknown_cast_expr(
        &self,
        unknown_value: &Operand,
        target: TypeId,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let source = self.operand_ty(unknown_value)?;
        let value_text = self.operand_expr(unknown_value)?;
        if let Some(collected) = self.generator_items_expr(&value_text, source, target)? {
            return self.rendered_at_type(&collected, target, dest_ty, &self.render_scope());
        }
        if let Some(projected) =
            self.project_union_value(&value_text, source, target, &self.render_scope())?
        {
            return self.rendered_at_type(&projected, target, dest_ty, &self.render_scope());
        }
        if let Some(projected) =
            self.optional_union_cast_expr(&value_text, source, target, &self.render_scope())?
        {
            return self.rendered_at_type(&projected, target, dest_ty, &self.render_scope());
        }
        if let Some(present) = self.single_absence_cast(&value_text, source, target) {
            return self.rendered_at_type(&present, target, dest_ty, &self.render_scope());
        }
        // To anything else an optional union converts as it does in any other
        // slot of the target's type.
        if let Some(Type::Optional(..)) = self.mir.types.get(source)
            && let (present, ..) = smelt_hir::type_normalize::peel_optional(&self.mir.types, source)
            && self.concrete_union_members(present).is_some()
        {
            let converted = self.value_at_type(unknown_value, target)?;
            return self.rendered_at_type(&converted, target, dest_ty, &self.render_scope());
        }
        // A value of a polymorphic class cast to one of its descendants (a
        // Python read narrowed by `isinstance`) is the checked downcast of the
        // same object, never an extraction from an erased value.
        if let Some(checked) = self.checked_downcast_expr(&value_text, source, target)? {
            return self.rendered_at_type(&checked, target, dest_ty, &self.render_scope());
        }
        if self.is_value_of_a_base(source, target)
            && let Some(step) = self.record_step(source, target, &self.render_scope())?
        {
            let ends = (source, target);
            let rebuilt = self.write_record_step(step, &value_text, ends, &self.render_scope())?;
            return self.rendered_at_type(&rebuilt, target, dest_ty, &self.render_scope());
        }
        let cast_text = if self.renders_erased(target)? {
            self.erase(unknown_value)?
        } else {
            let extracted = self.extract(unknown_value, target, &self.render_scope())?;
            // An extraction is an owned value at `target`: read there, it is
            // done. Re-rendering it as a same-type function copied the
            // freshly unwrapped callback a second time.
            if target == dest_ty {
                return Ok(extracted);
            }
            extracted
        };
        self.rendered_at_type(&cast_text, target, dest_ty, &self.render_scope())
    }
}

/// The closure name a container extraction binds its item conversion to. The
/// value it reads can be the `smelt_item` of a walk over a list.
pub(super) const SHARED_ITEM: &str = "smelt_to_item";

/// An item conversion that a container extraction spells in several arms.
///
/// `List` extraction converts its items in seven arms (array, string, byte
/// buffer, `arguments`, Map, Set, iterator) and a string-keyed `Dict` in
/// three, so a nested container spelled inline costs `arms^depth` text: a
/// record type nested eight levels deep (ts-pattern's `nesting` test) grew
/// past 12 GB while rendering. A large conversion is therefore bound once as
/// a closure, `let smelt_to_item = |value: SmeltUnknown| ..;`, and each arm calls
/// it, which keeps the text linear in the depth. A small one stays inline,
/// where it costs less than the binding and keeps the common output as it was.
pub(super) struct SharedItemConversion {
    /// The conversion of an erased `value` to the item type.
    item: RustExpr,
    /// Whether the conversion is bound once instead of spelled per arm.
    bound: bool,
}

impl SharedItemConversion {
    /// Above this many bytes an item conversion is bound once.
    const INLINE_LIMIT: usize = 512;

    /// Decide how `item` (a conversion reading the erased `value`) is spelled.
    pub(super) fn new(item: RustExpr) -> Self {
        let bound = item.as_str().len() > Self::INLINE_LIMIT;
        Self { item, bound }
    }

    /// The `let` binding, when the conversion is bound once.
    pub(super) fn binding(&self) -> Option<String> {
        self.bound.then(|| {
            format!(
                "let {SHARED_ITEM} = |smelt_value: SmeltUnknown| {};",
                self.item.delimited()
            )
        })
    }

    /// The text each arm spells for one item: the inline conversion, or a call
    /// of the bound closure.
    pub(super) fn use_text(&self) -> &str {
        if self.bound {
            "smelt_to_item(smelt_value)"
        } else {
            self.item.as_str()
        }
    }

    /// `container`, preceded by the binding its arms call when there is one.
    pub(super) fn wrap(&self, container: RustExpr) -> RustExpr {
        match self.binding() {
            Some(binding) => RustExpr::atom(format!(
                "{{ {binding} {container} }}",
                container = container.delimited()
            )),
            None => container,
        }
    }
}

/// What an untyped container becomes when a typed one is built from it while an
/// argument of a method is converted (`smelt_adopt_containers`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::emitter) enum ContainerAdoption {
    /// The program converts no such argument.
    None,
    /// A view of the typed container (`smelt_adopt_list`).
    View,
    /// Its elements do not convert both ways, so nothing can view them: the
    /// typed container is a copy, which the runtime refuses where the method
    /// would write it.
    Refused,
}

/// Emits the ONE arm set that rebuilds a typed `SmeltList` from an erased value.
///
/// Every element type funnels through here, so the set of sources a lowering
/// accepts does not depend on which element type it happens to carry. It used to:
/// the `SmeltUnknown`-element and `String`-element forms iterated a source string
/// into characters while the general form panicked on one, so the same JavaScript
/// value converted fine in `groupBy`'s adapter and blew up in `map`'s. The arms
/// mirror what JavaScript's iteration protocol accepts: nullish (an empty list by
/// design, not as `Array.from` does), an array, a string (by character), a host byte
/// buffer, an `arguments` object, a `Map`/`Set`, and finally any object exposing
/// `Symbol.iterator`.
///
/// `item_text` converts one erased element bound to `value`; `None` means the
/// element type IS `SmeltUnknown`, so elements pass through unconverted.
/// `char_text` converts one `char` bound to `ch` for the string arm.
///
/// # Why the array arm aliases when `item_text` is `None`
///
/// A JavaScript array is a reference value, and `SmeltList<SmeltUnknown>` and
/// `SmeltArray` model that identically: an `id` plus a *shared*
/// `Rc<RefCell<Vec<SmeltUnknown>>>`. When no element conversion is needed the
/// two representations are byte-identical, so extracting an erased array into a
/// typed list is a re-wrap of the SAME array, not the construction of a new one.
/// Rebuilding the element vector (`values.into_vec()` into a fresh `Rc`) kept
/// the `id` but detached the storage, producing a half reference: a stale
/// snapshot wearing the live array's identity. A write through the typed handle
/// — `arr.push(x)` inside a callback that received the array being iterated —
/// then went to a dead copy and was invisible through the erased value, even
/// though JavaScript says both names denote one object.
///
/// It is also where the time went. Every crossing of an erased boundary paid an
/// O(n) memcpy plus n `SmeltUnknown` clones and n drops; a library that routes
/// each call through a runtime dispatcher (so the boundary is crossed once per
/// callback invocation) turned an O(n) operation into O(n^2).
///
/// When `item_text` is `Some(..)` the elements genuinely have to be converted,
/// so the typed list has a buffer of its own, linked to the array's
/// (`crate::list_links`): a write through either is one write. Only an element
/// no link carries is copied, keeping `values.id`.
/// Every non-array arm builds a list that did not exist in the source program,
/// so it mints a fresh identity through `SmeltList::new`.
///
/// `link` is how an erased array becomes the typed list's other view
/// (`FunctionEmitter::erased_array_link`); without one it is copied.
/// `adoption` says what the array becomes while the untyped container it is, or
/// is in, is converted as the argument of a method. `placed` converts, for a
/// list that stores a tuple, the element at `smelt_index` of an array
/// ([`FunctionEmitter::placed_items`]).
pub(super) fn erased_to_list_expr(
    text: &RustExpr,
    item_text: Option<&str>,
    char_text: &RustExpr,
    link: Option<&ErasedArrayLink>,
    adoption: ContainerAdoption,
    placed: Option<&str>,
) -> RustExpr {
    erased_to_bounded_list_expr(text, item_text, char_text, None, link, (adoption, placed))
}

/// What linking an erased array to a typed list takes beside the item
/// conversion (`smelt_typed_array_list`).
pub(in crate::emitter) struct ErasedArrayLink {
    /// The erasure of one element, an expression of `smelt_value`.
    pub(in crate::emitter) erase: RustExpr,
}

impl ErasedArrayLink {
    /// The erased array `array` (an array, or a list of erased elements) at the
    /// typed element, each item converted by `item`, an expression of
    /// `smelt_value`, or by `placed`, one of `smelt_index` too.
    pub(in crate::emitter) fn list_expr(
        &self,
        array: &str,
        item: &str,
        placed: Option<&str>,
    ) -> String {
        let (index, converted) = placed.map_or(("_", item), |at_index| ("smelt_index", at_index));
        format!(
            "smelt_typed_array_list({array}, move |{index}, smelt_value| {{ {converted} }}, |smelt_value| {erase})",
            erase = self.erase.delimited()
        )
    }
}

/// [`erased_to_list_expr`] reading at most `limit` items of an iterator.
///
/// Only the iterator-protocol arm is bounded: it is the one source whose
/// stepping is observable (a generator runs code between items, and an
/// infinite one never ends), so it is stepped exactly `limit` times, as array
/// destructuring steps it. Every other arm already holds its items, and the
/// caller indexes only the first `limit`.
pub(in crate::emitter) fn erased_to_bounded_list_expr(
    text: &RustExpr,
    item_text: Option<&str>,
    char_text: &RustExpr,
    limit: Option<usize>,
    link: Option<&ErasedArrayLink>,
    (adoption, placed): (ContainerAdoption, Option<&str>),
) -> RustExpr {
    // `text` is usually already an owned temporary (an operand render clones the local
    // it reads), so take an owned copy rather than deep-copying it a second time.
    let smelt_owned_text = text.cloned_value();
    // Converts a `Vec<SmeltUnknown>`-producing expression into the element type,
    // then wraps it in a list with a FRESH JS reference identity. Only the array
    // arm has a source identity to carry over.
    let convert = |elements: &str| match item_text {
        None => format!("SmeltList::new({elements})"),
        Some(item) => format!(
            "SmeltList::new({elements}.into_iter().map(|smelt_value| {item}).collect::<Vec<_>>())"
        ),
    };
    let array_arm = match item_text {
        // The aliasing re-wrap: same identity, same buffer, no copy.
        None => "SmeltList::with_storage(smelt_values.id(), smelt_values.storage())".to_owned(),
        // The same array at another element type: the two are linked.
        Some(item) if let Some(array_link) = link => {
            array_link.list_expr("smelt_values", item, placed)
        }
        // A live view of a typed list of this element type is that list
        // itself (`SmeltLiveList`); anything else is converted element-wise.
        Some(item) => {
            const SOURCE: &str = "let smelt_source = smelt_values.clone(); ";
            let (source, built) = match adoption {
                ContainerAdoption::None => ("", "smelt_list"),
                ContainerAdoption::View => (SOURCE, "smelt_source.smelt_adopt_list(smelt_list)"),
                ContainerAdoption::Refused => ("", "smelt_refuse_copied_argument(); smelt_list"),
            };
            let items = placed.map_or_else(
                || format!("map(|smelt_value| {item})"),
                |at_index| format!("enumerate().map(|(smelt_index, smelt_value)| {at_index})"),
            );
            format!(
                "match smelt_values.live_list() {{ Some(smelt_live) => smelt_live, None => {{ {source}let smelt_list_id = smelt_values.id(); let smelt_list = SmeltList::with_id(smelt_list_id, smelt_values.into_iter().{items}.collect::<Vec<_>>()); smelt_array_props_adopt(smelt_list_id, &smelt_list.storage()); {built} }} }}"
            )
        }
    };
    // A string iterates by code point; each `ch` is the `JsString` of one.
    let string_arm = format!(
        "SmeltList::new(smelt_value.code_point_strings().into_iter().map(|smelt_ch| {char_text}).collect::<Vec<_>>())",
        char_text = char_text.delimited()
    );
    let object_arm = convert(&limit.map_or_else(
        || "smelt_object_items(&smelt_value, usize::MAX)".to_owned(),
        |count| format!("smelt_object_items(&smelt_value, {count})"),
    ));
    RustExpr::atom(format!(
        "{{ let smelt_src = {smelt_owned_text}.into_smelt_unknown(); \
         match smelt_src {{ \
         SmeltUnknown::Null | SmeltUnknown::Undefined => SmeltList::new(Vec::new()), \
         SmeltUnknown::Array(smelt_values) => {array_arm}, \
         SmeltUnknown::String(smelt_value) => {string_arm}, \
         SmeltUnknown::Object(smelt_value) => {object_arm}, \
         _ => smelt_throw_not_iterable(\"value\") }} }}",
        smelt_owned_text = smelt_owned_text.tight()
    ))
}

impl FunctionEmitter<'_> {
    /// Extraction at an optional type.
    ///
    /// `absence` is the optional's own absent value: an erased value holding
    /// that tag is the slot's `None`. A slot that admits both absences
    /// (`Option<Option<T>>`, `undefined` outside) puts each tag on its own
    /// layer.
    pub(super) fn extract_optional(
        &self,
        text: &RustExpr,
        inner: TypeId,
        absence: smelt_hir::Absence,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        if let Some(&Type::Optional(base, smelt_hir::Absence::Null)) = self.mir.types.get(inner)
            && absence == smelt_hir::Absence::Undefined
        {
            let base_text =
                self.extract_present(&RustExpr::bound("smelt_optional_source"), base, scope)?;
            return Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "match smelt_unknown_absences({text}) {{ None => None, Some(None) => Some(None), Some(Some(smelt_optional_source)) => Some(Some({base_text})) }}",
                text = text.delimited(),
                base_text = base_text.delimited()
            ))));
        }
        if absence == smelt_hir::Absence::Null
            && self.optional_inner_preserves_erased_singletons(inner)
        {
            // A `T | null` over an erased payload: `null` is the slot's
            // `None`; an `undefined` stays a present value of `T`. The tag
            // test is the runtime narrowing of an erased value its
            // `undefined` and nullish siblings below perform, spelled
            // through the same family of prelude helpers.
            let inner_text =
                self.extract_present(&RustExpr::bound("smelt_optional_source"), inner, scope)?;
            return Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "{{ let smelt_optional_source = {text}; if smelt_unknown_is_null(&smelt_optional_source) {{ None }} else {{ Some({inner_text}) }} }}",
                text = text.delimited(),
                inner_text = inner_text.delimited()
            ))));
        }
        if self.optional_inner_preserves_erased_singletons(inner)
            || (absence == smelt_hir::Absence::Undefined && self.payload_admits_null(inner))
        {
            // The slot keeps an explicit `null` as a present
            // `Some(SmeltUnknown::Null)`, but `undefined` IS the absent
            // case: `None`, as every other producer of such a slot
            // spells it (a missing record key reads `None`). Wrapping
            // it in `Some` made an absent erased property read present
            // (`!!(value as { then?: Function })?.then` on a number).
            // A payload that itself holds `null` (`null | undefined`'s
            // `Option<JsNull>`) splits the same way: a loose nullish test
            // read an erased `null` as the slot's `undefined`.
            if text.is_trivial_place() {
                let inner_text = self.extract_present(text, inner, scope)?;
                return Ok(RustExpr::loose(format!(
                    "if smelt_unknown_is_undefined({}) {{ None }} else {{ Some({inner_text}) }}",
                    text.borrowed_value().delimited(),
                    inner_text = inner_text.delimited()
                )));
            }
            let inner_text =
                self.extract_present(&RustExpr::bound("smelt_optional_source"), inner, scope)?;
            return Ok(RustExpr::atom(format!(
                "{{ let smelt_optional_source = {text}; if smelt_unknown_is_undefined(&smelt_optional_source) {{ None }} else {{ Some({inner_text}) }} }}",
                text = text.delimited(),
                inner_text = inner_text.delimited()
            )));
        }
        // The nullish guard and the `Some(...)` arm both read the source,
        // so a side-effecting `text` (e.g. an erased `.call(..)` that
        // consumes its argument list) would be evaluated twice and move
        // its inputs. Bind non-trivial sources to a single temporary so
        // the value is produced exactly once; a bare identifier is cheap
        // to re-read and keeps generated output stable.
        if text.is_trivial_place() {
            let inner_text = self.extract_present(text, inner, scope)?;
            return Ok(RustExpr::loose(format!(
                "if smelt_unknown_is_nullish({}) {{ None }} else {{ Some({inner_text}) }}",
                text.borrowed_value().delimited(),
                inner_text = inner_text.delimited()
            )));
        }
        let inner_text =
            self.extract_present(&RustExpr::bound("smelt_optional_source"), inner, scope)?;
        Ok(RustExpr::atom(format!(
            "{{ let smelt_optional_source = {text}; if smelt_unknown_is_nullish(&smelt_optional_source) {{ None }} else {{ Some({inner_text}) }} }}",
            text = text.delimited(),
            inner_text = inner_text.delimited()
        )))
    }

    /// Extraction at a function type.
    pub(super) fn extract_function(
        &self,
        target: TypeId,
        function: &FunctionType,
        scope: &RenderScope,
        smelt_owned_text: &RustExpr,
    ) -> Result<RustExpr, EmitError> {
        self.extract_function_in(
            target,
            function,
            &scope.substitution(),
            function.return_ty,
            scope,
            smelt_owned_text,
        )
    }

    /// Extraction of an erased value at a callee's DECLARED callback type
    /// under a call site's bindings (`function` is `target`'s function type).
    ///
    /// The declaration decides the callable's ABI (which parameters it takes
    /// by reference, `&T`), the bindings decide its types: an erased method
    /// value handed to `new ValueSetter<Value>(.., this.set, ..)` becomes a
    /// `Rc<dyn Fn(&mut SmeltDate, Flags, &f64)>` inside `YearParser`'s copy,
    /// which extracting at the substituted type (`f64` by value) or at the
    /// declared one without bindings (`&SmeltUnknown`) both miss (E0308).
    pub(in crate::emitter) fn extract_function_with_bindings(
        &self,
        text: &RustExpr,
        target: TypeId,
        function: &FunctionType,
        bindings: &CalleeTypeParamBindings,
    ) -> Result<RustExpr, EmitError> {
        let caller_scope = self.current_function_type_params();
        let substitution = callee_substitution(&caller_scope, Some(bindings));
        let return_target = crate::generic_bindings::substituted_type_id_interning(
            self.mir,
            function.return_ty,
            bindings,
        )
        .unwrap_or(function.return_ty);
        let owned = text.cloned_value();
        self.extract_function_in(
            target,
            function,
            &substitution,
            return_target,
            &self.render_scope(),
            &owned,
        )
    }

    /// The typed function `text`, an erased value, was made from, else one that
    /// throws when called: for a function whose result no conversion makes from
    /// an erased value (a generator).
    pub(in crate::emitter) fn restored_function(
        &self,
        text: &RustExpr,
        target: TypeId,
        function: &FunctionType,
    ) -> Result<RustExpr, EmitError> {
        let scope = self.render_scope();
        let substitution = scope.substitution();
        let target_text = self.rust_type(target, false, &substitution)?.into_string();
        let params = self
            .callback_arg_decls(function, &substitution, MutablePrefix::Apply)?
            .join(", ");
        Ok(RustExpr::atom(format!(
            "match &{text} {{ SmeltUnknown::Function(smelt_function) => smelt_restore_function_origin::<{target_text}>(smelt_function), _ => None }}.unwrap_or_else(|| ::std::rc::Rc::new(move |{params}| smelt_value_not_callable()))",
            text = text.delimited()
        )))
    }

    /// [`Self::extract_function`] with its rendering environment explicit:
    /// `substitution` spells the callable's type and parameters, the result
    /// is extracted at `return_target` in `scope`.
    fn extract_function_in(
        &self,
        target: TypeId,
        function: &FunctionType,
        substitution: &TypeSubstitution<'_>,
        return_target: TypeId,
        scope: &RenderScope,
        smelt_owned_text: &RustExpr,
    ) -> Result<RustExpr, EmitError> {
        if self.is_erased_unknown_rest_function(function) && !function.may_throw {
            let length = function
                .required_params
                .unwrap_or_else(|| function.rest.unwrap_or(function.params.len()));
            // The struct's callback wraps the erased function, and is linked
            // to its identity: a function stored through an erased-rest slot
            // (`const box: Box = { f: plain }`) is still `plain`, so
            // `box.f === plain` holds as in JavaScript.
            // Reading a value that holds no function is legal; only calling
            // it throws, so the adapter answers a callable that does.
            let default_callback = "SmeltErasedFunction { callback: ::std::rc::Rc::new(move |_smelt_args: Vec<SmeltUnknown>| smelt_value_not_callable()), length: 0.0, object: None }";
            return Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "{{ let smelt_value = {smelt_owned_text}; let smelt_function = match &smelt_value {{ SmeltUnknown::Function(smelt_function) => Some(smelt_function.clone()), SmeltUnknown::Object(smelt_object) => match smelt_object.get(\"{SMELT_CALL}\") {{ Some(SmeltUnknown::Function(smelt_function)) => Some(smelt_function), _ => None }}, _ => None }}; if let Some(smelt_function) = smelt_function {{ let smelt_origin_identity = smelt_canonical_function_identity(&smelt_function); let smelt_erased_callback: ::std::rc::Rc<dyn Fn(Vec<SmeltUnknown>) -> SmeltUnknown> = ::std::rc::Rc::new(move |smelt_args: Vec<SmeltUnknown>| (smelt_function)(smelt_args).unwrap_or_else(|smelt_error| smelt_panic_throw(smelt_error))); smelt_link_function_identity_key(&smelt_erased_callback, smelt_origin_identity); SmeltErasedFunction {{ callback: smelt_erased_callback, length: smelt_function_length_or(&smelt_value, {length}.0), object: match smelt_value {{ SmeltUnknown::Object(smelt_object) => Some(smelt_object), _ => None }} }} }} else {{ {default_callback} }} }}", smelt_owned_text = smelt_owned_text.delimited()
            ))));
        }
        // The callback slot and its return type render in `scope`, the
        // same environment the return value is extracted in below, so a
        // type parameter the scope spells (a generic union enum's own
        // parameter inside its `from_smelt_unknown`) stays spelled.
        let target_text = self.rust_type(target, false, substitution)?.into_string();
        let rendered_return = self.rust_type(function.return_ty, false, substitution)?;
        let return_ty = rendered_return.as_str();
        // The adapter closure is cast to `target_text`, so its
        // PARAMETER types render in the same `scope`: a parameter the
        // scope spells (`&T`) must be bound as `&T`, or the closure
        // does not coerce to the slot (E0631). Each argument is then
        // erased through `IntoSmeltUnknown`, which every spelled
        // parameter's bound provides.
        let params = self
            .callback_arg_decls(function, substitution, MutablePrefix::Apply)?
            .join(", ");
        let args = self.unknown_function_call_args_expr(function, substitution)?;
        let call_text = if function.may_throw {
            format!("(smelt_function)({args})?", args = args.delimited())
        } else {
            format!(
                "(smelt_function)({args}).unwrap_or_else(|smelt_error| smelt_panic_throw(smelt_error))",
                args = args.delimited()
            )
        };
        let converted_return_text = if let Some(Type::Future(item)) =
            self.mir.types.get(return_target)
        {
            drop(self.rendered_type(*item)?);
            // JavaScript `await` flattens promise chains: an erased
            // callable adapted to a promise-returning signature may
            // itself return an erased promise (e.g. a Vitest
            // `mockResolvedValue`/`mockRejectedValue` mock, or an erased
            // async function), and awaiting the adapter must resolve —
            // or reject as `Err` — through that inner promise instead of
            // stringifying/extracting the promise value itself.
            // `SmeltFuture::from_erased` answers that same promise seen at the
            // declared item type, so its reactions run in the turn the
            // callable's own promise gives them, and a promise already
            // fulfilled with any other value.
            let converted_item =
                self.extract_rendered(&RustExpr::bound("smelt_flattened"), *item, scope)?;
            self.carrier_format(self.carrier()?, format_args!(
                "SmeltFuture::from_erased((smelt_result).into_smelt_unknown(), move |smelt_flattened| Ok::<_, {ERROR_BOX}>({converted_item}))", converted_item = converted_item.delimited()
            ))
        } else if rendered_return.shape() == RustShape::Erased {
            "smelt_result".to_owned()
        } else {
            self.extract_rendered(&RustExpr::bound("smelt_result"), return_target, scope)?
                .into_string()
        };
        let return_text = if function.may_throw {
            format!("Ok::<_, {ERROR_BOX}>({converted_return_text})")
        } else {
            converted_return_text
        };
        // Reading a value that holds no function is legal; only calling it
        // throws, so the adapter answers a callable that does.
        let default_callback = format!(
            "{{ let smelt_not_callable: {target_text} = ::std::rc::Rc::new(move |{params}| -> {return_ty} {{ smelt_value_not_callable() }}); smelt_not_callable }}"
        );
        // A callable OBJECT whose `__smelt_call` is the erasure of a
        // typed callable restores that callable, and the object is then
        // recorded against the restored callback so erasing it again
        // answers the object with its properties. Recorded against the
        // restored callable ITSELF, the entry would own a path back to
        // its own key (object -> `__smelt_call` adapter -> captured
        // origin) and could never be swept (`callable_registry`), so the
        // object is recorded against a fresh forwarding callable
        // instead: the same JavaScript function (it is linked to the
        // same identity below), and an allocation only the program holds.
        //
        // A fresh adapter of a plain erased FUNCTION records that function
        // as the one it narrows (`smelt_register_narrowed_callable`), so
        // erasing the adapter again answers the function itself: the typed
        // view is a type assertion, which changes nothing at run time. An
        // erased call through the re-erased value otherwise ran both
        // adapters, recovering the typed result and erasing it again, on
        // every call (remeda's prepared lazy functions, once per item). The
        // restored origin above records nothing: the erased function wraps
        // it, and an entry on it would keep its own key alive.
        let forwarded_args = (0..function.params.len())
            .map(|index| format!("smelt_arg{index}"))
            .collect::<Vec<_>>()
            .join(", ");
        Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
            "{{ let smelt_source_value = {smelt_owned_text}; let smelt_function = match &smelt_source_value {{ SmeltUnknown::Function(smelt_function) => Some(smelt_function.clone()), SmeltUnknown::Object(smelt_object) => match smelt_object.get(\"{SMELT_CALL}\") {{ Some(SmeltUnknown::Function(smelt_function)) => Some(smelt_function), _ => None }}, _ => None }}; if let Some(smelt_function) = smelt_function {{ let smelt_origin_identity = smelt_canonical_function_identity(&smelt_function); let smelt_callback: {target_text} = if let Some(smelt_original) = smelt_restore_function_origin::<{target_text}>(&smelt_function) {{ if matches!(smelt_source_value, SmeltUnknown::Object(_)) {{ ::std::rc::Rc::new(move |{params}| (smelt_original)({forwarded_args})) }} else {{ smelt_original }} }} else {{ let smelt_adapter: {target_text} = ::std::rc::Rc::new(move |{params}| -> {return_ty} {{ let smelt_result = {call_text}; {return_text} }}); if matches!(smelt_source_value, SmeltUnknown::Function(_)) {{ smelt_register_narrowed_callable(&smelt_adapter, smelt_source_value.clone()); }} smelt_adapter }}; smelt_register_callable_object(&smelt_callback, smelt_source_value); smelt_link_function_identity_key(&smelt_callback, smelt_origin_identity); smelt_callback }} else {{ {default_callback} }} }}", smelt_owned_text = smelt_owned_text.delimited()
        ))))
    }

    /// Extraction at an integer.
    pub(super) fn extract_int(&self, smelt_owned_text: &RustExpr) -> Result<RustExpr, EmitError> {
        Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
            "match {looked_at} {{ {smelt_boxed_arm}SmeltUnknown::Number(smelt_value) => *smelt_value as i64, SmeltUnknown::Object(smelt_value) => match smelt_value.get(\"{SMELT_DATE}\") {{ Some(SmeltUnknown::Number(smelt_value)) => smelt_value as i64, _ => 0_i64 }}, SmeltUnknown::String(smelt_value) => smelt_js_string_to_number(smelt_value) as i64, SmeltUnknown::Bool(smelt_value) => if *smelt_value {{ 1_i64 }} else {{ 0_i64 }}, {smelt_bigint_arm}SmeltUnknown::Null | SmeltUnknown::Undefined | SmeltUnknown::Symbol(_) | SmeltUnknown::Array(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_) => 0_i64 }}", smelt_boxed_arm = self.boxed_primitive_arm(bigint::TagReading::Integer), smelt_bigint_arm = self.optional_tag_arms(bigint::TagReading::Integer), looked_at = smelt_owned_text.looked_at().delimited()
        ))))
    }

    /// Extraction at a tuple.
    pub(super) fn extract_tuple(
        &self,
        smelt_owned_text: &RustExpr,
        items: &[TypeId],
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let items_text = items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let value = RustExpr::chain(self.carrier_format(
                    self.carrier()?,
                    format_args!(
                        "smelt_tuple_values.get({index}).cloned().unwrap_or(SmeltUnknown::Undefined)"
                    ),
                ))
                .owned();
                self.extract_rendered(&value, *item, scope)
            })
            .collect::<Result<Vec<_>, _>>()?
            .join(", ");
        let tuple_text = match items.len() {
            0 => crate::stdlib::empty_tuple(self.mir).to_owned(),
            1 => format!("({items_text},)"),
            _ => format!("({items_text})"),
        };
        Ok(RustExpr::loose(self.carrier_format(self.carrier()?, format_args!(
            "if let SmeltUnknown::Array(smelt_tuple_values) = {smelt_owned_text} {{ {tuple_text} }} else {{ panic!(\"unknown is not tuple\") }}", smelt_owned_text = smelt_owned_text.delimited()
        ))))
    }

    /// Extraction of a record from an erased object.
    pub(super) fn extract_object_record(
        &self,
        text: &RustExpr,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        // Converting to a record type while already converting to it:
        // a field reaches its own type (`swap(): Pair<T>`). Inlining
        // again would never end, so call the hoisted helper, which
        // `hoisted_record_conversion` reserves before rendering its
        // body. Answering `Default::default()` here dropped the inner
        // value (`p.swap()` read `0 0`).
        if self
            .conversions
            .record_conversion_stack
            .borrow()
            .contains(&target)
        {
            return match self.hoisted_record_conversion(text, target)? {
                Some(call) => Ok(RustExpr::from(call)),
                None => self.generated_record_from_unknown_expr(text, target),
            };
        }
        // Every conversion of a record type that has a module-level spelling
        // calls that type's hoisted helper, the nested ones too (a field of a
        // record being converted, a callable slot's result). Inlining the
        // nested ones copied each record's whole conversion into every record
        // that reaches it, which grows with the product of the reaching
        // paths: typed callable slots returning their own builder class
        // (`get: (..) => App` on an `App` whose every route method is such a
        // slot) made one helper hundreds of megabytes.
        //
        // Requirement: the call is the inlined conversion moved behind a
        // name, so runtime behaviour is the same (same field reads, same
        // missing-field and wrong-type errors, same identity reuse), the
        // emitted types are the same (the helper returns the record's own
        // type), and the output is smaller. The helper's body is
        // rendered with the expansion stack set aside, exactly as an
        // outermost conversion renders it, so it is the same text wherever it
        // is first reached; a type already being converted further out is
        // reached through its reserved helper, as the recursion arm above
        // does.
        let hoisted = {
            let _outer = helper_reservation::suspend(&self.conversions.record_conversion_stack);
            self.hoisted_record_conversion(text, target)?
        };
        if let Some(call) = hoisted {
            return Ok(RustExpr::chain(call));
        }
        match self.inline_record_conversion(text, target, scope)? {
            Some(conversion) => Ok(RustExpr::from(conversion)),
            None => self.generated_record_from_unknown_expr(text, target),
        }
    }
}
