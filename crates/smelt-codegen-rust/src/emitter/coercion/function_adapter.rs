//! A function wrapped to be called through another function type, and one
//! erased: the writer of [`super::adapter_plan`], and the erased forms.

use super::super::callback_handle::whole_callback;
use super::adapter_plan::{
    AdapterPlan, Answer, Argument, ArgumentSource, CallErrors, Held, Passing, Tie, Wanted, Wrapped,
};
use super::*;
use crate::emitter::absent_value::PRESENT_AFTER_NARROWING;
use crate::generic_bindings::{
    TypeParamBinding, collect_type_param_occurrences, substituted_type_id_interning,
};

/// The binding of an adapter that holds the function it calls.
const HELD_FUNCTION: &str = "_smelt_adapted_callback";
/// The binding of the function an adapter is tied to.
const TIED_FUNCTION: &str = "smelt_identity_source";

/// Where an adapter is written.
struct AdapterSite<'a> {
    /// The wrapped function.
    function: &'a RustExpr,
    /// Its type.
    source: TypeId,
    /// Its `length`.
    length: usize,
    /// What spells the types of the adapter's parameters.
    substitution: &'a TypeSubstitution<'a>,
    /// The scope the arguments and the result are converted in.
    scope: &'a RenderScope,
    /// The type of the adapter's result, where inference has nothing to find it by.
    result: Option<String>,
    /// The type of the adapter, where nothing around it says it.
    slot: Option<String>,
}

/// The adapter one argument asks for ([`FunctionEmitter::with_adapter`]).
pub(in crate::emitter) struct AskedAdapter<'a> {
    /// How it calls the function it wraps.
    pub(in crate::emitter) plan: &'a AdapterPlan,
    /// The function it wraps.
    wrapped: Wrapped<'a>,
    /// The type it has.
    pub(in crate::emitter) wanted: &'a Wanted<'a>,
    /// What spells the types of its parameters.
    pub(in crate::emitter) substitution: &'a TypeSubstitution<'a>,
    /// The text of the function it wraps.
    function: RustExpr,
}

/// The adapter's binding that keeps the list converted for parameter `index`.
fn view_name(index: usize) -> String {
    format!("smelt_kept_list{index}")
}

/// `adapter`, lent to a call when it is a stored one ([`FunctionEmitter::may_count`]).
fn lent_handle(adapter: RustExpr, is_stored: bool) -> RustExpr {
    if is_stored {
        RustExpr::loose(format!("&*({})", adapter.delimited()))
    } else {
        adapter
    }
}

impl FunctionEmitter<'_> {
    /// The function `value` of type `source`, a value inside another one, as one
    /// of the function type `target`.
    ///
    /// # Errors
    /// When an argument or the result cannot be written.
    pub(in crate::emitter) fn adapted_function(
        &self,
        value: &RustExpr,
        (source, target): (TypeId, TypeId),
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let (Some(Type::Function(from)), Some(Type::Function(to))) =
            (self.mir.types.get(source), self.mir.types.get(target))
        else {
            return Err(EmitError::new("internal: only a function is adapted"));
        };
        let wrapped = Wrapped {
            abi: from,
            params: &from.params,
            held: self.held(from, value.is_borrowed_callback()),
        };
        // An erased callable is not an `Rc` of a closure: it has one in it. Two
        // are of one Rust type, whatever their function types say.
        if self.held(to, false) == Held::Erased {
            match wrapped.held {
                Held::Erased => return Ok(value.cloned_value()),
                Held::Shared => return self.erased_function(value, from),
                Held::Borrowed | Held::Written => {}
            }
        }
        let wanted = Wanted::stored(to);
        let plan = self.adapter_plan(wrapped, &wanted)?;
        let caller_scope = self.current_function_type_params();
        self.write_adapter(
            &plan,
            wrapped,
            &wanted,
            &AdapterSite {
                function: value,
                source,
                length: function_name::signature_length(from),
                substitution: &TypeSubstitution::lexical(&caller_scope),
                scope,
                result: None,
                slot: Some(self.rendered_type(target)?.into_string()),
            },
        )
    }

    /// The function `value` of type `from`, held in an `Rc`, as the erased
    /// callable that is the same JavaScript function.
    fn erased_function(
        &self,
        value: &RustExpr,
        from: &FunctionType,
    ) -> Result<RustExpr, EmitError> {
        let wrapped = Wrapped {
            abi: from,
            params: &from.params,
            held: Held::Shared,
        };
        let callee = RustExpr::path("smelt_callback");
        let answer = self.erased_callable_body(wrapped, &callee, false)?;
        let adapted = RustExpr::atom(self.carrier_format(
            self.carrier()?,
            format_args!(
                "{{ let smelt_callback = smelt_identity_source.clone(); ::std::rc::Rc::new(move |smelt_args: Vec<SmeltUnknown>| {}) }}",
                answer.delimited()
            ),
        ));
        let callback = if self.may_count_calls(from) {
            whole_callback(&adapted)
        } else {
            adapted
        };
        Ok(self.erased_from_identity_source(
            value,
            &callback,
            function_name::signature_length(from),
        ))
    }

    /// How a stored function of type `from` is called as one of type `to`.
    ///
    /// # Errors
    /// A type the program does not have.
    pub(in crate::emitter) fn plan_between(
        &self,
        from: &FunctionType,
        to: &FunctionType,
    ) -> Result<AdapterPlan, EmitError> {
        let wrapped = Wrapped {
            abi: from,
            params: &from.params,
            held: self.held(from, false),
        };
        self.adapter_plan(wrapped, &Wanted::stored(to))
    }

    /// The function `value` of type `ty`, lent to a parameter that borrows one.
    ///
    /// An `Rc` lends the `dyn Fn` in it. An erased callable has none of the
    /// parameter's type, so a closure that calls it is lent.
    ///
    /// # Errors
    /// When an argument or the result cannot be written.
    pub(in crate::emitter) fn lent_function(
        &self,
        value: &RustExpr,
        ty: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let Some(Type::Function(function)) = self.mir.types.get(ty) else {
            return Err(EmitError::new("internal: only a function is lent"));
        };
        let held = self.held(function, false);
        if held != Held::Erased {
            return Ok(RustExpr::loose(format!("&*({})", value.delimited())));
        }
        let wrapped = Wrapped {
            abi: function,
            params: &function.params,
            held,
        };
        let mut wanted = Wanted {
            abi: function,
            params: function.params.clone(),
            result: function.return_ty,
            answered_union: None,
            lasts_one_call: true,
            takes_vector: false,
        };
        wanted.lasts_one_call = !self.may_count(wrapped, &wanted);
        let is_stored = !wanted.lasts_one_call;
        let plan = self.adapter_plan(wrapped, &wanted)?;
        let caller_scope = self.current_function_type_params();
        self.write_adapter(
            &plan,
            wrapped,
            &wanted,
            &AdapterSite {
                function: value,
                source: ty,
                length: function_name::signature_length(function),
                substitution: &TypeSubstitution::lexical(&caller_scope),
                scope,
                result: None,
                slot: None,
            },
        )
        .map(|adapter| lent_handle(adapter, is_stored))
    }

    /// How a function of type `function` is held; `is_borrowed` when a
    /// parameter borrows it.
    fn held(&self, function: &FunctionType, is_borrowed: bool) -> Held {
        if is_borrowed {
            Held::Borrowed
        } else if self.is_erased_unknown_rest_function(function) && !function.may_throw {
            Held::Erased
        } else {
            Held::Shared
        }
    }

    /// The function `operand` as one of the function type `target`, whose type
    /// parameters `callee_bindings` fills where this call instantiates them;
    /// `None` when it is one already.
    ///
    /// The adapter is `lent` to one call, or else a value of its own.
    ///
    /// # Errors
    /// When an argument or the result cannot be written.
    pub(in crate::emitter) fn function_shape_adapter(
        &self,
        operand: &Operand,
        target: TypeId,
        lent: bool,
        callee_bindings: Option<&CalleeTypeParamBindings>,
    ) -> Result<Option<RustExpr>, EmitError> {
        let taken = self.as_taken(target, callee_bindings);
        if let Some(declared) = self.declared_item_value(operand, taken)? {
            return if lent {
                self.lent_function(&declared, taken, &self.render_scope())
                    .map(Some)
            } else {
                Ok(Some(declared))
            };
        }
        self.with_adapter(operand, target, lent, callee_bindings, |asked| {
            let site = AdapterSite {
                function: &asked.function,
                source: self.present_ty(operand)?,
                length: self.operand_function_length(operand)?,
                substitution: asked.substitution,
                scope: &self.render_scope(),
                result: self.callback_return_annotation(asked.wanted.abi, callee_bindings)?,
                slot: None,
            };
            let is_stored = lent && !asked.wanted.lasts_one_call;
            let adapter = self.write_adapter(asked.plan, asked.wrapped, asked.wanted, &site)?;
            Ok(lent_handle(adapter, is_stored))
        })
    }

    /// The type `target` of a parameter, or a part of it, as its function takes it: each
    /// type parameter at what `callee_bindings` fills it with, and untyped where
    /// they, or without them this body, declare none of that name. A parameter
    /// this body declares stays, as [`callee_substitution`] writes it.
    fn as_taken(
        &self,
        target: TypeId,
        callee_bindings: Option<&CalleeTypeParamBindings>,
    ) -> TypeId {
        let Some(erased) = self.mir.types.lookup(&Type::Unknown) else {
            return target;
        };
        let own = self.current_function_type_params();
        let mut named = HashSet::new();
        collect_type_param_occurrences(self.mir, target, &mut named);
        let filled = named.into_iter().filter_map(|name| {
            let bound = match callee_bindings {
                Some(bindings) => match bindings.get(name) {
                    Some(TypeParamBinding::Concrete(ty)) => ty,
                    _ => erased,
                },
                None if own.contains(&name) => return None,
                None => erased,
            };
            Some((name, bound))
        });
        substituted_type_id_interning(self.mir, target, &CalleeTypeParamBindings::stated(filled))
            .unwrap_or(target)
    }

    /// The declared value ([`crate::declared_values`]) of the generic function
    /// item `operand` holds at an instance, as a `target`; `None` for any other
    /// function, and for a target whose every parameter is typed.
    ///
    /// A target with an untyped parameter (`(value: any) => unknown`), or one with
    /// untyped values in it (`(into: any[]) => void`), is called with values no type
    /// was asked of. The instance would convert them to its own types, and what it
    /// puts in such a list as well; JavaScript hands them over as they are.
    pub(in crate::emitter) fn declared_item_value(
        &self,
        operand: &Operand,
        target: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let types = &self.mir.types;
        let (Some(Type::Function(wanted)), Some(Type::Function(held))) =
            (types.get(target), types.get(self.present_ty(operand)?))
        else {
            return Ok(None);
        };
        if self.held(held, false) == Held::Erased {
            return Ok(None);
        }
        let is_untyped = |ty: &TypeId| crate::generic_lifting::type_mentions_unknown(self.mir, *ty);
        if !wanted.params.iter().any(is_untyped)
            || crate::deep_equality::mentions_type_param(self.mir, target, 0)
        {
            return Ok(None);
        }
        let Some((_, value)) = self.declared_item(operand) else {
            return Ok(None);
        };
        // At its own type, whose parameters it takes as that type says, except
        // where that is an erased callable, which has an accessor of its own.
        let function = match self.function_item_typed_accessor(value.closure, value.ty)? {
            Some(accessor) => RustExpr::from(accessor),
            None => self.closure_expr_for_type(value.closure, value.ty)?,
        };
        let whole = if value.ty == target {
            function
        } else {
            self.adapted_function(&function, (value.ty, target), &self.render_scope())?
        };
        self.after_call(operand, whole).map(Some)
    }

    /// The type of what `operand` holds where it is not absent.
    pub(in crate::emitter) fn present_ty(&self, operand: &Operand) -> Result<TypeId, EmitError> {
        let ty = self.operand_ty(operand)?;
        Ok(smelt_hir::type_normalize::peel_optional(&self.mir.types, ty).0)
    }

    /// The value `held`, of type `ty`, as the function it is: an optional one
    /// reaches a function type only where the source tested or claimed it present.
    pub(in crate::emitter) fn present_function(&self, held: RustExpr, ty: TypeId) -> RustExpr {
        let mut present = held;
        let mut layer = self.mir.types.get(ty);
        while let Some(Type::Optional(inner, _)) = layer {
            layer = self.mir.types.get(*inner);
            present = present.postfix(match layer {
                Some(Type::Optional(..)) => ".flatten()",
                _ => PRESENT_AFTER_NARROWING,
            });
        }
        present
    }

    /// An optional `operand` converted to `target`, where the function it holds
    /// has a declared value there ([`Self::declared_item_value`],
    /// [`Self::function_item_erased_accessor`]). That stands for the present
    /// function alone: the absent value converts as any does. `None` for every
    /// other operand.
    pub(in crate::emitter) fn declared_present_value(
        &self,
        operand: &Operand,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<RustExpr>, EmitError> {
        let types = &self.mir.types;
        let Some(Type::Optional(_, absence)) = types.get(self.operand_ty(operand)?) else {
            return Ok(None);
        };
        let (slot, is_optional) = match types.get(target) {
            Some(Type::Optional(slot, kept)) if kept == absence => (*slot, true),
            _ => (target, false),
        };
        let declared = if types.get(slot) == Some(&Type::Unknown) {
            self.declared_item(operand)
                .is_some()
                .then(|| self.erase_function_operand(operand))
                .transpose()?
        } else {
            self.declared_item_value(operand, slot)?
        };
        let Some(present) = declared else {
            return Ok(None);
        };
        let held = self.operand_expr(operand)?;
        let mapped = present.delimited();
        let absent = if is_optional {
            None
        } else {
            self.held_absence(target, *absence, scope)?
        };
        Ok(Some(match absent {
            Some(value) => held.postfix(format!(
                ".as_ref().map_or({}, |_| {mapped})",
                value.delimited()
            )),
            None if is_optional => held.postfix(format!(".as_ref().map(|_| {mapped})")),
            None => held
                .postfix(format!(".as_ref().map(|_| {mapped})"))
                .postfix(PRESENT_AFTER_NARROWING),
        }))
    }

    /// What `then` answers about the adapter
    /// [`Self::function_shape_adapter`] writes; `None` where it writes none.
    ///
    /// # Errors
    /// When the function cannot be named, or `then` fails.
    pub(in crate::emitter) fn with_adapter<Answered>(
        &self,
        operand: &Operand,
        target: TypeId,
        lent: bool,
        callee_bindings: Option<&CalleeTypeParamBindings>,
        then: impl FnOnce(&AskedAdapter<'_>) -> Result<Answered, EmitError>,
    ) -> Result<Option<Answered>, EmitError> {
        let source = self.present_ty(operand)?;
        let (Some(Type::Function(at_site)), Some(Type::Function(to)), Some(place)) = (
            self.mir.types.get(source),
            self.mir.types.get(target),
            operand.place(),
        ) else {
            return Ok(None);
        };
        // A slot a nested base level stores holds its callable at that level's
        // DECLARED ABI (`record_slot_abi`), not at the substituted type MIR
        // hands this read.
        let declared = self.nested_slot_declaration(operand)?;
        let _declared_abi = self.enter_declared_slot_abi(declared.is_some());
        let from = declared.as_ref().unwrap_or(at_site);
        let place_text =
            self.present_function(self.operand_expr(operand)?, self.operand_ty(operand)?);
        let is_parameter = self.is_function_parameter_place(place)?;
        let wrapped = Wrapped {
            abi: from,
            params: &at_site.params,
            held: self.held(from, is_parameter || place_text.is_borrowed_callback()),
        };
        let answered_union =
            self.callback_union_bindings(from.return_ty, to.return_ty, callee_bindings);
        let mut wanted = Wanted {
            abi: to,
            params: to
                .params
                .iter()
                .map(|param| self.substituted_param_ty(*param, callee_bindings))
                .collect(),
            // The callee's enum is named by the union it declares.
            result: if answered_union.is_some() {
                to.return_ty
            } else {
                self.substituted_answer_ty(to.return_ty, callee_bindings)
            },
            answered_union,
            lasts_one_call: lent,
            takes_vector: false,
        };
        let is_stored = lent && self.may_count(wrapped, &wanted);
        wanted.lasts_one_call = lent && !is_stored;
        // The adapter's declarations spell the callee's types at what this call
        // fills them with, else at the caller's own parameters, which is how
        // the arguments beside it are converted.
        let caller_scope = self.current_function_type_params();
        let substitution = callee_substitution(&caller_scope, callee_bindings);
        // Asking writes nothing, so it erases nothing.
        let is_already_wanted = self
            .without_erasure_records(|| self.is_already_wanted(wrapped, &wanted, &substitution))?;
        if is_already_wanted {
            return Ok(None);
        }
        // Seams 1 and 1b (`emitter::seam_assertions`).
        #[cfg(debug_assertions)]
        {
            for (index, (param, filled)) in to.params.iter().zip(&wanted.params).enumerate() {
                self.debug_assert_adapter_param_agrees(index, *param, *filled, &substitution);
            }
            if wanted.answered_union.is_none() {
                self.debug_assert_adapter_return_agrees(to.return_ty, wanted.result, &substitution);
            }
        }
        let plan = self.adapter_plan(wrapped, &wanted)?;
        let function = if is_parameter {
            RustExpr::loose(format!("&*{}", place_text.tight()))
        } else {
            place_text
        };
        then(&AskedAdapter {
            plan: &plan,
            wrapped,
            wanted: &wanted,
            substitution: &substitution,
            function,
        })
        .map(Some)
    }

    /// The function type a nested base level declares for the slot `operand`
    /// reads ([`Self::nested_slot_level`]). Only a class field has one.
    pub(in crate::emitter) fn nested_slot_declaration(
        &self,
        operand: &Operand,
    ) -> Result<Option<FunctionType>, EmitError> {
        let Some(Place::Field { base, field }) = operand.place() else {
            return Ok(None);
        };
        let is_nested = matches!(
            self.mir.types.get(self.local_decl(*base)?.ty),
            Some(Type::Class { name, .. }) if self.nested_slot_level(*name, *field).is_some()
        );
        Ok(is_nested
            .then(|| self.class_field_declared_function_type(operand))
            .flatten())
    }

    /// Write the closure `plan` describes.
    fn write_adapter(
        &self,
        plan: &AdapterPlan,
        wrapped: Wrapped<'_>,
        wanted: &Wanted<'_>,
        site: &AdapterSite<'_>,
    ) -> Result<RustExpr, EmitError> {
        let held = RustExpr::path(HELD_FUNCTION);
        let callee = match wrapped.held {
            Held::Borrowed => site.function,
            Held::Shared | Held::Erased | Held::Written => &held,
        };
        let answer = self.adapter_body(plan, (wrapped.held, callee), wanted, site.scope)?;
        let parameters = self
            .callback_arg_decls(wanted.abi, site.substitution, MutablePrefix::Apply)?
            .join(", ");
        let closure = match &site.result {
            // Rust requires a block body once a closure annotates its result.
            Some(result) => format!(
                "move |{parameters}| -> {result} {{ {} }}",
                answer.delimited()
            ),
            None => format!("move |{parameters}| {}", answer.delimited()),
        };
        let mut before = String::new();
        if wrapped.held != Held::Borrowed {
            before.push_str(&format!(
                "let {HELD_FUNCTION} = {}; ",
                site.function.cloned_value().delimited()
            ));
        }
        for argument in &plan.arguments {
            if let ArgumentSource::Own {
                index,
                is_kept: true,
                ..
            } = argument.from
            {
                before.push_str(&format!(
                    "let {} = ::std::cell::Cell::new(None); ",
                    view_name(index)
                ));
            }
        }
        if wanted.lasts_one_call {
            return Ok(RustExpr::loose(if before.is_empty() {
                format!("&mut {closure}")
            } else {
                format!("&mut {{ {before}{closure} }}")
            }));
        }
        self.write_stored_adapter(plan.tie, &before, &closure, site)
    }

    /// The call of `callee`, held as it says, that `plan` describes, and what
    /// the adapter answers for it.
    fn adapter_body(
        &self,
        plan: &AdapterPlan,
        (held, callee): (Held, &RustExpr),
        wanted: &Wanted<'_>,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let arguments = plan
            .arguments
            .iter()
            .map(|argument| self.write_adapter_argument(argument, wanted, scope))
            .collect::<Result<Vec<_>, _>>()?
            .join(", ");
        let call = if held == Held::Erased {
            callee.postfix(format!(".call({arguments})"))
        } else {
            RustExpr::atom(format!("({})({arguments})", callee.delimited()))
        }
        .owned();
        self.write_adapter_answer(plan, &call, wanted.answered_union.as_ref(), scope)
    }

    /// The type of an erased callable, which answers a `Result` where it
    /// `may_fail`.
    fn erased_callable_type(&self, may_fail: bool) -> Result<FunctionType, EmitError> {
        let unknown = self.type_id(Type::Unknown)?;
        Ok(FunctionType {
            rest: Some(0),
            may_throw: may_fail,
            ..FunctionType::new(vec![self.type_id(Type::List(unknown))?], unknown)
        })
    }

    /// The body of the erased callable `|smelt_args: Vec<SmeltUnknown>| ..` that
    /// calls `callee`, the function `wrapped`: its answer erased, in a `Result`
    /// where it `may_fail`.
    ///
    /// # Errors
    /// When an argument or the answer cannot be written.
    pub(in crate::emitter) fn erased_callable_body(
        &self,
        wrapped: Wrapped<'_>,
        callee: &RustExpr,
        may_fail: bool,
    ) -> Result<RustExpr, EmitError> {
        let erased = self.erased_callable_type(may_fail)?;
        let wanted = Wanted::erased(&erased);
        let plan = self.adapter_plan(wrapped, &wanted)?;
        let body =
            self.adapter_body(&plan, (wrapped.held, callee), &wanted, &self.render_scope())?;
        Ok(taken_arguments::taking(plan.read_singly(), body))
    }

    /// The arguments an erased call of the method `wrapped` passes to it, each
    /// owned, and how many of them it reads singly ([`taken_arguments`]).
    ///
    /// # Errors
    /// When one cannot be written.
    pub(in crate::emitter) fn erased_call_arguments(
        &self,
        wrapped: Wrapped<'_>,
    ) -> Result<(usize, Vec<RustExpr>), EmitError> {
        let erased = self.erased_callable_type(true)?;
        let wanted = Wanted::erased(&erased);
        let plan = self.adapter_plan(wrapped, &wanted)?;
        let arguments = plan
            .arguments
            .iter()
            .map(|argument| self.write_adapter_argument(argument, &wanted, &self.render_scope()))
            .map(|written| written.map(RustExpr::atom))
            .collect::<Result<Vec<_>, _>>()?;
        Ok((plan.read_singly(), arguments))
    }

    /// A shared closure of the function type `target` that calls the method
    /// `written`; `call` writes that call from its arguments, each owned.
    ///
    /// # Errors
    /// When an argument or the answer cannot be written.
    pub(in crate::emitter) fn method_closure(
        &self,
        written: &FunctionType,
        target: TypeId,
        scope: &RenderScope,
        call: impl FnOnce(Vec<RustExpr>) -> Result<RustExpr, EmitError>,
    ) -> Result<RustExpr, EmitError> {
        let Some(Type::Function(to)) = self.mir.types.get(target) else {
            return Err(EmitError::new("internal: a method is a function"));
        };
        let wrapped = Wrapped {
            abi: written,
            params: &written.params,
            held: Held::Written,
        };
        let wanted = Wanted {
            abi: to,
            params: to.params.clone(),
            result: to.return_ty,
            answered_union: None,
            lasts_one_call: false,
            takes_vector: false,
        };
        let plan = self.adapter_plan(wrapped, &wanted)?;
        let arguments = plan
            .arguments
            .iter()
            .map(|argument| self.write_adapter_argument(argument, &wanted, scope))
            .map(|argument| argument.map(RustExpr::atom))
            .collect::<Result<Vec<_>, _>>()?;
        let answer = self.write_adapter_answer(&plan, &call(arguments)?, None, scope)?;
        let caller_scope = self.current_function_type_params();
        let parameters = self
            .callback_arg_decls(
                to,
                &TypeSubstitution::lexical(&caller_scope),
                MutablePrefix::Apply,
            )?
            .join(", ");
        Ok(RustExpr::loose(format!(
            "::std::rc::Rc::new(move |{parameters}| {}) as {}",
            answer.delimited(),
            self.rendered_type(target)?
        )))
    }

    /// The adapter `closure` as a value of its own, tied to the function it
    /// wraps, after the statements `before`.
    fn write_stored_adapter(
        &self,
        tie: Tie,
        before: &str,
        closure: &str,
        site: &AdapterSite<'_>,
    ) -> Result<RustExpr, EmitError> {
        let handle = format!("::std::rc::Rc::new({closure})");
        // The closure is of its own type until something asks for the slot's.
        let typed = match &site.slot {
            Some(slot) => format!("{handle} as {slot}"),
            None => handle,
        };
        let shared = format!("let {TIED_FUNCTION} = {HELD_FUNCTION}.clone(); ");
        let text = match tie {
            Tie::None if before.is_empty() => return Ok(RustExpr::loose(typed)),
            Tie::None => format!("{{ {before}{typed} }}"),
            Tie::SameFunction => {
                let link = self.same_function_link("smelt_adapted", TIED_FUNCTION, site.length);
                format!("{{ {before}{shared}let smelt_adapted = {typed};{link} smelt_adapted }}")
            }
            // A typed call passes what the slot's type has. The function is the
            // same one all the same, so an erased call of the adapter reaches
            // it with every argument (`smelt_register_narrowed_callable`).
            Tie::Narrowed => {
                let whole = self.erase_rendered(&RustExpr::path(TIED_FUNCTION), site.source)?;
                format!(
                    "{{ {before}{shared}let smelt_adapted = {typed}; smelt_register_narrowed_callable(&smelt_adapted, {}); smelt_adapted }}",
                    whole.delimited()
                )
            }
            // Dynamic boundary: the wrapped function is a `SmeltErasedFunction`,
            // whose parameters and result were erased before it reached this
            // slot, so the adapter's arguments and result are erased whatever
            // the slot's types are. `smelt-unknown-report` recognises the line
            // by `boundary::ERASED_CALLABLE_NARROWING`. Its length is a field
            // of the handle, which the adapter's own handle has not.
            Tie::Erased | Tie::Counting => format!(
                "{{ {before}{whole}let smelt_source_length = {HELD_FUNCTION}.length; let {TIED_FUNCTION} = {HELD_FUNCTION}{marker}{typed}; {narrowed}smelt_link_function_identity(&smelt_narrowed_callable, &{TIED_FUNCTION}); {register}(&smelt_narrowed_callable, smelt_source_length); smelt_narrowed_callable }}",
                whole = if tie == Tie::Counting {
                    format!(
                        "let smelt_whole = {}; ",
                        self.erase_rendered(
                            &RustExpr::path(HELD_FUNCTION).cloned_value(),
                            site.source
                        )?
                        .delimited()
                    )
                } else {
                    String::new()
                },
                narrowed = if tie == Tie::Counting {
                    "smelt_register_narrowed_callable(&smelt_narrowed_callable, smelt_whole); "
                } else {
                    ""
                },
                marker = smelt_stdlib::runtime_symbols::boundary::ERASED_CALLABLE_NARROWING,
                register = smelt_stdlib::runtime_symbols::function_length::REGISTER_ONCE,
            ),
        };
        Ok(RustExpr::atom(text))
    }

    /// What the adapter answers for `call`, the call of the wrapped function.
    fn write_adapter_answer(
        &self,
        plan: &AdapterPlan,
        call: &RustExpr,
        union: Option<&CalleeTypeParamBindings>,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let answered = match plan.errors {
            CallErrors::None => self.write_answer_value(plan.answer, call, union, scope)?,
            CallErrors::Propagated => self.write_answer_value(
                plan.answer,
                &RustExpr::atom(format!("{}?", call.tight())).owned(),
                union,
                scope,
            )?,
            CallErrors::Thrown => self.write_answer_value(
                plan.answer,
                &call
                    .postfix(".unwrap_or_else(|error| smelt_panic_throw(error))")
                    .owned(),
                union,
                scope,
            )?,
            CallErrors::Rejected => {
                let settled = self.write_answer_value(
                    plan.answer,
                    &RustExpr::bound("smelt_value"),
                    union,
                    scope,
                )?;
                RustExpr::atom(format!(
                    "match {} {{ Ok(smelt_value) => {}, Err(smelt_error) => SmeltFuture::rejected(smelt_error.as_ref()) }}",
                    call.delimited(),
                    settled.delimited()
                ))
            }
        };
        Ok(if plan.is_fallible {
            RustExpr::loose(format!("Ok::<_, {ERROR_BOX}>({})", answered.delimited()))
        } else {
            answered
        })
    }

    /// The value of the call `value` as `answer` says, in the callee's generic
    /// union at the bindings `union` where it answers one.
    fn write_answer_value(
        &self,
        answer: Answer,
        value: &RustExpr,
        union: Option<&CalleeTypeParamBindings>,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        if let (Answer::Value { from, wanted }, Some(bindings)) = (answer, union)
            && let Some(entered) =
                self.generic_union_argument_expr(value, from, wanted, bindings)?
        {
            return Ok(entered);
        }
        Ok(match answer {
            Answer::Nothing { wanted, is_promise } => {
                let nothing = self.default_value(wanted)?;
                // Calling the function starts it, here and now. A promise that
                // waits for its first reader to start (`fetch`) is started too.
                // Nothing reads it, so its rejection is one nobody handles.
                let called = if is_promise {
                    format!("{}.smelt_drive();", value.tight())
                } else {
                    format!("{};", value.delimited())
                };
                RustExpr::atom(format!("{{ {called} {} }}", nothing.delimited()))
            }
            // The converted value says nothing about the call, which happens.
            Answer::Absent { absence, wanted } => {
                let absent = self.type_id(Type::None(absence))?;
                let converted =
                    self.rendered_at_type(&self.default_value(absent)?, absent, wanted, scope)?;
                RustExpr::atom(format!(
                    "{{ {}; {} }}",
                    value.delimited(),
                    converted.delimited()
                ))
            }
            Answer::Value { from, wanted } => self.rendered_at_type(value, from, wanted, scope)?,
        })
    }

    /// The adapter's parameter `index` as an owned value, for its one use.
    fn received_argument(&self, wanted: &Wanted<'_>, index: usize) -> RustExpr {
        self.held_argument(wanted, index).given_up()
    }

    /// The adapter's parameter `index` as an owned value, which may be read again.
    fn held_argument(&self, wanted: &Wanted<'_>, index: usize) -> RustExpr {
        let name = format!("smelt_arg{index}");
        let declared = wanted.abi.params.get(index);
        match declared.map(|param| self.parameter_passed(wanted.abi, index, *param)) {
            Some(Passing::Shared) => RustExpr::reference(name).cloned_value(),
            Some(Passing::Mutable) => RustExpr::loose(format!("*{name}")).cloned_value(),
            Some(Passing::Value | Passing::Arguments) | None => RustExpr::path(name),
        }
    }

    /// The adapter's rest parameter `list` as a list, which it is given erased
    /// where it stands for a whole argument list of no known type.
    fn received_rest(
        &self,
        wanted: &Wanted<'_>,
        list: usize,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let is_erased = wanted
            .params
            .get(list)
            .is_some_and(|rest| self.is_erased_here(*rest));
        if !is_erased {
            return Ok(RustExpr::path(format!("smelt_arg{list}")));
        }
        let unknown = self.type_id(Type::Unknown)?;
        let items = self.mir.types.intern_late(Type::List(unknown));
        // Each parameter it stands for reads the list.
        self.rendered_at_type(&self.held_argument(wanted, list), unknown, items, scope)
    }

    /// The text of `argument`, as the wrapped function takes it.
    ///
    /// # Errors
    /// When its value cannot be written.
    pub(in crate::emitter) fn write_adapter_argument(
        &self,
        argument: &Argument,
        wanted: &Wanted<'_>,
        scope: &RenderScope,
    ) -> Result<String, EmitError> {
        let param = argument.param;
        let list_type = argument.passing.list_type();
        let value = match argument.from {
            ArgumentSource::Lent { index } => return Ok(format!("smelt_arg{index}")),
            ArgumentSource::Own {
                index,
                declared,
                is_kept,
            } => {
                let received = self.received_argument(wanted, index);
                let converted = self.argument_converted(argument, &received, declared, scope)?;
                if is_kept {
                    // Rust may learn the type only from the call, too late for
                    // a method of the value.
                    let copy = if argument.is_inferred {
                        "::std::clone::Clone::clone(&smelt_list)"
                    } else {
                        "smelt_list.clone()"
                    };
                    RustExpr::atom(format!(
                        "{{ let smelt_list = {}; {}.set(Some({copy})); smelt_list }}",
                        converted.delimited(),
                        view_name(index)
                    ))
                } else {
                    converted
                }
            }
            ArgumentSource::Element { list, offset, item } => {
                let read = if wanted.takes_vector {
                    taken_arguments::given(offset)
                } else {
                    self.received_rest(wanted, list, scope)?
                        .postfix(format!(".get_index({offset})"))
                };
                self.element_argument(argument, &read, item, scope)?
            }
            ArgumentSource::Tail {
                list,
                offset,
                item,
                wanted: element,
            } => {
                let taken = if wanted.takes_vector {
                    taken_arguments::REMAINING.to_owned()
                } else {
                    let rest = self.received_rest(wanted, list, scope)?;
                    format!("{}.to_vec().into_iter().skip({offset})", rest.tight())
                };
                let spread =
                    self.spread_at(&taken, (item, element), argument.is_inferred, scope)?;
                let tail = RustExpr::chain(format!("{spread}.collect::<{list_type}<_>>()"));
                self.list_at_param(argument, tail, element, scope)?
            }
            ArgumentSource::Collected {
                from,
                wanted: element,
            } => {
                let list = self.collected_arguments(argument, wanted, (from, element), scope)?;
                self.list_at_param(argument, list, element, scope)?
            }
            ArgumentSource::Missing => self.default_value(param)?,
        };
        // A borrowed temporary lives to the end of the call it is an argument of.
        Ok(match argument.passing {
            Passing::Value | Passing::Arguments => value.into_string(),
            Passing::Shared => value.lent().into_string(),
            Passing::Mutable => format!("&mut ({})", value.delimited()),
        })
    }

    /// `list`, of items of type `item`, as the parameter `argument` is for takes
    /// it: a type parameter that stands for the argument list is their tuple.
    fn list_at_param(
        &self,
        argument: &Argument,
        list: RustExpr,
        item: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        if !matches!(
            self.mir.types.get(argument.param),
            Some(Type::TypeParam { .. })
        ) {
            return Ok(list);
        }
        let erased = self.erase_rendered(&list, self.mir.types.intern_late(Type::List(item)))?;
        self.argument_converted(argument, &erased, self.type_id(Type::Unknown)?, scope)
    }

    /// `value`, of type `given`, at the parameter `argument` is for.
    fn argument_converted(
        &self,
        argument: &Argument,
        value: &RustExpr,
        given: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let at_param = (argument.param, argument.may_be_omitted);
        if let Some(defaulted) = self.zero_defaulted_argument(value, given, at_param, scope)? {
            return Ok(defaulted);
        }
        // Rust finds the type of a parameter that has no name here.
        if argument.is_inferred && self.is_erased_here(given) {
            return self.erased_argument_at_param_expr(value, argument.param);
        }
        self.rendered_at_type(value, given, argument.param, scope)
    }

    /// Whether a value of type `ty` is the erased one here: `unknown`, or a type
    /// parameter that has no name here.
    pub(super) fn is_erased_here(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::Unknown | Type::Never)) || self.is_unspelled(ty)
    }

    /// The argument that is an element of the arguments given, of type `item`,
    /// which `read` reads: past the end, what the parameter holds for an
    /// argument that was not given.
    fn element_argument(
        &self,
        argument: &Argument,
        read: &RustExpr,
        item: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let element = RustExpr::path("smelt_value").given_up();
        let held = self.held_absence(argument.param, smelt_hir::Absence::Undefined, scope)?;
        // The program is wrong about the arguments given: it reads what a list
        // reads past its end. And only Rust knows what a type parameter without
        // a name here is, so its absence is converted like any other value.
        let is_inferred = argument.is_inferred && self.is_erased_here(item);
        if is_inferred || held.is_none() && !argument.may_be_omitted {
            let missing = self.element_missing_value(item)?;
            let owned = read
                .postfix(if self.is_erased_here(item) {
                    format!(".unwrap_or({})", missing.delimited())
                } else {
                    format!(".unwrap_or_else(|| {})", missing.delimited())
                })
                .owned();
            return self.argument_converted(argument, &owned, item, scope);
        }
        let converted = self.argument_converted(argument, &element, item, scope)?;
        let is_same = converted == element;
        let present = converted.delimited();
        Ok(read.postfix(match held {
            Some(absent) if is_same => format!(".unwrap_or({})", absent.delimited()),
            Some(absent) => format!(".map_or({}, |smelt_value| {present})", absent.delimited()),
            None => {
                let default = self.element_missing_value(argument.param)?;
                if is_same {
                    format!(".unwrap_or_else(|| {})", default.delimited())
                } else {
                    format!(
                        ".map_or_else(|| {}, |smelt_value| {present})",
                        default.delimited()
                    )
                }
            }
        }))
    }

    /// The iterator `items`, of values of type `from`, as one of type `to`,
    /// which only Rust knows when `is_inferred`.
    fn spread_at(
        &self,
        items: &str,
        (from, to): (TypeId, TypeId),
        is_inferred: bool,
        scope: &RenderScope,
    ) -> Result<String, EmitError> {
        let item = RustExpr::bound("smelt_value");
        let converted = if is_inferred && self.is_erased_here(from) {
            self.erased_argument_at_param_expr(&item, to)?
        } else {
            self.rendered_at_type(&item, from, to, scope)?
        };
        Ok(if converted == item {
            items.to_owned()
        } else {
            format!("{items}.map(|smelt_value| {})", converted.delimited())
        })
    }

    /// The adapter's parameters after `from`, each at the type `element`, its rest
    /// list spread, as the list that `argument` is.
    fn collected_arguments(
        &self,
        argument: &Argument,
        wanted: &Wanted<'_>,
        (from, element): (usize, TypeId),
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let list_type = argument.passing.list_type();
        let mut single = Vec::new();
        let mut spread = None;
        for (index, declared) in wanted.params.iter().enumerate().skip(from) {
            match self.mir.types.get(*declared) {
                Some(Type::List(item)) if wanted.abi.rest == Some(index) => {
                    let items = format!("smelt_arg{index}.to_vec().into_iter()");
                    let pair = (*item, element);
                    spread = Some(self.spread_at(&items, pair, argument.is_inferred, scope)?);
                }
                _ => {
                    let received = self.received_argument(wanted, index);
                    single.push(
                        self.rendered_at_type(&received, *declared, element, scope)?
                            .into_string(),
                    );
                }
            }
        }
        let single_items = single.join(", ");
        let vector = match spread {
            Some(items) if single.is_empty() => {
                return Ok(RustExpr::chain(format!(
                    "{items}.collect::<{list_type}<_>>()"
                )));
            }
            Some(items) => format!(
                "{{ let mut smelt_rest_items = vec![{single_items}]; smelt_rest_items.extend({items}); smelt_rest_items }}"
            ),
            // The element type of an empty one has nothing to be found by.
            None if single.is_empty() => "Vec::new()".to_owned(),
            None => format!("vec![{single_items}]"),
        };
        Ok(RustExpr::atom(match (list_type, single.is_empty()) {
            ("Vec", true) => "Vec::<SmeltUnknown>::new()".to_owned(),
            ("Vec", false) => vector,
            _ => format!("{list_type}::new({vector})"),
        }))
    }

    /// The statements that make the callable `adapted` the JavaScript function
    /// `source` that it wraps, for a program that has [`Need::FunctionIdentity`].
    ///
    /// The two share one identity, so also `===`, own properties and the length
    /// recorded when the function was created (ECMA-262 fixes it then). A
    /// function records nothing when its type says its length, and that type is
    /// lost behind the adapter, so `length`, the one it implies, is recorded
    /// here unless there is one already.
    pub(in crate::emitter) fn same_function_link(
        &self,
        adapted: &str,
        source: &str,
        length: usize,
    ) -> String {
        let link = format!(" smelt_link_function_identity(&{adapted}, &{source});");
        if !self.context.demand().has(Need::FunctionLengths) {
            return link;
        }
        format!(
            "{link} {register}(&{adapted}, {length}.0);",
            register = smelt_stdlib::runtime_symbols::function_length::REGISTER_ONCE
        )
    }

    /// Render one erased argument at a callee parameter's declared type.
    ///
    /// The ordinary answer is [`Self::extract_rendered`] at the ambient render
    /// scope. The exception is a parameter whose declared type is a
    /// `Type::TypeParam` this position CANNOT spell: the erasure arm there
    /// answers `SmeltUnknown`, which is a claim about the callee's Rust
    /// signature that this position is in no state to make. The callee is
    /// reached through a value whose type arguments were fixed somewhere else --
    /// a method of `Router<[unknown, RouterRoute]>` erased into a callable,
    /// whose `add(.., handler: T)` really takes `&(SmeltUnknown, RouterRoute)` --
    /// so asserting `SmeltUnknown` is wrong wherever the instantiation was not
    /// itself erased (E0308, 8 of them in Hono's router).
    ///
    /// An ARGUMENT position is exactly where the right answer needs no scope:
    /// the callee's signature IS the expected type, so
    /// `SmeltFromUnknown::smelt_from_unknown(..)` with an INFERRED target lets
    /// rustc solve it from the position, and the identity impl on `SmeltUnknown`
    /// makes a genuinely erased parameter render the value unchanged. This is
    /// the H42 rule -- the render position decides what a type parameter means --
    /// at the one position whose decision is not the emitter's to make.
    ///
    /// This is NOT a general licence for inference: it applies only where the
    /// declared type is a bare type parameter with no Rust name in scope. Every
    /// other shape keeps its checked extraction.
    ///
    /// The `.into_smelt_unknown()` on the source mirrors the SPELLED-target arm
    /// of `extract_rendered` character for character
    /// (`<T as SmeltFromUnknown>::smelt_from_unknown((..).into_smelt_unknown())`).
    /// It is identity on a value that is already erased, and keeping the two
    /// spellings identical is deliberate: they are the same boundary crossing
    /// with and without a name for the target, so `unknown_report`'s
    /// `into_smelt_unknown` boundary marker classifies them the same way and a
    /// baseline diff stays comparable across the change.
    fn erased_argument_at_param_expr(
        &self,
        item: &RustExpr,
        param_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let scope = self.render_scope();
        if self.is_unspelled(param_ty) {
            return Ok(RustExpr::atom(self.carrier_format(
                self.carrier()?,
                format_args!(
                    "SmeltFromUnknown::smelt_from_unknown(({item}).into_smelt_unknown())",
                    item = item.delimited()
                ),
            )));
        }
        self.extract_rendered(item, param_ty, &scope)
    }

    /// Whether `ty` is a type parameter with no Rust name here, or an optional
    /// or a list of one.
    pub(super) fn is_unspelled(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::TypeParam { name }) => !self.render_scope().spells(*name),
            Some(Type::Optional(inner, _) | Type::List(inner)) => self.is_unspelled(*inner),
            _ => false,
        }
    }

    /// Resolve a callee parameter type through this call site's bindings.
    ///
    /// The adapter renders each parameter twice: once as a declaration
    /// (`arg0: f64`, via `callback_arg_decls` under a substitution carrying
    /// these bindings) and once as the source of the conversion into the wrapped
    /// callback's own parameter type. Both must start from the SAME type. The
    /// declaration side goes through `TypeSubstitution`, which resolves a bound
    /// name to its concrete type; this is the MIR-level equivalent for the body
    /// side, so the two cannot disagree.
    ///
    /// Falls back to the declared type when there are no bindings (this site
    /// did not monomorphize, and the declaration falls back the same way) or
    /// when the bindings leave a parameter unrendered. A substituted type no
    /// earlier phase interned is interned here: `() => Iterator<T>` at `T =
    /// f64`, fed a `Generator<number>` callback (`callback_matches_where_bound`),
    /// names `SmeltGenerator<f64, (), ()>` in the declaration, and the
    /// conversion must target the same type, not the erased `T`.
    pub(in crate::emitter) fn substituted_param_ty(
        &self,
        declared: TypeId,
        callee_bindings: Option<&CalleeTypeParamBindings>,
    ) -> TypeId {
        callee_bindings
            .and_then(|bindings| {
                crate::generic_bindings::substituted_type_id(self.mir, declared, bindings).or_else(
                    || {
                        crate::generic_bindings::substituted_type_id_interning(
                            self.mir, declared, bindings,
                        )
                    },
                )
            })
            .unwrap_or(declared)
    }

    /// [`Self::substituted_param_ty`] for what a callback answers. A type parameter
    /// this call fills with nothing and that has no name here is erased in the slot
    /// the answer goes to: no answer binds it.
    pub(in crate::emitter) fn substituted_answer_ty(
        &self,
        declared: TypeId,
        callee_bindings: Option<&CalleeTypeParamBindings>,
    ) -> TypeId {
        if callee_bindings.is_some() {
            self.substituted_param_ty(declared, callee_bindings)
        } else {
            self.as_taken(declared, None)
        }
    }

    /// The explicit `-> R` return annotation a call-site adapter closure needs,
    /// or `None` when its return type is already determined.
    ///
    /// Callback PARAMETER positions are annotated by `callback_arg_decls`, but a
    /// closure's RETURN type is inferred from its body, and at a callee that infers
    /// a type parameter ONLY through this callback there is nothing else to solve
    /// it from (`E0282`/`E0283`).
    ///
    /// An inference variable exists only where the call site MONOMORPHIZED the
    /// callee, so `callee_bindings` is the whole precondition: `Some` means the
    /// callee is generic and this site pinned its type parameters, which is the
    /// only situation in which the closure's return is genuinely unsolved. When
    /// it is `None` the callee's signature carries no free variable at all — it
    /// either is not generic or was not instantiated here — and its declared
    /// callback return is a known expected type rustc coerces the closure to.
    ///
    /// That precondition also makes a whole class of miscompile structurally
    /// unreachable. `Symbol` is name-interned, so rendering a callee's declared
    /// type under the CALLER's lexical scope does not merely lose the binding,
    /// it silently captures the caller's unrelated `T` (see the
    /// `type_substitution` module docstring). Deriving the substitution here
    /// from the bindings alone — the `Some` arm of [`callee_substitution`]
    /// verbatim — means no caller scope can ever reach this rendering, so the
    /// annotation cannot spell a name that is not the callee's own.
    ///
    /// The remaining `substituted != erased` test is what keeps it from being
    /// churn: a binding that renders the same text the erasure would carries
    /// nothing, so nothing is emitted.
    ///
    /// Rendered by [`Self::function_value_return_type`], the same helper
    /// [`Self::callback_fn_trait_text`] uses to build the `F{n}: Fn(..) -> R`
    /// bound, so the annotation and the bound cannot drift; it also composes
    /// `may_throw` into `Result<T, Box<dyn Error>>` and a `Future` return into
    /// `SmeltFuture<T>`.
    pub(in crate::emitter) fn callback_return_annotation(
        &self,
        target_function: &FunctionType,
        callee_bindings: Option<&CalleeTypeParamBindings>,
    ) -> Result<Option<String>, EmitError> {
        let Some(bindings) = callee_bindings else {
            return Ok(None);
        };
        let substitution = TypeSubstitution::erased().with_bindings(bindings);
        let substituted = self.function_value_return_type(target_function, &substitution)?;
        let erased =
            self.function_value_return_type(target_function, &TypeSubstitution::erased())?;
        Ok((substituted != erased).then_some(substituted.into_string()))
    }

    /// If `operand` is a bare function-item-as-value wrapper, return its crate
    /// unique item cache key and the self-contained erased `SmeltUnknown::Function`
    /// accessor body for that item.
    ///
    /// The body forwards to the function item directly: the wrapper closure has
    /// no captures and references the free function by name, so the resulting
    /// expression captures no outer local and can be lifted verbatim into a
    /// module-level `__smelt_fn_value_<key>()` accessor that caches one shared
    /// erased value. Returns `None` for any operand that is not a bare function
    /// item value (e.g. user arrows), so those keep their fresh per-reference
    /// identity through the ordinary erase path.
    pub(in crate::emitter) fn function_item_erased_accessor(
        &self,
        operand: &Operand,
    ) -> Result<Option<(usize, String)>, EmitError> {
        // The one value of an item read at several instances is at none of
        // them: untyped code hands it anything.
        let (key, value, source_ty) = if let Some((key, declared)) = self.declared_item(operand) {
            (key, declared.closure, declared.ty)
        } else {
            let created = self.created_closure(operand);
            let Some((key, wrapper)) =
                created.and_then(|closure| Some((closure.function_item_key?, closure.id)))
            else {
                return Ok(None);
            };
            (key, wrapper, self.operand_ty(operand)?)
        };
        let Some(Type::Function(_)) = self.mir.types.get(source_ty) else {
            return Ok(None);
        };
        // Everything below is rendered into a MODULE-LEVEL accessor, so it is
        // rendered with no type parameters in scope: the enclosing function may
        // be generic, but `fn __smelt_fn_value_<key>()` is not, and spelling its
        // `T` there is `E0412`. A generic function item's erased value is its
        // `T = SmeltUnknown` instantiation, which is what the empty scope emits.
        let hoisted = HoistedModuleItemScope::enter(self);
        // Self-contained typed wrapper that forwards to the function item by name
        // (no captures, no local reference): `::std::rc::Rc::new(move |..| func1(..))`.
        let wrapper_text = self.closure_expr_for_type(value, source_ty)?;
        // Erased forwarding closure using `smelt_callback` as the bound source.
        let inner = self.erased_rest_forwarding_closure(source_ty)?;
        // Register the source arity on the cached callable: an `Rc<dyn Fn>` cannot
        // carry `Function.prototype.length`, and this accessor is the only place a
        // function *item*'s erased value is built.
        let body = self.carrier_format(self.carrier()?, format_args!(
            "SmeltUnknown::Function({{ let smelt_callback = {wrapper_text}; let smelt_erased_fn: ::std::rc::Rc<dyn Fn(Vec<SmeltUnknown>) -> Result<SmeltUnknown, {ERROR_BOX}>> = {inner}; {register}(&smelt_erased_fn, {length}.0); smelt_erased_fn }})",
            register = smelt_stdlib::runtime_symbols::function_length::REGISTER,
            length = self.operand_function_length(operand)?, wrapper_text = wrapper_text.delimited(), inner = inner.delimited(),
        ));
        drop(hoisted);
        Ok(Some((key, body)))
    }

    /// Route a typed function-item-as-value wrapper through a cached accessor.
    ///
    /// Returns `__smelt_fn_typed_<key>_<ordinal>()` for a closure that is a bare
    /// function item referenced as a value (`function_item_key`, no captures)
    /// at a `Type::Function` destination whose Rust spelling needs no type
    /// parameter, registering the accessor's wrapper body on first use. See
    /// [`super::EmitContext::function_item_typed_accessors`] for why: every
    /// reference must share one `Rc` so `===` answers as in JavaScript.
    ///
    /// Returns `None` — keep the inline fresh wrapper — for a user closure
    /// (each arrow expression IS a distinct function), a non-function
    /// destination, or an erased-rest callable (it has its own per-item
    /// accessor). A callable type that mentions a type parameter in scope has
    /// no one value: [`Self::function_item_generic_accessor`] keeps one for
    /// each type it stands for.
    pub(in crate::emitter) fn function_item_typed_accessor(
        &self,
        id: smelt_mir::ClosureId,
        dest_ty: TypeId,
    ) -> Result<Option<String>, EmitError> {
        let closure = self.mir_closure(id)?;
        let Some(key) = closure.function_item_key else {
            return Ok(None);
        };
        let Some(Type::Function(function)) = self.mir.types.get(dest_ty) else {
            return Ok(None);
        };
        // An erased-rest callable renders as `SmeltErasedFunction`, whose
        // per-item `__smelt_fn_erased_<key>()` accessor (`closure_expr_for_type`)
        // already gives every reference one shared identity.
        if !closure.captures.is_empty() || self.is_erased_unknown_rest_function(function) {
            return Ok(None);
        }
        let scoped_text = self.rendered_type(dest_ty)?;
        let hoisted = HoistedModuleItemScope::enter(self);
        let module_text = self.rendered_type(dest_ty)?;
        if module_text != scoped_text {
            drop(hoisted);
            return self.function_item_generic_accessor(key, id, dest_ty, &scoped_text);
        }
        let wrapper = self.closure_expr_for_type(id, dest_ty)?;
        drop(hoisted);
        let mut accessors = self
            .context
            .minted
            .function_item_typed_accessors
            .borrow_mut();
        let next_ordinal = accessors
            .keys()
            .filter(|(existing, _)| *existing == key)
            .count();
        let (ordinal, _) = accessors
            .entry((key, module_text.into_string()))
            .or_insert_with(|| (next_ordinal, wrapper.into_string()));
        Ok(Some(format!("__smelt_fn_typed_{key}_{ordinal}()")))
    }

    /// The value of the function item `key`, wrapped by the closure `id`, at
    /// the type `dest_ty`, which names a type parameter in scope: the accessor
    /// is handed how to make it, since only this place can spell the type.
    fn function_item_generic_accessor(
        &self,
        key: usize,
        id: smelt_mir::ClosureId,
        dest_ty: TypeId,
        type_text: &crate::rust::RustType,
    ) -> Result<Option<String>, EmitError> {
        let wrapper = self.closure_expr_for_type(id, dest_ty)?;
        self.context
            .minted
            .function_item_generic_accessors
            .borrow_mut()
            .insert(key);
        Ok(Some(format!(
            "__smelt_fn_at_{key}(|| -> {type_text} {{ {wrapper} }})",
            wrapper = wrapper.delimited(),
        )))
    }

    /// The erased callable that calls the function `smelt_callback`, of type
    /// `source_ty`: it names nothing else, so it also stands in a module-level
    /// accessor.
    fn erased_rest_forwarding_closure(&self, source_ty: TypeId) -> Result<RustExpr, EmitError> {
        let Some(Type::Function(source)) = self.mir.types.get(source_ty) else {
            return Err(EmitError::new("only a function is erased to a callable"));
        };
        self.erased_callable(
            source,
            self.held(source, false),
            &RustExpr::path("smelt_callback"),
        )
    }

    /// The function `callee`, of type `source`, as an erased callable that may
    /// fail.
    fn erased_callable(
        &self,
        source: &FunctionType,
        held: Held,
        callee: &RustExpr,
    ) -> Result<RustExpr, EmitError> {
        let wrapped = Wrapped {
            abi: source,
            params: &source.params,
            held,
        };
        let body = self.erased_callable_body(wrapped, callee, true)?;
        Ok(RustExpr::loose(self.carrier_format(
            self.carrier()?,
            format_args!(
                "::std::rc::Rc::new(move |smelt_args: Vec<SmeltUnknown>| {})",
                body.delimited()
            ),
        )))
    }

    /// Registration text linking an erased callable to the class it constructs.
    ///
    /// Erasing `class X extends Host {}` to a callable value drops the one thing
    /// `instanceof` needs: which class the callable constructs. The instances
    /// record their own class (`__smelt_class`), so the callable records the
    /// tags of the classes whose instances belong to it — the class itself plus every
    /// subclass declared in this crate, resolved here where the hierarchy is
    /// known rather than by a runtime class-graph walk.
    ///
    /// Empty text unless the callable returns a class AND this crate has host
    /// override slots, since the registry only exists (and is only consulted)
    /// there: a crate that never reassigns a host global emits byte-identical
    /// output.
    fn constructed_class_registration_expr(&self, return_ty: TypeId) -> RustExpr {
        let Some(Type::Class { name, .. }) = self.mir.types.get(return_ty) else {
            return RustExpr::opaque("");
        };
        if crate::stdlib::host_override_slot_names(self.mir).is_empty() {
            return RustExpr::opaque("");
        }
        let tag = |class| crate::class_identity::identity_literal(self.mir, class);
        let mut classes = vec![tag(*name)];
        for class in &self.mir.classes {
            if class.name != *name && self.class_extends_or_equals(class.name, *name) {
                classes.push(tag(class.name));
            }
        }
        RustExpr::loose(format!(
            "smelt_register_function_classes(&smelt_erased_fn, &[{}]); ",
            classes.join(", ")
        ))
    }

    /// Adapts a concrete callback to the erased JavaScript callback surface.
    pub(super) fn rest_vector_unknown_adapter(
        &self,
        operand: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        let source_ty = self.operand_ty(operand)?;
        let Some(Type::Function(source)) = self.mir.types.get(source_ty) else {
            return Ok(None);
        };
        let function_text = self.callable_at_substituted_abi(operand)?;
        let needs_owned_callback = matches!(
            operand,
            Operand::Copy(place) | Operand::Move(place) if !self.is_function_parameter_place(place)?
        );
        if needs_owned_callback {
            // Bind the callback as `smelt_callback` and reuse the shared erased
            // forwarding closure builder. The bound name and call shapes match
            // the original owned-callback code, so the emitted text is identical.
            let inner = self.erased_rest_forwarding_closure(source_ty)?;
            return Ok(Some(RustExpr::atom(format!(
                // Bind the source ONCE, then record which callable the adapter
                // forwards to so JavaScript `===` can see through the wrapper
                // (`smelt_same_erased_function`). Two erasures of one closure
                // build two adapters; without this they compare unequal.
                // Register the source arity alongside the identity link: an
                // `Rc<dyn Fn>` cannot carry `Function.prototype.length`, so this is
                // the last point that knows both the arity and the allocation it
                // belongs to. es-toolkit `rest(func)` reads `func.length` off
                // exactly this adapter.
                // A callback built by an arity-NARROWING adapter
                // (`function_shape_adapter`) already recorded the
                // full-arity erased function it forwards to; that function, not
                // a fresh wrapper limited to the narrowed parameters, is the
                // value's erased form.
                "{{ let smelt_source_fn = {function_text}; let smelt_callback = smelt_source_fn.clone(); let smelt_erased_fn: ::std::rc::Rc<dyn Fn(Vec<SmeltUnknown>) -> Result<SmeltUnknown, Box<dyn std::error::Error>>> = if let Some(SmeltUnknown::Function(smelt_narrowed_fn)) = smelt_lookup_callable_object(&smelt_source_fn) {{ smelt_narrowed_fn }} else {{ {inner} }}; smelt_link_function_identity(&smelt_erased_fn, &smelt_source_fn); {register}(&smelt_erased_fn, {length}.0); {class_registration}smelt_erased_fn }}",
                // A length recorded when the function was created is its
                // own; the one its type implies stands in for none.
                register = if self.context.demand().has(Need::FunctionLengths) {
                    smelt_stdlib::runtime_symbols::function_length::REGISTER_ONCE
                } else {
                    smelt_stdlib::runtime_symbols::function_length::REGISTER
                },
                length = self.operand_function_length(operand)?,
                class_registration = self
                    .constructed_class_registration_expr(source.return_ty)
                    .delimited(),
                function_text = function_text.cloned_value().delimited(),
                inner = inner.delimited(),
            ))));
        }
        self.erased_callable(source, Held::Borrowed, &function_text)
            .map(Some)
    }
}
