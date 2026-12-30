//! Coercion seam: the one module where a value crosses between its static Rust
//! type and the erased `SmeltUnknown` form. The public surface is a small set of
//! intent-named verbs; the per-type mechanics stay private below them:
//!
//! - `value_at_type(op, target)` / `rendered_at_type(text, src, target)` —
//!   coerce a value to a concrete target type (both endpoints are known and
//!   interned). The general entry. What the types decide is decided first, as
//!   data ([`conversion`]), and written after; only what the operand itself
//!   tells (a constant, a closure, an element read) is asked before that.
//! - `erase(op)` / `erase_rendered(text, src)` — box a typed value into
//!   `SmeltUnknown`. This direction is *target-free*: boxing needs no MIR type.
//! - `extract(op, target)` / `extract_rendered(text, target)` — pull a typed
//!   value back out of `SmeltUnknown`.
//! - `tag_check(op, kind)` — runtime narrowing (`is this tag a String?`), which
//!   is a guard, not value coercion.
//!
//! See CONTEXT.md (## Coercion).

mod adapter_plan;
mod at_type;
pub(super) mod container_step;
mod conversion;
mod erase;
mod extract;
mod function_adapter;
mod optional_step;
mod prop_key;
pub(crate) mod record;
mod record_adapter;
mod record_plan;
mod record_step;
mod record_view;
mod shapes;
mod tag;

use super::*;
use crate::rust::RustExpr;

use crate::erased_list_alias;
use crate::rust::RustShape;
pub(in crate::emitter) use adapter_plan::{
    AdapterPlan, Answer, Argument, ArgumentSource, Held, Passing, Wanted, Wrapped,
};
pub(in crate::emitter) use container_step::{ContainerStep, ListStep};
pub(in crate::emitter) use conversion::{CallableStep, Conversion};
pub(in crate::emitter) use extract::{
    ContainerAdoption, ErasedArrayLink, erased_to_bounded_list_expr,
};
use extract::{SHARED_ITEM, SharedItemConversion, erased_to_list_expr};
pub(in crate::emitter) use optional_step::OptionalStep;
pub(in crate::emitter) use record_step::{RecordStep, SharedObject};
use smelt_hir::FunctionType;

impl FunctionEmitter<'_> {
    /// Rust text copying the erased object `smelt_values` into a typed
    /// dictionary, one `entry` (over `smelt_key`/`smelt_value`) per own
    /// enumerable property.
    ///
    /// A class value's static fields live in their storage, not in the
    /// object's store (which holds its `name` and static methods): in a
    /// program with class values the copy goes through
    /// `smelt_object_property_record`, which adds them to the store's
    /// entries, so `const v: { version: number } = Config` reads
    /// `Config.version` and `(Config as Record<string, F>)["make"]` still
    /// finds the static method.
    fn erased_object_entries_copy(&self, entry: &str) -> String {
        if self.context.demand().has(Need::ClassValue) {
            format!(
                "{{ let smelt_copy = smelt_object_property_record(smelt_values); SmeltRecord::with_id_from_entries(smelt_copy.id, smelt_copy.iter().map(|(smelt_key, smelt_value)| {entry})) }}"
            )
        } else {
            format!(
                "SmeltRecord::with_id_from_entries(smelt_values.id, smelt_values.into_iter().map(|(smelt_key, smelt_value)| {entry}))"
            )
        }
    }

    /// Whether two MIR types render to the SAME Rust type.
    ///
    /// Type identity in MIR is finer-grained than Rust representation: several
    /// distinct `TypeId`s legitimately share one Rust spelling (an erased
    /// `Type::TypeParam` and `Type::Unknown` are both `SmeltUnknown`, a union
    /// with no concrete Rust form likewise). A coercion keyed on `TypeId`
    /// inequality therefore fires for pairs where there is nothing to convert,
    /// and "nothing to convert" is not free: a container coercion rebuilds the
    /// backing buffer, which severs the JavaScript reference identity the source
    /// value carries. Asking about the RENDERING is the question these seams
    /// actually mean.
    pub(crate) fn same_rust_repr(&self, left: TypeId, right: TypeId) -> Result<bool, EmitError> {
        if left == right {
            return Ok(true);
        }
        Ok(self.signature_type(left)? == self.signature_type(right)?)
    }

    /// Converts an operand to Rust text, wrapping into `SmeltUnknown` when needed.
    ///
    /// Renders at the emitter's ambient scope — the type parameters the Rust
    /// item being emitted declares. A position whose target is a *callee-owned*
    /// type must not use that scope; it calls [`Self::value_at_type_in`] with a
    /// scope narrowed to what the callee's emitted signature also spells.
    pub(super) fn value_at_type(
        &self,
        operand: &Operand,
        target: TypeId,
    ) -> Result<RustExpr, EmitError> {
        self.value_at_type_in(operand, target, &self.render_scope())
    }

    /// Whether `function` is an `Iterable<T>`'s thunk, `() => Iterator<T>`: no
    /// parameters, answering a synchronous generator that returns and takes
    /// `undefined` (the frontend's `iterable_thunk_type`).
    pub(super) fn is_iterable_thunk(&self, function: &FunctionType) -> bool {
        function.params.is_empty()
            && !function.is_async
            && matches!(
                self.mir.types.get(function.return_ty),
                Some(Type::Generator { is_async: false, return_ty, next_ty, .. })
                    if matches!(self.mir.types.get(*return_ty), Some(Type::None(_)))
                        && matches!(self.mir.types.get(*next_ty), Some(Type::None(_)))
            )
    }

    /// Converts an operand to Rust text at an explicitly given render scope.
    ///
    /// The scope-taking form of [`Self::value_at_type`]. Every arm below — and
    /// every value-rendering verb they delegate to — asks this one scope rather
    /// than re-deriving the erasure rule at its own depth, which is what makes a
    /// render position's answer about a `Type::TypeParam` single-valued (H42).
    ///
    /// The arms here are the ones that need the operand itself, not only its
    /// rendering: its place, its constant, its closure, or a spelling an operand
    /// has that an inlined fragment cannot. Everything else falls through to
    /// [`Self::rendered_at_type`], the one ladder both entries share.
    pub(super) fn value_at_type_in(
        &self,
        operand: &Operand,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        if let Some(upcast) = self.base_initializer_receiver_upcast_expr(operand, target, scope)? {
            return Ok(upcast);
        }
        if let Some(method) = self.typed_method_value(operand, target, scope)? {
            return Ok(method);
        }
        if let Some(present) = self.declared_present_value(operand, target, scope)? {
            return Ok(present);
        }
        let source_ty = self.operand_ty(operand)?;
        if let Some(empty) = self.written_null_at(operand, target, scope)? {
            return Ok(empty);
        }
        // A function at an object type: its `name` and `length` read off the
        // operand itself, where the static name is known.
        if let Some(record) = self.function_record_expr(
            function_name::FunctionValue::Operand(operand),
            source_ty,
            target,
        )? {
            return Ok(record);
        }
        let operand_expr = self.operand_expr(operand)?;
        if self.builtin_value_at_record(source_ty, target) {
            return self.rendered_at_type(&operand_expr, source_ty, target, scope);
        }
        if let Some(wrapped) = self.callable_interface_from_function_expr(
            Some(operand),
            &operand_expr,
            (source_ty, target),
            scope,
        )? {
            return Ok(wrapped);
        }
        let conversion = self.convert(source_ty, target, scope)?;
        if matches!(
            conversion,
            Conversion::Key { .. } | Conversion::PyInt(_) | Conversion::Member
        ) {
            return self.write_conversion(conversion, &operand_expr, (source_ty, target), scope);
        }
        // A function goes into an `Any` as the shared handle its type names.
        if source_ty != target
            && matches!(self.mir.types.get(target), Some(Type::PyValue))
            && matches!(self.mir.types.get(source_ty), Some(Type::Function(_)))
        {
            let handle = self.value_at_type_in(operand, source_ty, scope)?;
            // A binding of the closure itself has the closure's own type.
            let shared = RustExpr::atom(format!(
                "{{ let smelt_function: {} = {}; smelt_function }}",
                self.rendered_type(source_ty)?,
                handle.delimited()
            ));
            return self.rendered_at_type(&shared, source_ty, target, scope);
        }
        if source_ty != target
            && matches!(operand, Operand::Const(_))
            && matches!(self.mir.types.get(target), Some(Type::PyValue))
            && self.erased_reason(source_ty, scope).is_none()
        {
            return Ok(Self::owned_python_value(&operand_expr));
        }
        if let Conversion::Python(_) = conversion {
            return self.write_conversion(conversion, &operand_expr, (source_ty, target), scope);
        }
        let _python_crossing = self.open_python_crossing(source_ty, target, scope);
        if conversion == Conversion::KeyOfUnion {
            return self.key_of_union(&operand_expr.cloned_value(), source_ty);
        }
        // A function operand renders as a borrow of its binding, and a union arm
        // owns its value: the binding may be read again after the injection.
        let owned_text = if matches!(self.mir.types.get(source_ty), Some(Type::Function(_)))
            && matches!(operand, Operand::Copy(Place::Local(_)))
        {
            operand_expr.cloned_value()
        } else {
            operand_expr.clone()
        };
        // An operand at `bool` that a guard narrowed to the boolean arm of its
        // union is that arm, and says so when the guard was wrong.
        if conversion == Conversion::Truth
            && let Some(step) = self.union_step(source_ty, target, scope)?
        {
            return self.write_union_step(&step, &owned_text, (source_ty, target), scope);
        }
        if let Conversion::Union(_) = conversion {
            return self.write_conversion(conversion, &owned_text, (source_ty, target), scope);
        }
        let target_is_erased = matches!(
            self.mir.types.get(target),
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
        ) && self.concrete_union_members(target).is_none()
            || self.is_erased_class_type(target);
        if target_is_erased
            && let Operand::Copy(Place::Field { base, field })
            | Operand::Move(Place::Field { base, field }) = operand
            && matches!(
                self.mir.types.get(self.local_decl(*base)?.ty),
                Some(Type::String | Type::PyStr)
            )
        {
            let (field_text, field_source_ty) =
                self.string_field_read(&self.local_value(*base)?, *field)?;
            return self.erase_rendered(&RustExpr::opaque(field_text), field_source_ty);
        }
        if source_ty == target && !matches!(self.mir.types.get(target), Some(Type::Function(_))) {
            return self.operand_expr(operand);
        }
        if (self.is_fresh_empty_dict(operand)
            || self.is_fresh_record_at(operand, source_ty, target))
            && self.rebuilds_entries(source_ty, target, scope)
        {
            return self.write_dict_entries(&operand_expr, (source_ty, target), scope);
        }
        if let Some(Type::TypeParam { name }) = self.mir.types.get(target)
            && scope.spells(*name)
        {
            // A `T | undefined` in a slot of `T` (`return record[key]`): a
            // present value is already at the slot's type.
            if let Some(&Type::Optional(inner, absence)) = self.mir.types.get(source_ty)
                && inner == target
            {
                let absent = self.absence_of_type_param(*name, absence)?;
                return Ok(
                    operand_expr.postfix(format!(".unwrap_or_else(|| {})", absent.delimited()))
                );
            }
            return self.rendered_at_type(&operand_expr, source_ty, target, scope);
        }
        if matches!(
            self.mir.types.get(target),
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
        ) && self.concrete_union_members(target).is_none()
        {
            // A JS element read flowing into an erased slot keeps its own
            // fallibility, exactly as the `Option<..>` target above does: an
            // out-of-range read is `undefined`, so it must erase to
            // `SmeltUnknown::Undefined` rather than be made total first and
            // erase as the element type's missing value (`''`, `0`, `[]`).
            if let Some(read) = self.erased_element_read_expr(operand)? {
                return Ok(read);
            }
            return self.erase(operand);
        }
        if self.is_erased_class_type(target) {
            if let Some(read) = self.erased_element_read_expr(operand)? {
                return Ok(read);
            }
            return self.erase(operand);
        }
        // JavaScript keeps `null` and `undefined` distinct under `===`
        // (`undefined === null` is false). An `Option<SmeltUnknown>` slot has
        // room for both: `None` is the absent/`undefined` case and a present
        // `SmeltUnknown::Null` payload is an explicit `null` (see
        // `optional_inner_preserves_erased_singletons`). Storing JS `null` as
        // `Some(SmeltUnknown::Null)` is what lets the strict comparison in
        // `optional_erased_singleton_equality_expr` answer `x === null`
        // correctly; folding it into `None` made `x !== null` true for a slot
        // that holds `null`. Slots whose payload cannot carry the tag (a
        // concrete inner or a tagged union with no nullish arm) keep the
        // collapsed `None` encoding. A slot whose type has a `null` layer of
        // its own stores `null` there instead (`absent_value_at` below).
        // `undefined` in a `T | null` slot is a value of `T` the same way.
        // Python has one absent value, which is the optional's own.
        if self.absent_spelling() == AbsentSpelling::Undefined
            && let Some((tag, layered)) = self.absent_constant_tag(operand, target)
            && !layered
            && let Some(Type::Optional(inner, _)) = self.mir.types.get(target)
            && self.optional_inner_preserves_erased_singletons(*inner)
        {
            return Ok(RustExpr::chain(format!(
                "Some({})",
                self.rendered_at_type(
                    &self.carrier_expr(self.carrier()?, &RustExpr::atom(tag)),
                    self.type_id(Type::Unknown)?,
                    *inner,
                    scope
                )?
                .delimited()
            )));
        }
        // `undefined` in a JavaScript `number` slot (a tuple or list literal's
        // element, an argument) is the number hole, the same value a missing
        // element of a `number[]` reads as (`element_missing_value`), so the
        // two compare equal and print as `undefined`.
        if matches!(operand, Operand::Const(Constant::Undefined))
            && self.indexes_utf16()
            && matches!(self.mir.types.get(target), Some(Type::Float))
        {
            return Ok(RustExpr::chain("smelt_number_hole()"));
        }
        // Any other `null`/`undefined` constant is its absent value at the
        // slot's type: `JsNull`/`()`, an optional's `None`, `Some(None)` in a
        // `T | null | undefined`, `Some(JsNull)` in a `null | undefined`, the
        // erased tag. A `null` in a `T | null` slot is its `None` whatever `T`
        // is: a generic body compiled once for every `T` tests `is_none()`.
        if let Operand::Const(constant @ (Constant::None | Constant::Undefined)) = operand {
            let absence = constant
                .absence(self.function.language)
                .unwrap_or(smelt_hir::Absence::Undefined);
            return self.absent_value_at(target, absence);
        }
        if let Some(read) =
            self.operand_at_optional_or_callable(operand, &conversion, (source_ty, target), scope)?
        {
            return Ok(read);
        }
        self.rendered_at_type(&operand_expr, source_ty, target, scope)
    }

    /// The erased tag of the absent value `operand` is written as, `null` or
    /// `undefined`, and whether `target` has an optional layer of its own for it.
    fn absent_constant_tag(
        &self,
        operand: &Operand,
        target: TypeId,
    ) -> Option<(&'static str, bool)> {
        let Operand::Const(constant @ (Constant::None | Constant::Undefined)) = operand else {
            return None;
        };
        let (_, undefined, null) =
            smelt_hir::type_normalize::peel_optional(&self.mir.types, target);
        Some(if matches!(constant, Constant::None) {
            ("SmeltUnknown::Null", null)
        } else {
            ("SmeltUnknown::Undefined", undefined)
        })
    }

    /// Marks a `source` → `target` structural coercion as being expanded.
    ///
    /// Returns `None` when the pair is already on
    /// [`FunctionEmitter::type_expansion_stack`], i.e. when the caller is about
    /// to re-enter an expansion it is already inside. Callers treat that as "no
    /// structural adapter available" and fall back to their remaining rules,
    /// which is what keeps mutually recursive record/callable shapes from
    /// exhausting the stack. The returned guard pops the pair on drop, so an
    /// early `?` return cannot leave the stack unbalanced.
    pub(super) fn enter_type_expansion(
        &self,
        source: TypeId,
        target: TypeId,
    ) -> Option<TypeExpansionGuard<'_>> {
        if self
            .conversions
            .type_expansion_stack
            .borrow()
            .contains(&(source, target))
        {
            return None;
        }
        Some(helper_reservation::push_entry(
            &self.conversions.type_expansion_stack,
            (source, target),
        ))
    }

    /// Whether the conversion of `source` to `target` is being written.
    pub(super) fn is_type_expanding(&self, source: TypeId, target: TypeId) -> bool {
        let expanding = self.conversions.type_expansion_stack.borrow();
        expanding.contains(&(source, target))
    }

    /// Coerces already-rendered Rust value text from a known source type to a destination type.
    ///
    /// `scope` is the render position's type-parameter environment
    /// ([`RenderScope`]). It decides, once for the whole render, whether a
    /// `Type::TypeParam` reached anywhere below is spellable as a Rust
    /// identifier or erases to `SmeltUnknown`, and every side of the position —
    /// the coerced entries, the recovered entries
    /// ([`Self::extract_rendered`]), and the container annotation
    /// ([`Self::collected_container_type`]) — asks that same scope. An
    /// ordinary emit site passes `&self.render_scope()`, the lexical scope of
    /// the Rust item being emitted; a site inside the recursion forwards the
    /// scope it was given rather than re-deriving one at its own depth. See
    /// `render_scope` for why that was the H42 defect.
    pub(super) fn rendered_at_type(
        &self,
        value_text: &RustExpr,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        // A mapped type's values are stored as its base's (`Type::Mapped`).
        // A union keeps a mapped arm apart from its base, so the union
        // adapters see the mapped side first; every other conversion is the
        // base's.
        let stored_source = self.mir.types.stored(source);
        let stored_target = self.mir.types.stored(target);
        if (stored_source, stored_target) != (source, target) {
            if let Some(step) = self.union_step(source, target, scope)? {
                return self.write_union_step(&step, value_text, (source, target), scope);
            }
            return self.rendered_at_type(value_text, stored_source, stored_target, scope);
        }
        let conversion = self.convert(source, target, scope)?;
        // A conversion of one value says itself what it moves across the erased
        // runtime; one with parts has a reason for all of them.
        let _python_crossing = match conversion {
            Conversion::Key { .. }
            | Conversion::PyInt(_)
            | Conversion::Member
            | Conversion::Python(_) => None,
            Conversion::Same
            | Conversion::KeyOfUnion
            | Conversion::Truth
            | Conversion::Number(_)
            | Conversion::Text(_)
            | Conversion::Present { .. }
            | Conversion::ThroughErased
            | Conversion::Erase
            | Conversion::Recover
            | Conversion::Absent(_)
            | Conversion::Host(_)
            | Conversion::Container(_)
            | Conversion::Optional(_)
            | Conversion::Union(_)
            | Conversion::HeldContainer
            | Conversion::Exception
            | Conversion::Callable(_)
            | Conversion::Record(_) => self.open_python_crossing(source, target, scope),
        };
        self.write_conversion(conversion, value_text, (source, target), scope)
    }
}

/// Scope guard that pops a type pair off
/// [`FunctionEmitter::type_expansion_stack`] when the expansion finishes.
///
/// Held by value at the expansion site (see
/// [`FunctionEmitter::enter_type_expansion`]) so the stack stays balanced even
/// when the expansion returns an `EmitError` through `?`.
type TypeExpansionGuard<'emit> = helper_reservation::StackEntryGuard<'emit, (TypeId, TypeId)>;

/// The two directional verbs of the seam. Adapters below re-enter here for
/// every nested crossing (a callback's arguments, a record's fields), so the
/// recursion over a type's structure runs through the seam, not sideways
/// between adapters.
impl FunctionEmitter<'_> {
    /// Converts a statically typed operand into a tagged `SmeltUnknown` value.
    ///
    /// [`Self::erase_value`] is the rule; the arms here are what only the
    /// operand can tell: the constant it is, a dictionary nobody else has seen
    /// yet, and the closure a function is.
    pub(in crate::emitter) fn erase(&self, operand: &Operand) -> Result<RustExpr, EmitError> {
        if matches!(operand, Operand::Const(Constant::Undefined)) {
            return Ok(self.carrier_expr(self.carrier()?, &RustExpr::undefined()));
        }
        let text = self.operand_expr(operand)?;
        let ty = self.operand_ty(operand)?;
        if self.keeps_python_kind(ty) {
            return self.erase_value(&RenderedValue::new(text, ty));
        }
        match self.mir.types.get(ty) {
            Some(Type::TypeParam { name }) if !self.current_function_has_type_param(*name) => {
                Ok(text)
            }
            // A dictionary written here has no other holder to stay live with.
            Some(Type::Dict(key, item))
                if (self.mir.types.get(*key).is_some_and(Type::is_text)
                    || self.is_prop_key_record_key(*key))
                    && self.mir.types.get(*item) != Some(&Type::Unknown)
                    && self.dict_erases_live(*item)
                    && !self.dict_erases_live_at(operand, *item) =>
            {
                let value_wrap = self.erase_rendered(&RustExpr::bound("smelt_value"), *item)?;
                if self.is_prop_key_record_key(*key) {
                    return Ok(text.postfix(format!(
                        ".to_unknown_with(|smelt_value| {})",
                        value_wrap.delimited()
                    )));
                }
                let adapter = self.typed_container_adapter(*item, &value_wrap);
                Ok(text
                    .cloned_value()
                    .postfix(self.carrier_format(self.carrier()?, format_args!("{adapter}"))))
            }
            Some(Type::Function(_)) => {
                let erased = self.erase_function_operand(operand)?;
                self.mark_erased_inline_constructor(operand, erased)
            }
            // Both erasures take their value whole, and erasing is looking: the
            // place keeps it. A future is a handle, so the erased one is the
            // same promise.
            Some(kind @ (Type::Union(_) | Type::Future(_)))
                if matches!(kind, Type::Future(_)) || self.concrete_union_members(ty).is_some() =>
            {
                self.erase_value(&RenderedValue::new(text.cloned_value(), ty))
            }
            _ => self.erase_value(&RenderedValue::new(text, ty)),
        }
    }

    /// Wrap a rendered value expression with a known static type into `SmeltUnknown`.
    ///
    /// Transitional wrapper: callers that still thread bare `(text, type)` reach
    /// the [`RenderedValue`]-based [`FunctionEmitter::erase_value`] through here
    /// by treating the text as a primary/postfix [`Precedence::Atom`]. New
    /// callers should build a [`RenderedValue`] with the right precedence and
    /// call [`FunctionEmitter::erase_value`] directly so erase can parenthesize
    /// loose operands itself.
    pub(in crate::emitter) fn erase_rendered(
        &self,
        value_text: &RustExpr,
        ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        self.erase_value(&RenderedValue::new(value_text.clone(), ty))
    }

    /// Emits extraction from `SmeltUnknown` into a concrete Rust type.
    ///
    /// JavaScript and Python code often narrows dynamic values through guards
    /// the frontend cannot fully preserve after generic or regex surfaces erase
    /// the shape. Keep primitive extraction total where the source language has
    /// a defined coercion/default instead of turning those paths into generated
    /// Rust panics.
    pub(in crate::emitter) fn extract(
        &self,
        value: &Operand,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        // The primitive-target arms of `extract_rendered` (`Bool`/`Int`/
        // `Float`/`String`) match directly on a `SmeltUnknown` scrutinee. A
        // caller that reaches here with an already-concrete `Option` source whose
        // inner type is itself concrete — e.g. an `Option<String>` array element
        // coerced to a `String` method receiver — must instead go through the
        // general concrete coercion, which unwraps the `Option`. (List/Dict and
        // other targets normalize their source through `into_smelt_unknown`
        // first, so they still accept a non-erased source.) `value_at_type`
        // handles a non-erased `Option` source directly without delegating back
        // to `extract`, so this cannot recurse.
        if let Some(empty) = self.written_null_at(value, target, scope)? {
            return Ok(empty);
        }
        let source_ty = self.operand_ty(value)?;
        let target_is_primitive = matches!(
            self.mir.types.get(target),
            Some(
                Type::Bool
                    | Type::Int
                    | Type::PyInt
                    | Type::FixedInt(_)
                    | Type::Float
                    | Type::Variants(_)
                    | Type::String
                    | Type::PyStr
            )
        );
        let source_inner_is_erased = matches!(
            self.mir.types.get(source_ty),
            Some(Type::Optional(inner, _)) if self.has_dynamic_shape(*inner)
        );
        // The same holds for a FUNCTION target that is the optional's own inner
        // type: a narrowed `Option<Rc<dyn Fn ..>>` unwraps to its function. The
        // erased path below matched it as a `SmeltUnknown`, which an
        // `Option<Rc<dyn Fn>>` is not (E0308), so it never compiled. Other
        // inner types keep the erased extraction and its handling of an absent
        // value (e.g. `Array.from(null)` reaching an iterable extraction).
        let target_is_source_inner =
            matches!(
                self.mir.types.get(source_ty),
                Some(Type::Optional(inner, _)) if *inner == target
            ) && matches!(self.mir.types.get(target), Some(Type::Function(_)));
        if (target_is_primitive || target_is_source_inner)
            && matches!(self.mir.types.get(source_ty), Some(Type::Optional(..)))
            && !source_inner_is_erased
        {
            return self.value_at_type(value, target);
        }
        // A bare function value (`Rc<dyn Fn ...>`) crossing into a record/list
        // extraction cannot be fed straight to the `into_smelt_unknown()` arms:
        // the erased-function Rust type does not implement `IntoSmeltUnknown`.
        // Wrap it into a `SmeltUnknown::Function` at the boundary first, then
        // extract from that erased value.
        // So is a container of functions, which has no impl either.
        // An error instance erases to the properties it owns, in their order,
        // which its impl does not know (`classes::place_error_name`).
        if self.holds_bare_function(source_ty)
            || matches!(self.mir.types.get(source_ty), Some(Type::Class { name, .. })
                if self.error_base_name(*name).is_some())
        {
            let erased = self.erase(value)?;
            return self.extract_rendered(&erased, target, scope);
        }
        // A RECORD source needs the same normalization for the same reason. The
        // fetch-runtime arm of `extract_rendered` hands its text straight to
        // `SmeltFromUnknown::smelt_from_unknown`, which takes a `SmeltUnknown`,
        // so an object literal flowing into a `Response`/`Headers` position
        // (`{}` at a `Response`-returning slot) reached it as a `SmeltRecord`
        // and produced an E0308 naming neither the source line nor the reason.
        // Erasing here keeps `extract_rendered`'s contract — its text IS an
        // erased value — instead of teaching one of its arms to re-derive the
        // source type it was never given.
        if matches!(self.mir.types.get(source_ty), Some(Type::Dict(_, _)))
            && matches!(self.mir.types.get(target), Some(Type::Class { .. }))
            && self.is_fetch_runtime_class_type(target)?
        {
            let erased = self.erase(value)?;
            return self.extract_rendered(&erased, target, scope);
        }
        let text = self.operand_expr(value)?;
        // A union whose enum misreads an absent value it holds likewise erases
        // by its source type before the extraction reads it, and so does one
        // with no arm for a primitive target: an erased arm may hold it
        // (`T | boolean` read as a string).
        if self.concrete_union_members(source_ty).is_some() {
            if let Some(erased) = self.hoisted_erasure(source_ty, &text.cloned_value())? {
                return self.extract_rendered(&erased, target, scope);
            }
            if target_is_primitive {
                let erased = self.erase(value)?;
                return self.extract_rendered(&erased, target, scope);
            }
        }
        self.extract_rendered(&text, target, scope)
    }

    /// Emits checked extraction from an already-rendered `SmeltUnknown` value.
    ///
    /// `scope` is the render position's type-parameter environment, threaded in
    /// by [`Self::rendered_at_type`] (or built by an ordinary emit site with
    /// `self.render_scope()`). The `Type::TypeParam` arm below recovers the
    /// value as the Rust generic exactly when `scope` spells that name, which is
    /// the same query the coercion path and the container annotation ask — so
    /// the recovered entries cannot carry a `T` the annotation erased, or vice
    /// versa.
    ///
    /// An erased `null` is no value of a type without one, and throws
    /// ([`Self::refuses_null`]).
    pub(in crate::emitter) fn extract_rendered(
        &self,
        text: &RustExpr,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        if self.refuses_null(target) {
            // A number is read out of the value where it is.
            if matches!(
                self.mir.types.get(target),
                Some(Type::Int | Type::Float | Type::BigInt)
            ) {
                let checked = RustExpr::reference(self.carrier_format(
                    self.carrier()?,
                    format_args!(
                        "smelt_seen_not_null({}, {:?})",
                        text.looked_at().delimited(),
                        self.js_type_name(target)
                    ),
                ));
                return self.extract_present(&checked, target, scope);
            }
            let checked = RustExpr::chain(self.carrier_format(
                self.carrier()?,
                format_args!(
                    "smelt_not_null({}, {:?})",
                    text.cloned_value().delimited(),
                    self.js_type_name(target)
                ),
            ))
            .owned();
            return self.extract_present(&checked, target, scope);
        }
        self.extract_present(text, target, scope)
    }

    /// The value of `target` for the operand `operand`, a `null` the source writes
    /// itself ([`Self::is_written_null`]); `None` for any other operand, and
    /// where `target` has no empty value.
    fn written_null_at(
        &self,
        operand: &Operand,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !self.is_written_null(operand) || !self.empty_for_written_null(target) {
            return Ok(None);
        }
        let source_ty = self.operand_ty(operand)?;
        let erased = matches!(self.mir.types.get(source_ty), Some(Type::Unknown));
        if erased && self.refuses_null(target) {
            self.extract_present(&self.operand_expr(operand)?, target, scope)
        } else {
            self.absent_value_at(target, smelt_hir::Absence::Null)
        }
        .map(Some)
    }

    /// Whether `operand` is a `null` the source writes at an erased type where it
    /// is used (`null as any`, `null as unknown as T`), as against one a binding
    /// holds.
    fn is_written_null(&self, operand: &Operand) -> bool {
        let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) = operand
        else {
            return false;
        };
        self.function.language != smelt_hir::Language::Python
            && self
                .local_decl(*local)
                .is_ok_and(|decl| decl.kind == LocalKind::Temp)
            && match self.single_assigned_value(*local) {
                Some(Rvalue::Use(value) | Rvalue::UnknownCast { value, .. }) => {
                    matches!(value, Operand::Const(Constant::None)) || self.is_written_null(value)
                }
                _ => false,
            }
    }

    /// Whether `target` has no `null` and an empty value stands for one the
    /// source writes there, as for a bare `null` (`null!`): a function that
    /// ignores the argument (`f(null as any)`) still runs. An object of a class
    /// or a record has no such value.
    fn empty_for_written_null(&self, target: TypeId) -> bool {
        self.refuses_null(target)
            || matches!(
                self.mir.types.get(target),
                Some(Type::Set(_) | Type::JsMap(..) | Type::Symbol)
            )
            || self.concrete_union_members(target).is_some()
    }

    /// Whether the extraction at `target` checks for `null` itself: a value of
    /// the type is never `null`, and its conversion would otherwise answer
    /// `null` with a value of the type (`""`, `NaN`, `[]`).
    ///
    /// The conversion to a record, a union, a `Set` and a class of the runtime
    /// checks on its own, wherever it is called from. A `boolean` takes `null`
    /// as `false`: what asks for one (`if`, `!`, a predicate's caller) does so
    /// in JavaScript too, and never throws. Python's `None` converts as it did.
    fn refuses_null(&self, target: TypeId) -> bool {
        self.function.language != smelt_hir::Language::Python
            && matches!(
                self.mir.types.get(target),
                Some(
                    Type::String
                        | Type::Float
                        | Type::Int
                        | Type::BigInt
                        | Type::List(_)
                        | Type::Dict(..)
                        | Type::Tuple(_)
                        | Type::Function(_)
                )
            )
    }

    /// [`Self::extract_rendered`] of a value known not to be a `null` that
    /// `target` lacks.
    pub(in crate::emitter) fn extract_present(
        &self,
        text: &RustExpr,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        if self.carries_python_container(target) {
            return self.carried_python_value(text, target, |carried| {
                self.extract_erased(carried, target, scope)
            });
        }
        Ok(text.converted_to(self.extract_erased(text, target, scope)?))
    }

    /// What an untyped container becomes when the typed one of `item`s is built
    /// from it: a view, where the program converts arguments of methods and an
    /// `item` converts both ways. The functions such an argument holds come back
    /// from their erasure (`class_proto::method_containers`); a list of
    /// callbacks that no method takes does not, and is never a view.
    fn container_adoption(&self, item: TypeId) -> ContainerAdoption {
        if !self.context.demand().has(Need::ArgumentAliases) {
            return ContainerAdoption::None;
        }
        if !record_coercion::type_round_trips_unknown(self.mir, self.context, item) {
            return ContainerAdoption::Refused;
        }
        ContainerAdoption::View
    }

    /// [`Self::extract_rendered`] of a value that came as a JavaScript one.
    fn extract_erased(
        &self,
        text: &RustExpr,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        // `text` is usually already an owned temporary (an operand render clones the local
        // it reads), so take an owned copy rather than deep-copying it a second time.
        let smelt_owned_text = text.cloned_value();
        match self.mir.types.get(target) {
            Some(Type::Unknown) => Ok(text.to_owned()),
            // A mapped type's values are stored as its base's.
            Some(&Type::Mapped(base)) => self.extract_erased(text, base, scope),
            // An erased `Date` keeps the marker record; the concrete `SmeltDate`
            // recovers through its own adapter (the runtime-class arm below).
            Some(Type::Class { name, .. })
                if self.stdlib_class_of_symbol(*name)? == Some(smelt_stdlib::StdlibClass::Date) && self.is_erased_class_type(target) =>
            {
                Ok(text.to_owned())
            }
            // Extracting an erased value into the unit type means the source
            // language discards it (a `=> void` callback ignores whatever it
            // returns; JS does not assert the value is null), so it is dropped, not
            // checked: `tap(identity)` and a `vi.fn<(x) => void>` transformer return
            // values here.
            Some(Type::None(_)) => Ok(RustExpr::atom(format!(
                "{{ let _ = {smelt_owned_text}; {unit} }}",
                smelt_owned_text = smelt_owned_text.delimited(),
                unit = self.default_value(target)?.as_str()
            ))),
            // A bigint is extracted the way its scalar siblings below are: an
            // exhaustive match over the tags, keeping the `BigInt` tag's exact
            // value and coercing the primitives a dynamic value can hold
            // exactly as `SmeltFromUnknown for BigInt` does.
            // A symbol and a property key extract through their runtime
            // `SmeltFromUnknown` adapters: the symbol tag's spelling moves into
            // the typed value, and a key is `ToPropertyKey` of whatever arrived.
            Some(Type::Symbol) => Ok(RustExpr::chain(self.carrier_format(self.carrier()?, format_args!(
                "<SmeltSymbol as SmeltFromUnknown>::smelt_from_unknown({smelt_owned_text})", smelt_owned_text = smelt_owned_text.delimited()
            )))),
            Some(Type::PropKey) => Ok(RustExpr::chain(self.carrier_format(self.carrier()?, format_args!(
                "SmeltToPropKey::smelt_to_prop_key(&({smelt_owned_text}))", smelt_owned_text = smelt_owned_text.delimited()
            )))),
            Some(Type::BigInt) => Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "match {looked_at} {{ SmeltUnknown::BigInt(smelt_value) => smelt_value.clone(), SmeltUnknown::Number(smelt_value) => smelt_bigint_from_number(*smelt_value).unwrap_or_default(), SmeltUnknown::String(smelt_value) => smelt_bigint_from_string(smelt_value).unwrap_or_default(), SmeltUnknown::Bool(smelt_value) => {big}::from(i64::from(*smelt_value)), SmeltUnknown::Null | SmeltUnknown::Undefined | SmeltUnknown::Symbol(_) | SmeltUnknown::Array(_) | SmeltUnknown::Object(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_) => {big}::default() }}",
                big = crate::bigint_prelude::BIGINT_TYPE, looked_at = text.cloned_value().looked_at().delimited()
            )))),
            Some(Type::Bool) => Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "match {looked_at} {{ SmeltUnknown::Null | SmeltUnknown::Undefined => false, SmeltUnknown::Bool(smelt_value) => *smelt_value, SmeltUnknown::Number(smelt_value) => *smelt_value != 0.0 && !smelt_value.is_nan(), SmeltUnknown::String(smelt_value) => !smelt_value.is_empty(), {smelt_bigint_arm}SmeltUnknown::Symbol(_) | SmeltUnknown::Array(_) | SmeltUnknown::Object(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_) => true }}", smelt_bigint_arm = self.optional_tag_arms(bigint::TagReading::Truth), looked_at = text.cloned_value().looked_at().delimited()
            )))),
            Some(Type::Float) => Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "match {looked_at} {{ {smelt_boxed_arm}SmeltUnknown::Number(smelt_value) => *smelt_value, SmeltUnknown::Object(smelt_value) => match smelt_value.get(\"{SMELT_DATE}\") {{ Some(SmeltUnknown::Number(smelt_value)) => smelt_value, _ => f64::NAN }}, SmeltUnknown::String(smelt_value) => smelt_js_string_to_number(smelt_value), SmeltUnknown::Bool(smelt_value) => if *smelt_value {{ 1.0 }} else {{ 0.0 }}, {smelt_bigint_arm}SmeltUnknown::Null | SmeltUnknown::Undefined | SmeltUnknown::Symbol(_) | SmeltUnknown::Array(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_) => f64::NAN }}", smelt_boxed_arm = self.boxed_primitive_arm(bigint::TagReading::Number), smelt_bigint_arm = self.optional_tag_arms(bigint::TagReading::Number), looked_at = text.cloned_value().looked_at().delimited()
            )))),
            Some(Type::Int) => self.extract_int(&smelt_owned_text),
            // Throws for a value that is no `int32`: nothing is cut to fit.
            Some(Type::FixedInt(smelt_hir::IntWidth::I32)) => {
                Ok(RustExpr::chain(self.carrier_format(self.carrier()?, format_args!(
                    "<i32 as SmeltFromUnknown>::smelt_from_unknown({smelt_owned_text})", smelt_owned_text = smelt_owned_text.delimited()
                ))))
            }
            // A Python `int` read back out of the carrier (a `json.loads`
            // result, a value through an erased generic): the runtime's adapter.
            Some(Type::PyValue) => {
                self.python_value_crossing(text, python_value::PythonCrossing::FromErased)
            }
            Some(Type::PyInt) => Ok(RustExpr::chain(self.carrier_format(self.carrier()?, format_args!(
                "<SmeltPyInt as SmeltFromUnknown>::smelt_from_unknown({smelt_owned_text})", smelt_owned_text = smelt_owned_text.delimited()
            )))),
            // Reading an erased value out into a `String` slot is not the JS
            // `String(x)` CONVERSION -- nothing in the source asked for one; the
            // slot's declared type simply says `string`. So absence must not
            // become the conversion's answer `"undefined"`: the slot cannot
            // represent absence at all, and inventing a five-letter string for
            // it makes the erased side disagree with the very same absence
            // written as a literal, which the typed side renders as the type's
            // default (`String::new()`). `Null` has always answered
            // `String::new()` here rather than `"null"` for exactly that
            // reason; `Undefined` was the arm that had drifted, and a
            // `[3, undefined]` expectation therefore compared unequal to the
            // `[3, undefined]` a callee produced. The real conversion lives in
            // `strings.rs` (`String(x)`, template literals, a `replace`
            // replacer's return) and keeps `"undefined"`.
            //
            // The honest representation of an absent `string` is
            // `Optional(String)`; where the declared type refuses it (here a
            // library overload asserting `[number, string][]` for a `zip` that
            // pads with `undefined`) the type's default is the closest the slot
            // can come -- and it is at least the SAME answer on both sides of a
            // comparison.
            // A JavaScript string target takes the erased payload itself and
            // transcodes only the text a non-string value coerces to.
            Some(Type::String) => Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "match {smelt_owned_text} {{ SmeltUnknown::String(smelt_value) => smelt_value, smelt_other => JsString::from(match smelt_other {{ {smelt_boxed_arm}{smelt_bigint_arm}SmeltUnknown::String(smelt_value) => smelt_value.to_string(), SmeltUnknown::Symbol(smelt_value) => smelt_symbol_to_string(&smelt_value), SmeltUnknown::Number(smelt_value) => smelt_number_to_string(smelt_value), SmeltUnknown::Bool(smelt_value) => smelt_value.to_string(), SmeltUnknown::Null | SmeltUnknown::Undefined => String::new(), SmeltUnknown::Array(_) | SmeltUnknown::Object(_) => \"[object Object]\".to_owned(), SmeltUnknown::Function(_) => \"function () {{ [native code] }}\".to_owned(), SmeltUnknown::Promise(_) => \"[object Promise]\".to_owned() }}) }}", smelt_boxed_arm = self.boxed_primitive_arm(bigint::TagReading::Text), smelt_bigint_arm = self.optional_tag_arms(bigint::TagReading::Text), smelt_owned_text = smelt_owned_text.delimited()
            )))),
            Some(Type::PyStr) => Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "match {looked_at} {{ {smelt_boxed_arm}{smelt_bigint_arm}SmeltUnknown::String(smelt_value) => smelt_value.to_string(), SmeltUnknown::Symbol(smelt_value) => smelt_symbol_to_string(smelt_value), SmeltUnknown::Number(smelt_value) => smelt_number_to_string(*smelt_value), SmeltUnknown::Bool(smelt_value) => smelt_value.to_string(), SmeltUnknown::Null | SmeltUnknown::Undefined => String::new(), SmeltUnknown::Array(_) | SmeltUnknown::Object(_) => \"[object Object]\".to_owned(), SmeltUnknown::Function(_) => \"function () {{ [native code] }}\".to_owned(), SmeltUnknown::Promise(_) => \"[object Promise]\".to_owned() }}", smelt_boxed_arm = self.boxed_primitive_arm(bigint::TagReading::Text), smelt_bigint_arm = self.optional_tag_arms(bigint::TagReading::Text), looked_at = text.cloned_value().looked_at().delimited()
            )))),
            // Iterable-to-list extraction inspects the source through the
            // `SmeltUnknown` variant space (array/string/`Symbol.iterator`). The
            // source expression is usually erased already, but a statically typed
            // `SmeltList<_>` or `Option<SmeltList<_>>` (e.g. `Array.from(arr)`
            // where `arr: ArrayLike<T> | null | undefined`) reaches here too, so
            // normalize through the `IntoSmeltUnknown` boundary adapter first
            // rather than matching `SmeltUnknown::` arms against a non-erased
            // value. The adapter is identity on an existing `SmeltUnknown` and
            // preserves the backing array id, so already-erased callers are
            // unaffected.
            Some(Type::List(item))
                if self.list_items_render_as_unknown(target, scope)
                    || self.stores_erased_without_a_scope(*item) =>
            {
                Ok(erased_to_list_expr(text, None, &self.carrier_expr(self.carrier()?, &RustExpr::atom("SmeltUnknown::String(smelt_ch)")), None, ContainerAdoption::None, None))
            }
            Some(Type::List(item)) if self.mir.types.get(*item) == Some(&Type::String) => {
                Ok(erased_to_list_expr(
                    text,
                    Some("<JsString as SmeltFromUnknown>::smelt_from_unknown(smelt_value)"),
                    &RustExpr::path("smelt_ch"),
                    self.erased_array_link(*item, scope)?.as_ref(),
                    self.container_adoption(*item),
                    None,
                ))
            }
            Some(Type::List(item)) if self.mir.types.get(*item).is_some_and(Type::is_text) => {
                Ok(erased_to_list_expr(
                    text,
                    Some(
                        "if let SmeltUnknown::String(smelt_text) = smelt_value { smelt_text.to_string() } else { smelt_value.to_string() }",
                    ),
                    &RustExpr::chain("smelt_ch.to_string()"),
                    self.erased_array_link(*item, scope)?.as_ref(),
                    self.container_adoption(*item),
                    None,
                ))
            }
            Some(Type::List(item)) => {
                let rendered_item = self.extract_rendered(&RustExpr::bound("smelt_value"), *item, scope)?;
                let holds_record = record_coercion::type_holds_generated_record(self.mir, *item);
                let item_text = if holds_record {
                    RustExpr::atom(format!("{{ smelt_conv_next_item(); {rendered_item} }}", rendered_item = rendered_item.delimited()))
                } else {
                    rendered_item
                };
                let shared = SharedItemConversion::new(item_text);
                let char_text = match shared.binding() {
                    Some(_) => RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                        "{SHARED_ITEM}(SmeltUnknown::String(smelt_ch))"
                    ))),
                    None => self.extract_rendered(
                        &self.carrier_expr(self.carrier()?, &RustExpr::atom("SmeltUnknown::String(smelt_ch)")),
                        *item,
                        scope,
                    )?,
                };
                let placed = self.placed_items(target, *item, shared.use_text(), scope)?;
                let list = shared.wrap(erased_to_list_expr(text, Some(shared.use_text()), &char_text, self.erased_array_link(*item, scope)?.as_ref(), self.container_adoption(*item), placed.as_deref()));
                Ok(if holds_record {
                    RustExpr::atom(format!("{{ let _smelt_conv_list = smelt_conv_enter_list(); {list} }}", list = list.delimited()))
                } else {
                    list
                })
            }
            Some(Type::Dict(key, item))
                if self.mir.types.get(*key).is_some_and(Type::is_text)
                    && self.mir.types.get(*item) == Some(&Type::Unknown) =>
            {
                // An erased object read as a dictionary is its own store,
                // shared, except a class value: its enumerable static fields
                // (`Object.keys(Box)`) live in their storage
                // (`smelt_object_dict_view`, in a program with class values).
                let object_view = if self.context.demand().has(Need::ClassValue) {
                    "smelt_object_dict_view(&smelt_value)"
                } else {
                    "smelt_value.smelt_shared_record()"
                };
                let units = "smelt_value.units().iter().enumerate().map(|(smelt_index, smelt_unit)| (JsString::from(smelt_index.to_string()), SmeltUnknown::String(JsString::from_units(&[*smelt_unit]))))";
                // A `String` object has the keys of its text, then its own
                // (without the marker and the text it is stored with).
                let boxed_text = if self.context.demand().has(Need::BoxedPrimitives) {
                    format!("SmeltUnknown::Object(smelt_object) if let Some(SmeltUnknown::String(smelt_value)) = smelt_boxed_primitive(&smelt_object) => {units}.chain(smelt_object.smelt_shared_record().iter().filter(|(smelt_key, _)| !smelt_key.starts_with(\"__smelt\") && smelt_key != \"value\")).collect(), ")
                } else {
                    String::new()
                };
                Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "match ({text}).into_smelt_unknown() {{ {boxed_text}SmeltUnknown::Object(smelt_value) => {object_view}, SmeltUnknown::Array(smelt_values) => smelt_values.own_entries().into_iter().map(|(smelt_key, smelt_value)| (JsString::from(smelt_key), smelt_value)).collect(), SmeltUnknown::String(smelt_value) => {units}.collect(), SmeltUnknown::Function(smelt_value) => smelt_function_record(smelt_value), _ => SmeltRecord::new() }}", text = text.delimited()
                ))))
            }
            Some(Type::Dict(key, item)) if self.mir.types.get(*key) == Some(&Type::String) => {
                let shared = SharedItemConversion::new(
                    self.extract_rendered(&RustExpr::bound("smelt_value"), *item, scope)?,
                );
                let item_text = shared.use_text();
                // An erased object that is a view of a typed record
                // (`emitter::live_view`) is read as a dictionary VIEW of that
                // record: the record stays one object, and the dictionary's
                // reads and writes are the record's. Any other object is its
                // own store and is copied entry by entry, as before.
                let entries = self.erased_object_entries_copy("(smelt_key, {item_text})")
                    .replace("{item_text}", item_text);
                // While the argument of an erased call is converted, the object
                // becomes a view of the dictionary built from it.
                let same_object = self.shared_dictionary_text("smelt_values", item_text, *item);
                let is_view = same_object.is_some();
                let copied = match self.container_adoption(*item) {
                    _ if let Some(dictionary) = same_object => dictionary,
                    ContainerAdoption::None => entries,
                    ContainerAdoption::View => format!("{{ let smelt_source = smelt_values.clone(); smelt_source.smelt_adopt_dictionary({entries}) }}"),
                    ContainerAdoption::Refused => format!("{{ let smelt_copied = {entries}; smelt_refuse_copied_argument(); smelt_copied }}"),
                };
                // A class value is likewise read as a dictionary VIEW of the
                // class (`SmeltClassStatics`): its statics stay the class's
                // own storage, read and written through the dictionary.
                let object_view = if crate::runtime_prelude::flag(self.context, "live_views") == Some(true)
                    && let Ok(erased_item) = self.erase_rendered(&RustExpr::path("smelt_typed").cloned_value(), *item)
                {
                    let admitting =
                        crate::stray_storage::admitting_text(self.mir, self.context, *item);
                    // `smelt_as_dictionary` looks for the view itself.
                    let own_view = if is_view && admitting.is_empty() {
                        copied
                    } else {
                        format!(
                        "match smelt_values.smelt_typed_view(move |smelt_value: SmeltUnknown| {item_text}, |smelt_typed| {erased_item}) {{ Some(smelt_view) => smelt_view{admitting}, None => {copied} }}",
                        erased_item = erased_item.delimited()
                    )};
                    let typed_view = match self.accessor_view_text("smelt_values", item_text, *item)? {
                        _ if is_view => own_view,
                        Some(view) => format!(
                            "match {view} {{ Some(smelt_view) => smelt_view, None => {own_view} }}"
                        ),
                        None => own_view,
                    };
                    if self.context.demand().has(Need::ClassValue) {
                        format!(
                            "match smelt_values.smelt_class_statics_view(move |smelt_value: SmeltUnknown| {item_text}, |smelt_typed| {erased_item}) {{ Some(smelt_view) => smelt_view, None => {typed_view} }}",
                            erased_item = erased_item.delimited()
                        )
                    } else {
                        typed_view
                    }
                } else {
                    copied
                };
                Ok(shared.wrap(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "match ({text}).into_smelt_unknown() {{ SmeltUnknown::Object(smelt_values) => {object_view}, SmeltUnknown::Array(smelt_values) => smelt_values.into_iter().enumerate().map(|(smelt_index, smelt_value)| (JsString::from(smelt_index.to_string()), {item_text})).collect(), SmeltUnknown::String(smelt_value) => smelt_value.units().iter().enumerate().map(|(smelt_index, smelt_unit)| {{ let smelt_value = SmeltUnknown::String(JsString::from_units(&[*smelt_unit])); (JsString::from(smelt_index.to_string()), {item_text}) }}).collect(), _ => SmeltRecord::new() }}", text = text.delimited()
                )))))
            }
            Some(Type::Dict(key, item)) if self.mir.types.get(*key).is_some_and(Type::is_text) => {
                let shared = SharedItemConversion::new(
                    self.extract_rendered(&RustExpr::bound("smelt_value"), *item, scope)?,
                );
                let item_text = shared.use_text();
                let copied = self.erased_object_entries_copy("(smelt_key.to_string_lossy(), {item_text})")
                    .replace("{item_text}", item_text);
                Ok(shared.wrap(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "match ({text}).into_smelt_unknown() {{ SmeltUnknown::Object(smelt_values) => {copied}, SmeltUnknown::Array(smelt_values) => smelt_values.into_iter().enumerate().map(|(smelt_index, smelt_value)| (smelt_index.to_string(), {item_text})).collect(), SmeltUnknown::String(smelt_value) => smelt_value.code_point_strings().into_iter().enumerate().map(|(smelt_index, smelt_ch)| {{ let smelt_value = SmeltUnknown::String(smelt_ch); (smelt_index.to_string(), {item_text}) }}).collect(), _ => SmeltRecord::new() }}", text = text.delimited()
                )))))
            }
            // A property-key record reads its keys back through the inverse of
            // the storage encoding: a reserved `__smelt_symbol` key is the
            // symbol it was written for, every other key the string it is.
            // An `unknown`-valued one recovers a second handle on the erased
            // object's own store, so the record and the value it was read
            // from stay one object (`data as Record<PropertyKey, unknown>`).
            Some(Type::Dict(key, item)) if self.is_prop_key_record_key(*key) => {
                if self.mir.types.get(*item) == Some(&Type::Unknown) {
                    return Ok(RustExpr::chain(self.carrier_format(self.carrier()?, format_args!(
                        "SmeltPropKeyRecord::from_shared_unknown({smelt_owned_text})", smelt_owned_text = smelt_owned_text.delimited()
                    ))));
                }
                // The object itself where it is one: its string-keyed view, whose keys
                // are the spellings this record stores.
                if crate::runtime_prelude::flag(self.context, "live_views") == Some(true) {
                    let text_key = self.type_id(Type::String)?;
                    let stored = self.mir.types.intern_late(Type::Dict(text_key, *item));
                    let view = self.extract_rendered(&smelt_owned_text, stored, scope)?;
                    return Ok(RustExpr::chain(self.carrier_format(self.carrier()?, format_args!(
                        "SmeltPropKeyRecord::smelt_over({})", view.delimited()
                    ))));
                }
                let item_text = self.extract_rendered(&RustExpr::bound("smelt_value"), *item, scope)?;
                if let Some(dictionary) = self.shared_dictionary_text("smelt_values", item_text.as_str(), *item) {
                    return Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                        "match {smelt_owned_text} {{ SmeltUnknown::Object(smelt_values) => SmeltPropKeyRecord::smelt_of_view({dictionary}), smelt_source => SmeltPropKeyRecord::from_unknown_with(smelt_source, |smelt_value| {item_text}) }}",
                        smelt_owned_text = smelt_owned_text.delimited(), item_text = item_text.delimited()
                    ))));
                }
                if let Some(view) = self.accessor_view_text("smelt_values", item_text.as_str(), *item)? {
                    return Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                        "{{ let smelt_source = {smelt_owned_text}; let smelt_view = if let SmeltUnknown::Object(smelt_values) = &smelt_source {{ {view} }} else {{ None }}; match smelt_view {{ Some(smelt_view) => SmeltPropKeyRecord::smelt_of_view(smelt_view), None => SmeltPropKeyRecord::from_unknown_with(smelt_source, |smelt_value| {item_text}) }} }}",
                        smelt_owned_text = smelt_owned_text.delimited(), item_text = item_text.delimited()
                    ))));
                }
                Ok(RustExpr::chain(self.carrier_format(self.carrier()?, format_args!(
                    "SmeltPropKeyRecord::from_unknown_with({smelt_owned_text}, |smelt_value| {item_text})",
                    smelt_owned_text = smelt_owned_text.delimited(), item_text = item_text.delimited()
                ))))
            }
            // The keys of a Python dict are no property names, and the dict
            // recovers through the impl of its own type.
            Some(Type::Dict(key, _))
                if self.dict_uses_js_key_map(*key)
                    && (matches!(self.mir.types.get(*key), Some(Type::Class { .. }))
                        || smelt_mir::shared_storage::holds_python_value(&self.mir.types, *key)) =>
            {
                let target_text = self.rendered_type(target)?;
                Ok(RustExpr::loose(self.carrier_format(self.carrier()?, format_args!(
                    "<{target_text} as SmeltFromUnknown>::smelt_from_unknown({smelt_owned_text})", smelt_owned_text = smelt_owned_text.delimited()
                ))))
            }
            Some(Type::Dict(key, item)) if self.mir.types.get(*key).is_none_or(|candidate| !candidate.is_text()) => {
                let key_text = self.rendered_at_type(&RustExpr::path("smelt_key"), self.type_id(Type::String)?, *key, scope)?;
                let item_text = self.extract_rendered(&RustExpr::bound("smelt_value"), *item, scope)?;
                if self.dict_uses_js_key_map(*key) {
                    return Ok(RustExpr::loose(self.carrier_format(self.carrier()?, format_args!(
                        "if let SmeltUnknown::Object(smelt_values) = {smelt_owned_text} {{ SmeltJsMap::from_iter(smelt_values.into_iter().map(|(smelt_key, smelt_value)| ({key_text}, {item_text}))) }} else {{ SmeltJsMap::new() }}", smelt_owned_text = smelt_owned_text.delimited(), key_text = key_text.delimited(), item_text = item_text.delimited()
                    ))));
                }
                // A record keyed by another type recovers through its own
                // impl, which hands a carried dictionary back as it is.
                if self.dict_uses_smelt_record(*key) {
                    let target_text = self.rendered_type(target)?;
                    return Ok(RustExpr::loose(self.carrier_format(self.carrier()?, format_args!(
                        "<{target_text} as SmeltFromUnknown>::smelt_from_unknown({smelt_owned_text})", smelt_owned_text = smelt_owned_text.delimited()
                    ))));
                }
                Ok(RustExpr::loose(self.carrier_format(self.carrier()?, format_args!(
                    "if let SmeltUnknown::Object(smelt_values) = {smelt_owned_text} {{ smelt_values.into_iter().map(|(smelt_key, smelt_value)| ({key_text}, {item_text})).collect::<::indexmap::IndexMap<_, _>>() }} else {{ ::indexmap::IndexMap::new() }}", smelt_owned_text = smelt_owned_text.delimited(), key_text = key_text.delimited(), item_text = item_text.delimited()
                ))))
            }
            // A container of functions converts each one here: a function has no
            // `SmeltFromUnknown`, and its type can spell a parameter that has a
            // name only here.
            Some(own @ (Type::Set(item) | Type::JsMap(_, item)))
                if untyped_reads::holds_callbacks(self.mir, own) =>
            {
                let (function, elements) = if let Type::JsMap(key, _) = own {
                    ("smelt_map_from_unknown_with", vec![*key, *item])
                } else {
                    ("smelt_set_from_unknown_with", vec![*item])
                };
                self.callbacks_from_unknown(function, text, &elements, scope)
            }
            // A source `Map` recovers through `SmeltJsMap`'s `SmeltFromUnknown`
            // impl, which round-trips the `__smelt_map` marker: an erased Map
            // rebuilds its entries (and stable id) from the marker payload, and a
            // plain object falls back to string-keyed entries. This is the
            // inverse of the `SmeltJsMap` erasure adapter, so `unknown -> Map`
            // extraction stays lossless. An enum of texts has its own impl too.
            Some(Type::JsMap(_, _) | Type::Variants(_)) => {
                let target_text = self.rendered_type(target)?;
                Ok(RustExpr::loose(self.carrier_format(self.carrier()?, format_args!(
                    "<{target_text} as SmeltFromUnknown>::smelt_from_unknown(({text}).into_smelt_unknown())", text = text.delimited()
                ))))
            }
            Some(Type::TypeParam { name }) if scope.spells(*name) => {
                let param_name = crate::names::type_param(self.symbol_name(*name)?).into_string();
                Ok(RustExpr::loose(self.carrier_format(self.carrier()?, format_args!(
                    "<{param_name} as SmeltFromUnknown>::smelt_from_unknown(({text}).into_smelt_unknown())", text = text.delimited()
                ))))
            }
            Some(Type::TypeParam { .. }) => Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!("({text}).into_smelt_unknown()", text = text.delimited())))),
            // A concrete union stores a tagged `SmeltUnion…` enum, so an erased
            // `SmeltUnknown` value extracted into that destination must be
            // reconstructed into the matching variant rather than passed through
            // as `SmeltUnknown`. This mirrors the `from_smelt_unknown` boundary
            // `inject_union_value` applies for `Unknown`/`TypeParam` sources;
            // here the source is a wider (non-concrete) union still stored erased.
            Some(Type::Union(_)) if self.concrete_union_members(target).is_some() => Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "{}::from_smelt_unknown(({text}).into_smelt_unknown())",
                self.union_name(target), text = text.delimited()
            )))),
            Some(Type::Never | Type::Union(_)) => Ok(text.to_owned()),
            Some(Type::Optional(inner, absence)) => {
                self.extract_optional(text, *inner, *absence, scope)
            }
            Some(Type::Tuple(items)) => self.extract_tuple(&smelt_owned_text, items, scope),
            // The prelude `SmeltFromUnknown` impl is the single inverse of the
            // `SmeltRegExp` erasure adapter, so `source`, `flags` AND the
            // writable `lastIndex` all survive a round trip through erased
            // dataflow (`clone(re)`, `structuredClone`, an `unknown` bag).
            Some(Type::Class { name, .. }) if self.is_regexp_class_symbol(*name)? => Ok(RustExpr::loose(self.carrier_format(self.carrier()?, format_args!(
                "<SmeltRegExp as SmeltFromUnknown>::smelt_from_unknown({smelt_owned_text})", smelt_owned_text = smelt_owned_text.delimited()
            )))),
            // Both synthetic match-result classes are backed by the concrete
            // `SmeltMatch` Rust type, whose prelude `SmeltFromUnknown` impl is
            // the inverse of its erasure adapter. Without this arm the generic
            // class fallback below answers `Default::default()`, silently
            // turning a round-tripped match into an EMPTY match.
            Some(Type::Class { name, .. }) if self.is_match_class_symbol(*name)? => Ok(RustExpr::loose(self.carrier_format(self.carrier()?, format_args!(
                "<SmeltMatch as SmeltFromUnknown>::smelt_from_unknown(({text}).into_smelt_unknown())", text = text.delimited()
            )))),
            // The inverse of the fetch-type erasure. Without this arm the generic
            // class fallback answers `Default::default()`, so a header list or a
            // parameter list that round-tripped through erased dataflow came back
            // EMPTY with no diagnostic.
            Some(Type::Class { .. }) if self.is_fetch_runtime_class_type(target)? => {
                let rust_type = self.rendered_type(target)?;
                Ok(RustExpr::loose(self.carrier_format(self.carrier()?, format_args!(
                    "<{rust_type} as SmeltFromUnknown>::smelt_from_unknown({smelt_owned_text})", smelt_owned_text = smelt_owned_text.delimited()
                ))))
            }
            Some(Type::Class { .. })
                if self.renders_erased(target)? =>
            {
                Ok(text.to_owned())
            }
            Some(Type::Class { .. }) if self.is_erased_class_type(target) => Ok(text.to_owned()),
            Some(Type::Class { .. }) if self.can_extract_unknown_object_record(target) => self.extract_object_record(text, target, scope),
            // A source `Set` recovers through `SmeltJsSet`'s `SmeltFromUnknown`
            // impl, which round-trips the `__smelt_set` marker (rebuilding members
            // and the stable id) and tolerantly accepts a bare array. This is the
            // inverse of the erasure adapter, so an `unknown -> Set` cast (e.g.
            // `data as unknown as Set` in a deep-equality walk) recovers the real
            // members instead of an empty set. `SmeltPrimSet` has the same impl.
            Some(Type::Set(_)) => {
                let target_text = self.rendered_type(target)?;
                Ok(RustExpr::loose(self.carrier_format(self.carrier()?, format_args!(
                    "<{target_text} as SmeltFromUnknown>::smelt_from_unknown(({text}).into_smelt_unknown())", text = text.delimited()
                ))))
            }
            // A record or class of the program with no field to read out is
            // still the object the erased value is: its own
            // `SmeltFromUnknown` hands back the instance the value is an
            // erasure of, as it does for one with fields, and takes an object
            // that is none as a new one (a live record adopts it with every
            // key it holds, `crate::reference_origin`: es-toolkit's `merge`
            // writes an array's indices into such a record and assigns it
            // back through `{} | number[]`). A default was another object.
            Some(Type::Class { name, .. })
                if self.mir.has_class(*name) || self.mir.has_interface(*name) =>
            {
                self.generated_record_from_unknown_expr(text, target)
            }
            // Only the runtime's own Python types come here
            // (`__SmeltPyException`, its arguments, `tuple`).
            Some(Type::Class { .. }) => {
                Ok(RustExpr::atom("Default::default()"))
            }
            // An erased value read as an `Iterable<T>` (`x as Iterable<T>`): the
            // iterable's thunk (`() => Iterator<T>`), each call of which
            // iterates the erased value afresh through the erased iteration
            // protocol (its elements extracted to `T` as `T[]` would extract
            // them: an array, a string's code points, a `Set`, a `Map`'s
            // entries) and steps through them. An object with a
            // `[Symbol.iterator]()` of its own is stepped by its iterator, so
            // nothing is read ahead and leaving a loop closes it.
            // An erased value is no function, so `extract_function` below does
            // not apply.
            Some(Type::Function(function)) if self.is_iterable_thunk(function) => {
                let stepped = self.erased_iteration(
                    &RustExpr::path("smelt_erased_iterable").cloned_value(),
                    function.return_ty,
                    scope,
                )?;
                let thunk_ty = self.rendered_type(target)?;
                Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "{{ let smelt_erased_iterable = ({text}).into_smelt_unknown(); ::std::rc::Rc::new(move || {{ {stepped} }}) as {thunk_ty} }}",
                    text = text.delimited()
                ))))
            }
            Some(Type::Function(function)) => self.extract_function(target, function, scope, &smelt_owned_text),
            // An already-erased `SmeltUnknown` at a `Type::Future` position is a
            // `SmeltUnknown::Promise` (e.g. `await`ing the result of an erased
            // vitest-mock call, or an `x as Promise<T>` cast). It CAN be recovered:
            // `SmeltFuture::from_erased` is the same promise seen at `T`, settling
            // when the erased one does (flattening a nested promise) with its value
            // extracted to the declared `Output`, so its reactions keep their turn. Discarding it for `SmeltFuture::resolved`
            // of a default would drop the real resolved value and leave the shared
            // settle state unobserved (breaking, e.g., mock result matchers and
            // chained awaits on the recovered promise).
            Some(Type::Future(output)) => {
                let extracted = self.extract_rendered(&RustExpr::bound("smelt_awaited"), *output, scope)?;
                // The erased source is read OUTSIDE the `async move` block. The
                // block is `'static`, so a `{text}` that borrows — a callback
                // parameter passed by shared reference
                // (`callback_param_is_shared_reference`) is the case that reaches
                // here — cannot be named inside it (E0521). Reading it eagerly is
                // also what the source does: the promise value already exists at
                // this point; only the `await` is deferred.
                Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "{{ let smelt_erased_future = ({text}).into_smelt_unknown(); SmeltFuture::from_erased(smelt_erased_future, move |smelt_awaited| Ok::<_, {ERROR_BOX}>({extracted})) }}", text = text.delimited(), extracted = extracted.delimited()
                ))))
            }
            Some(&Type::Generator { .. }) => self.extract_generator(text, target, scope),
            Some(&Type::GeneratorResult { yield_ty, return_ty }) => {
                let (yielded, returned) = self.extract_step_values(yield_ty, return_ty, scope)?;
                Ok(RustExpr::chain(self.carrier_format(self.carrier()?, format_args!(
                    "smelt_erased_step(&({text}).into_smelt_unknown(), {yielded}, {returned})", text = text.delimited()
                ))))
            }
            other => Err(EmitError::new(format!(
                "checked extraction from unknown expression `{text}` to {other:?} is not implemented yet", text = text.delimited()
            ))),
        }
    }

    /// [`Rvalue::ErasedIterate`]: the iterator of type `target` a loop or a
    /// `yield*` over the erased `value` steps. The value is read once, so its
    /// items are taken out of it.
    pub(super) fn erased_iterate_expr(
        &self,
        value: &Operand,
        target: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let erased = self.erase(value)?;
        let scope = self.render_scope();
        if matches!(
            self.mir.types.get(target),
            Some(Type::Generator { is_async: true, .. })
        ) {
            let iterator = RustExpr::chain(format!("smelt_async_iterator({})", erased.delimited()));
            return self.extract_generator(&iterator.owned(), target, &scope);
        }
        let stepped = self.erased_iteration(
            &RustExpr::path("smelt_erased_iterable").owned(),
            target,
            &scope,
        )?;
        Ok(RustExpr::atom(self.carrier_format(
            self.carrier()?,
            format_args!(
                "{{ let smelt_erased_iterable = {value}; {stepped} }}",
                value = erased.delimited()
            ),
        )))
    }

    /// The ways to step the erased `smelt_erased_iterable` as the generator
    /// `target`: by the iterator of its own, along the `Map` or `Set` it is, or
    /// over the list of the items of `iterable`, which is that value or a copy.
    /// Only a `yield*` sends the items' iterator values and has it complete with one.
    fn erased_iteration(
        &self,
        iterable: &RustExpr,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<String, EmitError> {
        let Some(&Type::Generator {
            yield_ty,
            return_ty,
            next_ty,
            ..
        }) = self.mir.types.get(target)
        else {
            return Err(EmitError::new("an erased value is iterated by a generator"));
        };
        let holds_nothing = |ty| matches!(self.mir.types.get(ty), Some(Type::None(_)));
        let stepper = if holds_nothing(return_ty) && holds_nothing(next_ty) {
            "smelt_live_iterator"
        } else {
            "smelt_delegated_items"
        };
        let steps =
            self.extract_generator(&RustExpr::path("smelt_iterator").owned(), target, scope)?;
        let item = self.extract_rendered(&RustExpr::bound("smelt_item"), yield_ty, scope)?;
        let items = self.extract_rendered(iterable, self.type_id(Type::List(yield_ty))?, scope)?;
        Ok(self.carrier_format(self.carrier()?, format_args!(
            "if let Some(smelt_iterator) = smelt_own_iterator(&smelt_erased_iterable) {{ {steps} }} else if let Some(mut smelt_steps) = smelt_collection_steps(&smelt_erased_iterable) {{ {stepper}(move |smelt_at| smelt_steps(smelt_at).map(|(smelt_at, smelt_item)| (smelt_at, {item}))) }} else {{ let smelt_items: SmeltList<_> = {items}; {stepper}(move |smelt_at| smelt_items.get_index(smelt_at).map(|smelt_item| (smelt_at, smelt_item))) }}",
            item = item.delimited(), items = items.delimited(), steps = steps.delimited()
        )))
    }

    /// The erased `text` read as the iterator `target`: its protocol methods are
    /// called as the typed one is stepped, so nothing is read ahead.
    fn extract_generator(
        &self,
        text: &RustExpr,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let Some(&Type::Generator {
            yield_ty,
            return_ty,
            next_ty,
            ..
        }) = self.mir.types.get(target)
        else {
            return Err(EmitError::new("an iterator is extracted as a generator"));
        };
        let value = RustExpr::bound("smelt_value");
        let mut inward = Vec::new();
        for ty in [next_ty, return_ty] {
            inward.push(format!(
                "|smelt_value| {}",
                self.erase_rendered(&value, ty)?.delimited()
            ));
        }
        let (yielded, returned) = self.extract_step_values(yield_ty, return_ty, scope)?;
        Ok(RustExpr::chain(self.carrier_format(
            self.carrier()?,
            format_args!(
                "<{target_text}>::from_erased(({text}).into_smelt_unknown(), {inward}, {yielded}, {returned})",
                target_text = self.collected_container_type(target, scope)?,
                text = text.delimited(),
                inward = inward.join(", ")
            ),
        )))
    }

    /// The closures that read an erased step's `value` as what a typed step
    /// yields and as what it completes with.
    fn extract_step_values(
        &self,
        yield_ty: TypeId,
        return_ty: TypeId,
        scope: &RenderScope,
    ) -> Result<(String, String), EmitError> {
        let read = |ty| {
            let value = self.extract_rendered(&RustExpr::bound("smelt_value"), ty, scope)?;
            Ok::<_, EmitError>(format!("|smelt_value: SmeltUnknown| {}", value.delimited()))
        };
        Ok((read(yield_ty)?, read(return_ty)?))
    }
}
