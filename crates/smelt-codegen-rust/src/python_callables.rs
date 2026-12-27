//! Functions over type parameters in a Python slot of no static type.
//!
//! A type parameter is passed to a stored function by reference:
//! `Callable[[T], bool]` is `Rc<dyn Fn(&T) -> bool>`. The runtime puts the
//! functions that take their parameters by value in a dynamic slot; for each
//! other way of passing them that the program's types have, one implementation
//! here serves the functions of every type.

#![expect(
    clippy::redundant_pub_crate,
    reason = "asked by the crate builder, which emits the implementations"
)]

use std::collections::BTreeSet;

use smelt_hir::{Type, TypeId};
use smelt_mir::Mir;

use crate::class_widening::{CallableSlot, SlotPassing};
use crate::emitter::EmitContext;
use crate::error::{EmitError, compact_index};
use crate::runtime_demand::Need;
use crate::rust::RustExpr;
use crate::structural_views::params_of;
use crate::type_substitution::TypeSubstitution;

/// How many parameters the functions the runtime serves have at most
/// (`smelt_py_typed_function!`).
const RUNTIME_ARITY: usize = 4;

/// How a function takes its parameters, and whether a call of it may throw.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct CallingForm {
    /// One for each parameter.
    passings: Vec<SlotPassing>,
    /// Whether it answers a `Result`.
    fallible: bool,
}

/// `impl SmeltPyTyped` for the program's functions that take a parameter by
/// reference, or more of them than the runtime serves, one for each calling
/// form.
pub(crate) fn typed_callable_impls_text(
    mir: &Mir,
    context: &EmitContext,
) -> Result<String, EmitError> {
    if !context.demand().has(Need::PyValue) {
        return Ok(String::new());
    }
    let mut forms = BTreeSet::new();
    for (index, held) in mir.types.all().iter().enumerate() {
        if !matches!(held, Type::Function(_)) {
            continue;
        }
        let ty = TypeId(compact_index(
            index,
            "function type index does not fit u32",
        )?);
        let params = params_of(mir, ty);
        let scope = TypeSubstitution::lexical(&params);
        if let Some(slot) = CallableSlot::of(mir, context, ty, &scope, &|_| true)? {
            let passings: Vec<SlotPassing> = slot.passings().collect();
            if passings.len() > RUNTIME_ARITY
                || passings
                    .iter()
                    .any(|passing| *passing != SlotPassing::Value)
            {
                forms.insert(CallingForm {
                    passings,
                    fallible: slot.is_fallible(),
                });
            }
        }
    }
    Ok(forms.iter().map(CallingForm::impl_text).collect())
}

impl CallingForm {
    /// The implementation for this form. A function read back at its own type
    /// is itself; at another one it is called through its dynamic call, each
    /// argument and the answer checked at the declared type.
    fn impl_text(&self) -> String {
        let count = self.passings.len();
        let mut generics = vec!["R: SmeltPyTyped".to_owned()];
        let mut types = Vec::new();
        let mut declared = Vec::new();
        let mut read = String::new();
        let mut given = Vec::new();
        let mut erased = Vec::new();
        for (index, passing) in self.passings.iter().enumerate() {
            let name = format!("smelt_arg{index}");
            let (sign, binding) = match passing {
                SlotPassing::Value => ("", "let"),
                SlotPassing::Shared => ("&", "let"),
                SlotPassing::Mutable => ("&mut ", "let mut"),
            };
            let argument = RustExpr::path(name.as_str());
            let owned = if *passing == SlotPassing::Value {
                argument
            } else {
                argument.cloned_value()
            };
            generics.push(format!("A{index}: SmeltPyTyped"));
            types.push(format!("{sign}A{index}"));
            declared.push(format!("{name}: {sign}A{index}"));
            read.push_str(&format!(
                "{binding} {name}: A{index} = smelt_py_argument(&mut smelt_items)?; "
            ));
            given.push(format!("{sign}{name}"));
            erased.push(format!("SmeltPyTyped::into_py_value({})", owned.tight()));
        }
        let error = crate::thrown::ERROR_BOX;
        let (answer, called, answered) = if self.fallible {
            (format!("Result<R, {error}>"), "?", "")
        } else {
            (
                "R".to_owned(),
                "",
                ".unwrap_or_else(|smelt_error| smelt_panic_throw(smelt_error))",
            )
        };
        format!(
            "impl<{generics}> SmeltPyTyped for ::std::rc::Rc<dyn Fn({types}) -> {answer}> {{\n    fn py_type_name() -> &'static str {{ \"function\" }}\n    fn into_py_value(self) -> SmeltPyValue {{\n        let smelt_function = self.clone();\n        smelt_py_callable(self, {count}, move |smelt_items| {{ let mut smelt_items = smelt_items.iter(); {read}Ok(SmeltPyTyped::into_py_value(smelt_function({given}){called})) }})\n    }}\n    fn from_py_value(value: &SmeltPyValue) -> Option<Self> {{\n        let SmeltPyValue::Callable(smelt_function) = value else {{ return None; }};\n        Some(smelt_function.typed.downcast_ref::<Self>().cloned().unwrap_or_else(|| {{ let smelt_call = smelt_function.call.clone(); let smelt_read: Self = ::std::rc::Rc::new(move |{declared}| -> {answer} {{ smelt_call(vec![{erased}]).and_then(|smelt_result| smelt_py_value_read(&smelt_result)){answered} }}); smelt_py_read_callable(smelt_function, &smelt_read); smelt_read }}))\n    }}\n}}\n",
            generics = generics.join(", "),
            types = types.join(", "),
            given = given.join(", "),
            declared = declared.join(", "),
            erased = erased.join(", "),
        )
    }
}
