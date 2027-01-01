//! The methods of a program's class on an instance that a slot of no static
//! type holds (`a: Any = bag`, `a.take(1)`): the function a `SmeltPyInstance`
//! answers them by.

use std::collections::BTreeSet;

use smelt_hir::{PyCallStep, Type};
use smelt_mir::{Callee, LocalKind, Mir, MirClass, MirFunction, Rvalue, Statement, Terminator};

use super::{EmitContext, EmitError, FunctionEmitter};
use crate::bound_traits::method_named;

/// The methods the program calls on values of no static type.
fn called_methods(mir: &Mir) -> BTreeSet<&str> {
    let mut names = BTreeSet::new();
    let closures = mir.closures.iter().flat_map(|closure| &closure.blocks);
    let functions = mir.functions.iter().flat_map(|function| &function.blocks);
    let calls = functions.chain(closures);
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
        if let Rvalue::PyValueMethod { method, .. }
        | Rvalue::PyCallBinding {
            step: PyCallStep::Method { method },
            ..
        } = value
        {
            names.insert(method.as_str());
        } else if matches!(value, Rvalue::PyValueContains { .. }) {
            // An object with no `__contains__` is walked.
            names.extend(["__contains__", "__iter__", "__next__"]);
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
/// class's own, for the error of a call that does not fit.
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
    let written = mir.python_methods.get(&function.id);
    let mut described = Vec::new();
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
        // The instance is the first parameter the source writes. `*args` and
        // `**kwargs` come after those with a name.
        let place = index.saturating_add(1);
        let mutable = if emitter.parameter_needs_mutable_reference(*param) {
            "&mut "
        } else {
            ""
        };
        if let Some(parameters) =
            written.filter(|parameters| place >= parameters.shape.parameters.len())
        {
            let shape = &parameters.shape;
            let is_items = shape.takes_items && place == shape.parameters.len();
            args.push(if is_items {
                let first = shape.positional.saturating_sub(1);
                format!("{mutable}smelt_call.rest({first})?")
            } else {
                format!("{mutable}smelt_call.others(&{})?", call_shape_text(shape))
            });
            continue;
        }
        let by_name_only = written.is_some_and(|parameters| place >= parameters.shape.positional);
        let position = if by_name_only {
            "usize::MAX".to_owned()
        } else {
            index.to_string()
        };
        let is_optional = written.map_or(matches!(kind, Some(Type::Optional(..))), |parameters| {
            let has_default = parameters.shape.parameters.get(place);
            has_default.is_some_and(|(_, has_default)| *has_default)
                && parameters.none_by_default.get(place) == Some(&false)
        });
        described.push((param_name.to_owned(), is_optional));
        args.push(format!(
            "{mutable}smelt_call.{}({position}, {param_name:?})?",
            if is_optional { "defaulted" } else { "read" }
        ));
    }
    let shape = written.map_or_else(
        || smelt_hir::PyCallShape {
            callee: format!("{class_name}.{name}"),
            positional_only: 0,
            positional: described.len().saturating_add(1),
            parameters: std::iter::once(("self".to_owned(), false))
                .chain(described)
                .collect(),
            ..smelt_hir::PyCallShape::default()
        },
        |parameters| parameters.shape.clone(),
    );
    let call = format!(
        "smelt_value.{}({})",
        emitter.method_rust_name(function.name)?,
        args.join(", ")
    );
    let raised = if emitter.call_is_throwing(function) {
        "?"
    } else {
        ""
    };
    Ok(format!(
        "smelt_call.bound(&{})?; Some(SmeltPyTyped::into_py_value({call}{raised}))",
        call_shape_text(&shape)
    ))
}

/// The parameter list of a Python function, for the runtime that binds a call
/// to it.
pub(super) fn call_shape_text(shape: &smelt_hir::PyCallShape) -> String {
    format!(
        "SmeltPyCallShape {{ callee: {:?}, parameters: &{:?}, positional_only: {}, positional: {}, takes_items: {}, takes_names: {}, is_plain_class: {} }}",
        shape.callee,
        shape.parameters,
        shape.positional_only,
        shape.positional,
        shape.takes_items,
        shape.takes_names,
        shape.is_plain_class
    )
}
