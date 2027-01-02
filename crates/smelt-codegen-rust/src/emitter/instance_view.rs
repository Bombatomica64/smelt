//! What an instance answers for a property of its view that its class has no field
//! for (`crate::structural_views::Code`), and what an assignment of one runs.

use std::collections::HashSet;

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::MirField;

use super::render_scope::RenderScope;
use super::{EmitError, FunctionEmitter};
use crate::rust::RustExpr;
use crate::structural_views::cases::Method;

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
        let computed = crate::class_getter_slots::instance_getter(self.mir, class, field.name)
            .and_then(|descriptor| self.function_by_id(descriptor.getter?));
        let answer = if let Some(getter) = computed {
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
        class: Symbol,
        target: Symbol,
        field: &MirField,
        (name, receiver): (&str, &str),
    ) -> Result<Option<Method>, EmitError> {
        self.virtual_method_direct(
            (
                self.plain_record_type(class)?,
                self.plain_record_type(target)?,
            ),
            field.name,
            (name, receiver),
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
        let read = crate::accessor_prelude::read_shared_expr(&RustExpr::path(format!(
            "::std::cell::RefCell::borrow(&{INSTANCE}).{stored}"
        )));
        let scope = RenderScope::lexical(HashSet::new());
        let held = self.held_accessor_type(owner, field);
        Ok(self
            .rendered_at_type(&read, held, field.ty, &scope)?
            .delimited()
            .to_owned())
    }

    /// The statement writing `smelt_value`, of the type `field` declares, to that
    /// accessor. With `back` it is what the program changed in place, which runs no
    /// setter.
    pub(crate) fn held_accessor_assignment(
        &self,
        owner: Symbol,
        field: &MirField,
        back: bool,
    ) -> Result<String, EmitError> {
        let stored = self.context.names().field_text(self.mir, field.name);
        let scope = RenderScope::lexical(HashSet::new());
        let held = self.held_accessor_type(owner, field);
        let value =
            self.rendered_at_type(&RustExpr::path("smelt_value"), field.ty, held, &scope)?;
        let place = format!("::std::cell::RefCell::borrow_mut(&{INSTANCE}).{stored}");
        Ok(if back {
            crate::accessor_prelude::store_back_statement(&place, &value)
        } else {
            let name = self.symbol_source_name(field.name)?;
            crate::accessor_prelude::write_statement(&place, name, &value)
        })
    }

    /// The accessor that the object behind the view `base` of the record `owner`
    /// holds for its property `field`: the object is a literal of that record, which
    /// is being given the accessor.
    pub(super) fn held_accessor_place(
        &self,
        base: &str,
        owner: Symbol,
        field: Symbol,
    ) -> Result<String, EmitError> {
        Ok(format!(
            "::std::cell::RefCell::borrow_mut(&{}).{}",
            crate::accessor_prelude::own_cell_expr(
                base,
                &crate::record_cell::cell_type(self.context.names().type_name(owner)?.as_str(), "")
            ),
            self.context.names().field_text(self.mir, field)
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
        let Some((owner, descriptor)) = self
            .descriptor_for_field(own, field.name)
            .filter(|(_, found)| found.setter.is_some())
        else {
            return Ok(None);
        };
        let taken = descriptor.write_ty.unwrap_or(field.ty);
        let value = self.rendered_at_type(
            &RustExpr::path("smelt_value"),
            field.ty,
            taken,
            &RenderScope::lexical(HashSet::new()),
        )?;
        self.descriptor_setter_on(
            (&RustExpr::path(INSTANCE), own),
            (owner, descriptor),
            &value,
            false,
        )
        .map(Some)
    }
}
