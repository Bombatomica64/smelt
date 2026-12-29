//! A Python `TypedDict` in a slot of no static type: the program holds it as a
//! struct, and the slot as the `dict` it is.

use smelt_mir::{FuncId, Mir, MirClass, MirClassProtocol};

use super::{EmitContext, EmitError, FunctionEmitter};

/// What makes a plain dictionary of an instance, and an instance of one.
pub(super) struct TypedDictMethods {
    /// The method that makes a plain dictionary with the same entries.
    as_dict: FuncId,
    /// The method that takes the entries of a plain dictionary.
    take_entries: Option<FuncId>,
}

impl TypedDictMethods {
    /// Those of `class`, when it is a `TypedDict`.
    pub(super) fn of(class: &MirClass) -> Option<Self> {
        class.protocols.iter().find_map(|protocol| {
            if let &MirClassProtocol::PyTypedDict {
                as_dict,
                take_entries,
            } = protocol
            {
                Some(Self {
                    as_dict,
                    take_entries,
                })
            } else {
                None
            }
        })
    }

    /// The `SmeltPyTyped` and `SmeltPyTypedDict` impls of the class of type
    /// `own_type`, which the source calls `source_name` and
    /// whose instances are references where `is_shared`. `upward` finds the class
    /// an instance is of, and `downward` reads one of a class below this one.
    pub(super) fn impl_text(
        &self,
        (mir, context): (&Mir, &EmitContext),
        (own_type, impl_generics): (&str, &str),
        (source_name, is_shared): (&str, bool),
        (upward, downward): (&str, &str),
    ) -> Result<String, EmitError> {
        let function = |id: FuncId| {
            mir.function(id)
                .ok_or_else(|| EmitError::new("a `TypedDict` lacks a method of its own"))
        };
        let plain = super::py_text_protocol::protocol_method_call(
            mir,
            context,
            function(self.as_dict)?,
            ("self", ""),
        )?;
        let refused = format!(
            "smelt_py_type_error(\"a value that `{source_name}` does not declare was stored in one\")"
        );
        let taken = match self.take_entries {
            Some(id) => {
                let taker = function(id)?;
                let emitter = FunctionEmitter::new(mir, context, taker)?;
                let smelt_mir::HirOrigin::ClassMethod { method, .. } = taker.origin else {
                    return Err(EmitError::new("`take_entries` is no method"));
                };
                let call = format!(
                    "self.{}({}smelt_entries)",
                    emitter.method_rust_name(method)?,
                    reference_text(mir, context, id)?
                );
                let answer = if taker.can_throw {
                    call
                } else {
                    format!("{call}; Ok(())")
                };
                format!(
                    "let smelt_entries = SmeltPyTyped::from_py_value(given).ok_or_else(|| {refused})?; {answer}"
                )
            }
            None => format!("let _ = given; Err({refused})"),
        };
        let identity = if is_shared {
            "|value| Some(::std::rc::Rc::as_ptr(&value.0).cast::<()>().addr())"
        } else {
            "|_| None"
        };
        Ok(format!(
            "\nimpl{impl_generics} SmeltPyTyped for {own_type} {{\n    fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool {{ matches!(builtin, SmeltPyBuiltin::Dict) }}\n    fn py_type_name() -> &'static str {{ {source_name:?} }}\n    fn into_py_value(self) -> SmeltPyValue {{\n{upward}        smelt_py_typed_dict_value(self, {identity})\n    }}\n    fn from_py_value(value: &SmeltPyValue) -> Option<Self> {{ value.stored_as::<Self>(){downward}.or_else(|| smelt_py_typed_dict_read(value)) }}\n}}\nimpl{impl_generics} SmeltPyTypedDict for {own_type} {{\n    fn entries(&self) -> SmeltPyValue {{ {plain}.into_py_value() }}\n    fn take_entries(&self, given: &SmeltPyValue) -> Result<(), Box<dyn ::std::error::Error>> {{ {taken} }}\n}}\n"
        ))
    }
}

/// `&mut ` where the function `id` borrows the dictionary it reads.
fn reference_text(mir: &Mir, context: &EmitContext, id: FuncId) -> Result<&'static str, EmitError> {
    let function = mir
        .function(id)
        .ok_or_else(|| EmitError::new("a `TypedDict` lacks a method of its own"))?;
    let emitter = FunctionEmitter::new(mir, context, function)?;
    let is_borrowed = function
        .params
        .last()
        .is_some_and(|param| emitter.parameter_needs_mutable_reference(*param));
    Ok(if is_borrowed { "&mut " } else { "" })
}
