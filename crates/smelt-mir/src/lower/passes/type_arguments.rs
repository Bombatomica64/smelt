//! Every static call's type arguments, one per type parameter its callee
//! declares.
//!
//! A frontend states the arguments of the signature the source resolved, by
//! parameter name; lowering finds the function that signature runs. The two
//! lists can differ: the frontend adds parameters the source does not have (an
//! implicit parameter for `any`), and the source can instantiate an overload.
//! This pass writes each call's arguments in its callee's order, with a reason
//! for each one the source does not state, so every later reader can take the
//! list as it is and the validator can check it.

use std::collections::HashMap;

use smelt_hir::TypeArguments;

use crate::{Callee, FuncId, Mir, Terminator};

/// Align the type arguments of every static call with its callee.
pub(in crate::lower) fn align_type_arguments(mir: &mut Mir) {
    let generic: HashMap<FuncId, Vec<smelt_hir::TypeParamDef>> = mir
        .functions
        .iter()
        .map(|function| (function.id, mir.own_type_params(function)))
        .filter(|(_, params)| !params.is_empty())
        .map(|(id, params)| (id, params.to_vec()))
        .collect();
    let blocks = mir
        .functions
        .iter_mut()
        .map(|function| &mut function.blocks)
        .chain(mir.closures.iter_mut().map(|closure| &mut closure.blocks));
    for block in blocks.flatten() {
        if let Some(Terminator::Call {
            callee: Callee::Static(id, type_args),
            ..
        }) = &mut block.terminator
        {
            *type_args = generic.get(id).map_or_else(
                || TypeArguments::Each(Vec::new()),
                |params| type_args.for_params(params, &mir.types),
            );
        }
    }
}
