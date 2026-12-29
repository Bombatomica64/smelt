//! `SmeltPyTyped` of a value held at a Python `Protocol` (`crate::protocol_objects`).

use std::collections::HashSet;

use smelt_hir::Type;
use smelt_mir::{Mir, MirInterface};

use super::render_scope::RenderScope;
use super::{EmitContext, FunctionEmitter};
use crate::EmitError;
use crate::protocol_objects::{NO_OBJECT, OBJECT_METHOD, are_kept, for_each_dynamic_flow};
use crate::rust::RustExpr;

/// The `impl SmeltPyTyped` of `interface`, whose handle is a `handle` with the type
/// parameters `impl_generics`; nothing in a program that asks no value for its object.
pub(crate) fn typed_impl_text(
    mir: &Mir,
    context: &EmitContext,
    interface: &MirInterface,
    (handle, impl_generics): (&str, &str),
) -> Result<String, EmitError> {
    let Some(host) = mir.functions.first().filter(|_| are_kept(context)) else {
        return Ok(String::new());
    };
    let is_view = context.structural_views().is_target(interface.name);
    let object = if is_view {
        format!("self.0.clone().{OBJECT_METHOD}()")
    } else if !context.carries_function_identity(interface.name) {
        NO_OBJECT.to_owned()
    } else {
        let record = if context.is_reference_class(interface.name) {
            "self.0.borrow()"
        } else {
            "self"
        };
        format!(
            "{record}.{}.object()",
            crate::function_identity::FUNCTION_IDENTITY_FIELD
        )
    };
    let mut read = "value.stored_as::<Self>()".to_owned();
    let slot = mir.types.lookup(&Type::Class {
        name: interface.name,
        args: Vec::new(),
    });
    let mut converted = Vec::new();
    for_each_dynamic_flow(mir, |held, target| {
        if slot == Some(smelt_hir::type_normalize::peel_optional(&mir.types, target).0)
            && !converted.contains(&held)
        {
            converted.push(held);
        }
    });
    if let Some(target) = slot {
        let emitter = FunctionEmitter::for_generated_item(mir, context, host, HashSet::new())?;
        for held in converted {
            let seen = emitter.rendered_at_type(
                &RustExpr::bound("smelt_value"),
                held,
                target,
                &RenderScope::lexical(HashSet::new()),
            )?;
            read.push_str(&format!(
                ".or_else(|| SmeltPyTyped::from_py_value(value).map(|smelt_value: {}| {}))",
                emitter.rendered_type(held)?,
                seen.delimited()
            ));
        }
    }
    let name = crate::class_identity::python_class_name(mir, interface.name);
    // A record of functions derives no `==`, which a `deque` of them asks.
    let derives_equality = context.is_reference_class(interface.name)
        || crate::classes::effective_interface_fields(mir, interface)
            .iter()
            .all(|field| {
                crate::derive_impls::type_supports_partial_eq(
                    mir,
                    context,
                    field.ty,
                    &mut Vec::new(),
                )
            });
    let equality = if derives_equality {
        String::new()
    } else {
        format!(
            "impl{impl_generics} PartialEq for {handle} {{\n    fn eq(&self, other: &Self) -> bool {{ self.clone().into_py_value() == other.clone().into_py_value() }}\n}}\n"
        )
    };
    Ok(format!(
        "{equality}impl{impl_generics} SmeltPyTyped for {handle} {{\n    fn py_type_name() -> &'static str {{ {name:?} }}\n    fn class_names(&self) -> &'static [&'static str] {{ SmeltPyTyped::class_names(&self.clone().into_py_value()) }}\n    fn into_py_value(self) -> SmeltPyValue {{ {object} }}\n    fn from_py_value(value: &SmeltPyValue) -> Option<Self> {{ {read} }}\n}}\n"
    ))
}
