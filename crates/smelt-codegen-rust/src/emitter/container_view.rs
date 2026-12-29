//! An instance of a class that extends `Map` or `Set`, where the program asks
//! for the built-in container itself.
//!
//! Such a class extends an ordinary class that holds the container
//! (`Mir::container_classes`), so the instance and the container are two Rust
//! types. The contents are one shared store, so the container an instance holds
//! IS the instance to every reader and writer of its contents, and its identity
//! stands for the instance's.

use super::*;
use crate::rust::RustExpr;

impl FunctionEmitter<'_> {
    /// The class standing for the container that `class` is or extends.
    fn container_ancestor(&self, class: Symbol) -> Option<&MirClass> {
        let declared = crate::classes::find_class(self.mir, class)?;
        crate::container_classes::container_ancestor(self.mir, declared)
    }

    /// The `[Symbol.toStringTag]` of `value`, an instance of type `ty`: the
    /// answer of its class's getter, or what its own field holds. `None` for an
    /// instance without one.
    pub(super) fn class_tag_expr(
        &self,
        value: &RustExpr,
        ty: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(class) = self.class_for_type(ty) else {
            return Ok(None);
        };
        if let Some(getter) = crate::container_classes::tag_getter(self.mir, class) {
            return self.tag_getter_call(value, getter).map(Some);
        }
        let own = self
            .structural_record_fields(ty)
            .into_iter()
            .flatten()
            .find(|field| {
                self.mir.symbols.get(field.name) == Some("__smelt_symbol_to_string_tag")
                    && matches!(self.mir.types.get(field.ty), Some(Type::String))
            });
        let Some(field) = own else {
            return Ok(None);
        };
        let read = if self.is_reference_class_type(ty) {
            self.reference_field_read_expr(value, ty, field.name)?
        } else {
            value.postfix(format!(
                ".{}",
                self.context.names().field_text(self.mir, field.name)
            ))
        };
        Ok(Some(read.cloned_value()))
    }

    /// The call of the tag getter `getter` on `receiver`.
    pub(super) fn tag_getter_call(
        &self,
        receiver: &RustExpr,
        getter: &MirFunction,
    ) -> Result<RustExpr, EmitError> {
        let HirOrigin::ClassMethod { method, .. } = getter.origin else {
            return Err(EmitError::new("a tag getter is a class method"));
        };
        let name = self
            .context
            .names()
            .method(method)
            .ok_or_else(|| EmitError::new("a tag getter has no planned name"))?;
        Ok(receiver.postfix(format!(".{}()", name.as_str())).owned())
    }

    /// The field in which an instance of type `source` holds its container, and
    /// that container's type; `None` for a class that extends no container.
    pub(super) fn held_container_field(&self, source: TypeId) -> Option<(Symbol, TypeId)> {
        let Some(Type::Class { name, .. }) = self.mir.types.get(source) else {
            return None;
        };
        let contents = self.container_ancestor(*name)?.fields.first()?.name;
        self.structural_record_fields(source)?
            .into_iter()
            .find(|field| field.name == contents)
            .map(|field| (contents, field.ty))
    }

    /// The container that `value`, an instance of type `source`, holds, and that
    /// container's type; `None` for a class that extends no container.
    pub(super) fn held_container(
        &self,
        value: &RustExpr,
        source: TypeId,
    ) -> Result<Option<(RustExpr, TypeId)>, EmitError> {
        let Some((contents, held)) = self.held_container_field(source) else {
            return Ok(None);
        };
        let read = self.reference_field_read_expr(value, source, contents)?;
        Ok(Some((read.cloned_value(), held)))
    }

    /// Whether an instance of the class `source` enters a slot of type `target`
    /// as the container it holds: the slot is that built-in type, or optional
    /// over it, or a union with an arm of it and none that takes the instance.
    fn takes_the_container(&self, source: Symbol, target: TypeId) -> bool {
        match self.mir.types.get(target) {
            Some(Type::JsMap(..) | Type::Set(_)) => true,
            Some(Type::Optional(inner, _)) => self.takes_the_container(source, *inner),
            Some(Type::Union(arms)) => {
                let takes_the_instance = |arm: &TypeId| match self.mir.types.get(*arm) {
                    Some(Type::Class { name, .. }) => {
                        self.class_extends_or_equals(source, *name)
                            || self.mir.interface_named(*name).is_some()
                    }
                    Some(Type::Unknown | Type::TypeParam { .. }) => true,
                    _ => false,
                };
                !arms.iter().any(takes_the_instance)
                    && arms
                        .iter()
                        .any(|arm| self.takes_the_container(source, *arm))
            }
            _ => false,
        }
    }

    /// Whether a value of type `source` is an instance that enters a slot of
    /// type `target` as the container it holds, if it holds one.
    pub(super) fn enters_as_container(&self, source: TypeId, target: TypeId) -> bool {
        matches!(
            self.mir.types.get(source),
            Some(Type::Class { name, .. }) if self.takes_the_container(*name, target)
        )
    }

    /// `value`, an instance of a class that extends `Map` or `Set`, at a slot
    /// that takes that built-in type: the container it holds.
    ///
    /// # Errors
    ///
    /// When a class of the instance replaces a method of the container: a call
    /// through the slot would not reach it.
    pub(super) fn container_from_instance(
        &self,
        value: &RustExpr,
        (source, target): (TypeId, TypeId),
        scope: &RenderScope,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !self.enters_as_container(source, target) {
            return Ok(None);
        }
        let Some((contents, held)) = self.held_container(value, source)? else {
            return Ok(None);
        };
        if let Some((class, method)) = self.replaced_container_method(source) {
            return Err(EmitError::new(format!(
                "an instance of `{}`, which replaces the container's `{}`, cannot be passed on \
                 as the built-in container yet: a call there would not reach the replacement",
                self.symbol_source_name(class)?,
                self.symbol_source_name(method)?,
            )));
        }
        self.rendered_at_type(&contents, held, target, scope)
            .map(Some)
    }

    /// A class an instance held at `source` may be of, and the method of its
    /// container that class replaces.
    fn replaced_container_method(&self, source: TypeId) -> Option<(Symbol, Symbol)> {
        let Some(Type::Class { name: held, .. }) = self.mir.types.get(source) else {
            return None;
        };
        let container_class = self.container_ancestor(*held)?;
        let container = container_class.name;
        let methods_of = |class: &MirClass| -> Vec<Symbol> {
            class
                .methods
                .iter()
                .filter_map(|id| {
                    let origin = &self.mir.function(*id)?.origin;
                    if let HirOrigin::ClassMethod { method, .. } = origin {
                        Some(*method)
                    } else {
                        None
                    }
                })
                .collect()
        };
        let own = methods_of(container_class);
        self.mir
            .classes
            .iter()
            .filter(|class| {
                class.name != container
                    && self.class_extends_or_equals(class.name, container)
                    && (self.class_extends_or_equals(class.name, *held)
                        || self.class_extends_or_equals(*held, class.name))
            })
            .find_map(|class| {
                methods_of(class)
                    .into_iter()
                    .find(|method| own.contains(method))
                    .map(|method| (class.name, method))
            })
    }

    /// `value instanceof Map` (or `Set`) in a program with classes that extend
    /// it, for an operand whose type is one of the program's classes or erased:
    /// whether its class reaches the built-in's own class. `None` leaves the
    /// answer to the operand's storage.
    pub(super) fn extends_container_check(
        &self,
        value: &RustExpr,
        value_ty: TypeId,
        builtin: &str,
    ) -> Result<Option<RustExpr>, EmitError> {
        self.mir
            .container_class(builtin)
            .map(|container| self.declared_class_instance_of_expr(value, value_ty, container))
            .transpose()
    }
}
