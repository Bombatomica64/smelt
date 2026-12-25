//! The per-target arms of `value_at_type` and `rendered_at_type`.
//!
//! The seam's general entries (in `coercion.rs`) decide which family a
//! crossing belongs to; the arms here render it: an optional's absence layers,
//! a callable or list target, a same-container rebuild, a scalar widening, and a
//! container-to-container projection. Nested crossings re-enter through the
//! seam's verbs, never through a sibling adapter's internals.

use super::*;
use crate::emitter::absent_value::PRESENT_AFTER_NARROWING;
use crate::erased_list_alias;
use crate::rust::RustType;

impl FunctionEmitter<'_> {
    /// A list value at a tuple type: each position read out of the list, or the
    /// source item's default past its end.
    fn tuple_from_list_expr(
        &self,
        value_text: &RustExpr,
        source_item: TypeId,
        target_items: &[TypeId],
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let items_text = target_items
            .iter()
            .enumerate()
            .map(|(index, target_item)| {
                let item = RustExpr::chain(format!(
                    "smelt_tuple_values.get({index}).cloned().unwrap_or({})",
                    self.default_value(source_item)?.delimited()
                ));
                self.rendered_at_type(&item, source_item, *target_item, scope)
            })
            .collect::<Result<Vec<_>, _>>()?
            .join(", ");
        let tuple_text = if target_items.len() == 1 {
            format!("({items_text},)")
        } else {
            format!("({items_text})")
        };
        Ok(RustExpr::atom(format!(
            "{{ let smelt_tuple_values = {value_text}.to_vec(); {tuple_text} }}",
            value_text = value_text.tight()
        )))
    }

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

    /// Convert an owned optional `value` of `source` to `target` when the two
    /// render a different number of `Option` layers.
    ///
    /// A type admitting both `null` and `undefined` is `Option<Option<T>>`
    /// (`undefined` outside); one admitting a single absence is `Option<T>`.
    /// Into the two-layer form, a `T | undefined` keeps its `None` outside
    /// (`v.map(Some)`) and a `T | null` keeps its `None` inside
    /// (`Some(v)`). Out of it, the two absences meet in one `None`
    /// (`v.flatten()`), which is only reached where the source narrowed one
    /// of them away. An erased payload holds the absent value its layer is not
    /// as a tag, so there the two sides are matched value by value
    /// ([`Self::absence_by_absence`]), also at one layer each. `None` when the
    /// layouts agree (the ordinary optional rules apply) or when either side is
    /// not optional.
    fn reshape_absence_layers(
        &self,
        value: &RustExpr,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<RustExpr>, EmitError> {
        use smelt_hir::type_normalize::peel_optional;
        if let Some(settled) = self.settled_type_argument_layers(value, source, target, scope)? {
            return Ok(Some(settled));
        }
        if self.settled_absences(target).is_some()
            && matches!(self.mir.types.get(source), Some(Type::Optional(..)))
        {
            return self
                .absence_by_absence(value, source, target, scope)
                .map(Some);
        }
        let (source_base, source_undefined, source_null) = peel_optional(&self.mir.types, source);
        let (target_base, target_undefined, target_null) = peel_optional(&self.mir.types, target);
        let layers = |undefined: bool, null: bool| match (undefined, null) {
            (true, true) => 2_u8,
            (false, false) => 0,
            _ => 1,
        };
        let source_layers = layers(source_undefined, source_null);
        let target_layers = layers(target_undefined, target_null);
        // Out of both layers into a bare value (a narrowed read): the two
        // absences are one `None`, and the single-layer rules take it from
        // there (`expect` after narrowing, a default, an erased payload).
        // An erased target can hold either absence as a tag, so it takes the
        // ordinary erasure, which keeps them apart.
        let target_erased = matches!(
            self.mir.types.get(target_base),
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
        ) || self.is_erased_class_type(target_base);
        let typed_union = self.concrete_union_members(target_base).is_some();
        if source_layers == 2 && target_layers == 0 && (typed_union || !target_erased) {
            // A read narrowed to the payload is present by construction, as
            // the one-layer narrowing asserts (`expect`). A record may also be
            // a parameter that an unchecked `null` reached: storing it where
            // only a record fits is a use of it.
            let present = if matches!(
                self.mir.types.get(source_base),
                Some(Type::Class { .. } | Type::Dict(..))
            ) {
                self.present_record(value)
            } else {
                value.postfix(".flatten()").postfix(PRESENT_AFTER_NARROWING)
            };
            if source_base == target {
                return Ok(Some(present));
            }
            return self
                .rendered_at_type(&present, source_base, target, scope)
                .map(Some);
        }
        let erased = |base| self.is_carrier_payload(base, scope);
        let tag_changes_layer = match (source_layers, target_layers) {
            (1, 1) => erased(target_base) && source_null != target_null,
            (1, 2) => erased(source_base) && source_null,
            (2, 1) => erased(target_base) && target_null,
            _ => false,
        };
        if tag_changes_layer {
            return self
                .absence_by_absence(value, source, target, scope)
                .map(Some);
        }
        if source_layers == 0 || target_layers == 0 || source_layers == target_layers {
            return Ok(None);
        }
        let payload = |from: TypeId, to: TypeId| {
            if from == to {
                Ok(RustExpr::path("smelt_value"))
            } else {
                self.rendered_at_type(&RustExpr::path("smelt_value"), from, to, scope)
            }
        };
        Ok(Some(if source_layers == 1 {
            if source_undefined {
                // `undefined` stays the outer `None`; a present payload is
                // converted to the inner `T | null` layer, so an erased
                // payload holding `null` lands on `Some(None)`.
                let inner_target = match self.mir.types.get(target) {
                    Some(Type::Optional(inner, _)) => *inner,
                    _ => target_base,
                };
                let mapped = payload(source_base, inner_target)?;
                value.postfix(format!(
                    ".map(|smelt_value| {mapped})",
                    mapped = mapped.delimited()
                ))
            } else {
                let mapped = payload(source_base, target_base)?;
                RustExpr::atom(format!(
                    "Some({value}.map(|smelt_value| {mapped}))",
                    value = value.tight(),
                    mapped = mapped.delimited()
                ))
            }
        } else if target_erased && target_undefined {
            // `undefined` stays the outer `None`; the inner `T | null` layer
            // erases into the payload, `null` as its tag.
            let inner_source = match self.mir.types.get(source) {
                Some(Type::Optional(inner, _)) => *inner,
                _ => source_base,
            };
            let mapped = payload(inner_source, target_base)?;
            value.postfix(format!(
                ".map(|smelt_value| {mapped})",
                mapped = mapped.delimited()
            ))
        } else {
            let mapped = payload(source_base, target_base)?;
            value.postfix(format!(
                ".flatten().map(|smelt_value| {mapped})",
                mapped = mapped.delimited()
            ))
        }))
    }

    /// Convert the optional a generic function answered at a type argument that
    /// is itself optional: `T | null` at `T = number | undefined`.
    ///
    /// The callee's `Option<T>` is then `Option<Option<f64>>` with `null`
    /// outside, where a value of the written type has `undefined` outside
    /// (`docs/null-and-undefined.md`). Each layer's `None` becomes what `target`
    /// holds for that absent value. Two layers of one absent value are one
    /// value: `T | null` at `T = number | null` has a single `null`.
    ///
    /// `None` when `source` has the layers its own type is written with.
    fn settled_type_argument_layers(
        &self,
        value: &RustExpr,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<RustExpr>, EmitError> {
        use smelt_hir::Absence;
        if source == target {
            return Ok(None);
        }
        let mut layers = Vec::new();
        let mut base = source;
        while let Some(&Type::Optional(inner, absence)) = self.mir.types.get(base) {
            layers.push((base, absence));
            base = inner;
        }
        let [(_, outer), (inner, second), ..] = *layers.as_slice() else {
            return Ok(None);
        };
        if (outer, second, layers.len()) == (Absence::Undefined, Absence::Null, 2) {
            return Ok(None);
        }
        if outer == second {
            let flat = value.postfix(".flatten()");
            return if inner == target {
                Ok(Some(flat))
            } else {
                self.rendered_at_type(&flat, inner, target, scope).map(Some)
            };
        }
        let absent = self.absent_value_at(target, outer)?;
        let held = self.rendered_at_type(&RustExpr::path("smelt_value"), inner, target, scope)?;
        Ok(Some(RustExpr::atom(format!(
            "match {} {{ None => {}, Some(smelt_value) => {} }}",
            value.delimited(),
            absent.delimited(),
            held.delimited()
        ))))
    }

    /// Convert an optional `value` whose absent value, or the one its erased
    /// payload holds as a tag, lands on another layer of `target`.
    ///
    /// Each absent value is asked for at `target` by name. A `None` that is
    /// `null` is a present `null` in an erased slot whose own `None` is
    /// `undefined` (`given(n)` for `value?: T` and a `number | null`), and an
    /// `undefined` payload is that slot's `None`. Mapping the payload alone
    /// made both the target's `None`, or converted the tag as if it were a
    /// value (`undefined` read as a number is `NaN`).
    fn absence_by_absence(
        &self,
        value: &RustExpr,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let Some(&Type::Optional(payload, absence)) = self.mir.types.get(source) else {
            return Err(EmitError::new("an optional value has an optional type"));
        };
        let held = RustExpr::path("smelt_value");
        let present = if self.is_carrier_payload(payload, scope) {
            self.extract_rendered(&held, target, scope)?
        } else {
            self.rendered_at_type(&held, payload, target, scope)?
        };
        let absent = match self.mir.types.get(target) {
            Some(&Type::Optional(slot, own))
                if own != absence && self.is_carrier_payload(slot, scope) =>
            {
                let tag = RustExpr::atom(Self::absent_tag(absence));
                RustExpr::chain(format!(
                    "Some({})",
                    self.carrier_expr(self.carrier()?, &tag).delimited()
                ))
            }
            _ => self.absent_value_at(target, absence)?,
        };
        Ok(RustExpr::atom(format!(
            "match {} {{ None => {}, Some(smelt_value) => {} }}",
            value.delimited(),
            absent.delimited(),
            present.delimited()
        )))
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

    /// Optional rules of [`Self::value_at_type_in`].
    pub(super) fn value_at_optional(
        &self,
        operand: &Operand,
        target: TypeId,
        scope: &RenderScope,
        source_ty: TypeId,
        operand_expr: &RustExpr,
    ) -> Result<RustExpr, EmitError> {
        if let Some(reshaped) = self.reshape_absence_layers(
            &self.operand_expr(operand)?.cloned_value(),
            self.operand_ty(operand)?,
            target,
            scope,
        )? {
            return Ok(reshaped);
        }
        if let (Some(Type::Optional(source_inner, _)), Some(Type::Optional(target_inner, _))) = (
            self.mir.types.get(self.operand_ty(operand)?),
            self.mir.types.get(target),
        ) {
            let value_text = self.operand_expr(operand)?;
            if self.mir.types.get(*source_inner)
                == Some(&Type::Optional(
                    *target_inner,
                    smelt_hir::Absence::Undefined,
                ))
            {
                return Ok(value_text.cloned_value().postfix(".flatten()"));
            }
            if source_inner == target_inner {
                return Ok(value_text);
            }
            return self.optional_value_map_expr(&value_text, *source_inner, *target_inner, scope);
        }
        // A union asserted to be one of its arms (`raw as string`) fills the
        // slot with that arm.
        if let Some(projected) = self.optional_union_cast_expr(
            &self.operand_expr(operand)?,
            self.operand_ty(operand)?,
            target,
        )? {
            return Ok(projected);
        }
        // A property that holds an erased value may hold an absence as its tag.
        // One whose type is the slot's own payload, stored typed, is present.
        if let Some(Type::Optional(slot, _)) = self.mir.types.get(target)
            && (self.operand_ty(operand)? != *slot || self.is_carrier_payload(*slot, scope))
            && matches!(
                operand,
                Operand::Copy(Place::Field { .. }) | Operand::Move(Place::Field { .. })
            )
            && (matches!(
                self.mir.types.get(self.operand_ty(operand)?),
                Some(Type::Unknown | Type::TypeParam { .. })
            ) || self.is_erased_union(self.operand_ty(operand)?)
                || self.is_erased_class_type(self.operand_ty(operand)?))
        {
            return self.extract(operand, target, scope);
        }
        if let Some(Type::Optional(inner, _)) = self.mir.types.get(target) {
            // A JS element read flowing into an optional slot keeps its own
            // fallibility instead of being made total and then re-wrapped in
            // `Some(..)`. Without this, `last<T>(arr: T[]): T | undefined`
            // returned `Some(Default::default())` for an empty array.
            if let Some(read) = self.optional_element_read_expr(operand, *inner)? {
                return Ok(read);
            }
            let operand_ty = self.operand_ty(operand)?;
            if matches!(self.mir.types.get(operand_ty), Some(Type::Optional(source_inner, _)) if matches!(self.mir.types.get(*source_inner), Some(Type::Unknown)))
                && (self.has_dynamic_shape(*inner))
            {
                return self.operand_expr(operand);
            }
            if let Some(absence) = self.mir.types.get(operand_ty).and_then(Type::bare_absence) {
                return self.absent_value_at(target, absence);
            }
            // A union with a `null`/`undefined` arm is stored erased, and its
            // nullish values are the slot's ABSENT case. Wrapping the whole
            // value in `Some(..)` sent `null` into the inner type's
            // reconstruction instead, which picked whichever arm accepts it:
            // `new Response(null as Data | null)` built a
            // `URLSearchParams` body and answered a 204 with
            // `content-type: application/x-www-form-urlencoded`. `extract`
            // tests for nullish first.
            if matches!(
                self.mir.types.get(operand_ty),
                Some(Type::Union(items)) if items.iter().any(|item| matches!(self.mir.types.get(*item), Some(Type::None(_))))
            ) {
                return self.extract(operand, target, scope);
            }
            // An erased value carries its own tag: the slot's absence is its
            // `None` (`extract_optional`). A generic callee's `is_none()`
            // reads exactly that, also when the slot's payload is erased
            // (`isDefined<T>(data: T | undefined)` at `T = unknown`).
            if matches!(self.mir.types.get(operand_ty), Some(Type::Unknown)) {
                return self.extract(operand, target, scope);
            }
            // An erased value into `T | null | undefined` carries its own tag:
            // each absence lands on its own layer (see `rendered_at_optional`).
            if matches!(self.mir.types.get(*inner), Some(Type::Optional(..)))
                && matches!(self.mir.types.get(operand_ty), Some(Type::Unknown))
            {
                return self.rendered_at_type(
                    &self.operand_expr(operand)?.cloned_value(),
                    operand_ty,
                    target,
                    scope,
                );
            }
            // A present value into `T | null | undefined` (`Option<Option<T>>`)
            // is present in both layers.
            if operand_ty == *inner
                || (matches!(self.mir.types.get(*inner), Some(Type::Optional(..)))
                    && !matches!(self.mir.types.get(operand_ty), Some(Type::Optional(..))))
            {
                return Ok(RustExpr::chain(format!(
                    "Some({})",
                    self.value_at_type_in(operand, *inner, scope)?.delimited()
                )));
            }
            if self.can_coerce_to_optional_inner(operand_ty, *inner)
                || self.is_payload_value(operand_ty, *inner)?
            {
                return Ok(RustExpr::chain(format!(
                    "Some({})",
                    self.value_at_type_in(operand, *inner, scope)?.delimited()
                )));
            }
            if self.has_dynamic_shape(*inner) {
                return Ok(RustExpr::chain(format!(
                    "Some({})",
                    self.value_at_type_in(operand, *inner, scope)?.delimited()
                )));
            }
            if matches!(self.mir.types.get(*inner), Some(Type::Function(_)))
                && matches!(self.mir.types.get(operand_ty), Some(Type::Function(_)))
            {
                return Ok(RustExpr::chain(format!(
                    "Some({})",
                    self.value_at_type_in(operand, *inner, scope)?.delimited()
                )));
            }
            if matches!(
                self.mir.types.get(operand_ty),
                Some(Type::List(_) | Type::Dict(_, _) | Type::Set(_) | Type::Tuple(_))
            ) {
                return Ok(RustExpr::path("None"));
            }
        }
        self.value_at_callable_or_list(operand, target, scope, source_ty, operand_expr)
    }

    /// Whether a value of type `source` already has the Rust type of an optional
    /// slot's `payload`, so it is present there: a `File` for a `Blob | null`.
    /// An erased value is not, since it may hold an absence.
    fn is_payload_value(&self, source: TypeId, payload: TypeId) -> Result<bool, EmitError> {
        Ok(!self.has_dynamic_shape(source)
            && !matches!(
                self.mir.types.get(source),
                Some(Type::Optional(..) | Type::None(_))
            )
            && self.rendered_type(source)? == self.rendered_type(payload)?)
    }

    /// Scalar, function and list rules of [`Self::value_at_type_in`].
    fn value_at_callable_or_list(
        &self,
        operand: &Operand,
        target: TypeId,
        scope: &RenderScope,
        source_ty: TypeId,
        operand_expr: &RustExpr,
    ) -> Result<RustExpr, EmitError> {
        // A generated union at `bool` is its truthiness (`on && id` as a
        // condition), and no `SmeltUnknown` for the extraction below to match.
        if self.mir.types.get(target) == Some(&Type::Bool)
            && self.concrete_union_members(source_ty).is_some()
        {
            return self.value_truthy_expr(operand_expr, source_ty);
        }
        if matches!(
            self.mir.types.get(self.operand_ty(operand)?),
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
        ) || self.is_erased_class_type(self.operand_ty(operand)?)
        {
            return self.extract(operand, target, scope);
        }
        if self.mir.types.get(target) == Some(&Type::Float)
            && self.mir.types.get(self.operand_ty(operand)?) == Some(&Type::Int)
        {
            // `operand_expr` is always a primary/postfix expression (an
            // identifier, literal, `.clone()`, field, or index), so the cast
            // never reassociates against a surrounding operator and needs no
            // defensive wrapping. Emitting it bare avoids the `unused_parens`
            // warning it drew in every argument/return/let position. The only
            // context that would need parentheses is a following method call,
            // which no consumer of this seam appends to a coercion result.
            return Ok(RustExpr::cast(format!(
                "{} as f64",
                self.operand_expr(operand)?.as_cast_operand()
            )));
        }
        if self.mir.types.get(target) == Some(&Type::Int)
            && self.mir.types.get(self.operand_ty(operand)?) == Some(&Type::Float)
        {
            // Keep the inner parentheses around the `as f64` cast: `.trunc()` is a
            // method call whose receiver must be grouped.
            return Ok(RustExpr::loose(format!(
                "({} as f64).trunc() as i64",
                self.operand_expr(operand)?.as_cast_operand()
            )));
        }
        if matches!(self.mir.types.get(target), Some(Type::Function(_)))
            && matches!(
                self.mir.types.get(self.operand_ty(operand)?),
                Some(Type::Function(_))
            )
        {
            if let Some(adapter) = self.erased_rest_function_value(operand, target)? {
                return Ok(adapter);
            }
            if let Some(adapter) = self.rest_vector_function_adapter(operand, target, false)? {
                return Ok(adapter);
            }
            if let Some(adapter) = self.function_shape_adapter(operand, target, false, None)? {
                return Ok(adapter);
            }
            let text = self.operand_expr(operand)?;
            if let Operand::Copy(place) | Operand::Move(place) = operand
                && self.is_function_parameter_place(place)?
            {
                return self.borrowed_function_handle_expr(&text, target);
            }
            if text.is_borrowed_callback() {
                return self.borrowed_function_handle_expr(&text, target);
            }
            // `text` already renders an owned value here; a second clone would
            // deep-copy the temporary for nothing.
            return Ok(text.cloned_value());
        }
        if let Some(Type::Optional(inner, _)) = self.mir.types.get(self.operand_ty(operand)?)
            && *inner == target
        {
            let absence = self.optional_absence(self.operand_ty(operand)?);
            let owned = self.operand_expr(operand)?;
            return Ok(match self.held_absence(target, absence, scope)? {
                Some(absent) => owned.postfix(format!(".unwrap_or({})", absent.delimited())),
                None => owned.postfix(PRESENT_AFTER_NARROWING),
            });
        }
        if let Some(Type::Optional(inner, _)) = self.mir.types.get(self.operand_ty(operand)?) {
            let absence = self.optional_absence(self.operand_ty(operand)?);
            let owned = self.operand_expr(operand)?;
            return self.converted_payload(&owned, (*inner, absence), target, scope);
        }
        if matches!(self.mir.types.get(target), Some(Type::Function(_))) {
            return self.default_value(target);
        }
        if let (Some(Type::List(source_item)), Some(Type::List(target_item))) = (
            self.mir.types.get(self.operand_ty(operand)?),
            self.mir.types.get(target),
        ) && source_item != target_item
        {
            // Distinct MIR item types can already share the same erased Rust
            // representation. Keep the buffer when no element adapter is needed.
            // The two sides answer to different scopes: the operand is a value
            // of the item being emitted, so its type was rendered at that item's
            // own lexical scope, while the target is rendered at `scope`, which a
            // callee argument narrows to what the callee also spells.
            //
            // Boundary: when the source element is an erased type parameter,
            // the value leaves the erased-generic ABI through the named alias
            // helper, which adds no erasure. A source `unknown[]` keeps the
            // general conversion. See `crate::erased_list_alias`.
            if self.list_items_render_as_unknown(self.operand_ty(operand)?, &self.render_scope())
                && self.list_items_render_as_unknown(target, scope)
            {
                let text = self.operand_expr(operand)?;
                if erased_list_alias::leaves_erased_generic(self.mir.types.get(*source_item)) {
                    return Ok(erased_list_alias::list_alias_expr(&text));
                }
                return Ok(RustExpr::atom(format!(
                    "Into::<SmeltList<_>>::into({text})",
                    text = text.delimited()
                )));
            }
            // A target element that is a GENERATED union (`number | number[]`
            // stored as `SmeltUnionN`) is concrete storage, not the erased
            // carrier: a list element injects into its arm through
            // `rendered_at_type` (`flat([[1, 2], [[3]]])`, E0308 when it
            // erased instead).
            let value_text = if matches!(self.mir.types.get(*source_item), Some(Type::List(_)))
                && self.has_dynamic_shape(*target_item)
                && self.concrete_union_members(*target_item).is_none()
                && !self.nested_list_has_its_own_erasure(*source_item)
            {
                self.nested_list_boxed(*source_item)?
            } else {
                self.list_element_at(*source_item, *target_item, scope)?
            };
            let op = self.operand_expr(operand)?.cloned_value();
            if self.links_list_to_unknown(*source_item, target, scope) {
                return Ok(self.linked_list(&op, *source_item, &value_text));
            }
            if let Some(linked) = self.narrowed_erased_list(
                &op,
                (self.operand_ty(operand)?, *target_item),
                &value_text,
                scope,
            )? {
                return Ok(linked);
            }
            if let Some(linked) =
                self.linked_record_list(&op, (*source_item, *target_item), &value_text)?
            {
                return Ok(linked);
            }
            return Ok(list_of_converted(&op, &value_text));
        }
        if let Some(Type::List(target_item)) = self.mir.types.get(target)
            && matches!(
                self.mir.types.get(*target_item),
                Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
            )
            && !matches!(
                self.mir.types.get(self.operand_ty(operand)?),
                Some(Type::List(_) | Type::Dict(_, _) | Type::Set(_) | Type::Tuple(_))
            )
        {
            return Ok(RustExpr::atom(format!(
                "SmeltList::from(vec![{}])",
                self.value_at_type_in(operand, *target_item, scope)?
                    .delimited()
            ))
            .smelt_list());
        }
        if let (Some(Type::Function(source)), Some(Type::Function(target_function))) = (
            self.mir.types.get(self.operand_ty(operand)?),
            self.mir.types.get(target),
        ) && (source.params.len() < target_function.params.len()
            || (source.may_throw || self.operand_closure_can_throw(operand)?)
                != target_function.may_throw
            || matches!(
                self.mir.types.get(target_function.return_ty),
                Some(Type::Unknown)
            ))
        {
            return self
                .function_shape_adapter(operand, target, false, None)?
                .ok_or_else(|| EmitError::new("function adapter was unexpectedly unavailable"));
        }
        // A value asked for at `bool` is a TRUTHINESS test — the same rule
        // `rendered_at_type` states, reached here because this operand entry
        // point has its own arms and then falls through to the raw operand.
        // A `&&` chain whose middle operand is a string is the case that found
        // it: `nextP === undefined && p && …` lowers the chain's value into a
        // `bool` local, and the branch handed back `p.clone()` (E0308, hono's
        // trie-router `insert`). Stated last so it only catches the
        // fallthrough; every arm above already answered for its own shape.
        if matches!(self.mir.types.get(target), Some(Type::Bool))
            && !matches!(
                self.mir.types.get(source_ty),
                Some(Type::Bool | Type::Unknown | Type::TypeParam { .. })
            )
        {
            return self.value_truthy_expr(operand_expr, source_ty);
        }
        self.rendered_at_type(operand_expr, source_ty, target, scope)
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
        let Some(fields) = self.structural_record_fields(target) else {
            return Ok(None);
        };
        let mut call_slot = None;
        for field in &fields {
            if self.symbol_name(field.name)? == SMELT_CALL {
                call_slot = Some(field.ty);
            }
        }
        let Some(call_slot_ty) = call_slot else {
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
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(Type::Class { name, .. }) = self.mir.types.get(source) else {
            return Ok(None);
        };
        if self.match_class_kind(*name)? != Some(smelt_stdlib::StdlibClass::Match) {
            return Ok(None);
        }
        let Some(Type::List(target_item)) = self.mir.types.get(target) else {
            return Ok(None);
        };
        // An ERASED element slot keeps the erasure adapter: it records
        // `index`/`input`/`groups` against the array's identity, which a
        // `T[]` reader that narrows with `Array.isArray` still consults.
        if matches!(
            self.mir.types.get(*target_item),
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
        ) {
            return Ok(None);
        }
        let view = RustExpr::atom(format!(
            "({value_text}).to_array_view()",
            value_text = value_text.delimited()
        ));
        let interned_view_ty = self
            .find_type_id(&Type::String)
            .and_then(|string_ty| {
                self.find_type_id(&Type::Optional(string_ty, smelt_hir::Absence::Undefined))
            })
            .and_then(|group_ty| self.find_type_id(&Type::List(group_ty)));
        if let Some(view_ty) = interned_view_ty {
            if view_ty == target {
                return Ok(Some(view));
            }
            return self
                .rendered_at_type(&view, view_ty, target, scope)
                .map(Some);
        }
        if self.mir.types.get(*target_item).is_some_and(Type::is_text) {
            return Ok(Some(RustExpr::atom(format!(
                "SmeltList::new({view}.into_iter().map(|smelt_group| smelt_group.unwrap_or_default()).collect::<Vec<_>>())",
                view = view.tight()
            )).smelt_list()));
        }
        Ok(None)
    }

    /// A typed JavaScript dictionary at an `unknown`-valued dictionary slot
    /// (`Record<string, number>` passed as `Record<PropertyKey, unknown>`):
    /// the store of its live erased view (`dict_erases_live`), so a write
    /// through the slot is the caller's. `None` for every other pair, which
    /// keeps the element-wise rebuild.
    fn dict_live_widening(
        &self,
        value_text: &RustExpr,
        source: TypeId,
        target: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let (
            Some(Type::Dict(source_key, source_value)),
            Some(Type::Dict(target_key, target_value)),
        ) = (self.mir.types.get(source), self.mir.types.get(target))
        else {
            return Ok(None);
        };
        if self.mir.types.get(*target_value) != Some(&Type::Unknown)
            || !self.dict_erases_live(*source_value)
        {
            return Ok(None);
        }
        let erase = Self::dict_live_erase_closure(
            &self.erase_rendered(&RustExpr::path("smelt_value"), *source_value)?,
        );
        let value = value_text.cloned_value();
        let text = match (
            self.mir.types.get(*source_key),
            self.mir.types.get(*target_key),
        ) {
            (Some(Type::String), Some(Type::String)) => {
                format!(
                    "{value}.smelt_live_unknown_record({erase})",
                    value = value.tight()
                )
            }
            (Some(Type::String), Some(Type::PropKey)) => format!(
                "SmeltPropKeyRecord::smelt_live_from({value}, {erase})",
                value = value.delimited()
            ),
            (Some(Type::PropKey), Some(Type::PropKey)) => {
                format!("{value}.smelt_live_unknown({erase})", value = value.tight())
            }
            _ => return Ok(None),
        };
        Ok(Some(RustExpr::opaque(
            self.carrier_format(self.carrier()?, format_args!("{text}")),
        )))
    }

    /// The dictionary `target` holding the entries of the dictionary `source`,
    /// each key and value converted; `None` when the two are stored alike.
    fn dict_entries_rebuilt(
        &self,
        value_text: &RustExpr,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<RustExpr>, EmitError> {
        if let (
            Some(
                source_ty @ (Type::Dict(source_key, source_value)
                | Type::JsMap(source_key, source_value)),
            ),
            Some(
                target_ty @ (Type::Dict(target_key, target_value)
                | Type::JsMap(target_key, target_value)),
            ),
        ) = (self.mir.types.get(source), self.mir.types.get(target))
            && (source_key != target_key
                || source_value != target_value
                || self.call_rebinds(source)
                || self.map_backing_differs(source_ty, target_ty))
        {
            let key_text = if self.mir.types.get(*target_key).is_some_and(Type::is_text) {
                self.property_key_to_string_expr(&RustExpr::path("smelt_key"), *source_key)?
            } else {
                self.at_call_part(source, 0, || {
                    self.rendered_at_type(
                        &RustExpr::path("smelt_key"),
                        *source_key,
                        *target_key,
                        scope,
                    )
                })?
            };
            let mapped_value_text = self.at_call_part(source, 1, || {
                self.rendered_at_type(
                    &RustExpr::path("smelt_value"),
                    *source_value,
                    *target_value,
                    scope,
                )
            })?;
            let target_text = self.collected_container_type(target, scope)?;
            if matches!(source_ty, Type::Dict(..))
                && let Some(kept) =
                    self.kept_entry_at(*source_key, *source_value, *target_value, scope)?
            {
                return Ok(Some(RustExpr::opaque(format!(
                    "{value_text}.smelt_carried().map(|(smelt_key, smelt_value)| ({key_text}, match smelt_value {{ Ok(smelt_value) => {mapped_value_text}, Err(smelt_stray) => {kept} }})).collect::<{target_text}>()",
                    value_text = value_text.tight(),
                    key_text = key_text.delimited(),
                    mapped_value_text = mapped_value_text.delimited(),
                    kept = kept.delimited()
                ))));
            }
            return Ok(Some(RustExpr::opaque(format!(
                "{value_text}.into_iter().map(|(smelt_key, smelt_value)| ({key_text}, {mapped_value_text})).collect::<{target_text}>()",
                value_text = value_text.tight(),
                key_text = key_text.delimited(),
                mapped_value_text = mapped_value_text.delimited()
            ))));
        }
        Ok(None)
    }

    /// A record of erased values read as a typed dictionary, in a program where
    /// such a record can store a getter: one that does is viewed
    /// (`SmeltAccessorObject` in the runtime), so each read runs the getter, and
    /// any other is rebuilt. `None` for every other pair.
    fn dict_accessor_narrowing(
        &self,
        value_text: &RustExpr,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<RustExpr>, EmitError> {
        let (
            Some(Type::Dict(source_key, source_value)),
            Some(Type::Dict(target_key, target_value)),
        ) = (self.mir.types.get(source), self.mir.types.get(target))
        else {
            return Ok(None);
        };
        let keyed = |key: TypeId| {
            self.mir.types.get(key) == Some(&Type::String) || self.is_prop_key_record_key(key)
        };
        if self.mir.types.get(*source_value) != Some(&Type::Unknown)
            || !keyed(*source_key)
            || !keyed(*target_key)
        {
            return Ok(None);
        }
        let item = self.extract_rendered(&RustExpr::path("smelt_value"), *target_value, scope)?;
        let held = RustExpr::path("smelt_source");
        let (Some(view), Some(rebuilt)) = (
            self.accessor_view_text("smelt_source.shared_object()", item.as_str(), *target_value)?,
            self.dict_entries_rebuilt(&held, source, target, scope)?,
        ) else {
            return Ok(None);
        };
        let viewed = if self.is_prop_key_record_key(*target_key) {
            "SmeltPropKeyRecord::smelt_of_view(smelt_view)"
        } else {
            "smelt_view"
        };
        Ok(Some(RustExpr::atom(self.carrier_format(
            self.carrier()?,
            format_args!(
                "{{ let smelt_source = {value}; match {view} {{ Some(smelt_view) => {viewed}, None => {rebuilt} }} }}",
                value = value_text.cloned_value().delimited(),
                rebuilt = rebuilt.delimited()
            ),
        ))))
    }

    /// Rules of [`Self::rendered_at_type`] for two containers of one kind, element by element.
    pub(super) fn rendered_at_same_container(
        &self,
        value_text: &RustExpr,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
        smelt_owned_value: RustExpr,
    ) -> Result<RustExpr, EmitError> {
        if let (Some(Type::Future(source_item)), Some(Type::Future(target_item))) =
            (self.mir.types.get(source), self.mir.types.get(target))
        {
            let awaited = self.rendered_at_type(
                &RustExpr::path("smelt_future_value"),
                *source_item,
                *target_item,
                scope,
            )?;
            // Evaluate the source future expression BEFORE the `async move`
            // block: `value_text` (e.g. `reduce_async(arr.clone(), ..)`) only
            // borrows its outer captures, but an `async move` block would move
            // every named binding it references into the returned task (E0382).
            // Binding the source future outside moves just that handle in.
            return Ok(RustExpr::atom(format!(
                "{{ let smelt_source_future = {value_text}; SmeltFuture::from_future(Box::pin(async move {{ let smelt_future_value = smelt_source_future.await?; Ok::<_, {ERROR_BOX}>({awaited}) }})) }}",
                value_text = value_text.delimited(),
                awaited = awaited.delimited()
            )));
        }
        // Element-wise `List<A>` -> `List<B>` re-mapping. The operand-based
        // coercion already handles this for a place
        // operand, but this string-based entry point is reached when the source
        // list flows through an expression (e.g. an awaited erased future whose
        // static item is `SmeltList<SmeltUnknown>` coerced into the call site's
        // `SmeltList<f64>`). Drive the same `.into_iter().map(..)` rebuild off the
        // value expression, coercing each element from the source item type.
        if let (Some(Type::List(source_item)), Some(Type::List(target_item))) =
            (self.mir.types.get(source), self.mir.types.get(target))
            && (source_item != target_item || self.call_rebinds(*source_item))
        {
            // Match operand coercion: an erased generic and unknown have the
            // same element representation, so conversion must preserve aliases.
            // As there, the source value was rendered at the emitted item's own
            // scope and the target at the position's `scope`. Same boundary
            // split as the operand twin: see `crate::erased_list_alias`.
            if self.list_items_render_as_unknown(source, &self.render_scope())
                && self.list_items_render_as_unknown(target, scope)
            {
                if erased_list_alias::leaves_erased_generic(self.mir.types.get(*source_item)) {
                    return Ok(erased_list_alias::list_alias_expr(&smelt_owned_value));
                }
                return Ok(RustExpr::atom(format!(
                    "Into::<SmeltList<_>>::into({smelt_owned_value})",
                    smelt_owned_value = smelt_owned_value.delimited()
                )));
            }
            let source_item = *source_item;
            let target_item = *target_item;
            let element_text = if matches!(self.mir.types.get(source_item), Some(Type::List(_)))
                && self.has_dynamic_shape(target_item)
                && !self.nested_list_has_its_own_erasure(source_item)
            {
                self.nested_list_boxed(source_item)?
            } else {
                self.list_element_at(source_item, target_item, scope)?
            };
            // `value_text` may be a bare `Vec` (e.g. an inlined spread/concat
            // `[...list, ...args]`) rather than a `SmeltList`. Normalize through
            // `.into()` (reflexive for `SmeltList`, `From<Vec>` otherwise) so the
            // `.id()` identity read is always available.
            if self.links_list_to_unknown(source_item, target, scope) {
                return Ok(self.linked_list(&smelt_owned_value, source_item, &element_text));
            }
            if let Some(linked) = self.narrowed_erased_list(
                &smelt_owned_value,
                (source, target_item),
                &element_text,
                scope,
            )? {
                return Ok(linked);
            }
            if let Some(linked) = self.linked_record_list(
                &smelt_owned_value,
                (source_item, target_item),
                &element_text,
            )? {
                return Ok(linked);
            }
            return Ok(list_of_converted(&smelt_owned_value, &element_text));
        }
        // A set at another member type, member by member in insertion order.
        if let (Some(&Type::Set(source_item)), Some(&Type::Set(target_item))) =
            (self.mir.types.get(source), self.mir.types.get(target))
            && (source_item != target_item || self.call_rebinds(source_item))
        {
            let member = self.rendered_at_type(
                &RustExpr::path("smelt_value"),
                source_item,
                target_item,
                scope,
            )?;
            let target_text = self.collected_container_type(target, scope)?;
            return Ok(RustExpr::opaque(format!(
                "{value_text}.iter().map(|smelt_value| {member}).collect::<{target_text}>()",
                value_text = value_text.tight(),
                member = member.delimited()
            )));
        }
        // An iterator step at another step type (`entries().next()` read as
        // `IteratorYieldResult<[number, string]>`): each arm's payload is
        // converted to the target's yield or return type.
        if let (
            Some(&Type::GeneratorResult {
                yield_ty: source_yield,
                return_ty: source_return,
            }),
            Some(&Type::GeneratorResult {
                yield_ty: target_yield,
                return_ty: target_return,
            }),
        ) = (self.mir.types.get(source), self.mir.types.get(target))
        {
            let value = RustExpr::path("smelt_value");
            let yielded = self.rendered_at_type(&value, source_yield, target_yield, scope)?;
            let completed = self.completion_at_type(&value, source_return, target_return, scope)?;
            return Ok(RustExpr::atom(format!(
                "match {value_text} {{ SmeltGeneratorResult::Yielded(smelt_value) => SmeltGeneratorResult::Yielded({yielded}), SmeltGeneratorResult::Complete(smelt_value) => SmeltGeneratorResult::Complete({completed}) }}",
                value_text = value_text.delimited(),
                yielded = yielded.delimited(),
                completed = completed.delimited()
            )));
        }
        // A synchronous generator at another generator type (`nat():
        // Generator<number>`, whose resume type is the erased one, returned to
        // an `Iterator<number>` slot, whose resume type is `undefined`): the
        // same state machine through `SmeltGenerator::adapt`, values sent in
        // converted to the source's types and steps out to the target's.
        if let (
            Some(&Type::Generator {
                is_async: false,
                yield_ty: source_yield,
                return_ty: source_return,
                next_ty: source_next,
            }),
            Some(&Type::Generator {
                is_async: false,
                yield_ty: target_yield,
                return_ty: target_return,
                next_ty: target_next,
            }),
        ) = (self.mir.types.get(source), self.mir.types.get(target))
            && self.collected_container_type(source, scope)?
                != self.collected_container_type(target, scope)?
        {
            let value = RustExpr::path("smelt_value");
            let mut adapters = Vec::new();
            for (from, to) in [
                (target_next, source_next),
                (target_return, source_return),
                (source_yield, target_yield),
                (source_return, target_return),
            ] {
                let converted = self.completion_at_type(&value, from, to, scope)?;
                adapters.push(format!(
                    "|smelt_value: {}| {}",
                    self.collected_container_type(from, scope)?,
                    converted.delimited()
                ));
            }
            return Ok(RustExpr::chain(format!(
                "{value_text}.adapt({adapters})",
                value_text = value_text.parenthesized_if_needed(),
                adapters = adapters.join(", ")
            )));
        }
        if let (Some(Type::Tuple(source_items)), Some(Type::Tuple(target_items))) =
            (self.mir.types.get(source), self.mir.types.get(target))
            && source_items.len() == target_items.len()
        {
            // Element-wise coercion references `{value_text}.{index}` once per
            // field. When `value_text` is a non-trivial expression (e.g. an
            // inlined call `partition(arr, cb)`), duplicating it would evaluate
            // the call — and re-move any by-value arguments — once per element,
            // producing E0382. Materialize such an expression into a single
            // temporary and project the binding instead. A trivial place (a bare
            // name or field path) is safe to duplicate and kept inline to avoid
            // churn.
            let (prefix, base) = if value_text.is_trivial_place() {
                (String::new(), value_text.clone())
            } else {
                (
                    "let smelt_tuple_src = ".to_owned(),
                    RustExpr::path("smelt_tuple_src"),
                )
            };
            let items_text = source_items
                .iter()
                .zip(target_items.iter())
                .enumerate()
                .map(|(index, (source_item, target_item))| {
                    self.at_call_part(source, index, || {
                        self.rendered_at_type(
                            &RustExpr::tuple_field(&base, index),
                            *source_item,
                            *target_item,
                            scope,
                        )
                    })
                })
                .collect::<Result<Vec<_>, _>>()?
                .join(", ");
            let tuple_text = if target_items.len() == 1 {
                RustExpr::atom(format!("({items_text},)"))
            } else {
                RustExpr::atom(format!("({items_text})"))
            };
            return if prefix.is_empty() {
                Ok(tuple_text)
            } else {
                Ok(RustExpr::atom(format!(
                    "{{ {prefix}{value_text}; {tuple_text} }}",
                    value_text = value_text.delimited(),
                    tuple_text = tuple_text.delimited()
                )))
            };
        }
        self.rendered_at_callable_or_record(value_text, source, target, scope, smelt_owned_value)
    }

    /// The `value` a generator completes with, of type `source`, read at `target`.
    /// At an `undefined` one (the lib's open `TReturn` of an `Iterator<T>` slot,
    /// a loop's iterator) it carries nothing.
    fn completion_at_type(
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

    /// Callable-object, record and dict rules of [`Self::rendered_at_type`].
    fn rendered_at_callable_or_record(
        &self,
        value_text: &RustExpr,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
        smelt_owned_value: RustExpr,
    ) -> Result<RustExpr, EmitError> {
        if let Some(slot) =
            self.callable_object_call_slot_expr(value_text, source, target, scope)?
        {
            return Ok(slot);
        }
        if let Some(adapter) =
            self.rendered_function_shape_adapter(value_text, source, target, scope)?
        {
            return Ok(adapter);
        }
        if let Some(adapter) = self.structural_record_adapter(value_text, source, target, scope)? {
            return Ok(adapter);
        }
        // A `Type::TypeParam` target erases ONLY where the render position
        // cannot spell it, the same question `extract_rendered`'s recovery arm
        // asks through `scope`. A container whose entries took one path and whose
        // annotation took the other could not type-check, so the position's answer
        // has to be the same wherever it is asked.
        //
        // This introduces no new erasure and removes some: where `scope` does
        // spell the name the value is recovered as that real Rust generic
        // instead of being boxed into the runtime carrier, which is exactly the
        // "concrete types, then scoped generics, then erasure" order CLAUDE.md
        // asks for. Where it does not spell the name — a hoisted module item, a
        // callee the generic-emission gate demoted — the erased rendering is
        // still the only spelling available, and is unchanged.
        if let Some(Type::TypeParam { name }) = self.mir.types.get(target)
            && scope.spells(*name)
        {
            return self.extract_rendered(value_text, target, scope);
        }
        if matches!(
            self.mir.types.get(target),
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
        ) && self.concrete_union_members(target).is_none()
            || self.is_erased_class_type(target)
        {
            return self.erase_rendered(value_text, source);
        }
        if let (Some(Type::Class { .. }), Some(Type::Dict(target_key, target_value))) =
            (self.mir.types.get(source), self.mir.types.get(target))
            && let Some(adapter) = self.structural_record_to_string_dict_adapter(
                value_text,
                source,
                *target_key,
                *target_value,
                scope,
            )?
        {
            return Ok(adapter);
        }
        if matches!(
            self.mir.types.get(source),
            // A `never`-returning source (e.g. a `(value: never) => value`
            // predicate) still evaluates to a real value at runtime, which the
            // emitter renders as an erased `SmeltUnknown`. Extract it into the
            // concrete target through the same `SmeltUnknown` discriminant path
            // as `Unknown`, so e.g. a `bool` target gets JS-truthiness coercion
            // rather than the raw erased value (E0308).
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_) | Type::Never)
        ) || self.is_erased_class_type(source)
        {
            // A concrete union stores a tagged `SmeltUnion…` enum, but the erased
            // extraction below matches over `SmeltUnknown` discriminants. When the
            // source carries a concrete union, project it back to its erased value
            // first so the extraction sees the `SmeltUnknown` shape it expects.
            // (A concrete-union → concrete-union coercion has already been handled
            // above by `project_union_value`.)
            if self.concrete_union_members(source).is_some() {
                let erased = self.erase_concrete_union_expr(value_text, source)?;
                return self.extract_rendered(&erased, target, scope);
            }
            return self.extract_rendered(value_text, target, scope);
        }
        self.rendered_at_scalar(value_text, source, target, scope, smelt_owned_value)
    }

    /// Scalar rules of [`Self::rendered_at_type`]: void, numbers, strings and host initializers.
    fn rendered_at_scalar(
        &self,
        value_text: &RustExpr,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
        smelt_owned_value: RustExpr,
    ) -> Result<RustExpr, EmitError> {
        if let Some(absence) = self.mir.types.get(source).and_then(Type::bare_absence) {
            return self.absent_value_at(target, absence);
        }
        // What an optional slot holds decides: a function in a
        // `(() => void) | null | undefined` slot is present in every layer.
        let (payload, ..) = smelt_hir::type_normalize::peel_optional(&self.mir.types, target);
        if matches!(self.mir.types.get(source), Some(Type::Function(_)))
            && !matches!(
                self.mir.types.get(payload),
                Some(Type::Function(_) | Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
            )
            && !self.is_erased_class_type(payload)
        {
            if let Some(record) = self.function_record_expr(
                function_name::FunctionValue::Text(value_text),
                source,
                target,
            )? {
                return Ok(record);
            }
            return self.default_value(target);
        }
        if self.mir.types.get(target) == Some(&Type::Float)
            && self.mir.types.get(source) == Some(&Type::Int)
        {
            return Ok(RustExpr::atom(format!(
                "({value_text} as f64)",
                value_text = value_text.as_cast_operand()
            )));
        }
        if self.mir.types.get(target) == Some(&Type::Int)
            && self.mir.types.get(source) == Some(&Type::Float)
        {
            return Ok(RustExpr::atom(format!(
                "(({value_text} as f64).trunc() as i64)",
                value_text = value_text.as_cast_operand()
            )));
        }
        // A `FixedInt` is exactly an `f64`. The opposite direction is only
        // reached for a value the TypeScript frontend proved to be in range
        // (a Bun `int32` field of an object literal; see `lowering::int32`),
        // so the narrowing cast is exact.
        if let (Some(Type::Float), Some(Type::FixedInt(_))) =
            (self.mir.types.get(target), self.mir.types.get(source))
        {
            return Ok(RustExpr::atom(format!(
                "({value_text} as f64)",
                value_text = value_text.as_cast_operand()
            )));
        }
        if let (Some(Type::FixedInt(width)), Some(Type::Float)) =
            (self.mir.types.get(target), self.mir.types.get(source))
        {
            return Ok(RustExpr::atom(format!(
                "({value_text} as {})",
                width.rust_name(),
                value_text = value_text.as_cast_operand()
            )));
        }
        if self.mir.types.get(target) == Some(&Type::Float)
            && self.mir.types.get(source).is_some_and(Type::is_text)
        {
            let js_text = self.mir.types.get(source) == Some(&Type::String);
            return Ok(primitive_cast::string_to_number_call(value_text, js_text));
        }
        if self.mir.types.get(target).is_some_and(Type::is_text)
            && matches!(
                self.mir.types.get(source),
                Some(Type::Bool | Type::Int | Type::FixedInt(_) | Type::Float)
            )
        {
            if self.mir.types.get(target) == Some(&Type::String) {
                return Ok(RustExpr::chain(format!(
                    "JsString::from({value_text}.to_string())",
                    value_text = value_text.tight()
                )));
            }
            return Ok(value_text.postfix(".to_string()"));
        }
        if matches!(
            self.mir.types.get(target),
            Some(Type::Class { name, .. }) if self.is_regexp_class_symbol(*name)?
        ) && self.mir.types.get(source).is_some_and(Type::is_text)
        {
            return Ok(RustExpr::atom(format!(
                "SmeltRegExp::new({value_text}, String::new())",
                value_text = value_text.delimited()
            )));
        }
        // A value at a `Headers` slot is the spec's `HeadersInit` conversion of
        // it: WHATWG says a header list is built from a `Headers`, a
        // `Record<string, string>` or a sequence of name/value pairs, and
        // `headers_conversion_expr` is already that conversion — the `new
        // Headers(init)` constructor and every init-dictionary key go through
        // it. A coercion seam reaches the same pairing whenever an init arm
        // flows into a `Headers`-typed slot (Hono's
        // `responseHeaders ?? (headers as Record<string, string> | undefined)`),
        // and without the arm the record was assigned to the header list
        // unconverted.
        if self.is_headers_class_type(target)? && self.is_headers_init_type(source)? {
            return self.headers_conversion_expr(value_text, source);
        }
        self.rendered_at_optional(value_text, source, target, scope, smelt_owned_value)
    }

    /// Optional rules of [`Self::rendered_at_type`]: wrapping into, and unwrapping out of, `Option`.
    fn rendered_at_optional(
        &self,
        value_text: &RustExpr,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
        smelt_owned_value: RustExpr,
    ) -> Result<RustExpr, EmitError> {
        // `T | int | None` returned at `T = int | None`: the callee's absence
        // and the one its `T` arm holds are layers of the one target.
        if let Some(&Type::Optional(source_inner, absence)) = self.mir.types.get(source)
            && self.binds_optional_arm(source_inner)
        {
            let present =
                self.rendered_at_type(&RustExpr::path("smelt_value"), source_inner, target, scope)?;
            let (_, undefined, null) =
                smelt_hir::type_normalize::peel_optional(&self.mir.types, target);
            let absent = if undefined && null && absence == smelt_hir::Absence::Null {
                "Some(None)"
            } else {
                "None"
            };
            return Ok(RustExpr::atom(format!(
                "match {} {{ Some(smelt_value) => {}, None => {absent} }}",
                smelt_owned_value.delimited(),
                present.delimited()
            )));
        }
        if let Some(reshaped) =
            self.reshape_absence_layers(&smelt_owned_value, source, target, scope)?
        {
            return Ok(reshaped);
        }
        if let (Some(Type::Optional(source_inner, _)), Some(Type::Optional(target_inner, _))) =
            (self.mir.types.get(source), self.mir.types.get(target))
            && self.mir.types.get(*source_inner)
                == Some(&Type::Optional(
                    *target_inner,
                    smelt_hir::Absence::Undefined,
                ))
        {
            return Ok(smelt_owned_value.postfix(".flatten()"));
        }
        if let (Some(Type::Optional(source_inner, _)), Some(Type::Optional(target_inner, _))) =
            (self.mir.types.get(source), self.mir.types.get(target))
        {
            if source_inner == target_inner {
                return Ok(smelt_owned_value);
            }
            return self.optional_value_map_expr(
                &smelt_owned_value,
                *source_inner,
                *target_inner,
                scope,
            );
        }
        // An erased value into `T | null | undefined`: each tag lands on its
        // own layer, `undefined` outside and `null` inside.
        if let (base, true, true) =
            smelt_hir::type_normalize::peel_optional(&self.mir.types, target)
            && !self.is_bare_absent(base)
            && matches!(self.mir.types.get(source), Some(Type::Unknown))
        {
            let mapped_value =
                self.rendered_at_type(&RustExpr::path("smelt_value"), source, base, scope)?;
            return Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "match smelt_unknown_absences({smelt_owned_value}) {{ None => None, Some(None) => Some(None), Some(Some(smelt_value)) => Some(Some({mapped_value})) }}", smelt_owned_value = smelt_owned_value.delimited(), mapped_value = mapped_value.delimited()
            ))));
        }
        // A type parameter that renders as a real Rust generic (a lifted `T`)
        // is a value of its own type, not the carrier: it takes the plain
        // wrapping below.
        if let Some(Type::Optional(inner, _)) = self.mir.types.get(target)
            && (matches!(
                self.mir.types.get(source),
                Some(Type::Unknown | Type::Union(_))
            ) || (matches!(self.mir.types.get(source), Some(Type::TypeParam { .. }))
                && (source != *inner || self.renders_erased(source).unwrap_or(true))))
        {
            let mapped_value =
                self.rendered_at_type(&RustExpr::path("smelt_value"), source, *inner, scope)?;
            if self.optional_inner_preserves_erased_singletons(*inner) {
                return Ok(RustExpr::chain(format!(
                    "Some({mapped_value})",
                    mapped_value = mapped_value.delimited()
                )));
            }
            return Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "match {smelt_owned_value} {{ SmeltUnknown::Null | SmeltUnknown::Undefined => None, smelt_value => Some({mapped_value}) }}", smelt_owned_value = smelt_owned_value.delimited(), mapped_value = mapped_value.delimited()
            ))));
        }
        if let Some(Type::Optional(inner, _)) = self.mir.types.get(target)
            && source == *inner
        {
            return Ok(RustExpr::chain(format!(
                "Some({value_text})",
                value_text = value_text.delimited()
            )));
        }
        // A present value into `T | null | undefined` is present in both
        // layers.
        if let Some(Type::Optional(inner, _)) = self.mir.types.get(target)
            && matches!(self.mir.types.get(*inner), Some(Type::Optional(..)))
            && !matches!(
                self.mir.types.get(source),
                Some(Type::Optional(..) | Type::None(_))
            )
        {
            let mapped_value = self.rendered_at_type(value_text, source, *inner, scope)?;
            return Ok(RustExpr::chain(format!(
                "Some({mapped_value})",
                mapped_value = mapped_value.delimited()
            )));
        }
        if let Some(Type::Optional(inner, _)) = self.mir.types.get(target) {
            if let Some(absence) = self.mir.types.get(source).and_then(Type::bare_absence) {
                return self.absent_value_at(target, absence);
            }
            if self.can_coerce_to_optional_inner(source, *inner)
                || self.is_payload_value(source, *inner)?
            {
                let mapped_value = self.rendered_at_type(value_text, source, *inner, scope)?;
                return Ok(RustExpr::chain(format!(
                    "Some({mapped_value})",
                    mapped_value = mapped_value.delimited()
                )));
            }
        }
        if let Some(Type::Optional(inner, _)) = self.mir.types.get(source)
            && *inner == target
        {
            let absence = self.optional_absence(source);
            return Ok(match self.held_absence(target, absence, scope)? {
                Some(absent) => {
                    smelt_owned_value.postfix(format!(".unwrap_or({})", absent.delimited()))
                }
                None => smelt_owned_value.postfix(PRESENT_AFTER_NARROWING),
            });
        }
        if let Some(Type::Optional(inner, _)) = self.mir.types.get(source) {
            let optional = (*inner, self.optional_absence(source));
            return self.converted_payload(&smelt_owned_value, optional, target, scope);
        }
        self.rendered_across_containers(value_text, source, target, scope)
    }

    /// Conversions between container kinds: a tuple, list, dict or record read as another.
    fn rendered_across_containers(
        &self,
        value_text: &RustExpr,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        // A fixed-arity tuple flowing into a list target (`[T, U] -> V[]`, as
        // when a `zip` result of tuples is passed to `unzipWith`'s
        // `readonly T[][]` parameter with `T` erased). Each tuple field is
        // coerced to the list element type and collected into a `SmeltList`
        // with a fresh id.
        if let (Some(Type::Tuple(source_items)), Some(Type::List(target_item))) =
            (self.mir.types.get(source), self.mir.types.get(target))
        {
            let source_items = source_items.clone();
            let target_item = *target_item;
            let (prefix, base) = if value_text.is_trivial_place() {
                (String::new(), value_text.clone())
            } else {
                (
                    "let smelt_tuple_src = ".to_owned(),
                    RustExpr::path("smelt_tuple_src"),
                )
            };
            let items_text = source_items
                .iter()
                .enumerate()
                .map(|(index, source_item)| {
                    self.rendered_at_type(
                        &RustExpr::tuple_field(&base, index),
                        *source_item,
                        target_item,
                        scope,
                    )
                })
                .collect::<Result<Vec<_>, _>>()?
                .join(", ");
            let list_text = RustExpr::atom(format!(
                "SmeltList::with_id(smelt_next_object_id(), vec![{items_text}])"
            ));
            return if prefix.is_empty() {
                Ok(list_text)
            } else {
                Ok(RustExpr::atom(format!(
                    "{{ {prefix}{value_text}; {list_text} }}",
                    value_text = value_text.delimited(),
                    list_text = list_text.delimited()
                )))
            };
        }
        if let Some(Type::List(target_item)) = self.mir.types.get(target)
            && matches!(
                self.mir.types.get(*target_item),
                Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
            )
            && !matches!(
                self.mir.types.get(source),
                Some(Type::List(_) | Type::Dict(_, _) | Type::Set(_) | Type::Tuple(_))
            )
        {
            let item_text = self.rendered_at_type(value_text, source, *target_item, scope)?;
            return Ok(RustExpr::atom(format!(
                "SmeltList::from(vec![{item_text}])",
                item_text = item_text.delimited()
            ))
            .smelt_list());
        }
        if let (Some(Type::List(source_item)), Some(Type::Tuple(target_items))) =
            (self.mir.types.get(source), self.mir.types.get(target))
        {
            return self.tuple_from_list_expr(value_text, *source_item, target_items, scope);
        }
        if let (Some(Type::Dict(_, source_value)), Some(Type::List(target_item))) =
            (self.mir.types.get(source), self.mir.types.get(target))
        {
            let item_text = self.rendered_at_type(
                &RustExpr::path("smelt_value"),
                *source_value,
                *target_item,
                scope,
            )?;
            return Ok(RustExpr::atom_on(
                &value_text,
                format!(
                    "{value_text}.into_iter().map(|(_, smelt_value)| {item_text}).collect::<SmeltList<_>>()",
                    value_text = value_text.tight(),
                    item_text = item_text.delimited()
                ),
            ));
        }
        if let (Some(Type::List(source_item)), Some(Type::Dict(target_key, target_value))) =
            (self.mir.types.get(source), self.mir.types.get(target))
        {
            let int_ty = self.type_id(Type::Int)?;
            let key_text = if self.mir.types.get(*target_key).is_some_and(Type::is_text) {
                "smelt_index.to_string()".to_owned()
            } else {
                self.rendered_at_type(
                    &RustExpr::cast("smelt_index as i64"),
                    int_ty,
                    *target_key,
                    scope,
                )?
                .into_string()
            };
            let item_text = self.rendered_at_type(
                &RustExpr::path("smelt_value"),
                *source_item,
                *target_value,
                scope,
            )?;
            let target_text = self.collected_container_type(target, scope)?;
            return Ok(RustExpr::opaque(format!(
                "{value_text}.into_iter().enumerate().map(|(smelt_index, smelt_value)| ({key_text}, {item_text})).collect::<{target_text}>()",
                value_text = value_text.tight(),
                item_text = item_text.delimited()
            )));
        }
        if let Some(live) = self.dict_live_widening(value_text, source, target)? {
            return Ok(live);
        }
        if let Some(viewed) = self.dict_accessor_narrowing(value_text, source, target, scope)? {
            return Ok(viewed);
        }
        if let Some(rebuilt) = self.dict_entries_rebuilt(value_text, source, target, scope)? {
            return Ok(rebuilt);
        }
        if let (Some(Type::Dict(source_key, source_value)), Some(Type::Class { .. })) =
            (self.mir.types.get(source), self.mir.types.get(target))
            && let Some(adapter) = self.string_dict_record_adapter(
                value_text,
                *source_key,
                *source_value,
                target,
                scope,
            )?
        {
            return Ok(adapter);
        }
        if self.builtin_value_at_record(source, target) {
            let erased = self.erase_rendered(&value_text.cloned_value(), source)?;
            return self.extract_rendered(&erased, target, scope);
        }
        // Last resort, after every structural rule above has declined: a value
        // asked for at `string` is its STRING CONVERSION. That is what
        // JavaScript does wherever a string is expected, and it is the sibling
        // of the truthiness arm near the top of this function ("a value asked
        // for at `bool` is a truthiness test, not a cast").
        //
        // It is reached only where nothing else has an answer. tsc has already
        // rejected any genuinely ill-typed assignment before Smelt runs; what
        // survives is the shape TypeScript itself permits, `never` flowing into a
        // string slot:
        //
        // ```ts
        // const bufferToString = (buffer: ArrayBuffer): string => {
        //   if (buffer instanceof ArrayBuffer) { return decoder.decode(buffer); }
        //   return buffer;   // `buffer` is `never` here
        // };
        // ```
        //
        // The CLOSURE-bodied spelling of that same function already emitted
        // exactly this conversion (its return channel erases first), so this
        // makes the two paths agree rather than inventing a rule for one.
        if self.mir.types.get(target).is_some_and(Type::is_text)
            && matches!(
                self.mir.types.get(source),
                Some(
                    Type::Class { .. }
                        | Type::List(_)
                        | Type::Set(_)
                        | Type::Dict(_, _)
                        | Type::JsMap(_, _)
                        | Type::Tuple(_)
                )
            )
        {
            let erased = self.erase_rendered(value_text, source)?;
            return self.extract_rendered(&erased, target, scope);
        }
        Ok(value_text.to_owned())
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
        let slot = self.callable_slot(value_text, source);
        // The slot holds the function at the ABI its declaration gave it.
        let call = self
            .structural_record_fields(source)
            .and_then(|fields| fields.into_iter().find(|field| field.ty == call_ty));
        let read = match call {
            Some(field) => self.slot_read_at_substituted_abi(slot, source, field.name)?,
            None => slot,
        };
        Ok(Some(self.rendered_at_type(&read, call_ty, target, scope)?))
    }
}

/// `list` with each element, a `smelt_value`, converted by `element`. Where that
/// is the element itself, nothing is to convert and it stays the same list: two
/// types that render alike, as a type that names itself and its expansion do.
fn list_of_converted(list: &RustExpr, element: &RustExpr) -> RustExpr {
    if element.as_str() == "smelt_value" {
        return RustExpr::atom(format!(
            "Into::<SmeltList<_>>::into({list})",
            list = list.delimited()
        ));
    }
    RustExpr::atom(format!(
        "{{ let smelt_l: SmeltList<_> = {list}.into(); SmeltList::with_id(smelt_l.id(), smelt_l.into_iter().map(|smelt_value| {element}).collect::<Vec<_>>()) }}",
        list = list.tight(),
        element = element.delimited()
    ))
}
