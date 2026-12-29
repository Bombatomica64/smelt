//! Callable fields of a class instance, viewed through an interface record.
//!
//! JavaScript binds `this` from the CALL: `router.match(m, p)` runs whatever
//! function `router.match` currently holds with `this === router`, whether the
//! member is a prototype method or an own property holding a plain function
//! (Hono's reg-exp router installs `match: typeof match<..> = match`, a module
//! function declared `this: R`, and that function replaces itself with
//! `this.match = ..` on its first call).
//!
//! Smelt views a class instance through an interface type by building the
//! interface's record from the instance's members (the structural adapter in
//! `coercion/record_adapter.rs`). A prototype method becomes a closure bound to the instance
//! (`virtual_method_storage_field_expr`). An own CALLABLE FIELD copied as a bare
//! value would be called with no receiver installed (`this` reads `undefined`)
//! and would never see a reassignment of the instance's field. A hand-written
//! port would store a closure that dispatches through the instance, which is
//! what this module emits: a slot of the interface member's type that, on each
//! call,
//!
//! 1. installs the SOURCE INSTANCE as `this` for the duration of the call
//!    (lazily erased, exactly like a direct `instance.field(..)` call does
//!    through `Rvalue::BindThis`), and
//! 2. reads the instance's field AT CALL TIME, so `this.m = other` inside the
//!    callee is observed by the next call through the interface view.
//!
//! The rule is pay-for-use: it applies only when the program reads `this`
//! through the dynamic receiver channel at all ([`program_reads_this`]); a
//! program that never does keeps the plain field copy, which is then
//! indistinguishable.

use crate::rust::RustExpr;
use smelt_hir::{Type, TypeId};
use smelt_mir::MirField;

use super::render_scope::RenderScope;
use super::{EmitError, FunctionEmitter};

impl FunctionEmitter<'_> {
    /// Whether a slot of the interface record `target` that `source_field` of the
    /// class instance `source` fills dispatches through the instance on every
    /// call (module docs): the program reads `this`, and both the field and the
    /// slot `target_field` are plain function types.
    ///
    /// Only an INTERFACE view of a class: converting between two classes copies
    /// the instance's members into another class value, whose callable fields keep
    /// their own function values (and identity).
    pub(super) fn is_bound_callable(
        &self,
        source: TypeId,
        target: TypeId,
        source_field: &MirField,
        target_field: &MirField,
    ) -> bool {
        self.is_bound_slot(target, target_field)
            && matches!(self.mir.types.get(source), Some(Type::Class { name, .. })
                if self.mir.has_class(*name))
            && matches!(self.mir.types.get(source_field.ty), Some(Type::Function(_)))
    }

    /// Whether the program reads `this` and `field` of the interface record
    /// `target` is a slot that takes a closure, so that one filled from an ERASED
    /// object dispatches through that object on every call. An erased-rest
    /// callable is a `SmeltErasedFunction`, not an `Rc<dyn Fn>`; it keeps the copy.
    ///
    /// Only for an INTERFACE record: narrowing an erased object back to a CLASS
    /// rebuilds that class's value, whose callable fields must stay the very
    /// function values the object holds (`b.d === d` after a deep clone), not
    /// wrappers around them.
    pub(super) fn is_bound_slot(&self, target: TypeId, field: &MirField) -> bool {
        self.context.program_reads_this()
            && self.is_interface_record_type(target)
            && matches!(self.mir.types.get(field.ty), Some(Type::Function(slot))
                if !self.is_erased_unknown_rest_function(slot))
    }

    /// The number of parameters of the function in `field`.
    fn slot_arity(&self, field: &MirField) -> Result<usize, EmitError> {
        match self.mir.types.get(field.ty) {
            Some(Type::Function(slot)) => Ok(slot.params.len()),
            _ => Err(EmitError::new("internal: a bound slot holds no function")),
        }
    }

    /// An interface record slot `target_field` filled by the callable FIELD
    /// `source_field` of the class instance `smelt_struct_value` of type
    /// `source`, dispatching through the instance on every call
    /// ([`Self::is_bound_callable`]).
    pub(super) fn receiver_bound_field_slot_expr(
        &self,
        source: TypeId,
        source_field: &MirField,
        target_field: &MirField,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let field_name = self.context.names().field_text(self.mir, source_field.name);
        let field_read = if self.is_reference_class_type(source) {
            RustExpr::chain(format!("smelt_slot_receiver.0.borrow().{field_name}")).cloned_value()
        } else {
            RustExpr::path(format!("smelt_slot_receiver.{field_name}")).cloned_value()
        };
        let callee = self.rendered_at_type(&field_read, source_field.ty, target_field.ty, scope)?;
        // Every generated class implements `IntoSmeltUnknown`, so the deferred
        // erasure calls it instead of inlining the class's whole erased view
        // into each slot (which multiplied a class with many callable fields
        // by its own erasure size, once per slot).
        let erase = "::std::clone::Clone::clone(&smelt_bound_receiver).into_smelt_unknown()";
        let args = (0..self.slot_arity(target_field)?)
            .map(|index| format!("smelt_slot_arg_{index}"))
            .collect::<Vec<_>>()
            .join(", ");
        Ok(RustExpr::atom(format!(
            "{{ let smelt_slot_receiver = smelt_struct_value.clone(); \
             let smelt_slot: {ty} = ::std::rc::Rc::new(move |{args}| {{ \
             let _smelt_this_guard = smelt_push_this_lazy({{ let smelt_bound_receiver = smelt_slot_receiver.clone(); ::std::rc::Rc::new(move || {erase}) }}); \
             let smelt_slot_callee = {callee}; \
             (smelt_slot_callee)({args}) }}); smelt_slot }}",
            ty = self.rendered_type(target_field.ty)?,
            callee = callee.delimited(),
        )))
    }

    /// Emit a callable slot of a record projected out of an ERASED object
    /// (`record_map` holds the object's entries), dispatching through that
    /// object on every call.
    ///
    /// The erased-to-record projection is the same seam as the class view
    /// above, one step later: an instance erased first (its callable fields
    /// and prototype methods become entries) and then narrowed to an
    /// interface. A method call through the record is a member call on the
    /// object in JavaScript, so the slot reads the member from the object at
    /// call time (seeing a `this.m = ..` write the callee made through the
    /// object, which also writes through to a class instance) and installs
    /// the object as `this` ([`Self::is_bound_slot`]).
    pub(super) fn erased_record_callable_slot_expr(
        &self,
        record_map: &str,
        field: &MirField,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        // The object's entries are keyed by the JavaScript spelling
        // (`getResponse`), not the Rust field name (`get_response`).
        let key = self.symbol_source_name(field.name)?;
        let unknown_ty = self.type_id(Type::Unknown)?;
        let callee = self.rendered_at_type(
            &RustExpr::chain(format!("smelt_live_member(&smelt_slot_source, {key:?})")).owned(),
            unknown_ty,
            field.ty,
            scope,
        )?;
        let args = (0..self.slot_arity(field)?)
            .map(|index| format!("smelt_slot_arg_{index}"))
            .collect::<Vec<_>>()
            .join(", ");
        Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
            "{{ let smelt_slot_source: SmeltUnknown = {record_map}.clone().into_smelt_unknown(); \
             let smelt_slot: {ty} = ::std::rc::Rc::new(move |{args}| {{ \
             let smelt_slot_callee = {callee}; \
             let _smelt_this_guard = smelt_push_this(smelt_slot_source.clone()); \
             (smelt_slot_callee)({args}) }}); smelt_slot }}",
            ty = self.rendered_type(field.ty)?, callee = callee.delimited(),
        ))))
    }
}
