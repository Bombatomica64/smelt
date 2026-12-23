//! The type of the module slot of a literal that has no annotation.
//!
//! The inference that types a module binding runs before any body is lowered
//! and joins the members of a literal of mixed types into an erased one (`{ a:
//! { n: 1 }, width: 3 }`). An object handed out of such a slot would be a copy
//! taken out of an erased value, so where the program reaches one, the slot has
//! the type TypeScript gives the binding, if that can be spelled without
//! erasure and can store what the literal holds.

use crate::lowering::ModuleBuilder;
use oxc::ast::ast::{BindingIdentifier, Expression, ObjectPropertyKind, PropertyKind};
use smelt_hir::{Type, TypeId};

use super::inner_objects::InnerRead;

impl ModuleBuilder<'_> {
    /// The type of the slot of `binding`, whose initializer `init` was inferred
    /// as `inferred`.
    pub(super) fn unerased_slot_type(
        &mut self,
        inferred: TypeId,
        binding: &BindingIdentifier<'_>,
        init: &Expression<'_>,
    ) -> TypeId {
        if !self.type_holds_erasure(inferred, 0) {
            return inferred;
        }
        self.checker_record_type(binding.span.start, binding.span.end)
            .filter(|checked| !self.type_holds_erasure(*checked, 0))
            .filter(|checked| self.type_stores_literal(*checked, init))
            .unwrap_or(inferred)
    }

    /// Whether a slot of type `ty` stores what the literal `init` holds, and not
    /// a copy or a value of another kind.
    ///
    /// TypeScript's type leaves out two things. An accessor (`get area()`) has
    /// the type of the value it answers, but what is stored is its function,
    /// run on every read with the object as `this`, which the inferred slot
    /// stores among erased values. And an object that comes from another
    /// binding is stored at that binding's type, so a binding that is erased
    /// would be converted into a new object.
    fn type_stores_literal(&mut self, ty: TypeId, init: &Expression<'_>) -> bool {
        let present = smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, ty).0;
        let stored = self.ctx.krate.types.get(present).cloned();
        match init.get_inner_expression() {
            Expression::ObjectExpression(object) => object.properties.iter().all(|entry| {
                let ObjectPropertyKind::ObjectProperty(property) = entry else {
                    // A spread copies the values its getters answer.
                    return true;
                };
                if property.kind != PropertyKind::Init {
                    return false;
                }
                let (Some(Type::Dict(..) | Type::Class { .. }), Some(key)) =
                    (&stored, property.key.static_name())
                else {
                    return true;
                };
                let field =
                    self.intern_source_name(&crate::lowering::js_text::static_name_text(key));
                self.class_field_type(present, field)
                    .map_or(true, |member| {
                        self.type_stores_literal(member, &property.value)
                    })
            }),
            Expression::ArrayExpression(array) => {
                array.elements.iter().enumerate().all(|(index, element)| {
                    let member = match &stored {
                        Some(Type::List(item)) => Some(*item),
                        Some(Type::Tuple(items)) => items.get(index).copied(),
                        _ => None,
                    };
                    element
                        .as_expression()
                        .zip(member)
                        .is_none_or(|(value, item)| self.type_stores_literal(item, value))
                })
            }
            value => {
                !self.has_reference_identity(present)
                    || InnerRead::of(value)
                        .and_then(|read| {
                            self.mutable_global_ref(&read.name)
                                .map(|global| global.ty)
                                .or_else(|| self.module_globals.get(&read.name).copied())
                        })
                        .is_none_or(|source| !self.type_holds_erasure(source, 0))
            }
        }
    }
}

/// Whether `init` is an object or array literal with something in it. An empty
/// one says nothing about what the program will put there.
pub(super) fn holds_members(init: &Expression<'_>) -> bool {
    match init.get_inner_expression() {
        Expression::ObjectExpression(object) => !object.properties.is_empty(),
        Expression::ArrayExpression(array) => !array.elements.is_empty(),
        _ => false,
    }
}
