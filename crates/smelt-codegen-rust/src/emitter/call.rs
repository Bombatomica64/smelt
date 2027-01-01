//! Rendering a call: the callee shape decides the call form and its arguments.

use super::call_generics::CallMonomorphization;
use super::render_scope::UnionReturn;
use super::static_call_args::ArgumentLayout;
use super::*;
use crate::rust::RustExpr;
use smelt_hir::FunctionType;
use std::borrow::Cow;

/// A rendered call, and whether it propagates the callee's error.
///
/// `rendered_call` keeps the `?` apart from the call: a caller that cannot propagate
/// (a body with no error channel, a `try` block with a catch arm) handles the
/// `Result` itself.
#[derive(Clone, Debug)]
pub(super) struct RenderedCall {
    /// The call expression, without any `?`.
    call: RustExpr,
    /// Whether the call yields a `Result` this body propagates with `?`.
    propagates: bool,
    /// Whether the call text suspends (holds an `.await`): a `try` must then
    /// match on its `Result` in place instead of running it in a
    /// `catch_unwind` closure, which cannot await.
    suspends: bool,
    /// See [`Self::runs_in_place`].
    in_place: bool,
}

impl From<RustExpr> for RenderedCall {
    /// A call that yields its value directly.
    fn from(call: RustExpr) -> Self {
        Self::plain(call)
    }
}

impl RenderedCall {
    /// A call that yields its value directly.
    pub(super) fn plain(call: impl Into<RustExpr>) -> Self {
        Self {
            call: call.into(),
            propagates: false,
            suspends: false,
            in_place: false,
        }
    }

    /// A call that yields a `Result` whose error propagates.
    pub(super) fn propagating(call: impl Into<RustExpr>) -> Self {
        Self {
            call: call.into(),
            propagates: true,
            suspends: false,
            in_place: false,
        }
    }

    /// A `Result`-valued call that cannot panic, so it runs in place where a
    /// `try` surrounds it: its `Result` is its only failure channel.
    pub(super) fn propagating_in_place(call: impl Into<RustExpr>) -> Self {
        Self {
            in_place: true,
            ..Self::propagating(call)
        }
    }

    /// `call`, propagating exactly when the callee can throw.
    pub(super) fn propagating_if(call: impl Into<RustExpr>, propagates: bool) -> Self {
        Self {
            call: call.into(),
            propagates,
            suspends: false,
            in_place: false,
        }
    }

    /// The call as an expression of its value.
    pub(super) fn into_expression(self) -> RustExpr {
        if self.propagates {
            RustExpr::atom(format!("{}?", self.call.tight()))
        } else {
            self.call
        }
    }

    /// A `Result`-valued call whose text suspends (see [`Self::suspends`]).
    pub(super) fn propagating_suspending(call: impl Into<RustExpr>) -> Self {
        Self {
            call: call.into(),
            propagates: true,
            suspends: true,
            in_place: true,
        }
    }

    /// Whether the call text holds an `.await`, so it cannot run in a closure.
    pub(super) const fn suspends(&self) -> bool {
        self.suspends
    }

    /// Whether the call's `Result` is its only failure channel, so nothing
    /// needs to catch a panic around it.
    pub(super) const fn runs_in_place(&self) -> bool {
        self.in_place
    }

    /// Whether the call propagates the callee's error.
    pub(super) const fn propagates(&self) -> bool {
        self.propagates
    }

    /// The call expression, without any `?`.
    pub(super) fn into_call(self) -> RustExpr {
        self.call
    }

    /// This call with its text rewritten by `rewrite`, keeping whether it
    /// propagates (the text is a `Result` exactly when it does).
    pub(super) fn map_call(self, rewrite: impl FnOnce(&RustExpr) -> String) -> Self {
        Self {
            call: RustExpr::chain(rewrite(&self.call)),
            propagates: self.propagates,
            suspends: self.suspends,
            in_place: self.in_place,
        }
    }
}

impl From<String> for RenderedCall {
    fn from(call: String) -> Self {
        Self::plain(call)
    }
}

impl FunctionEmitter<'_> {
    /// Converts a function call to its Rust text representation.
    pub(super) fn rendered_call(
        &self,
        callee: &Callee,
        args: &[Operand],
        dest_ty: Option<TypeId>,
    ) -> Result<RenderedCall, EmitError> {
        match callee {
            Callee::Builtin(BuiltinFn::ConsoleLog {
                stderr,
                args: ConsoleArgs::Format,
                ..
            }) => self.console_format_call(*stderr, args),
            Callee::Builtin(BuiltinFn::ConsoleLog {
                stderr,
                args: ConsoleArgs::Spread,
                ..
            }) => self.console_spread_call(*stderr, args),
            Callee::Builtin(BuiltinFn::ConsoleLog { absent, stderr, .. }) => {
                self.console_log_call(*absent, *stderr, args)
            }
            Callee::Builtin(BuiltinFn::ErasedListWriteBack) => {
                let [receiver, list] = args else {
                    return Err(EmitError::new(
                        "an erased list writeback takes the receiver and the list",
                    ));
                };
                let erased_list = self.erase(list)?;
                Ok(RustExpr::atom(format!(
                    "{{ smelt_erased_list_write_back(&{}, {}); }}",
                    self.operand_expr(receiver)?.tight(),
                    erased_list.delimited()
                ))
                .into())
            }
            Callee::Builtin(BuiltinFn::AddPrototypeMember) => {
                let [
                    Operand::Const(Constant::String(host)),
                    Operand::Const(Constant::String(member)),
                    value,
                    Operand::Const(Constant::Bool(listed)),
                ] = args
                else {
                    return Err(EmitError::new(
                        "a prototype member takes both names, the member and whether it is listed",
                    ));
                };
                let erased = self.erase(value)?;
                Ok(RustExpr::atom(format!(
                    "smelt_add_prototype_member({host:?}, {member:?}, {}, {listed})",
                    erased.delimited()
                ))
                .into())
            }
            Callee::Builtin(BuiltinFn::RemovePrototypeMember) => {
                let [
                    Operand::Const(Constant::String(host)),
                    Operand::Const(Constant::String(member)),
                ] = args
                else {
                    return Err(EmitError::new("a prototype member goes by both names"));
                };
                Ok(RustExpr::atom(format!(
                    "smelt_remove_prototype_member({host:?}, {member:?})"
                ))
                .into())
            }
            Callee::Builtin(BuiltinFn::ListedPrototypeMembers) => {
                let [keys, object] = args else {
                    return Err(EmitError::new(
                        "the listed prototype members take the keys and the object",
                    ));
                };
                let hosts = if let Operand::Const(Constant::String(host)) = object {
                    format!("smelt_prototype_chain(Some({host:?}))")
                } else {
                    format!(
                        "smelt_prototype_chain(smelt_prototype_host({}).as_deref())",
                        self.erase(object)?.looked_at().delimited()
                    )
                };
                let key = match self.mir.types.get(self.operand_ty(keys)?) {
                    Some(Type::List(key)) if self.renders_erased(*key)? => "SmeltUnknown",
                    _ => "JsString",
                };
                Ok(RustExpr::atom(format!(
                    "smelt_listed_prototype_members::<{key}, _, _>({}, &{hosts})",
                    self.operand_expr(keys)?.delimited()
                ))
                .into())
            }
            Callee::Builtin(BuiltinFn::PanicThrow) => {
                let [
                    Operand::Const(Constant::String(class)),
                    Operand::Const(Constant::String(message)),
                ] = args
                else {
                    return Err(EmitError::new(
                        "a panic throw takes the class and the message as string constants",
                    ));
                };
                // The record `new <class>(message)` builds, so a `catch` sees
                // its class and message as for a source-level throw.
                Ok(RustExpr::atom(format!(
                    "{{ smelt_throw_builtin_error({class:?}, {message:?}.to_owned()); }}"
                ))
                .into())
            }
            Callee::Builtin(BuiltinFn::ConsoleWrite | BuiltinFn::ConsoleErrorWrite) => {
                // The text a Python decorator printed when it ran, so the
                // optional arm is unreachable from here.
                let (format_spec, value) = args
                    .first()
                    .map(|argument| self.console_arg(argument, AbsentSpelling::Undefined))
                    .transpose()?
                    .unwrap_or_else(|| ("{}", "\"\"".to_owned()));
                let writer = if matches!(callee, Callee::Builtin(BuiltinFn::ConsoleWrite)) {
                    "smelt_print"
                } else {
                    "smelt_print_error"
                };
                Ok(RustExpr::atom(format!(
                    "{{ {writer}(format_args!(\"{format_spec}\", {value})); }}"
                ))
                .into())
            }
            Callee::Op(op, Some(ty)) => match self.bound_attempt_of(op)? {
                Some((call, _)) => Ok(call),
                None => Ok(self.rvalue_expr_for_dest(op, *ty)?.into()),
            },
            Callee::Op(op, None) => Ok(self.fallible_op_call(op, dest_ty)?.text),
            Callee::BaseInit(func) => self.base_initializer_call(*func, args),
            Callee::Static(..) => match self.static_call_of(callee, args, dest_ty)? {
                Some(call) => self.static_call(call),
                None => Err(EmitError::new("a static call names its function")),
            },
            Callee::Indirect(indirect_callee) => self.indirect_call(indirect_callee, args),
        }
    }

    /// Render arguments for a call into an erased `SmeltErasedFunction`, erasing
    /// each to `SmeltUnknown` and packing them into the `vec![..]` the runtime
    /// `.call(..)` method consumes.
    pub(super) fn erased_call_args_expr(&self, args: &[Operand]) -> Result<RustExpr, EmitError> {
        let unknown_ty = self.type_id(Type::Unknown)?;
        let rendered = args
            .iter()
            .map(|arg| self.value_at_type(arg, unknown_ty))
            .collect::<Result<Vec<_>, _>>()?
            .join(", ");
        Ok(RustExpr::atom(format!("vec![{rendered}]")))
    }

    /// Renders arguments for a first-class function call using the callee's
    /// parameter types, including mutable callback arguments.
    ///
    /// A source call may supply fewer arguments than the callee's function type
    /// declares whenever the trailing parameters are optional or defaulted
    /// (`const f = (name?: string) => ..` invoked as `f()`). JavaScript fills the
    /// gap with `undefined`, but the Rust value the callee lowered to is a
    /// `dyn Fn(..)` of fixed arity, so every declared parameter must receive an
    /// expression or rustc reports E0057 ("this function takes N arguments but M
    /// arguments were supplied"). Missing trailing parameters are therefore
    /// padded with their parameter type's default value — the same rule the
    /// static-call argument ladder already applies to direct calls of a known
    /// function, applied here to the value-callable form so both call shapes
    /// agree on arity.
    pub(super) fn indirect_call_args_expr(
        &self,
        function: &FunctionType,
        args: &[Operand],
    ) -> Result<RustExpr, EmitError> {
        self.indirect_call_args_text_with_abi(function, args, None, None)
            .map(RustExpr::from)
    }

    /// `indirect_call_args_expr`, with the DECLARED parameter types that decide
    /// the callee's ABI supplied separately from the substituted ones.
    ///
    /// The two differ exactly where a generic declaration has been instantiated.
    /// A callable slot declared `(value: T) => ..` is emitted as
    /// `Rc<dyn Fn(&T) -> ..>`, because `param_type_is_by_shared_reference`
    /// answers TRUE for a bare type parameter — the ABI has to be the callee's,
    /// and the callee's own declaration is the only place that knows it. Rust
    /// then instantiates that slot at `Fn(&f64)` for a `Chain<number>`, while
    /// MIR hands this call site the SUBSTITUTED parameter type `f64`, which the
    /// same predicate answers FALSE for. The argument was packed by value
    /// against a slot spelled `&`, which is E0308 and is the
    /// `&(SmeltUnknown, RouterRoute)` family in `hono-round30-types.md` (in git history).
    ///
    /// So the ABI is asked of `abi_params` — the declaration's parameter list —
    /// while the VALUE is still rendered at the substituted type, which is what
    /// it has to be coerced to. Substituting a type parameter at a call site
    /// must not change how the callee is called.
    /// `slot_callee` is the callee when it is a record slot, so a callable
    /// argument whose nested ABI the declaration fixes is bridged to it
    /// (`slot_argument_at_declared_abi`).
    pub(super) fn indirect_call_args_text_with_abi(
        &self,
        function: &FunctionType,
        args: &[Operand],
        abi_params: Option<&[TypeId]>,
        slot_callee: Option<&Operand>,
    ) -> Result<String, EmitError> {
        let abi_param = |index: usize, substituted: TypeId| {
            abi_params
                .and_then(|params| params.get(index).copied())
                .unwrap_or(substituted)
        };
        let packs_from = match slot_callee {
            Some(callee) => self.slot_packs_arguments_from(callee)?,
            None => None,
        };
        // An argument inside a packed list is an element of a tuple.
        let is_packed = |index: usize| packs_from.is_some_and(|from| index >= from);
        let mut rendered_args = args
            .iter()
            .enumerate()
            .map(|(index, arg)| {
                let written = function
                    .params
                    .get(index)
                    .copied()
                    .ok_or_else(|| EmitError::new("indirect call has too many arguments"))?;
                let target_ty = self.erased_instance(self.operand_ty(arg)?, written)?;
                let zero_defaulted = self.zero_defaulted_operand(
                    arg,
                    (target_ty, function.may_omit(index)),
                    &self.render_scope(),
                )?;
                if self.param_passed_by_mut_ref(function, index) {
                    match zero_defaulted {
                        Some(value) => Ok(RustExpr::loose(format!("&mut ({})", value.delimited()))),
                        None => self
                            .container_handle_argument(args, index, target_ty, None)?
                            .map_or_else(
                                || self.mutable_reference_argument_expr(arg, target_ty, None),
                                Ok,
                            ),
                    }
                } else if !is_packed(index)
                    && self.with_declared_slot_abi(
                        slot_callee.is_some_and(|callee| self.callee_is_nested_slot(callee)),
                        || {
                            self.callback_param_is_shared_reference(
                                function,
                                index,
                                abi_param(index, target_ty),
                            )
                        },
                    )
                {
                    // The parameter is `&T` (see `callback_param_is_shared_reference`).
                    match zero_defaulted {
                        Some(value) => Ok(value.lent()),
                        None => self.shared_reference_argument_expr(arg, target_ty),
                    }
                } else {
                    let value = match zero_defaulted {
                        Some(value) => value,
                        None => self.closure_value_argument_expr(arg, target_ty)?,
                    };
                    match slot_callee {
                        Some(callee) => {
                            self.slot_argument_at_declared_abi(callee, index, target_ty, value)
                        }
                        None => Ok(value),
                    }
                }
            })
            .collect::<Result<Vec<_>, _>>()?;
        for (index, target_ty) in function
            .params
            .iter()
            .copied()
            .enumerate()
            .skip(rendered_args.len())
        {
            // A by-reference (`mutable_params`) parameter lowers to `&mut T`,
            // which has no value-shaped default expression to pad with; such a
            // parameter is only reachable through an explicit argument, so stop
            // padding rather than inventing a temporary place for it.
            if self.param_passed_by_mut_ref(function, index) {
                break;
            }
            // A padded argument is a fresh temporary, so a by-shared-reference
            // parameter borrows it in place. The ABI question takes the
            // declaration's parameter here too, for the reason above.
            let padding = self.closure_value_padding_expr(target_ty)?;
            rendered_args.push(if is_packed(index) {
                padding
            } else {
                self.callback_call_arg_expr(function, index, abi_param(index, target_ty), &padding)
            });
        }
        let taken = match slot_callee {
            Some(callee) => self.arguments_as_slot_takes_them(callee, rendered_args)?,
            None => rendered_args,
        };
        Ok(taken.join(", "))
    }

    /// The call of `smelt_function`, the present value of an optional callee
    /// that cannot throw, and the type it answers.
    ///
    /// A function over an erased rest list (`(...args: any[]) => any`) is a
    /// `SmeltErasedFunction`, called through its `call` method and always
    /// answering the erased value, as [`Self::typed_closure_call_expr`] calls
    /// one that is not optional. Any other function is an `Rc<dyn Fn>`.
    pub(super) fn present_function_call(
        &self,
        function: &FunctionType,
        rendered_args: &RustExpr,
    ) -> Result<(RustExpr, TypeId), EmitError> {
        let args = rendered_args.delimited();
        if self.is_erased_unknown_rest_function(function) && !function.may_throw {
            return Ok((
                RustExpr::atom(format!("smelt_function.call({args})")),
                self.type_id(Type::Unknown)?,
            ));
        }
        Ok((
            RustExpr::atom(format!("(smelt_function)({args})")),
            function.return_ty,
        ))
    }

    /// `call`, a call of `smelt_function`, on the function that the optional
    /// `callee` (rendered as `callee_text`) holds, `None` when it holds none.
    /// `method` is `map`, or `and_then` for a call that answers an `Option`.
    ///
    /// A callee read through a shared cell is taken out first: the function may
    /// write the object it was read from.
    pub(super) fn present_callee_call_expr(
        &self,
        callee: &Operand,
        callee_text: &RustExpr,
        method: &str,
        call: &RustExpr,
    ) -> RustExpr {
        let run = call.delimited();
        if self.operand_reads_through_ref_cell(callee) {
            RustExpr::atom(format!(
                "{{ let smelt_callee = {callee}; smelt_callee.{method}(|smelt_function| {run}) }}",
                callee = callee_text.cloned_value().delimited()
            ))
        } else {
            callee_text
                .cloned_value()
                .postfix(format!(".{method}(|smelt_function| {run})"))
        }
    }

    /// Emits an optional first-class function call as an optional return value.
    pub(super) fn optional_indirect_call_expr_for_dest(
        &self,
        callee: &Operand,
        args: &[Operand],
        dest_ty: TypeId,
        unwrap_errors: bool,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(Type::Optional(inner_callee_ty, _)) = self.mir.types.get(self.operand_ty(callee)?)
        else {
            return Ok(None);
        };
        let Some(Type::Function(function)) = self.mir.types.get(*inner_callee_ty) else {
            return Ok(None);
        };
        let callee_text = self.callable_at_substituted_abi(callee)?;
        let rendered_args = self.indirect_call_args_expr(function, args)?;
        let (raw_call, answer_ty) = if self.function_value_call_is_fallible(function) {
            let raw_call = if unwrap_errors {
                RustExpr::atom(format!(
                    "(smelt_function)({rendered_args}).unwrap_or_else(|smelt_error| smelt_panic_throw(smelt_error))",
                    rendered_args = rendered_args.delimited()
                ))
            } else {
                RustExpr::loose(format!(
                    "(smelt_function)({rendered_args})?",
                    rendered_args = rendered_args.delimited()
                ))
            };
            (raw_call, function.return_ty)
        } else {
            self.present_function_call(function, &rendered_args)?
        };
        self.call_where_callable((callee, &callee_text), &raw_call, answer_ty, dest_ty)
            .map(Some)
    }

    /// Converts a call expression to Rust, coercing the result to `dest_ty`.
    pub(super) fn call_expr_for_dest(
        &self,
        callee: &Callee,
        args: &[Operand],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if let Callee::Indirect(indirect_callee) = callee
            && let Some(call_text) =
                self.optional_indirect_call_expr_for_dest(indirect_callee, args, dest_ty, false)?
        {
            return self.counted_call(indirect_callee, args, call_text, dest_ty);
        }
        if let Some(adapter) = self.static_call_mut_list_adapter(callee, args, dest_ty)? {
            return Ok(adapter);
        }
        // Seam 2 (`emitter::seam_assertions`): the argument half of this call
        // site is rendered inside `rendered_call` and the return half inside
        // `call_emitted_source_ty`, each recomputing the monomorphization
        // decision for itself. Sample it on both sides of the argument
        // rendering and compare.
        #[cfg(debug_assertions)]
        let monomorphization_before_arguments =
            self.sampled_call_monomorphization(callee, args, dest_ty);
        let mut call_text = self
            .rendered_call(callee, args, Some(dest_ty))?
            .into_expression();
        #[cfg(debug_assertions)]
        self.debug_assert_call_monomorphization_stable(
            &self.sampled_callee_name(callee),
            monomorphization_before_arguments.as_ref(),
            self.sampled_call_monomorphization(callee, args, dest_ty)
                .as_ref(),
        );
        call_text = self.wrap_native_async_call_expr(callee, call_text)?;
        let answer = self.call_result_at(&call_text, callee, args, dest_ty)?;
        self.counted_answer(callee, args, answer, dest_ty)
    }

    /// `answer`, what `callee(args)` answers, or that of the function that what
    /// is called holds only a part of ([`Self::counted_call`]).
    pub(super) fn counted_answer(
        &self,
        callee: &Callee,
        args: &[Operand],
        answer: RustExpr,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        match self.called_value(callee, args)? {
            Some((value, given)) => self.counted_call(&value, given, answer, dest_ty),
            None => Ok(answer),
        }
    }

    /// The function value that `callee(args)` calls, with the arguments it gets:
    /// a method kept in a slot is called without its receiver.
    pub(super) fn called_value<'c>(
        &self,
        callee: &'c Callee,
        args: &'c [Operand],
    ) -> Result<Option<(Cow<'c, Operand>, &'c [Operand])>, EmitError> {
        Ok(match callee {
            Callee::Indirect(function) => Some((Cow::Borrowed(function), args)),
            Callee::Static(id, _) => match args.split_first() {
                Some((receiver, given)) => self
                    .slot_of_method_call(*id, receiver)?
                    .map(|slot| (Cow::Owned(slot), given)),
                None => None,
            },
            Callee::Builtin(_) | Callee::Op(..) | Callee::BaseInit(_) => None,
        })
    }

    /// The slot of `receiver` that a call of its method `id` goes through.
    fn slot_of_method_call(
        &self,
        id: FuncId,
        receiver: &Operand,
    ) -> Result<Option<Operand>, EmitError> {
        let Some(function) = self.mir.function(id) else {
            return Ok(None);
        };
        let HirOrigin::ClassMethod { method, .. } = function.origin else {
            return Ok(None);
        };
        let is_super_call = self
            .written_receiver_class(receiver)?
            .is_some_and(|class| self.context.is_super_call(self.mir, class, id));
        if is_super_call
            || self
                .method_field(self.operand_ty(receiver)?, method)
                .is_none()
        {
            return Ok(None);
        }
        Ok(counted_calls::kept_method(receiver, method))
    }

    /// The value `call_text` of the call `callee(args)` at the destination
    /// type `dest_ty`, converted from the type the emitted call really
    /// evaluates to ([`Self::call_emitted_source_ty`]).
    ///
    /// A generic callee returning its own generic union (`pick<T>(..): T |
    /// string`, `SmeltUnionN<T>`), bare or inside a container, evaluates to
    /// that enum at the call's bindings; while the result converts, the
    /// bindings are in scope ([`Self::union_return`]) so the `T` arm meets the
    /// destination's arm for the bound type.
    pub(super) fn call_result_at(
        &self,
        call_text: &RustExpr,
        callee: &Callee,
        args: &[Operand],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let source_ty = self.call_emitted_source_ty(callee, args, dest_ty)?;
        let answered = if matches!(callee, Callee::Static(..) | Callee::Indirect(_)) {
            call_text.clone().owned()
        } else {
            call_text.clone()
        };
        let bridged =
            self.returned_callable_bridge(&answered, callee, args, (source_ty, dest_ty))?;
        let held = self.union_return(callee, args, (source_ty, dest_ty))?;
        let _elements = self.converts_for(dest_ty);
        let scope = self.render_scope().of_call(held);
        self.rendered_at_type(&bridged, source_ty, dest_ty, &scope)
    }

    /// The declared return and bindings of a call whose callee returns its own
    /// generic unions, `None` for any other call. `source_ty` is the type the
    /// call evaluates to.
    ///
    /// The declaration decides: `pair<T>(..): T[]` returns no union of its own,
    /// although its result at `T = T | number` holds one of the caller's.
    fn union_return(
        &self,
        callee: &Callee,
        args: &[Operand],
        (source_ty, dest_ty): (TypeId, TypeId),
    ) -> Result<Option<UnionReturn>, EmitError> {
        let Some(call) = self.static_call_of(callee, args, Some(dest_ty))? else {
            return Ok(None);
        };
        let function = call.function;
        let declared = self
            .emitted_function_return_type(&self.emitted_signature_key(function)?)
            .unwrap_or(function.return_ty);
        if !self.returns_generic_union(declared) {
            return Ok(None);
        }
        // An async callee's call evaluates to a future of its return.
        let returned = match self.mir.types.get(source_ty) {
            Some(Type::Future(output)) => *output,
            _ => source_ty,
        };
        // A call that does not monomorphize the callee (it emits no
        // generics, or this site demotes) evaluates to the declared union
        // with every type-parameter arm holding the erased carrier
        // (`SmeltUnionN<SmeltUnknown>`): each parameter is bound `Erased`,
        // so `project_union_value` routes that arm's value by its runtime
        // tag instead of reading it as excluded.
        // A method's receiver binds the parameters of its class.
        if let Some(receiver) = args.first()
            && let Some(bindings) = self.receiver_class_bindings(function, receiver)?
        {
            return Ok(Some(UnionReturn { declared, bindings }));
        }
        let bindings = match self.call_monomorphization(call)? {
            Some(pinned) if [source_ty, returned].contains(&pinned.return_ty) => pinned.bindings,
            Some(_) => return Ok(None),
            None => CalleeTypeParamBindings::all_erased(
                function.type_params.iter().map(|param| param.name),
            ),
        };
        Ok(Some(UnionReturn { declared, bindings }))
    }

    /// `call_text` at the ABI the caller holds, when the generic callee
    /// returns a callable whose DECLARED shape passes arguments differently
    /// from its instantiation at this call site:
    ///
    /// - over the callee's own argument list (`fn(...A) -> R`, Rule A of
    ///   `docs/design/variadic-callable-generics.md`), the emitted call yields
    ///   the packed `Fn((X, Y)) -> R` while `source_ty`, the substituted
    ///   return, is the positional `Fn(X, Y) -> R`;
    /// - with a bare type parameter as a parameter (`later<T>(f: (x: T) => ..):
    ///   (x: T) => ..`), it yields `Fn(&f64)` where the substituted return is
    ///   `Fn(f64)`.
    ///
    /// Any other call is returned as it is.
    fn returned_callable_bridge(
        &self,
        call_text: &RustExpr,
        callee: &Callee,
        args: &[Operand],
        (source_ty, dest_ty): (TypeId, TypeId),
    ) -> Result<RustExpr, EmitError> {
        let Some((declared, bindings)) =
            self.bridged_callable_return(callee, args, (source_ty, dest_ty))?
        else {
            return Ok(call_text.clone());
        };
        let caller_scope = self.current_function_type_params();
        self.slot_abi_bridge(
            call_text,
            (
                declared,
                &TypeSubstitution::lexical(&caller_scope).with_bindings(&bindings),
            ),
            (source_ty, &TypeSubstitution::lexical(&caller_scope)),
        )
    }

    /// The declared return type of the generic `callee` and this call's
    /// bindings, when [`Self::returned_callable_bridge`] adapts the call's
    /// result to `source_ty`; `None` when the call is left as it is.
    pub(super) fn bridged_callable_return(
        &self,
        callee: &Callee,
        args: &[Operand],
        (source_ty, dest_ty): (TypeId, TypeId),
    ) -> Result<Option<(TypeId, CalleeTypeParamBindings)>, EmitError> {
        let Some(call) = self.static_call_of(callee, args, Some(dest_ty))? else {
            return Ok(None);
        };
        let function = call.function;
        if !self.context.is_generic_function(function.id) {
            return Ok(None);
        }
        let Some(pinned) = self.call_monomorphization(call)? else {
            return Ok(None);
        };
        if pinned.return_ty != source_ty {
            return Ok(None);
        }
        let caller_scope = self.current_function_type_params();
        let held_scope = TypeSubstitution::lexical(&caller_scope);
        let instantiated = TypeSubstitution::lexical(&caller_scope).with_bindings(&pinned.bindings);
        Ok(self
            .slot_abi_bridge_needed(
                (function.return_ty, &instantiated),
                (source_ty, &held_scope),
            )?
            .then_some((function.return_ty, pinned.bindings)))
    }

    /// Returns the Rust type a call *actually* evaluates to in the emitted code.
    ///
    /// Unlike [`Self::call_source_ty`] (which returns the callee's declared MIR
    /// return type), this resolves the type the generated call expression really
    /// produces, accounting for erasure: async functions yield
    /// `Future<return_ty>`, functions whose emitted signature erased a return
    /// type parameter yield the emitted return type, and monomorphized generic
    /// returns yield the callee's declared return with the call site's bindings
    /// applied. Callers coerce the call value from this type to the destination,
    /// so it must match the emitted signature, not the frontend's specialized
    /// view of the call site.
    ///
    /// `args` is needed because a generic callee's real Rust return type is a
    /// property of the *call*, not of the callee: it is whatever the arguments
    /// pinned its type parameters to.
    pub(super) fn call_emitted_source_ty(
        &self,
        callee: &Callee,
        args: &[Operand],
        dest_ty: TypeId,
    ) -> Result<TypeId, EmitError> {
        let source_ty = match callee {
            // The initializer answers the receiver it was handed, which is the
            // derived instance the destination holds.
            Callee::BaseInit(_) => dest_ty,
            Callee::Static(..) => match self.static_call_of(callee, args, Some(dest_ty))? {
                Some(call) => match self.initialized_instance_answered(call.function, args)? {
                    Some(owner_ty) => owner_ty,
                    None => self.static_call_result_ty(call, dest_ty)?,
                },
                None => dest_ty,
            },
            Callee::Indirect(_) | Callee::Builtin(_) | Callee::Op(..) => {
                self.call_source_ty(callee, Some(dest_ty))?
            }
        };
        Ok(source_ty)
    }

    /// Converts a function call inside a Rust closure body.
    ///
    /// Throwing closure bodies use the same `Result` ABI as free functions, so
    /// calls that can throw keep their `?` and propagate through the closure's
    /// returned function value instead of being unwrapped at the callback
    /// boundary.
    pub(super) fn closure_call_expr_for_dest(
        &self,
        callee: &Callee,
        args: &[Operand],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if let Callee::Indirect(indirect_callee) = callee
            && let Some(call_text) =
                self.optional_indirect_call_expr_for_dest(indirect_callee, args, dest_ty, true)?
        {
            return self.counted_call(indirect_callee, args, call_text, dest_ty);
        }
        let rendered = self.rendered_call(callee, args, Some(dest_ty))?;
        // A closure body that is itself fallible returns
        // `Result<_, Box<dyn std::error::Error>>`, so a throwing call inside it
        // keeps its `?` and the error stays recoverable for whoever invokes the
        // callback. Only a closure whose Rust signature genuinely cannot carry
        // an error (a non-throwing body, or a generator whose `?` would target
        // the step output) collapses the error into a `panic!`.
        let mut call_text = if rendered.propagates() && !self.body_can_propagate_error() {
            rendered
                .into_call()
                .postfix(".unwrap_or_else(|error| smelt_panic_throw(error))")
        } else {
            rendered.into_expression()
        };
        call_text = self.wrap_native_async_call_expr(callee, call_text)?;
        // The emitted return, not the declared one. A monomorphized generic
        // callee really evaluates to its declared return with this call site's
        // bindings applied (`shift<T>(SmeltList<T>) -> SmeltList<T>` called with
        // a `SmeltList<f64>` yields `SmeltList<f64>`), while the declared return
        // renders `T` as `SmeltUnknown` in the caller's scope. Asking for the
        // declared type here makes the coercion a no-op whenever the destination
        // is erased, so the concrete value is bound to an erased local and the
        // argument is what rustc reports as mismatched (E0308).
        let answer = self.call_result_at(&call_text, callee, args, dest_ty)?;
        self.counted_answer(callee, args, answer, dest_ty)
    }

    /// Bind every argument that reads through a `RefCell` borrow to a local.
    ///
    /// `args` are the call's argument operands, positionally paired with
    /// `rendered_args` (their rendered text, rewritten in place to the bound
    /// name). Returns the `let` bindings to emit before the call, in argument
    /// order, so evaluation order is unchanged. See
    /// [`Self::operand_reads_through_ref_cell`] for which reads hold a guard.
    fn prebind_ref_cell_arguments(
        &self,
        function: &MirFunction,
        args: &[Operand],
        rendered_args: &mut [RustExpr],
    ) -> Result<Vec<String>, EmitError> {
        let mut bindings = Vec::new();
        for (index, (arg, rendered)) in args.iter().zip(rendered_args.iter_mut()).enumerate() {
            // A by-reference argument (`&mut` in-place ABI, borrowed callback)
            // borrows INTO the read; binding it would outlive its temporary.
            let param = function.params.get(index.saturating_add(1)).copied();
            let by_reference = match param {
                Some(param) => {
                    self.parameter_needs_mutable_reference_in(function, param)
                        || (matches!(
                            self.mir
                                .types
                                .get(self.function_local_decl(function, param)?.ty),
                            Some(Type::Function(_))
                        ) && !self.function_parameter_requires_owned_in(function, param)?)
                }
                None => false,
            };
            if !self.operand_reads_through_ref_cell(arg) || by_reference {
                continue;
            }
            let name = RustExpr::opaque(format!("smelt_call_arg_{index}"));
            bindings.push(format!(
                "let {name} = {rendered};",
                name = name.delimited(),
                rendered = rendered.delimited()
            ));
            *rendered = name;
        }
        Ok(bindings)
    }

    /// Render a derived `super(..)`: `Self::__smelt_init_Base(this, args..)`.
    ///
    /// The first argument is the receiver (the derived `this`), handed to the
    /// base constructor body re-emitted into this impl as an initializer (see
    /// `crate::base_init`); the rest are the base constructor's own arguments,
    /// each coerced to its parameter's type, and an omitted trailing argument
    /// takes that type's default, as a `Base::new(..)` call does. A throwing
    /// base constructor makes the initializer fallible, so the call carries the
    /// same `?` suffix a throwing `new` does.
    fn base_initializer_call(
        &self,
        func: FuncId,
        args: &[Operand],
    ) -> Result<RenderedCall, EmitError> {
        let function = self
            .mir
            .functions
            .get(id_index(func.0, "function index does not fit usize")?)
            .ok_or_else(|| EmitError::new("base initializer references an unknown function"))?;
        let class = crate::base_init::constructor_class(function)
            .ok_or_else(|| EmitError::new("base initializer callee is not a constructor"))?;
        let Some((receiver, rest)) = args.split_first() else {
            return Err(EmitError::new(
                "base initializer call is missing its receiver",
            ));
        };
        // The initializer is emitted into THIS impl, so its parameters are
        // rendered in the same type-parameter scope as this call: coercing each
        // argument to the declared parameter type here is exactly what the
        // initializer's signature spells (a base type parameter the derived
        // layout erases is erased on both sides). No callee-generic binding
        // applies, unlike a `Base::new(..)` call into the base's own impl.
        //
        // The initializer's parameters are spelled in the derived class's scope
        // (`extends Base<string>` makes `value: T` a `JsString`), so the targets
        // come from the same substituted copy the initializer is emitted from.
        let params = self.base_initializer_params(function)?;
        let mut rendered_args = vec![self.operand_expr(receiver)?];
        for (index, arg) in rest.iter().enumerate() {
            rendered_args.push(match params.get(index) {
                Some(target_ty) => self.value_at_type(arg, *target_ty)?,
                None => self.operand_expr(arg)?,
            });
        }
        for target_ty in params.iter().skip(rest.len()) {
            rendered_args.push(self.missing_argument_value(*target_ty)?);
        }
        Ok(RenderedCall::propagating_if(
            RustExpr::atom(format!(
                "Self::{}({})",
                crate::base_init::base_initializer_name(self.context, class)?,
                rendered_args.join(", "),
            )),
            self.call_is_throwing(function),
        ))
    }

    /// The types a call of the base initializer `function` gives its arguments,
    /// the receiver left out.
    pub(super) fn base_initializer_params(
        &self,
        function: &MirFunction,
    ) -> Result<Vec<TypeId>, EmitError> {
        let substituted = self.base_initializer_owner().and_then(|owner| {
            crate::classes::substituted_inherited_member(self.mir, function, owner)
        });
        let declared = substituted.as_ref().unwrap_or(function);
        declared
            .params
            .iter()
            .map(|param| Ok(self.function_local_decl(declared, *param)?.ty))
            .collect()
    }

    /// The class whose `impl` receives the initializer a `super(..)` here calls:
    /// the receiving class of a base-initializer copy, else this constructor's own.
    fn base_initializer_owner(&self) -> Option<Symbol> {
        match &self.role {
            emit_role::EmitRole::BaseInitializerCopy { receiver, .. } => Some(receiver.owner),
            emit_role::EmitRole::Own { .. }
            | emit_role::EmitRole::InheritedCopy { .. }
            | emit_role::EmitRole::Closure(_) => crate::base_init::constructor_class(self.function),
        }
    }

    /// The call of a bound's method that `op` is, with the type it answers.
    fn bound_attempt_of(&self, op: &Rvalue) -> Result<Option<(RenderedCall, TypeId)>, EmitError> {
        let Rvalue::BoundMethod {
            receiver,
            bound,
            method,
            args,
            ..
        } = op
        else {
            return Ok(None);
        };
        self.bound_method_attempt(receiver, *bound, *method, args)
            .map(Some)
    }

    /// Returns the static return type of a call expression.
    pub(super) fn call_source_ty(
        &self,
        callee: &Callee,
        dest_ty: Option<TypeId>,
    ) -> Result<TypeId, EmitError> {
        let source_ty = match callee {
            Callee::Builtin(
                BuiltinFn::ConsoleLog { .. }
                | BuiltinFn::ConsoleWrite
                | BuiltinFn::ConsoleErrorWrite
                | BuiltinFn::ErasedListWriteBack
                | BuiltinFn::PanicThrow,
            ) => self.none_ty,
            // Each gives what the call says.
            Callee::Builtin(
                BuiltinFn::AddPrototypeMember
                | BuiltinFn::RemovePrototypeMember
                | BuiltinFn::ListedPrototypeMembers,
            ) => dest_ty.unwrap_or(self.none_ty),
            Callee::Op(op, Some(ty)) => {
                return Ok(self
                    .bound_attempt_of(op)?
                    .map_or(*ty, |(_, answered)| answered));
            }
            Callee::Op(op, None) => return Ok(self.fallible_op_call(op, dest_ty)?.source_ty),
            Callee::Static(func, _) | Callee::BaseInit(func) => {
                let function = self
                    .mir
                    .functions
                    .get(id_index(func.0, "function index does not fit usize")?)
                    .ok_or_else(|| EmitError::new("call references an unknown function"))?;
                function.return_ty
            }
            Callee::Indirect(indirect_callee) => {
                let callee_ty = self.operand_ty(indirect_callee)?;
                // A dynamically dispatched callee has no static signature, so
                // its call produces the erased carrier (see the matching arm in
                // `indirect` call emission).
                if self.has_dynamic_shape(callee_ty) {
                    return self.type_id(Type::Unknown);
                }
                // An erased-rest callable (`(...args: any) => LazyFn`) is the
                // `SmeltErasedFunction` carrier, and `.call(..)` on it answers
                // `SmeltUnknown` whatever its declared return: the call's value
                // is erased and converts to the destination from there
                // (remeda `const fn = lazy(...lazyArgs)`, E0308/E0618).
                if self.callee_uses_erased_call_method(indirect_callee)? {
                    return self.type_id(Type::Unknown);
                }
                let Some(Type::Function(function)) = self.mir.types.get(callee_ty) else {
                    return Err(EmitError::new("indirect call target is not a function"));
                };
                if self.declared_slot_return_is_erased(indirect_callee, function) {
                    return self.type_id(Type::Unknown);
                }
                function.return_ty
            }
        };
        Ok(source_ty)
    }

    /// Returns whether a class/interface callable slot's DECLARED return renders
    /// as the erased carrier while MIR types this call at a concrete return.
    ///
    /// A slot keeps the ABI its declaration gave it. A declared return that is a
    /// union over the class's type parameters (`match: .. => Result<T>`, a union
    /// of tuples of `T`) has no generated enum and renders `SmeltUnknown` in the
    /// slot, even though MIR hands the call the receiver-substituted union
    /// (`Result<string>`, a concrete generated enum). The call really produces
    /// the erased carrier, so callers treat its source type as `Unknown` and the
    /// destination extracts from it instead of receiving it unconverted (E0308
    /// `expected SmeltUnionN, found SmeltUnknown`, Hono's router `match`).
    pub(super) fn declared_slot_return_is_erased(
        &self,
        callee: &Operand,
        function: &FunctionType,
    ) -> bool {
        self.class_field_declared_function_type(callee)
            .is_some_and(|declared| {
                declared.return_ty != function.return_ty
                    && matches!(self.mir.types.get(declared.return_ty), Some(Type::Union(_)))
                    && self.concrete_union_members(declared.return_ty).is_none()
            })
    }

    /// `console.log`, or with `stderr` `console.error`.
    fn console_log_call(
        &self,
        absent: AbsentSpelling,
        stderr: bool,
        args: &[Operand],
    ) -> Result<RenderedCall, EmitError> {
        let rendered_args = args
            .iter()
            .map(|arg| self.console_arg(arg, absent))
            .collect::<Result<Vec<_>, _>>()?;
        let format = rendered_args
            .iter()
            .map(|(format, _)| *format)
            .collect::<Vec<_>>()
            .join(" ");
        let python = absent == AbsentSpelling::None;
        let end = if python { "\\n" } else { "" };
        let mut line = format!("\"{format}{end}\"");
        for (_, value) in &rendered_args {
            line.push_str(", ");
            line.push_str(value);
        }
        let call = match (python, stderr) {
            (true, false) => format!("smelt_print(format_args!({line}))"),
            (true, true) => format!("smelt_print_error(format_args!({line}))"),
            (false, false) => format!("smelt_console_log(format_args!({line}))"),
            (false, true) => format!("smelt_console_error(format_args!({line}))"),
        };
        Ok(RustExpr::atom(format!("{{ {call}; }}")).into())
    }

    /// A direct call of a function this program defines.
    pub(super) fn static_call(&self, call: StaticCall<'_>) -> Result<RenderedCall, EmitError> {
        let StaticCall { function, args, .. } = call;
        if let HirOrigin::ClassConstructor { class, .. } = function.origin {
            let class_name = self.constructed_class_path(class, call.dest)?;
            let arguments = self.call_arguments(call)?;
            let mut rendered_args = self.render_call_arguments(&arguments, function, args, None)?;
            for param in function.params.iter().skip(args.len()) {
                let declared_ty = self.function_local_decl(function, *param)?.ty;
                let target_ty = self.omitted_argument_type(call, None, declared_ty)?;
                rendered_args.push(self.missing_argument_value(target_ty)?);
            }
            let arg_values = rendered_args.join(", ");
            return Ok(RenderedCall::propagating_if(
                RustExpr::atom(format!("{class_name}::new({arg_values})")),
                self.call_is_throwing(function),
            ));
        }
        self.member_call(call, Vec::new())
    }

    /// A direct call of a method, a static method or a free function.
    ///
    /// `converted` are the arguments of a member, by their position after its
    /// receiver, that the caller has rendered itself.
    pub(super) fn member_call(
        &self,
        call: StaticCall<'_>,
        converted: Vec<(usize, RustExpr)>,
    ) -> Result<RenderedCall, EmitError> {
        match call.function.origin {
            HirOrigin::ClassMethod { method, .. } => self.method_call(call, method, converted),
            HirOrigin::ClassStaticMethod { class, .. } => {
                self.class_static_method_call(call, (class, None), converted)
            }
            HirOrigin::Body(_) | HirOrigin::ClassConstructor { .. } => {
                self.static_call_positional(call)
            }
        }
    }

    /// `receiver.method(args)`, with `converted` as in [`Self::member_call`].
    fn method_call(
        &self,
        call: StaticCall<'_>,
        method: Symbol,
        converted: Vec<(usize, RustExpr)>,
    ) -> Result<RenderedCall, EmitError> {
        let StaticCall { function, args, .. } = call;
        let Some((receiver, rest)) = args.split_first() else {
            return Err(EmitError::new("method call is missing a receiver"));
        };
        if matches!(
            self.mir.types.get(self.operand_ty(receiver)?),
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
        ) || self.is_erased_class_type(self.operand_ty(receiver)?)
        {
            return self
                .default_value(function.return_ty)
                .map(RenderedCall::from);
        }
        let receiver_text = match receiver {
            Operand::Copy(place) | Operand::Move(place) => self.place_expr(place)?,
            Operand::Const(_) => {
                return Err(EmitError::new("method receiver cannot be a constant"));
            }
        };
        // `super.method()` reaches the ancestor's copy, not the override
        // the receiver's own method and slot hold.
        let super_copy = self
            .written_receiver_class(receiver)?
            .filter(|class| self.context.is_super_call(self.mir, *class, function.id))
            .and_then(|_| crate::classes::super_copy_name(self.context, function));
        if super_copy.is_none()
            && let Some(field_call) =
                self.call_virtual_function_field_expr(receiver, method, rest)?
        {
            return Ok(field_call.into());
        }
        // The method that keeps how many arguments the call gives.
        let given_method = if super_copy.is_none() {
            self.given_method_call(function, receiver, rest.len())?
        } else {
            None
        };
        let is_padded = given_method.is_none();
        let method_name = match super_copy.clone().or(given_method) {
            Some(name) => name,
            None => self.method_rust_name(method)?,
        };
        // A method declaring its own Rust generics (`map<U>`) is
        // monomorphized here exactly as a free function is: the same
        // decision types the call's result (`call_emitted_source_ty`),
        // and each argument renders at its parameter with the call's
        // bindings applied, so `U` is the caller's concrete type.
        let pinned = self.call_monomorphization(call)?;
        let mut rendered_args = self.render_call_arguments(
            &self.call_arguments(call)?,
            function,
            rest,
            pinned.as_ref().map(|instance| &instance.bindings),
        )?;
        place_converted(&mut rendered_args, converted);
        // A parameter the call OMITS is padded with its default, the
        // way the static-method and free-function arms already pad
        // theirs: `#pushHandlerSets(sets, node, method, params)`
        // leaves the trailing `params?: Record<string, string>`
        // unwritten, and TypeScript's optional parameter is
        // `Option<T>` here, whose default is `None`. Without this
        // the call was short by one argument (`takes 5 arguments but
        // 4 were supplied`, 19 more of the slice's errors).
        //
        // A by-reference parameter is skipped rather than padded:
        // `&mut T` has no value-shaped default to invent, and such a
        // parameter is only reachable through an explicit argument.
        // Same rule, same reason, as `indirect_call_args_expr`.
        let omitted = function.params.iter().skip(rest.len().saturating_add(1));
        for param in omitted.take_while(|_| is_padded) {
            if self.parameter_needs_mutable_reference_in(function, *param) {
                break;
            }
            let declared_ty = self.function_local_decl(function, *param)?.ty;
            if matches!(self.mir.types.get(declared_ty), Some(Type::Optional(..)))
                && self.type_mentions_any(declared_ty, &self.callee_emitted_type_params(function))
            {
                // The receiver and the call's type arguments say what is missing.
                rendered_args.push(RustExpr::path("None"));
                continue;
            }
            let target_ty = self.omitted_argument_type(call, pinned.as_ref(), declared_ty)?;
            rendered_args.push(self.missing_argument_value(target_ty)?);
        }
        self.widen_copied_call_arguments(function, args, &mut rendered_args)?;
        if !is_padded {
            rendered_args.truncate(rest.len());
        }
        // An argument read through a reference class's cell
        // (`this.0.borrow()._path.clone()`) holds its `Ref` guard to
        // the end of the statement, so a method on a reference
        // receiver that writes its own cell panicked "already
        // borrowed" — `this.#addRoute(m, this.#path, h)` in Hono's
        // base constructor. Such arguments are bound first, which
        // drops each guard before the call runs (JavaScript
        // evaluates arguments before the call anyway).
        let prebound = if self.is_reference_class_type(self.operand_ty(receiver)?) {
            self.prebind_ref_cell_arguments(function, rest, &mut rendered_args)?
        } else {
            Vec::new()
        };
        let arg_values = rendered_args.join(", ");
        let turbofish = self.absence_turbofish(
            if super_copy.is_some() {
                function
            } else {
                self.entered_method(function, receiver)
            },
            &CallMonomorphization::given(pinned.as_ref(), function),
            args.len(),
        )?;
        let mut invoked = receiver_text.postfix(format!(".{method_name}{turbofish}({arg_values})"));
        if let Some(named) = self.super_value_receiver(function, receiver)? {
            invoked = RustExpr::atom(format!(
                "match {taken} {{ \
                 Some(smelt_named) => smelt_named.{body}{turbofish}({arg_values}), \
                 None => {invoked} }}",
                taken = named.taken,
                body = named.body,
                invoked = invoked.delimited(),
            ));
        }
        let rendered = if prebound.is_empty() {
            invoked
        } else {
            RustExpr::atom(format!(
                "{{ {} {invoked} }}",
                prebound.join(" "),
                invoked = invoked.delimited()
            ))
        };
        if self.inherited_self_call_is_infallible(function, receiver) {
            return Ok(RenderedCall::propagating(RustExpr::atom(format!(
                "Ok::<_, Box<dyn std::error::Error>>({})",
                rendered.delimited()
            ))));
        }
        Ok(RenderedCall::propagating_if(
            rendered,
            self.call_is_throwing(function),
        ))
    }

    /// `Class.staticMethod(args)`: the receiver-free associated function
    /// `Class::staticMethod(args)`, arguments coerced to the emitted parameter
    /// types and missing trailing parameters defaulted.
    ///
    /// A static method that uses `this` (`crate::static_receiver`) also takes
    /// the class it was called on: `receiver`, or the declaring `class` for a
    /// call through its own name.
    pub(super) fn class_static_method_call(
        &self,
        call: StaticCall<'_>,
        (class, receiver): (Symbol, Option<Symbol>),
        converted: Vec<(usize, RustExpr)>,
    ) -> Result<RenderedCall, EmitError> {
        let StaticCall { function, args, .. } = call;
        // `Class.staticMethod(args)` lowers to the receiver-free
        // associated function `Class::staticMethod(args)`. Arguments
        // are coerced to the emitted parameter types like any other
        // static call, and missing trailing parameters default.
        let class_name = crate::class_proto::static_receiver_path(self.mir, self.context, class)?;
        let method_name = static_method_rust_name(self.context, function.id)?;
        // A static method declaring its own Rust generics
        // (`static create<T>(v: T)`) monomorphizes like a free function.
        let monomorphization = self.call_monomorphization(call)?;
        let mut rendered_args = self.render_call_arguments(
            &self.call_arguments(call)?,
            function,
            args,
            monomorphization.as_ref().map(|pinned| &pinned.bindings),
        )?;
        place_converted(&mut rendered_args, converted);
        for param in function.params.iter().skip(args.len()) {
            let target_ty = self.function_local_decl(function, *param)?.ty;
            let value = self.omitted_argument(function, target_ty, monomorphization.as_ref())?;
            rendered_args.push(self.given_to(function, Some(*param), value));
        }
        if self
            .context
            .static_receivers()
            .receiver_class(function.id)
            .is_some()
        {
            let receiver_type = self.type_rust_name(receiver.unwrap_or(class))?;
            rendered_args.insert(
                0,
                RustExpr::atom(crate::static_receiver::receiver_argument(&receiver_type)),
            );
        }
        let arg_values = rendered_args.join(", ");
        Ok(RenderedCall::propagating_if(
            RustExpr::atom(format!(
                "{class_name}::{method_name}{turbofish}({arg_values})",
                turbofish = self.call_turbofish(call, monomorphization.as_ref())?
            )),
            self.call_is_throwing(function),
        ))
    }

    /// What a call that pins `pinned` passes for an argument it leaves out, of
    /// the type `declared_ty`.
    fn omitted_argument(
        &self,
        function: &MirFunction,
        declared_ty: TypeId,
        pinned: Option<&CallMonomorphization>,
    ) -> Result<RustExpr, EmitError> {
        if pinned.is_some()
            && matches!(self.mir.types.get(declared_ty), Some(Type::Optional(..)))
            && self.type_mentions_any(declared_ty, &self.callee_emitted_type_params(function))
        {
            // What the call pins says what is missing.
            return Ok(RustExpr::path("None"));
        }
        self.missing_argument_value(declared_ty)
    }

    /// A call whose callee takes its arguments by position: rest and default parameters filled in.
    fn static_call_positional(&self, call: StaticCall<'_>) -> Result<RenderedCall, EmitError> {
        let StaticCall { function, args, .. } = call;
        let rust_function_name = self.function_rust_name(function)?;
        let emitted_params =
            self.emitted_function_param_types(&self.emitted_signature_key(function)?)?;
        // One decision per call, shared with the return side in
        // `call_emitted_source_ty`: either this call monomorphizes the
        // callee at the caller's concrete types (arguments pass through,
        // the call's type is the substituted return) or it does not
        // (everything erases).
        let monomorphization = self.call_monomorphization(call)?;
        let arguments = self.call_arguments(call)?;
        let mut rendered_args = self.render_call_arguments(
            &arguments,
            function,
            args,
            monomorphization.as_ref().map(|pinned| &pinned.bindings),
        )?;
        let packed = match arguments.layout {
            ArgumentLayout::Positional => None,
            ArgumentLayout::WholeRest => Some(format!("vec![{}]", rendered_args.join(", "))),
            ArgumentLayout::TrailingRest(rest) => {
                let items = rendered_args.split_off(rest).join(", ");
                rendered_args.push(RustExpr::atom(format!("SmeltList::from(vec![{items}])")));
                Some(rendered_args.join(", "))
            }
        };
        if let Some(arg_values) = packed {
            return Ok(RenderedCall::propagating_if(
                RustExpr::chain(format!("{rust_function_name}({arg_values})")),
                self.call_is_throwing(function),
            ));
        }
        for (index, param) in function.params.iter().enumerate().skip(args.len()) {
            let local = self.function_local_decl(function, *param)?;
            let target_ty = emitted_params
                .as_ref()
                .and_then(|params| params.get(index).copied())
                .unwrap_or(local.ty);
            if matches!(self.mir.types.get(target_ty), Some(Type::Function(_)))
                && !self
                    .function_parameter_requires_owned_in(function, *param)
                    .unwrap_or(false)
            {
                rendered_args.push(self.borrowed_default_function_expr(
                    target_ty,
                    monomorphization.as_ref().map(|pinned| &pinned.bindings),
                )?);
            } else {
                let value =
                    self.omitted_argument(function, target_ty, monomorphization.as_ref())?;
                rendered_args.push(self.given_to(function, Some(*param), value));
            }
        }
        let arg_values = rendered_args.join(", ");
        let turbofish = self.call_turbofish(call, monomorphization.as_ref())?;
        Ok(RenderedCall::propagating_if(
            RustExpr::chain(format!("{rust_function_name}{turbofish}({arg_values})")),
            self.call_is_throwing(function),
        ))
    }

    /// A call through a function value.
    fn indirect_call(
        &self,
        indirect_callee: &Operand,
        args: &[Operand],
    ) -> Result<RenderedCall, EmitError> {
        // An erased callee (source `unknown`, a union, an erased class)
        // has no static function type, so the concrete callable shape is
        // only known at run time. It is the same boundary `ClosureCall`
        // already routes through `dynamic_callable_dispatch_expr`; the
        // two call forms must agree, or moving a call between the
        // statement and terminator forms changes whether it is emittable
        // at all.
        let callee_ty = self.operand_ty(indirect_callee)?;
        if self.has_dynamic_shape(callee_ty) {
            let callee_text = self.operand_expr(indirect_callee)?;
            let rendered_args = args
                .iter()
                .map(|arg| self.erase(arg))
                .collect::<Result<Vec<_>, EmitError>>()?;
            let args_expr = RustExpr::atom(format!("vec![{}]", rendered_args.join(", ")));
            return Ok(self
                .with_erased_call_receiver(
                    indirect_callee,
                    self.dynamic_callable_dispatch_expr(
                        &callee_text,
                        &args_expr,
                        self.callee_spelling(indirect_callee).as_deref(),
                    )?,
                )?
                .into());
        }
        let Some(Type::Function(function)) = self.mir.types.get(callee_ty) else {
            // The statement form of `closure_call_rvalue_expr`'s fallback.
            return Ok(self.erased_callee_call_expr(indirect_callee, args)?.into());
        };
        let callee_text = self.operand_expr(indirect_callee)?;
        // An erased-unknown-rest callable *value* (e.g. an untyped
        // `vi.fn()` spy) lowers to `SmeltErasedFunction`, whose call ABI
        // is the `.call(vec![..])` method over an erased argument vector,
        // not a direct `(f)(args)` invocation. The same MIR type bound to
        // a borrowed callback parameter is emitted as a bare `&dyn Fn`
        // instead, so the question is delegated to the one authority
        // (`callee_uses_erased_call_method`) that `Rvalue::ClosureCall`
        // also consults — otherwise moving a call between the statement
        // and terminator forms would flip its ABI.
        if self.callee_uses_erased_call_method(indirect_callee)? {
            return Ok(RustExpr::atom(format!(
                "({callee_text}).call({})",
                self.erased_call_argument_vector_expr(indirect_callee, args)?
                    .delimited(),
                callee_text = callee_text.delimited()
            ))
            .into());
        }
        let declared_abi = self
            .class_field_declared_function_type(indirect_callee)
            .map(|declared| declared.params);
        let rendered_args = self.indirect_call_args_text_with_abi(
            function,
            args,
            declared_abi.as_deref(),
            Some(indirect_callee),
        )?;
        let suffix = if self.function_value_call_is_fallible(function) {
            "?"
        } else {
            ""
        };
        if let Some(call) = self.viewed_method_call(indirect_callee, &rendered_args)? {
            return Ok(RustExpr::atom(format!("{call}{suffix}")).into());
        }
        // A callee read out of a `RefCell` — a reference class's
        // function-typed field, or a shared closure capture — renders as
        // `recv.0.borrow().f.clone()`. The `Ref` guard that read creates
        // lives to the END of the enclosing statement, so calling it in
        // place holds the borrow while the callee runs; a class-field
        // arrow's whole purpose is to `borrow_mut()` that same cell, so
        // the call panicked with "already borrowed". Binding the callable
        // in its own `let` drops the guard before the call.
        if self.operand_reads_through_ref_cell(indirect_callee) {
            // CLONED out of the guard, not moved out of it. A shared
            // closure capture renders as `(*cell.borrow())`, whose
            // `Rc<dyn Fn ..>` is not `Copy`, so binding it directly was
            // a move out of a `Ref` deref — E0507, and the es-toolkit
            // probe crate did not compile at all (`flatten`'s recursive
            // capture). Cloning an `Rc` bumps a refcount, the `let`
            // still drops the guard before the call, and a callee text
            // that is already an owned clone (a reference class's
            // function-typed field, `recv.0.borrow().f.clone()`) only
            // pays one more refcount.
            return Ok(RustExpr::atom(format!(
                "{{ let smelt_callable = ::std::clone::Clone::clone(&{callee_text}); (smelt_callable)({rendered_args}){suffix} }}", callee_text = callee_text.tight()
            )).into());
        }
        let called = self.called_in_place(indirect_callee, args, callee_text);
        Ok(RenderedCall::propagating_if(
            self.with_member_call_receiver(
                indirect_callee,
                RustExpr::atom(format!(
                    "({called})({rendered_args})",
                    called = called.delimited()
                )),
            )?,
            self.function_value_call_is_fallible(function),
        ))
    }

    /// The function `callee`, which reads as `text`, for a call that passes
    /// `args`: where it stands in the variable that holds it, unless the call
    /// writes to that variable through one of its arguments.
    pub(super) fn called_in_place(
        &self,
        callee: &Operand,
        args: &[Operand],
        text: RustExpr,
    ) -> RustExpr {
        let is_lent = match callee.place() {
            Some(Place::Field { base, .. }) => {
                self.locals_lent_mutably(callee, args).contains(base)
            }
            _ => false,
        };
        if is_lent { text } else { text.read_in_place() }
    }
}

impl FunctionEmitter<'_> {
    /// Whether a call of the method `callee` on `self` reaches an override
    /// that cannot throw although `callee` can: in a body re-emitted into a
    /// subclass's `impl` (`EmitRole::InheritedCopy`), or in a method item of a
    /// subclass whose body is a base method's (the alias a `super()` call
    /// reaches), `self.f()` resolves to the emitting class's own `f`.
    ///
    /// Override
    /// families agree on fallibility (`smelt_mir`'s throwing pass), except an
    /// abstract method's stub, which no dispatch reaches and which may raise
    /// (`raise NotImplementedError`) while every override is infallible. The
    /// call then answers the override's plain value, which the caller wraps
    /// in `Ok` so the call keeps the `Result` shape its MIR terminator has.
    fn inherited_self_call_is_infallible(&self, callee: &MirFunction, receiver: &Operand) -> bool {
        let owner = match (&self.role, self.function.origin) {
            (emit_role::EmitRole::InheritedCopy { owner, .. }, _) => *owner,
            (emit_role::EmitRole::Own { .. }, HirOrigin::ClassMethod { class, .. }) => class,
            _ => return false,
        };
        if !self.call_is_throwing(callee) {
            return false;
        }
        let receives_self = matches!(
            receiver,
            Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))
                if self.function.params.first() == Some(local)
        );
        if !receives_self {
            return false;
        }
        let HirOrigin::ClassMethod { method, .. } = callee.origin else {
            return false;
        };
        for class_name in self.mir.class_mro(owner) {
            let Some(class) = crate::classes::find_class(self.mir, class_name) else {
                return false;
            };
            let own = class.methods.iter().find_map(|id| {
                let found = self.mir.functions.get(usize::try_from(id.0).ok()?)?;
                matches!(found.origin, HirOrigin::ClassMethod { method: own, .. } if own == method)
                    .then_some(found)
            });
            if let Some(found) = own {
                return !self.call_is_throwing(found);
            }
        }
        false
    }
}

/// Puts each of `converted` at its position of `arguments`.
fn place_converted(arguments: &mut [RustExpr], converted: Vec<(usize, RustExpr)>) {
    for (position, value) in converted {
        if let Some(argument) = arguments.get_mut(position) {
            *argument = value;
        }
    }
}
