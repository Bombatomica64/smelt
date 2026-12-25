//! An interface record's accessor field answered by a class instance's getter
//! (`crate::class_getter_slots`), and the accessor storage of every other
//! value the structural adapter puts in such a field.

use crate::rust::RustExpr;
use smelt_hir::{Type, TypeId};
use smelt_mir::MirField;

use super::render_scope::RenderScope;
use super::{EmitError, FunctionEmitter};

impl FunctionEmitter<'_> {
    /// `value`, a plain value of field `field` of record `record`, as that
    /// field stores it: wrapped in an accessor answering it when the field is
    /// an accessor (`crate::accessor_prelude`), else unchanged. Every adapter
    /// that rebuilds a record from another value stores its fields through
    /// this.
    pub(super) fn accessor_storage(
        &self,
        record: smelt_hir::Symbol,
        field: &MirField,
        value: RustExpr,
    ) -> RustExpr {
        if crate::accessor_prelude::is_accessor_field(self.mir, record, field.name) {
            crate::accessor_prelude::stored_expr(self.mir, field.ty, &value)
        } else {
            value
        }
    }

    /// Whether the class type `source` answers field `field` of the interface
    /// record type `target` through an instance getter, the field being stored
    /// as an accessor.
    pub(super) fn class_getter_answers(
        &self,
        source: TypeId,
        target: TypeId,
        field: smelt_hir::Symbol,
    ) -> bool {
        let (Some(Type::Class { name: class, .. }), Some(Type::Class { name: record, .. })) =
            (self.mir.types.get(source), self.mir.types.get(target))
        else {
            return false;
        };
        crate::accessor_prelude::is_accessor_field(self.mir, *record, field)
            && crate::class_getter_slots::instance_getter(self.mir, *class, field).is_some()
    }

    /// The accessor of the field `target_field` of interface record `target`
    /// built from the class instance `smelt_struct_value` of type `source`: a
    /// getter closure over the instance that runs its `get` accessor on every
    /// read, the answer converted to the field's declared type, and a setter
    /// closure that runs its `set` accessor, when it has one. `None` when
    /// the class does not answer the field through a getter.
    pub(super) fn class_getter_slot_expr(
        &self,
        source: TypeId,
        target: TypeId,
        target_field: &MirField,
        scope: &RenderScope,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !self.class_getter_answers(source, target, target_field.name) {
            return Ok(None);
        }
        let Some(Type::Class { name: class, .. }) = self.mir.types.get(source) else {
            return Ok(None);
        };
        let Some(descriptor) =
            crate::class_getter_slots::instance_getter(self.mir, *class, target_field.name)
        else {
            return Ok(None);
        };
        let Some(getter) = descriptor.getter.and_then(|id| self.function_by_id(id)) else {
            return Ok(None);
        };
        let receiver = RustExpr::path("smelt_getter_receiver");
        // The closure is a non-fallible `Fn() -> T`: a throwing getter takes
        // the panic route of every non-fallible seam.
        let Some(read) = self.descriptor_getter_on(&receiver, source, target_field.name, false)?
        else {
            return Ok(None);
        };
        let read_ty = self.source_method_substituted_ty(source, getter, getter.return_ty);
        let value = self.rendered_at_type(&read, read_ty, target_field.ty, scope)?;
        let value_ty = self.rendered_type(target_field.ty)?;
        let getter_closure = RustExpr::atom(format!(
            "{{ let smelt_getter_receiver = smelt_struct_value.clone(); let smelt_getter: ::std::rc::Rc<dyn Fn() -> {value_ty}> = ::std::rc::Rc::new(move || -> {value_ty} {{ {value} }}); smelt_getter }}",
            value = value.delimited()
        ));
        let Some(write_ty) = descriptor.setter.and(descriptor.write_ty) else {
            let class_name = self.getter_owner_expr(*class, target_field.name)?;
            return Ok(Some(crate::accessor_prelude::class_getter_expr(
                &getter_closure,
                &class_name,
            )));
        };
        let owner = self
            .descriptor_for_field(source, target_field.name)
            .ok_or_else(|| EmitError::new("a getter slot names no property of its class"))?;
        let written = self.rendered_at_type(
            &RustExpr::path("smelt_next_value"),
            target_field.ty,
            write_ty,
            scope,
        )?;
        let store = self.descriptor_setter_on(
            &RustExpr::path("smelt_setter_receiver"),
            owner,
            &written,
            false,
        )?;
        let setter_closure = RustExpr::atom(format!(
            "{{ let smelt_setter_receiver = smelt_struct_value.clone(); let smelt_setter: ::std::rc::Rc<dyn Fn({value_ty})> = ::std::rc::Rc::new(move |smelt_next_value: {value_ty}| {{ {store} }}); smelt_setter }}"
        ));
        Ok(Some(crate::accessor_prelude::property_expr(
            &getter_closure,
            &setter_closure,
        )))
    }
    /// The name of the class whose getter of `property` answers for
    /// `smelt_struct_value`, an instance of `class`, as the error of a refused
    /// write says it. A subclass may override the getter: which one the instance
    /// has is then known only at run time.
    fn getter_owner_expr(
        &self,
        class: smelt_hir::Symbol,
        property: smelt_hir::Symbol,
    ) -> Result<RustExpr, EmitError> {
        let (declaring_class, others) =
            crate::class_getter_slots::getter_owners(self.mir, class, property)
                .ok_or_else(|| EmitError::new("a getter slot names no getter of its class"))?;
        let owner = self.symbol_source_name(declaring_class)?;
        if others.is_empty() || !self.context.is_polymorphic_class(class) {
            return Ok(RustExpr::atom(format!("{owner:?}")));
        }
        let mut arms = String::new();
        for (subclass, declaring) in others {
            arms.push_str(&format!(
                "{:?} => {:?}, ",
                self.symbol_source_name(subclass)?,
                self.symbol_source_name(declaring)?
            ));
        }
        Ok(RustExpr::atom(format!(
            "match smelt_struct_value.smelt_class_name() {{ {arms}_ => {owner:?} }}"
        )))
    }
}
