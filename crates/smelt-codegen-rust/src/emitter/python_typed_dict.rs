//! A Python `TypedDict` in a slot of no static type: the program holds it as a
//! struct, and the slot as the `dict` it is.

use smelt_hir::TypedDictMethods;
use smelt_mir::{FuncId, HirOrigin, Mir, MirClass, MirClassProtocol};

use super::callback_signature::ParameterPassing;
use super::{EmitContext, EmitError, FunctionEmitter};

/// The methods of a `TypedDict` that emitted glue calls.
pub(super) struct TypedDictGlue {
    /// The method that makes a plain dictionary with the same entries.
    as_dict: FuncId,
    /// What code without the type calls.
    dynamic: Option<TypedDictMethods<FuncId>>,
}

impl TypedDictGlue {
    /// Those of `class`, when it is a `TypedDict`.
    pub(super) fn of(class: &MirClass) -> Option<Self> {
        class.protocols.iter().find_map(|protocol| {
            if let &MirClassProtocol::PyTypedDict { as_dict, dynamic } = protocol {
                Some(Self { as_dict, dynamic })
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
        let plain = method_call((mir, context), self.as_dict, "")?.raising();
        let dynamic = if let Some(methods) = &self.dynamic {
            dynamic_methods_text((mir, context), methods)?
        } else {
            // No dictionary of no static type meets an instance.
            format!(
                "    fn take_entries(&self, _given: SmeltRecord<String, SmeltPyValue>) -> Result<(), Box<dyn ::std::error::Error>> {{ Err(smelt_py_type_error(\"a value that `{source_name}` does not declare was stored in one\")) }}\n    fn count(&self) -> usize {{ self.entries().len() }}\n    fn key_at(&self, position: usize) -> Option<String> {{ self.entries().keys().nth(position) }}\n    fn item_at(&self, key: &str) -> Option<SmeltPyValue> {{ self.entries().get(key) }}\n"
            )
        };
        // An instance that is a plain struct has one name, and no dictionary
        // is read as one (`crate::classify`).
        let (names, place) = if is_shared {
            (
                "::std::rc::Rc::strong_count(&self.0)",
                "Some(::std::rc::Rc::as_ptr(&self.0).cast::<()>().addr())",
            )
        } else {
            ("1", "None")
        };
        Ok(format!(
            "\nimpl{impl_generics} SmeltPyTyped for {own_type} {{\n    fn is_builtin(&self, builtin: SmeltPyBuiltin) -> bool {{ matches!(builtin, SmeltPyBuiltin::Dict) }}\n    fn py_type_name() -> &'static str {{ {source_name:?} }}\n    fn into_py_value(self) -> SmeltPyValue {{\n{upward}        smelt_py_typed_dict_value(self)\n    }}\n    fn from_py_value(value: &SmeltPyValue) -> Option<Self> {{ Self::stored_row(value).or_else(|| smelt_py_typed_dict_read(value).ok()) }}\n    fn misread(value: &SmeltPyValue) -> Box<dyn ::std::error::Error> {{ smelt_py_typed_dict_read::<Self>(value).err().unwrap_or_else(|| smelt_py_misfit::<Self>(value)) }}\n}}\nimpl{impl_generics} SmeltPyTypedDict for {own_type} {{\n    fn entries(&self) -> SmeltRecord<String, SmeltPyValue> {{ {plain} }}\n{dynamic}    fn stored_row(value: &SmeltPyValue) -> Option<Self> {{ value.stored_as::<Self>(){downward} }}\n    fn names(&self) -> usize {{ {names} }}\n    fn place(&self) -> Option<usize> {{ {place} }}\n}}\n"
        ))
    }
}

/// A call of one of the class's own methods.
struct MethodCall {
    /// Its text.
    text: String,
    /// Whether it answers a `Result`.
    can_throw: bool,
}

impl MethodCall {
    /// The call where the glue has no error to answer: one goes through the
    /// panic route.
    fn raising(self) -> String {
        if self.can_throw {
            format!(
                "{}.unwrap_or_else(|smelt_error| smelt_panic_throw(smelt_error))",
                self.text
            )
        } else {
            self.text
        }
    }

    /// The call as an `Option`, without a value where it raises.
    fn found(self) -> String {
        if self.can_throw {
            format!("{}.ok()", self.text)
        } else {
            format!("Some({})", self.text)
        }
    }

    /// The call as a `Result`.
    fn fallible(self) -> String {
        if self.can_throw {
            self.text
        } else {
            format!("Ok({})", self.text)
        }
    }
}

/// `self.method(argument)` for the method `id`, `argument` being the text of an
/// owned value, or empty.
fn method_call(
    (mir, context): (&Mir, &EmitContext),
    id: FuncId,
    argument: &str,
) -> Result<MethodCall, EmitError> {
    let function = mir
        .function(id)
        .ok_or_else(|| EmitError::new("a `TypedDict` lacks a method of its own"))?;
    let HirOrigin::ClassMethod { method, .. } = function.origin else {
        return Err(EmitError::new("a `TypedDict` is read by a method"));
    };
    let emitter = FunctionEmitter::new(mir, context, function)?;
    let passed = match function.params.last() {
        Some(param) if !argument.is_empty() => match emitter.parameter_passing(*param)? {
            ParameterPassing::MutableReference => format!("&mut {argument}"),
            ParameterPassing::Reference => format!("&{argument}"),
            ParameterPassing::Owned | ParameterPassing::BorrowedCallback => argument.to_owned(),
        },
        _ => String::new(),
    };
    Ok(MethodCall {
        text: format!("self.{}({passed})", emitter.method_rust_name(method)?),
        can_throw: function.can_throw,
    })
}

/// The members of `SmeltPyTypedDict` that the class's own `methods` answer.
fn dynamic_methods_text(
    program: (&Mir, &EmitContext),
    methods: &TypedDictMethods<FuncId>,
) -> Result<String, EmitError> {
    let taken = method_call(program, methods.take_entries, "given")?.fallible();
    let count = method_call(program, methods.count, "")?.raising();
    let key = method_call(program, methods.key_at, "SmeltPyInt::from(position)")?.found();
    let item = method_call(program, methods.item_at, "key.to_owned()")?.found();
    Ok(format!(
        "    fn take_entries(&self, given: SmeltRecord<String, SmeltPyValue>) -> Result<(), Box<dyn ::std::error::Error>> {{ {taken} }}\n    fn count(&self) -> usize {{ smelt_py_counted(&{count}) }}\n    fn key_at(&self, position: usize) -> Option<String> {{ {key} }}\n    fn item_at(&self, key: &str) -> Option<SmeltPyValue> {{ {item} }}\n"
    ))
}
