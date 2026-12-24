//! What an instance answers for a property of its view that its class has no field
//! for (`crate::structural_views::Code`), and what an assignment of one runs.

use std::collections::HashSet;

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::MirField;

use super::render_scope::RenderScope;
use super::{EmitError, FunctionEmitter};
use crate::rust::RustExpr;

/// The instance, a handle of its class.
const INSTANCE: &str = "smelt_struct_value";

impl FunctionEmitter<'_> {
    /// The type of the class or the plain record `name`.
    fn plain_record_type(&self, name: Symbol) -> Result<TypeId, EmitError> {
        self.type_id(Type::Class {
            name,
            args: Vec::new(),
        })
    }

    /// The property `field` of `target`, asked of [`INSTANCE`], one of `class`: its
    /// getter's answer at the type `target` declares, or its method bound to it.
    pub(crate) fn instance_member_expr(
        &self,
        class: Symbol,
        target: Symbol,
        field: &MirField,
    ) -> Result<String, EmitError> {
        let own = self.plain_record_type(class)?;
        let getter = crate::class_getter_slots::instance_getter(self.mir, class, field.name)
            .and_then(|descriptor| self.function_by_id(descriptor.getter?));
        let answer = if let Some(getter) = getter {
            // The accessor answers no `Result`: a getter that throws takes the
            // panic route of every non-fallible seam.
            self.descriptor_getter_on(&RustExpr::path(INSTANCE), own, field.name, false)?
                .map(|read| {
                    let answered = self.source_method_substituted_ty(own, getter, getter.return_ty);
                    let scope = RenderScope::lexical(HashSet::new());
                    self.rendered_at_type(&read, answered, field.ty, &scope)
                })
                .transpose()?
        } else {
            let seen = self.plain_record_type(target)?;
            self.virtual_method_storage_field_expr(own, seen, field.name)?
        };
        answer
            .map(|value| value.delimited().to_owned())
            .ok_or_else(|| EmitError::new("an instance does not answer a property of its view"))
    }

    /// The method `field` of `target` run on an instance of `class`, as the function
    /// `name` of the view's trait. `None` when `class` does not answer it by a method.
    pub(crate) fn instance_call_text(
        &self,
        (class, class_name): (Symbol, &str),
        target: Symbol,
        field: &MirField,
        name: &str,
    ) -> Result<Option<String>, EmitError> {
        self.virtual_method_direct(
            (
                self.plain_record_type(class)?,
                self.plain_record_type(target)?,
            ),
            field.name,
            (name, &format!("{class_name}(self)")),
        )
    }

    /// The property `field` of a view, asked of the accessor that the cell
    /// [`INSTANCE`] of the record `owner` holds for it
    /// (`crate::accessor_prelude`). The getter runs with the cell free.
    pub(crate) fn held_accessor_expr(
        &self,
        owner: Symbol,
        field: &MirField,
    ) -> Result<String, EmitError> {
        let stored = self.context.names().field_text(self.mir, field.name);
        let read = RustExpr::atom(format!(
            "{{ let smelt_accessor = ::std::cell::RefCell::borrow(&{INSTANCE}).{stored}.clone(); smelt_accessor.get() }}"
        ));
        let scope = RenderScope::lexical(HashSet::new());
        let held = self.held_accessor_type(owner, field);
        Ok(self
            .rendered_at_type(&read, held, field.ty, &scope)?
            .delimited()
            .to_owned())
    }

    /// The assignment of `smelt_value`, of the type `field` declares, to that
    /// accessor: `false` when it is a getter.
    pub(crate) fn held_accessor_assignment(
        &self,
        owner: Symbol,
        field: &MirField,
    ) -> Result<String, EmitError> {
        let stored = self.context.names().field_text(self.mir, field.name);
        let scope = RenderScope::lexical(HashSet::new());
        let held = self.held_accessor_type(owner, field);
        let value =
            self.rendered_at_type(&RustExpr::path("smelt_value"), field.ty, held, &scope)?;
        Ok(format!(
            "::std::cell::RefCell::borrow_mut(&{INSTANCE}).{stored}.assign({})",
            value.delimited()
        ))
    }

    /// The type the record `owner` declares its property `field` at.
    fn held_accessor_type(&self, owner: Symbol, field: &MirField) -> TypeId {
        self.class_or_interface_fields(owner)
            .into_iter()
            .find(|own| own.name == field.name)
            .map_or(field.ty, |own| own.ty)
    }

    /// The statement assigning `smelt_value`, of the type `field` declares, to that
    /// property of [`INSTANCE`]. `None` when `class` has no setter for it.
    pub(crate) fn instance_assignment(
        &self,
        class: Symbol,
        field: &MirField,
    ) -> Result<Option<String>, EmitError> {
        let own = self.plain_record_type(class)?;
        let settable = self
            .descriptor_for_field(own, field.name)
            .is_some_and(|(_, descriptor)| descriptor.setter.is_some());
        if !settable {
            return Ok(None);
        }
        let scope = RenderScope::lexical(HashSet::new());
        let stored = |write_ty: TypeId| {
            self.rendered_at_type(&RustExpr::path("smelt_value"), field.ty, write_ty, &scope)
        };
        self.descriptor_write_on(&RustExpr::path(INSTANCE), (own, field.name), &stored, false)
    }
}
