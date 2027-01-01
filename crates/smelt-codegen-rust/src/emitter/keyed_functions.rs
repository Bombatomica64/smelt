//! What `repr` says of a function that is a key of a Python dict or a member of a
//! set, or is in one (`dict[tuple[str, Callable[[], int]], int]`), for the
//! `KeyError` of a key that is missing.
//!
//! `CPython` names the function and its address. A function value here has no name of
//! its own, so the text has the address of its identity alone.

#![expect(
    clippy::redundant_pub_crate,
    reason = "called by the crate builder, which emits the implementations"
)]

use std::collections::BTreeSet;

use smelt_hir::{Type, TypeId};
use smelt_mir::Mir;

use super::{EmitContext, FunctionEmitter};
use crate::error::EmitError;
use crate::type_substitution::TypeSubstitution;

/// Whether `ty` is a function in a key whose text is written here.
pub(super) fn has_key_text(mir: &Mir, context: &EmitContext, ty: TypeId) -> bool {
    matches!(mir.types.get(ty), Some(Type::Function(_)))
        && context.keyed.types.contains(&ty)
        && crate::structural_views::params_of(mir, ty).is_empty()
}

/// `impl SmeltPyRepr` for the types of the functions that are in keys.
pub(crate) fn emit_key_texts(mir: &Mir, context: &EmitContext) -> Result<String, EmitError> {
    let functions = context.keyed.types.iter().copied();
    let functions = functions.filter(|ty| has_key_text(mir, context, *ty));
    let Some(host) = mir.functions.first() else {
        return Ok(String::new());
    };
    let emitter =
        FunctionEmitter::for_generated_item(mir, context, host, std::collections::HashSet::new())?;
    // Two signatures may share one Rust type, which takes one impl.
    let mut targets = BTreeSet::new();
    for function in functions {
        let target = emitter.rust_type(function, false, &TypeSubstitution::erased())?;
        targets.insert(target.into_string());
    }
    Ok(targets
        .iter()
        .map(|target| {
            format!(
                "impl SmeltPyRepr for {target} {{\n    fn py_repr(&self) -> String {{ format!(\"<function at {{:#x}}>\", smelt_canonical_function_identity(self).key()) }}\n}}\n"
            )
        })
        .collect())
}
