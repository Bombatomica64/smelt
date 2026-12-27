//! Emission of the steps of a Python call whose argument count only the run
//! tells (`f(*xs, **extra)`): the checks of a function the program names
//! (`py_call_binding.rs` in `smelt-runtime`), and the calls of a function value
//! (`py_held_call.rs`).

use smelt_hir::{PyCallStep, Type, TypeId};
use smelt_mir::Operand;

use super::{EmitError, FunctionEmitter, RustExpr};
use crate::class_widening::{CallableSlot, SlotPassing};

impl FunctionEmitter<'_> {
    /// The call of the runtime function that checks a Python call bound at run
    /// time.
    pub(super) fn py_call_binding_expr(
        &self,
        step: &PyCallStep,
        args: &[Operand],
    ) -> Result<RustExpr, EmitError> {
        let mut rendered = Vec::with_capacity(args.len().saturating_add(1));
        let operation = match step {
            PyCallStep::Keywords { callee } => {
                rendered.push(format!("{callee:?}"));
                "smelt_py_add_keywords"
            }
            PyCallStep::Arguments(shape) => {
                rendered.push(format!(
                    "&SmeltPyCallShape {{ callee: {:?}, parameters: &{:?}, positional_only: {}, positional: {}, takes_items: {}, takes_names: {}, is_plain_class: {} }}",
                    shape.callee,
                    shape.parameters,
                    shape.positional_only,
                    shape.positional,
                    shape.takes_items,
                    shape.takes_names,
                    shape.is_plain_class,
                ));
                "smelt_py_bind_arguments"
            }
            PyCallStep::Describe { callee } => {
                rendered.push(format!("{callee:?}"));
                "smelt_py_describe_function"
            }
            PyCallStep::Held => "smelt_py_call_held",
        };
        // The function that takes the arguments packed is the last operand.
        let packed = matches!(step, PyCallStep::Describe { .. } | PyCallStep::Held);
        let plain = args.len().saturating_sub(usize::from(packed));
        for arg in args.iter().take(plain) {
            rendered.push(format!("&{}", self.operand_borrow_expr(arg)?.tight()));
        }
        for whole in args.iter().skip(plain) {
            let function = args
                .first()
                .ok_or_else(|| EmitError::new("internal: a packed call has no function"))?;
            rendered.push(self.packed_call_text(whole, self.operand_ty(function)?)?);
        }
        Ok(RustExpr::atom(format!(
            "{operation}({})",
            rendered.join(", ")
        )))
    }

    /// The function `whole` as the runtime calls it: each argument by value, the
    /// first a function of type `held`, and a `Result` for an answer.
    fn packed_call_text(&self, whole: &Operand, held: TypeId) -> Result<String, EmitError> {
        const PARAMS: [&str; 3] = ["smelt_function", "smelt_items", "smelt_names"];
        let ty = self.operand_ty(whole)?;
        let scope = self.render_scope();
        let slot = CallableSlot::of(self.mir, self.context, ty, &scope.substitution(), &|_| true)?
            .ok_or_else(|| EmitError::new("internal: a packed call has no function type"))?;
        let taken = match self.mir.types.get(ty) {
            Some(Type::Function(function)) => function.params.first().copied(),
            _ => None,
        };
        let function = match taken.filter(|declared| *declared != held) {
            Some(declared) => self
                .adapted_function(&RustExpr::path(PARAMS[0]), (held, declared), &scope)?
                .into_string(),
            None => PARAMS[0].to_owned(),
        };
        let names = [function.as_str(), PARAMS[1], PARAMS[2]];
        let given: Vec<String> = slot
            .passings()
            .zip(names)
            .map(|(passing, name)| match passing {
                SlotPassing::Value => name.to_owned(),
                SlotPassing::Shared => format!("&{name}"),
                SlotPassing::Mutable => format!("&mut {name}.clone()"),
            })
            .collect();
        let called = format!("smelt_whole({})", given.join(", "));
        let answered = if slot.is_fallible() {
            called
        } else {
            format!("Ok({called})")
        };
        Ok(format!(
            "{{ let smelt_whole: {ty_text} = {whole}.clone(); move |{params}| {answered} }}",
            ty_text = slot.spelled(),
            whole = self.operand_borrow_expr(whole)?.tight(),
            params = PARAMS.join(", "),
        ))
    }

    /// The type a step of a call bound at run time answers: that of the
    /// function which makes the call, else nothing.
    pub(super) fn py_call_binding_answer(
        &self,
        step: &PyCallStep,
        args: &[Operand],
    ) -> Result<TypeId, EmitError> {
        let made = args.last().filter(|_| *step == PyCallStep::Held);
        match made
            .map(|otherwise| self.operand_ty(otherwise))
            .transpose()?
        {
            Some(ty) => match self.mir.types.get(ty) {
                Some(Type::Function(function)) => Ok(function.return_ty),
                _ => Err(EmitError::new(
                    "internal: a held call has no function to make it",
                )),
            },
            None => self.type_id(Type::UNDEFINED),
        }
    }
}
