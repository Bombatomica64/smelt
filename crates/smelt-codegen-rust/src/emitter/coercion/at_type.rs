//! The per-target arms of `value_at_type` and `rendered_at_type`.
//!
//! The seam's general entries (in `coercion.rs`) decide which family a
//! crossing belongs to; the arms here render it: an optional's absence layers,
//! a callable or list target, a same-container rebuild, a scalar widening, and a
//! container-to-container projection. Nested crossings re-enter through the
//! seam's verbs, never through a sibling adapter's internals.

use super::optional_step::OptionalStep;
use super::*;
use crate::rust::RustType;

impl FunctionEmitter<'_> {
    /// Render a collected container's target type so it names what the element
    /// mappers above it actually produce.
    ///
    /// The four map-and-collect arms in this module build each entry by coercing
    /// it to the target's key/value type, then annotate the `collect::<..>()`
    /// with the container type. Entries and annotation are two sides of ONE
    /// render position, so both are rendered under the same `scope`: whatever
    /// `scope` decided about a `Type::TypeParam` in the entries
    /// (`rendered_at_type`'s type-parameter arm, `extract_rendered`'s
    /// recovery arm) is what the turbofish spells.
    ///
    /// That is the whole of H42. Before it, this rendered under
    /// `TypeSubstitution::erased()` UNCONDITIONALLY — installed by H41a so the
    /// annotation would agree with the coercion path's own unconditional
    /// erasure — and the two still disagreed whenever an entry took the
    /// recovery path instead, because that path respected the lexical scope.
    /// The entries then carried `T` while the annotation said `SmeltUnknown`,
    /// which is the `E0277` the Hono router slice failed on. Narrowing the
    /// annotation ALONE to the lexical scope was measured and made things worse
    /// (the slice went from 15 errors to 27): no choice of substitution for one
    /// side can satisfy a rule the other side derives independently. Threading
    /// the scope is what removes the independence.
    ///
    /// On `SmeltUnknown`: this still writes `SmeltUnknown` into a turbofish
    /// wherever `scope` cannot spell the type parameter — a hoisted module-level
    /// item, or a callee the crate-wide generic-emission gate demoted to an
    /// erased signature. That is a genuine erased-interop boundary decided
    /// upstream of this function, and the annotation is only naming what the
    /// iterator really holds. Where the parameter IS spellable the entries keep
    /// it and so does this.
    pub(in crate::emitter) fn collected_container_type(
        &self,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<RustType, EmitError> {
        self.rust_type(target, false, &scope.substitution())
    }

    /// Whether an optional's payload `ty` is the erased value where `scope`
    /// renders it, so it can hold an absent value as a tag: `unknown`, a type
    /// parameter the position cannot spell, or a union or class stored erased.
    pub(in crate::emitter) fn is_carrier_payload(&self, ty: TypeId, scope: &RenderScope) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::TypeParam { name }) => !scope.spells(*name),
            _ => self.optional_inner_preserves_erased_singletons(ty),
        }
    }

    /// The rules of [`Self::value_at_type_in`] about a value at an optional
    /// slot or at a function type that read the operand itself: an element read,
    /// which keeps its own absence, and a function, whose closure is known.
    /// `None` leaves the operand to the conversion its types decide.
    pub(super) fn operand_at_optional_or_callable(
        &self,
        operand: &Operand,
        conversion: &Conversion,
        (source, target): (TypeId, TypeId),
        scope: &RenderScope,
    ) -> Result<Option<RustExpr>, EmitError> {
        match (self.mir.types.get(source), self.mir.types.get(target)) {
            (_, Some(Type::Optional(inner, _)))
                if !matches!(self.mir.types.get(source), Some(Type::Optional(..))) =>
            {
                // `last<T>(arr: T[]): T | undefined` answers `undefined` for an
                // empty array, not the element type's missing value.
                if let Some(read) = self.optional_element_read_expr(operand, *inner)? {
                    return Ok(Some(read));
                }
                // What is present in the slot is still the operand.
                let is_present = matches!(
                    conversion,
                    Conversion::Optional(OptionalStep::Present | OptionalStep::PresentConverted)
                ) || *conversion == Conversion::Recover
                    && self.is_present_erased_operand(operand, source, *inner);
                is_present
                    .then(|| {
                        let present = self.value_at_type_in(operand, *inner, scope)?;
                        Ok(RustExpr::chain(format!("Some({})", present.delimited())))
                    })
                    .transpose()
            }
            // An operand is a primary or postfix expression, so its cast needs
            // no parentheses of its own.
            (Some(Type::Int), Some(Type::Float)) => Ok(Some(RustExpr::cast(format!(
                "{} as f64",
                self.operand_expr(operand)?.as_cast_operand()
            )))),
            (Some(Type::Float), Some(Type::Int)) => Ok(Some(RustExpr::loose(format!(
                "({} as f64).trunc() as i64",
                self.operand_expr(operand)?.as_cast_operand()
            )))),
            (Some(Type::Function(_)), Some(Type::Function(_))) => {
                self.function_operand_at(operand, target).map(Some)
            }
            _ => Ok(None),
        }
    }

    /// Whether `operand`, an erased value of type `source`, is present in an
    /// optional slot of `payload`s that can hold its tag: a type parameter or a
    /// union is a value of the slot, whichever it is. An `unknown` and a
    /// property read may be absent, which only the tag says.
    fn is_present_erased_operand(
        &self,
        operand: &Operand,
        source: TypeId,
        payload: TypeId,
    ) -> bool {
        let is_absence = |arm: &TypeId| matches!(self.mir.types.get(*arm), Some(Type::None(_)));
        let may_be_absent = match self.mir.types.get(source) {
            Some(Type::Unknown) => true,
            Some(Type::Union(arms)) => arms.iter().any(is_absence),
            _ => false,
        };
        let is_field = operand
            .place()
            .is_some_and(|place| matches!(place, Place::Field { .. }));
        !may_be_absent
            && !is_field
            && (source == payload
                || self.has_dynamic_shape(payload)
                || matches!(self.mir.types.get(payload), Some(Type::Optional(..))))
    }

    /// A function operand at the function type `target`.
    fn function_operand_at(
        &self,
        operand: &Operand,
        target: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if let Some(declared) = self.declared_item_value(operand, target)? {
            return Ok(declared);
        }
        if let Some(adapter) = self.erased_rest_function_value(operand, target)? {
            return Ok(adapter);
        }
        if let Some(adapter) = self.function_shape_adapter(operand, target, false, None)? {
            return Ok(adapter);
        }
        let text = self.operand_expr(operand)?;
        let is_parameter = match operand {
            Operand::Copy(place) | Operand::Move(place) => {
                self.is_function_parameter_place(place)?
            }
            Operand::Const(_) => false,
        };
        if is_parameter || text.is_borrowed_callback() {
            return self.borrowed_function_handle_expr(&text, target);
        }
        Ok(text.cloned_value())
    }

    /// Whether a value of type `source` already has the Rust type of an optional
    /// slot's `payload`, so it is present there: a `File` for a `Blob | null`.
    /// An erased value is not, since it may hold an absence.
    pub(super) fn is_payload_value(
        &self,
        source: TypeId,
        payload: TypeId,
    ) -> Result<bool, EmitError> {
        Ok(!self.has_dynamic_shape(source)
            && !matches!(
                self.mir.types.get(source),
                Some(Type::Optional(..) | Type::None(_))
            )
            && self.rendered_type(source)? == self.rendered_type(payload)?)
    }

    /// Wrap a function value into a callable-interface record.
    ///
    /// A callable interface (`interface Use { (h: H): App; (p: string, h: H):
    /// App }`) is emitted as a record whose synthetic `__smelt_call` slot holds
    /// the implementation; assigning a function to it (`this.use = (arg1,
    /// ...handlers) => ..`, Hono's `HonoBase` constructor) stores that function
    /// in the slot. Without this the coercion found no adapter and emitted the
    /// record's `Default::default()`, so every later `app.use(..)` called an
    /// inert default and did nothing.
    ///
    /// Declines (`None`) unless `source` is a function type and `target` is a
    /// record carrying `__smelt_call`. A member the interface requires is one
    /// the program assigns after the assertion (`const c = f as Chain; c.value
    /// = 1`): until then it holds what a record without it does.
    ///
    /// With the `operand` at hand the slot takes it as any function-typed place
    /// does, so the adapter still knows the closure and its length. A `target`
    /// that may be absent holds the record as a present value.
    pub(in crate::emitter) fn callable_interface_from_function_expr(
        &self,
        operand: Option<&Operand>,
        value_text: &RustExpr,
        (source, target): (TypeId, TypeId),
        scope: &RenderScope,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !matches!(self.mir.types.get(source), Some(Type::Function(_))) {
            return Ok(None);
        }
        if let Some(&Type::Optional(present, _)) = self.mir.types.get(target) {
            let record = self.callable_interface_from_function_expr(
                operand,
                value_text,
                (source, present),
                scope,
            )?;
            return Ok(record.map(|value| RustExpr::atom(format!("Some({})", value.delimited()))));
        }
        let Some(Type::Class { name, args }) = self.mir.types.get(target) else {
            return Ok(None);
        };
        let Some((fields, call_slot_ty)) = self.call_slot(target)? else {
            return Ok(None);
        };
        let type_params = self.current_function_type_params();
        let mut field_text = Vec::new();
        for field in &fields {
            let raw_name = self.symbol_name(field.name)?;
            let value = if raw_name == SMELT_CALL {
                match operand {
                    Some(function) if !self.is_erased_slot(call_slot_ty) => {
                        self.value_at_type_in(function, call_slot_ty, scope)?
                    }
                    _ => {
                        self.callable_interface_slot_value(value_text, source, call_slot_ty, scope)?
                    }
                }
            } else {
                self.absent_member_value(
                    field.name,
                    field.ty,
                    &TypeSubstitution::lexical(&type_params),
                )?
            };
            // A slot keeps the ABI its declaration gave it (`record_slot_abi`).
            let stored = self.record_field_value_at_slot_abi(value.into_string(), target, field)?;
            field_text.push(format!(
                "{}: {stored}",
                self.context.names().field_text(self.mir, field.name),
                stored = stored.delimited()
            ));
        }
        self.callable_record_literal(field_text, *name, args.len())
            .map(Some)
    }

    /// The fields of the record `ty` and the type of its `__smelt_call` slot;
    /// `None` when it has none.
    fn call_slot(&self, ty: TypeId) -> Result<Option<(Vec<MirField>, TypeId)>, EmitError> {
        let Some(fields) = self.structural_record_fields(ty) else {
            return Ok(None);
        };
        let mut slot = None;
        for field in &fields {
            if self.symbol_name(field.name)? == SMELT_CALL {
                slot = Some(field.ty);
            }
        }
        Ok(slot.map(|found| (fields, found)))
    }

    /// Whether `ty`, or what it holds when present, is a record a function can
    /// be put into ([`Self::callable_interface_from_function_expr`]).
    pub(super) fn is_callable_interface(&self, ty: TypeId) -> Result<bool, EmitError> {
        let mut present = ty;
        while let Some(&Type::Optional(inner, _)) = self.mir.types.get(present) {
            present = inner;
        }
        Ok(
            matches!(self.mir.types.get(present), Some(Type::Class { .. }))
                && self.call_slot(present)?.is_some(),
        )
    }

    /// Render a function value at a callable interface's `__smelt_call` slot.
    ///
    /// An OVERLOADED interface stores its implementation in the erased
    /// variadic slot (`SmeltErasedFunction`), because no single typed signature
    /// covers every overload. The typed source is therefore first erased to a
    /// runtime callable — whose adapter converts each positional runtime
    /// argument to the source's own parameter, and gathers a trailing rest
    /// parameter from the remaining ones — and that callable fills the slot.
    /// Coercing typed-to-erased-variadic directly instead read the slot's own
    /// `(...args: unknown[])` view and handed the whole argument vector to the
    /// source's FIRST parameter (E0308). A typed slot takes the ordinary
    /// function-to-function coercion.
    fn callable_interface_slot_value(
        &self,
        value_text: &RustExpr,
        source: TypeId,
        slot_ty: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        if self.is_erased_slot(slot_ty) {
            let unknown_ty = self.type_id(Type::Unknown)?;
            let erased = self.rendered_at_type(value_text, source, unknown_ty, scope)?;
            return self.rendered_at_type(&erased, unknown_ty, slot_ty, scope);
        }
        self.rendered_at_type(value_text, source, slot_ty, scope)
    }

    /// Whether a callable interface's `__smelt_call` slot of type `slot_ty` holds
    /// the erased variadic callable of an overload set.
    fn is_erased_slot(&self, slot_ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(slot_ty),
            Some(Type::Function(slot)) if self.is_erased_unknown_rest_function(slot)
        )
    }

    /// Coerce a regex match value to a LIST: the match's array view.
    ///
    /// A JavaScript match result IS an array, so wherever one is used at an
    /// array type — an array-method receiver, `for...of`, spread, a `string[]`
    /// parameter — its value is the list of numbered groups. The frontend
    /// types that view `(string | undefined)[]`; `SmeltMatch::to_array_view`
    /// builds exactly it (an unmatched group is `None`), and any other list
    /// target is reached from the view by the ordinary element-wise list
    /// coercion. This replaces erasing the match to `SmeltUnknown` and walking
    /// the erased array back into a list.
    ///
    /// When the view type is not in the program's type table the only target
    /// reached is `string[]` (TypeScript's own `RegExpMatchArray` element
    /// type): an unmatched group then reads `""`, the missing value an
    /// `Option<String>` takes at a `String` slot everywhere else.
    ///
    /// Returns `None` when `source` is not the match class, `target` is not
    /// a list, or the list's element slot is erased, leaving the caller's
    /// other rules (the erasure adapter) in charge.
    pub(super) fn match_array_view_expr(
        &self,
        value_text: &RustExpr,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let view = RustExpr::atom(format!(
            "({}).to_array_view()",
            value_text.read_in_place().delimited()
        ));
        if let Some(view_ty) = self.match_array_view_ty() {
            return if view_ty == target {
                Ok(view)
            } else {
                self.rendered_at_type(&view, view_ty, target, scope)
            };
        }
        Ok(RustExpr::atom(format!(
            "SmeltList::new({}.into_iter().map(|smelt_group| smelt_group.unwrap_or_default()).collect::<Vec<_>>())",
            view.tight()
        ))
        .smelt_list())
    }

    /// The type of a match's array view, where the program has it.
    fn match_array_view_ty(&self) -> Option<TypeId> {
        let string = self.find_type_id(&Type::String)?;
        let group = self.find_type_id(&Type::Optional(string, smelt_hir::Absence::Undefined))?;
        self.find_type_id(&Type::List(group))
    }

    /// Whether a value of type `source` is a match that `target` takes as its
    /// array view ([`Self::match_array_view_expr`]).
    pub(super) fn is_seen_as_match_array(
        &self,
        source: TypeId,
        target: TypeId,
    ) -> Result<bool, EmitError> {
        let (Some(Type::Class { name, .. }), Some(Type::List(item))) =
            (self.mir.types.get(source), self.mir.types.get(target))
        else {
            return Ok(false);
        };
        // An erased element slot keeps the erasure adapter: it records
        // `index`/`input`/`groups` against the array's identity, which a `T[]`
        // reader that narrows with `Array.isArray` still consults.
        let is_erased_element = matches!(
            self.mir.types.get(*item),
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
        );
        Ok(!is_erased_element
            && self.match_class_kind(*name)? == Some(smelt_stdlib::StdlibClass::Match)
            && (self.match_array_view_ty().is_some()
                || self.mir.types.get(*item).is_some_and(Type::is_text)))
    }

    /// The `value` a generator completes with, of type `source`, read at `target`.
    /// At an `undefined` one (the lib's open `TReturn` of an `Iterator<T>` slot,
    /// a loop's iterator) it carries nothing.
    pub(super) fn completion_at_type(
        &self,
        value: &RustExpr,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        if source != target && matches!(self.mir.types.get(target), Some(Type::None(_))) {
            return Ok(RustExpr::atom(format!(
                "{{ let _ = {value}; }}",
                value = value.delimited()
            )));
        }
        self.rendered_at_type(value, source, target, scope)
    }

    /// Coerces a callable-object value into a function-typed destination by
    /// reading its synthetic `__smelt_call` slot.
    ///
    /// A TypeScript interface (or class) carrying a call signature lowers to a
    /// record struct whose declared members become fields and whose underlying
    /// callable is stored in a synthetic `__smelt_call` field (frontend
    /// `add_interface_call_signature_field`). Invoking such a value — `f(..)`
    /// where `f: DebouncedFunction` — lowers to a `closure_call` whose callee
    /// temporary is *function*-typed, so MIR asks the coercion seam for a
    /// record → function conversion. Without this rule the record source falls
    /// through to the function-typed fallbacks below, which fabricate a
    /// `default_value` stub: an empty closure that is then called, silently
    /// dropping the real call.
    ///
    /// Returns `None` unless the destination is a function type and the source
    /// is a record with a `__smelt_call` slot, so ordinary record and function
    /// coercions are untouched. The slot's own declared type drives the nested
    /// coercion, which reuses the normal function → function adapters (arity,
    /// throw, erased-rest) instead of duplicating them.
    ///
    /// That nested coercion can come back around: a call signature may return
    /// the callable interface itself (`interface Curried { (a: A): Curried }`),
    /// and the return-value adapter then asks for the same record → function
    /// conversion. [`Self::enter_type_expansion`] bounds that: a pair already
    /// being expanded yields `None` and falls through to the outer coercion's
    /// remaining rules rather than recursing forever.
    pub(in crate::emitter) fn callable_object_call_slot_expr(
        &self,
        value_text: &RustExpr,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !matches!(self.mir.types.get(target), Some(Type::Function(_))) {
            return Ok(None);
        }
        let Some(call_ty) = self.callable_interface_call_field_ty(source) else {
            return Ok(None);
        };
        let Some(_guard) = self.enter_type_expansion(source, target) else {
            return Ok(None);
        };
        // The slot holds the function at the ABI its declaration gave it.
        let call = self
            .structural_record_fields(source)
            .and_then(|fields| fields.into_iter().find(|field| field.ty == call_ty));
        let function = |object: &RustExpr| {
            let slot = self.callable_slot(object, source);
            let read = match &call {
                Some(field) => self.slot_read_at_substituted_abi(slot, source, field.name)?,
                None => slot,
            };
            self.rendered_at_type(&read, call_ty, target, scope)
        };
        let is_erased = matches!(self.mir.types.get(target), Some(Type::Function(function))
            if self.is_erased_rest_value(function));
        Ok(Some(if is_erased {
            self.function_of_callable_object(value_text, source, &function)?
        } else {
            function(value_text)?
        }))
    }
}
