//! The methods of a program's class on an instance that a slot of no static
//! type holds (`a: Any = bag`, `a.take(1)`): the function a `SmeltPyInstance`
//! answers them by.

use std::collections::BTreeSet;

use smelt_hir::Type;
use smelt_mir::{Callee, LocalKind, Mir, MirClass, MirFunction, Rvalue, Statement, Terminator};

use super::{EmitContext, EmitError, FunctionEmitter};
use crate::bound_traits::method_named;

/// The methods the program calls on values of no static type.
fn called_methods(mir: &Mir) -> BTreeSet<&str> {
    let mut names = BTreeSet::new();
    let calls = mir.functions.iter().flat_map(|function| &function.blocks);
    let values = calls.flat_map(|block| {
        let checked = match &block.terminator {
            Some(Terminator::Call {
                callee: Callee::Op(value, _),
                ..
            }) => Some(&**value),
            _ => None,
        };
        block
            .statements
            .iter()
            .filter_map(Statement::value)
            .chain(checked)
    });
    for value in values {
        if let Rvalue::PyValueMethod { method, .. } = value {
            names.insert(method.as_str());
        } else if matches!(value, Rvalue::PyValueContains { .. }) {
            names.insert("__contains__");
        } else if matches!(value, Rvalue::PyValueIterate { .. }) {
            // What a loop asks, of the object and of its iterator.
            names.extend(["__iter__", "__next__"]);
        }
    }
    names
}

/// The function that answers a method called on an instance of `class` in a
/// slot of no static type: `None` for a method the class does not have.
pub(super) fn dynamic_methods(
    mir: &Mir,
    context: &EmitContext,
    class: &MirClass,
    class_name: &str,
) -> Result<String, EmitError> {
    let mut arms = String::new();
    for name in called_methods(mir) {
        if let Some((function, params, _)) = method_named(mir, class, name) {
            let call = method_call(mir, context, function, (class_name, params.len()))?;
            arms.push_str(&format!("{name:?} => {{ {call} }}, "));
        }
    }
    Ok(if arms.is_empty() {
        "|_, _| Ok(None)".to_owned()
    } else {
        format!("|smelt_value, smelt_call| Ok(match smelt_call.method {{ {arms}_ => None }})")
    })
}

/// The call of `function`, which takes `count` arguments beside its receiver,
/// with those of `smelt_call` at the types it declares. `class_name` is the
/// class's own, for the error of too many.
fn method_call(
    mir: &Mir,
    context: &EmitContext,
    function: &MirFunction,
    (class_name, count): (&str, usize),
) -> Result<String, EmitError> {
    let emitter = FunctionEmitter::new(mir, context, function)?;
    let name = mir.symbols.get(function.name).unwrap_or_default();
    let own = function
        .params
        .get(function.params.len().saturating_sub(count)..)
        .unwrap_or_default();
    let mut args = Vec::new();
    for (index, param) in own.iter().enumerate() {
        let decl = emitter.local_decl(*param)?;
        let kind = mir.types.get(decl.ty);
        if matches!(kind, Some(Type::Function(_)))
            || super::rest_list::rest_list_param(function) == Some(*param)
        {
            return Err(EmitError::new(format!(
                "method `{name}` called on a value of no static type takes a function or a list of arguments"
            )));
        }
        let param_name = match decl.kind {
            LocalKind::Param {
                symbol: Some(symbol),
            } => mir.symbols.source(symbol).unwrap_or_default(),
            LocalKind::Param { symbol: None } | LocalKind::Temp | LocalKind::UserBinding(_) => "",
        };
        let borrow = if emitter.parameter_needs_mutable_reference(*param) {
            "&mut "
        } else {
            ""
        };
        args.push(if matches!(kind, Some(Type::Optional(..))) {
            format!("{borrow}smelt_call.optional({index}, {param_name:?})?")
        } else {
            format!("{borrow}smelt_call.required({index}, {param_name:?})?")
        });
    }
    let call = format!(
        "smelt_value.{}({})",
        emitter.method_rust_name(function.name)?,
        args.join(", ")
    );
    let raised = if function.can_throw { "?" } else { "" };
    Ok(format!(
        "smelt_call.counted({count}, {class_name:?})?; Some(SmeltPyTyped::into_py_value({call}{raised}))"
    ))
}
