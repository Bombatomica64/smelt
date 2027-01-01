//! Built-in async operations: `Promise` combinators and their callbacks, timers
//! and awaited values, and the erased forms their results take.

use super::*;
use crate::rust::RustExpr;
use smelt_hir::FunctionType;

/// A handler given to `then`, `catch` or `finally`, by its type.
enum Handler<'a> {
    /// A function under `absences` levels of `Option`.
    Typed {
        /// The type it is called by.
        function: &'a FunctionType,
        /// How many of `undefined` and `null` may stand in its place.
        absences: usize,
    },
    /// `undefined` or `null`.
    Absent,
    /// Any other value: a function if it turns out to be one.
    Untyped,
}

/// The pattern that binds the function under `absences` levels of `Option`.
fn present_pattern(absences: usize) -> String {
    format!(
        "{}smelt_handler{}",
        "Some(".repeat(absences),
        ")".repeat(absences)
    )
}

impl FunctionEmitter<'_> {
    /// Converts a runtime-backed async operation to Rust.
    fn async_op_expr(
        &self,
        op: smelt_hir::AsyncOp,
        args: &[Operand],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        match op {
            smelt_hir::AsyncOp::All => self.promise_all_expr(args),
            smelt_hir::AsyncOp::AllSettled => self.promise_all_settled_expr(args, dest_ty),
            smelt_hir::AsyncOp::Race => self.promise_race_expr(
                args,
                dest_ty,
                smelt_stdlib::runtime_symbols::timers::PROMISE_RACE,
            ),
            smelt_hir::AsyncOp::Any => self.promise_race_expr(
                args,
                dest_ty,
                smelt_stdlib::runtime_symbols::timers::PROMISE_ANY,
            ),
            smelt_hir::AsyncOp::ImportModule(file) => {
                let [namespace] = args else {
                    return Err(EmitError::new("a module import gives one namespace"));
                };
                // A function builds the namespace once the module is evaluated.
                let import = match self.mir.types.get(self.operand_ty(namespace)?) {
                    Some(Type::Function(_)) => "import_object",
                    _ => "import",
                };
                Ok(RustExpr::atom(format!(
                    "SmeltModule::{import}(&{}, {})",
                    self.context.startup().state(file)?,
                    self.operand_expr(namespace)?.delimited()
                )))
            }
            smelt_hir::AsyncOp::EvaluateModule(file) => Ok(RustExpr::atom(format!(
                "SmeltModule::require(&{})",
                self.context.startup().state(file)?
            ))),
            // The entry is evaluated once its last statement has run, before
            // what is left on the event loop.
            smelt_hir::AsyncOp::ExitDrain => Ok(RustExpr::atom(format!(
                "SmeltFuture::from_future(Box::pin(async move {{ {finished}{exit_drain}().await; Ok::<_, {ERROR_BOX}>(()) }}))",
                finished = self
                    .context
                    .startup()
                    .state_path_of(self.function.id)
                    .map_or_else(String::new, |state| format!(
                        "SmeltModule::finish(&{state}); "
                    )),
                exit_drain = smelt_stdlib::runtime_symbols::timers::RUN_UNTIL_EXIT,
            ))),
            smelt_hir::AsyncOp::Sleep => self.sleep_expr(args),
            smelt_hir::AsyncOp::Resolve => self.promise_resolve_expr(args, dest_ty),
            smelt_hir::AsyncOp::Reject => self.promise_reject_expr(args),
            smelt_hir::AsyncOp::SetTimeout => self.set_timeout_expr(args),
            smelt_hir::AsyncOp::ClearTimeout => {
                let Some(timeout) = args.first() else {
                    return Err(EmitError::new(
                        "clearTimeout requires a timeout handle operand",
                    ));
                };
                Ok(RustExpr::chain(format!(
                    "{clear_timeout}({})",
                    self.operand_expr(timeout)?.delimited(),
                    clear_timeout = smelt_stdlib::runtime_symbols::timers::CLEAR_TIMEOUT,
                )))
            }
            smelt_hir::AsyncOp::SetInterval => self.set_interval_expr(args),
            smelt_hir::AsyncOp::ClearInterval => {
                let Some(timer) = args.first() else {
                    return Err(EmitError::new(
                        "clearInterval requires an interval handle operand",
                    ));
                };
                Ok(RustExpr::chain(format!(
                    "{clear_interval}({})",
                    self.operand_expr(timer)?.delimited(),
                    clear_interval = smelt_stdlib::runtime_symbols::timers::CLEAR_INTERVAL,
                )))
            }
            smelt_hir::AsyncOp::Promise => self.promise_constructor_expr(args, dest_ty),
            smelt_hir::AsyncOp::Then => self.promise_then_expr(args, dest_ty),
            smelt_hir::AsyncOp::Catch => self.promise_catch_expr(args, dest_ty),
            smelt_hir::AsyncOp::Finally => self.promise_finally_expr(args),
            smelt_hir::AsyncOp::SpawnLocal => {
                let [future] = args else {
                    return Err(EmitError::new("spawn local requires one future operand"));
                };
                let future_text = self.await_operand_expr(future)?;
                Ok(RustExpr::atom(format!(
                    "{{ {spawn_promise_task}(Box::pin(async move {{ if let Err(smelt_error) = {future_text}.await {{ smelt_note_rejection(::std::rc::Rc::new(::std::cell::Cell::new(false)), smelt_thrown_value(&*smelt_error)); }} }})); () }}",
                    spawn_promise_task = smelt_stdlib::runtime_symbols::timers::SPAWN_PROMISE_TASK,
                    future_text = future_text.tight(),
                )))
            }
            smelt_hir::AsyncOp::CreateTask => {
                Ok(self.future_operand(args, 0)?.postfix(".smelt_py_task()"))
            }
            smelt_hir::AsyncOp::PyRun => Ok(RustExpr::atom(format!(
                "SmeltFuture::from_future(Box::pin(smelt_py_run({})))",
                self.future_operand(args, 0)?.delimited()
            ))),
            smelt_hir::AsyncOp::PySleep => self.py_sleep_expr(args, dest_ty),
            smelt_hir::AsyncOp::PyGather | smelt_hir::AsyncOp::PyGatherSettled => {
                self.py_gather_expr(args, dest_ty, op == smelt_hir::AsyncOp::PyGatherSettled)
            }
            smelt_hir::AsyncOp::WaitFor => {
                let timeout = args
                    .get(1)
                    .ok_or_else(|| EmitError::new("async wait_for requires a timeout operand"))?;
                let seconds = self.type_id(Type::Float)?;
                let limit = self.type_id(Type::Optional(seconds, smelt_hir::Absence::Undefined))?;
                Ok(RustExpr::atom(format!(
                    "smelt_py_wait_for({}, {})",
                    self.future_operand(args, 0)?.delimited(),
                    self.value_at_type(timeout, limit)?.delimited()
                )))
            }
            smelt_hir::AsyncOp::HttpFetch => self.http_fetch_async_expr(args),
            smelt_hir::AsyncOp::HttpGetText => {
                let Some(url) = args.first() else {
                    return Err(EmitError::new("async HTTP GET requires a URL operand"));
                };
                if !matches!(
                    self.mir.types.get(self.operand_ty(url)?),
                    Some(Type::String | Type::PyStr)
                ) {
                    return Err(EmitError::new("async HTTP GET URL must be a string"));
                }
                // The I/O guard keeps an idle event loop waiting for the
                // response instead of stopping (`SMELT_IO_IN_FLIGHT`).
                Ok(RustExpr::atom(format!(
                    "SmeltFuture::from_future(Box::pin(async move {{ let _smelt_io = SmeltIoGuard::new(); Ok::<_, {ERROR_BOX}>({}) }}))",
                    self.text_from_string(&format!("reqwest::get({}.to_string()).await.expect(\"HTTP GET failed\").text().await.expect(\"HTTP response body read failed\")", self.operand_expr(url)?.tight()))
                )))
            }
        }
    }

    /// Render the timer-callback invocation shared by setTimeout/setInterval.
    ///
    /// A statically-typed zero-parameter closure is invoked directly (only
    /// possible without forwarded arguments); every other callback dispatches
    /// through the erased `SmeltUnknown` callable ABI, receiving the packed
    /// extra-argument vector (the `setTimeout(cb, ms, ...args)` tail) bound by
    /// [`Self::timer_extra_args_binding`] when present.
    fn timer_callback_call_expr(
        &self,
        callback: &Operand,
        extra: Option<&Operand>,
    ) -> Result<RustExpr, EmitError> {
        let callback_ty = self.operand_ty(callback)?;
        if extra.is_none()
            && let Some(Type::Function(function)) = self.mir.types.get(callback_ty)
            && function.params.is_empty()
        {
            return Ok(if self.function_value_call_is_fallible(function) {
                RustExpr::atom("(smelt_timer_callback)().map(|_| ())")
            } else {
                RustExpr::loose(format!(
                    "Ok::<(), {ERROR_BOX}>({{ (smelt_timer_callback)(); () }})"
                ))
            });
        }
        // A callback with a statically-known function type (e.g. `delay`'s
        // `(...args: any[]) => any`) is a concrete `dyn Fn`, not a
        // `SmeltUnknown`, so the erased callable probe below does not apply.
        // Call it directly, adapting the forwarded argument vector to the
        // declared parameters.
        if let Some(Type::Function(function)) = self.mir.types.get(callback_ty).cloned() {
            return self.timer_typed_callback_call_expr(&function, extra);
        }
        let call_args = if extra.is_some() {
            "smelt_timer_args.clone()"
        } else {
            "Vec::new()"
        };
        Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
            "{{ if let Some(smelt_function) = smelt_erased_callable(&smelt_timer_callback) {{ (smelt_function)({call_args}).map(|_| ()) }} else {{ Err(std::io::Error::new(std::io::ErrorKind::Other, \"timer callback is not callable\").into()) }} }}"
        ))))
    }

    /// Render a direct call to a statically-typed timer callback.
    ///
    /// The forwarded argument vector (`smelt_timer_args`, present only when the
    /// timer call has trailing `...args`) is adapted to the callback's declared
    /// parameters: a rest parameter receives the remaining arguments as a list,
    /// and each fixed parameter receives one positional argument (defaulting to
    /// `undefined` when absent). The callback result is discarded and mapped to
    /// the `Result<(), _>` shape the timer runtime expects.
    fn timer_typed_callback_call_expr(
        &self,
        function: &FunctionType,
        extra: Option<&Operand>,
    ) -> Result<RustExpr, EmitError> {
        let unknown_ty = self.type_id(Type::Unknown)?;
        let unknown_list_ty = self.type_id(Type::List(unknown_ty))?;
        let args_source = if extra.is_some() {
            RustExpr::path("smelt_timer_args")
        } else {
            RustExpr::path("smelt_timer_args_empty")
        };
        let prelude = if extra.is_some() {
            String::new()
        } else {
            self.carrier_expr(
                self.carrier()?,
                &RustExpr::loose("let smelt_timer_args_empty: Vec<SmeltUnknown> = Vec::new(); "),
            )
            .into_string()
        };
        // The fully-erased `(...args: unknown[]) => unknown` callback lowers to a
        // `SmeltErasedFunction` struct rather than a bare `dyn Fn`, and is
        // invoked through its inherent `.call(...)` method (see the runtime
        // prelude). The forwarded argument vector is passed straight through.
        if self.is_erased_unknown_rest_function(function) && !function.may_throw {
            let call = format!(
                "smelt_timer_callback.call({args_source})",
                args_source = args_source.cloned_value().tight()
            );
            return Ok(RustExpr::atom(format!(
                "{{ {prelude}let _ = {call}; Ok::<(), {ERROR_BOX}>(()) }}"
            )));
        }
        let mut call_args = Vec::new();
        for (index, param) in function.params.iter().enumerate() {
            if function.rest == Some(index) {
                let rest_text = RustExpr::atom(format!(
                    "SmeltList::from({args_source}.iter().skip({index}).cloned().collect::<Vec<_>>())",
                    args_source = args_source.tight()
                ));
                call_args.push(self.rendered_at_type(
                    &rest_text,
                    unknown_list_ty,
                    *param,
                    &self.render_scope(),
                )?);
            } else {
                let arg_text = args_source
                    .postfix(self.carrier_format(
                        self.carrier()?,
                        format_args!(".get({index}).cloned().unwrap_or(SmeltUnknown::Undefined)"),
                    ))
                    .owned();
                let rendered =
                    self.rendered_at_type(&arg_text, unknown_ty, *param, &self.render_scope())?;
                // The callback takes this parameter by shared reference; the
                // converted value is a temporary living to the end of the call.
                call_args.push(
                    if self.callback_param_is_shared_reference(function, index, *param) {
                        rendered.lent()
                    } else {
                        rendered
                    },
                );
            }
        }
        let call = format!("(smelt_timer_callback)({})", call_args.join(", "));
        if self.function_value_call_is_fallible(function) {
            Ok(RustExpr::atom(format!(
                "{{ {prelude}({call}).map(|_| ()) }}"
            )))
        } else {
            Ok(RustExpr::atom(format!(
                "{{ {prelude}let _ = {call}; Ok::<(), {ERROR_BOX}>(()) }}"
            )))
        }
    }

    /// Render the `let smelt_timer_args = ...;` prelude for forwarded timer
    /// arguments, or an empty string when the timer call has no extras.
    fn timer_extra_args_binding(&self, extra: Option<&Operand>) -> Result<String, EmitError> {
        let Some(extra_operand) = extra else {
            return Ok(String::new());
        };
        let unknown_ty = self.type_id(Type::Unknown)?;
        let args_ty = self.type_id(Type::List(unknown_ty))?;
        Ok(self.carrier_format(
            self.carrier()?,
            format_args!(
                "let smelt_timer_args: Vec<SmeltUnknown> = {}.iter().cloned().collect(); ",
                list_read_expr(&self.value_at_type(extra_operand, args_ty)?).tight()
            ),
        ))
    }

    /// Whether awaiting this operand yields an erased value that may itself be a
    /// `SmeltUnknown::Promise` (i.e. the future's `Output` is `Unknown`), so its
    /// awaited result needs flattening through `smelt_await_flatten`.
    fn awaited_operand_is_erased(&self, operand: &Operand) -> bool {
        self.operand_ty(operand)
            .is_ok_and(|ty| self.is_erased_future_type(ty))
    }

    /// Whether `ty` is a future whose awaited value is `unknown`.
    fn is_erased_future_type(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(Type::Future(output)) if self.mir.types.get(*output) == Some(&Type::Unknown)
        )
    }

    /// Whether `ty` is a list of `unknown` elements.
    pub(super) fn is_unknown_list_type(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(Type::List(item)) if self.mir.types.get(*item) == Some(&Type::Unknown)
        )
    }

    /// Return the future item type when the operand is a list of futures.
    ///
    /// `Promise.all`-style async ops accept a `List<Future<_>>` operand; this
    /// resolves that operand's element type so callers can inspect the awaited
    /// output shape. Returns `None` when the operand is not a list of futures.
    fn async_list_operand_item_type(&self, operand: &Operand) -> Result<Option<TypeId>, EmitError> {
        let operand_ty = self.operand_ty(operand)?;
        let Some(Type::List(item_ty)) = self.mir.types.get(operand_ty) else {
            return Ok(None);
        };
        if matches!(self.mir.types.get(*item_ty), Some(Type::Future(_))) {
            Ok(Some(*item_ty))
        } else {
            Ok(None)
        }
    }

    /// How a `then`, `catch` or `finally` calls a handler of type `ty`.
    fn promise_handler(&self, ty: TypeId) -> Handler<'_> {
        let (mut held, mut absences) = (ty, 0_usize);
        while let Some(Type::Optional(inner, _)) = self.mir.types.get(held) {
            (held, absences) = (*inner, absences.saturating_add(1));
        }
        match self.mir.types.get(held) {
            Some(Type::Function(function)) => Handler::Typed { function, absences },
            Some(Type::None(_)) => Handler::Absent,
            _ => Handler::Untyped,
        }
    }

    /// What a reaction does with a settled promise: `handler`, held as
    /// `handler_text`, called with `given`, and its answer as the `output_ty` the
    /// new promise settles with. JavaScript ignores a handler that is no
    /// function: then the reaction answers `passed`, a `Result`.
    fn promise_reaction(
        &self,
        (handler, handler_text): (&Operand, &str),
        (given, given_ty): (&RustExpr, TypeId),
        output_ty: TypeId,
        passed: &str,
    ) -> Result<String, EmitError> {
        let ty = self.operand_ty(handler)?;
        let answered = |settle: &str, settled_ty| -> Result<String, EmitError> {
            let output = self.rendered_at_type(
                &RustExpr::path("smelt_callback_value"),
                settled_ty,
                output_ty,
                &self.render_scope(),
            )?;
            Ok(format!(
                "{settle} Ok::<_, {ERROR_BOX}>({})",
                output.delimited()
            ))
        };
        match self.promise_handler(ty) {
            Handler::Typed { function, absences } => {
                let argument = self.promised_argument(function, given, given_ty)?;
                let called = if absences == 0 {
                    handler_text
                } else {
                    "smelt_handler"
                };
                let invocation = self.promise_callback_invocation(
                    function,
                    &RustExpr::opaque(called),
                    &argument,
                )?;
                let (settle, settled_ty) = self.promise_callback_settle(function, &invocation);
                let answer = answered(&settle, settled_ty)?;
                Ok(if absences == 0 {
                    answer
                } else {
                    format!(
                        "match {handler_text} {{ {present} => {{ {answer} }} _ => {passed} }}",
                        present = present_pattern(absences),
                    )
                })
            }
            Handler::Untyped => {
                let argument = self.erase_rendered(given, given_ty)?;
                let answer = answered(
                    &self.untyped_handler_call(&argument)?,
                    self.type_id(Type::Unknown)?,
                )?;
                Ok(format!(
                    "match smelt_erased_callable(&{handler}) {{ Some(smelt_handler) => {{ {answer} }} None => {passed} }}",
                    handler = self.untyped_handler(handler_text, ty)?.tight(),
                ))
            }
            Handler::Absent => Ok(passed.to_owned()),
        }
    }

    /// The handler `text` of type `ty` as an untyped value.
    fn untyped_handler(&self, text: &str, ty: TypeId) -> Result<RustExpr, EmitError> {
        let handler = RustExpr::path(text);
        if self.mir.types.get(ty) == Some(&Type::Unknown) {
            return Ok(handler);
        }
        self.erase_rendered(&handler, ty)
    }

    /// The call of the untyped function `smelt_handler`: the promise takes the
    /// state of one it answers, and is rejected with what it throws.
    fn untyped_handler_call(&self, given: &RustExpr) -> Result<String, EmitError> {
        Ok(self.carrier_format(
            self.carrier()?,
            format_args!(
                "let smelt_callback_value = smelt_await_flatten((smelt_handler)(vec![{given}])?).await?;",
                given = given.delimited()
            ),
        ))
    }

    /// The call of the handler `callback_text`, of type `function`, with `arg_expr`.
    fn promise_callback_invocation(
        &self,
        function: &FunctionType,
        callback_text: &RustExpr,
        arg_expr: &RustExpr,
    ) -> Result<String, EmitError> {
        if self.is_erased_unknown_rest_function(function) && !function.may_throw {
            return Ok(self.carrier_format(self.carrier()?, format_args!(
                "({callback_text}).call(vec![IntoSmeltUnknown::into_smelt_unknown({arg_expr})])", callback_text = callback_text.delimited(), arg_expr = arg_expr.delimited()
            )));
        }
        // JavaScript `.then(cb)`/`.catch(cb)` always invoke the continuation
        // with the resolved value (or rejection reason), but a 0-arity source
        // callback declares no parameter to receive it. Adapt to the callback's
        // declared arity: a statically-typed closure with no parameters and no
        // rest must be called with no arguments, dropping the value, or Rust
        // reports E0057 (too many arguments).
        if function.rest.is_none() && function.params.is_empty() {
            return Ok(format!(
                "({{ let _ = {arg_expr}; ({callback_text})() }})",
                arg_expr = arg_expr.delimited(),
                callback_text = callback_text.delimited()
            ));
        }
        // The continuation's declared parameter may be by shared reference
        // (`callback_param_is_shared_reference`); `arg_expr` is an owned
        // erased value, so borrow the temporary at the call.
        if let Some(param_ty) = function.params.first().copied() {
            let arg_text = self.callback_call_arg_expr(function, 0, param_ty, arg_expr);
            return Ok(format!(
                "({callback_text})({arg_text})",
                callback_text = callback_text.delimited(),
                arg_text = arg_text.delimited()
            ));
        }
        Ok(format!(
            "({callback_text})({arg_expr})",
            callback_text = callback_text.delimited(),
            arg_expr = arg_expr.delimited()
        ))
    }

    /// Bind a `.then`/`.catch` continuation's settled value as
    /// `smelt_callback_value`, returning that statement and the value's type.
    ///
    /// The statement runs inside the `async move` block the continuation's
    /// promise is built from, whose error channel IS that promise's rejection.
    /// Two continuation shapes need unwrapping there:
    ///
    /// * A handler returning a promise is flattened (`.await?`), so neither
    ///   method answers `Promise<Promise<T>>`.
    /// * A THROWING handler (`may_throw`, emitted as a function returning
    ///   `Result<T, Box<dyn Error>>`) propagates its error with `?`: in
    ///   JavaScript a `then`/`catch` handler that throws rejects the promise the
    ///   call returns (`p.catch(e => { if (!ok(e)) throw e; ... })` rethrows).
    ///   Binding the bare `Result` instead settled the promise with a
    ///   `Result<Result<T, _>, _>`, which does not type-check.
    fn promise_callback_settle(
        &self,
        function: &FunctionType,
        invocation: &str,
    ) -> (String, TypeId) {
        let callback_return_ty = function.return_ty;
        match self.mir.types.get(callback_return_ty) {
            Some(Type::Future(item)) => (
                format!("let smelt_callback_value = {invocation}.await?;"),
                *item,
            ),
            _ if function.may_throw => (
                format!("let smelt_callback_value = {invocation}?;"),
                callback_return_ty,
            ),
            _ => (
                format!("let smelt_callback_value = {invocation};"),
                callback_return_ty,
            ),
        }
    }

    /// Hoist a `.then`/`.catch` callback out of the `Box::pin(async move { .. })`
    /// block it is invoked in.
    ///
    /// An `async move` block captures every referenced outer binding by move, so
    /// a callback that names a live outer variable would be consumed by the
    /// future even though JavaScript's `.then(cb)`/`.catch(cb)` do not consume
    /// `cb`. Returns a `(prelude, callback_expr)` pair: for a
    /// place-based callback the prelude binds a clone in an enclosing block and
    /// the future moves that clone; an inline callback (a literal closure) is not
    /// live afterward and is left in place with an empty prelude.
    fn promise_callback_hoist(&self, callback: &Operand) -> Result<(String, String), EmitError> {
        self.promise_callback_hoist_as(callback, "smelt_promise_callback")
    }

    /// [`Self::promise_callback_hoist`] under a caller-chosen binding, for an
    /// operation holding more than one callback.
    fn promise_callback_hoist_as(
        &self,
        callback: &Operand,
        binding: &str,
    ) -> Result<(String, String), EmitError> {
        let callback_text = self.operand_expr(callback)?;
        if matches!(callback, Operand::Copy(_) | Operand::Move(_)) {
            Ok((
                format!(
                    "let {binding} = {callback}; ",
                    callback = callback_text.cloned_value().delimited()
                ),
                binding.to_owned(),
            ))
        } else {
            Ok((String::new(), callback_text.into_string()))
        }
    }

    /// Wrap a generated native `async fn` call in Smelt's stable future ABI.
    ///
    /// Rust evaluates an `async fn` call as an anonymous `impl Future`, while
    /// MIR `Type::Future(T)` is emitted as `SmeltFuture<T>`. Materializing the
    /// wrapper at call destinations keeps free async functions compatible with
    /// closure temporaries, adapters, and values that escape before an await.
    /// The wrapper starts the call as a job and runs it to its first
    /// suspension now (`SmeltFuture::from_future_primed`): calling an async
    /// function runs its body synchronously up to the first `await`, as in
    /// JavaScript, whether or not anything awaits the result.
    ///
    /// Only callees that are themselves emitted as a real Rust `async fn` yield
    /// an `impl Future` needing this wrapper: free functions (`HirOrigin::Body`)
    /// and static methods (`ClassStaticMethod`). An async *instance* method is
    /// emitted as a synchronous `fn(&self, ..) -> SmeltFuture<T>` whose body
    /// runs inside a moved `async` block (see `emit_async_method_owned_self_body`),
    /// so its call already produces a `SmeltFuture<T>`. Wrapping that again in
    /// `SmeltFuture::from_future(Box::pin(..))` fails to compile because
    /// `SmeltFuture<T>` is not a `Future` (E0277), so instance methods are
    /// excluded here and their call value passes through unchanged.
    pub(super) fn wrap_native_async_call_expr(
        &self,
        callee: &Callee,
        call_text: RustExpr,
    ) -> Result<RustExpr, EmitError> {
        let Callee::Static(func, _) = callee else {
            return Ok(call_text);
        };
        let function = self
            .mir
            .functions
            .get(id_index(func.0, "function index does not fit usize")?)
            .ok_or_else(|| EmitError::new("call references an unknown function"))?;
        if function.is_async
            && !function.is_generator
            && !matches!(function.origin, HirOrigin::ClassMethod { .. })
        {
            // JavaScript that calls Python starts the body, as it starts its own.
            let language = if self.function.language == smelt_hir::Language::Python {
                function.language
            } else {
                self.function.language
            };
            Ok(RustExpr::atom(format!(
                "{}(Box::pin({call_text}))",
                Self::called_body_constructor(language),
                call_text = call_text.delimited()
            )))
        } else {
            Ok(call_text)
        }
    }

    /// `await` of a value.
    pub(super) fn await_rvalue_expr(
        &self,
        operand: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if self
            .mir
            .types
            .get(self.operand_ty(operand)?)
            .is_some_and(Type::is_bare_absent)
        {
            return self.default_value(dest_ty);
        }
        let awaited = self.awaited(&self.await_operand_expr(operand)?);
        Ok(RustExpr::loose(format!("{}?", awaited.tight())))
    }

    /// A built-in async operation at its destination.
    pub(super) fn async_rvalue_expr(
        &self,
        op: smelt_hir::AsyncOp,
        args: &[Operand],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let text = self.async_op_expr(op, args, dest_ty)?;
        if matches!(op, smelt_hir::AsyncOp::Sleep)
            && let Some(Type::Future(item)) = self.mir.types.get(dest_ty)
            && self
                .mir
                .types
                .get(*item)
                .is_none_or(|ty| !ty.is_bare_absent())
        {
            return Ok(RustExpr::atom(format!(
                "SmeltFuture::from_future(Box::pin(async move {{ {text}.await?; Ok::<_, {ERROR_BOX}>({}) }}))",
                self.default_value(*item)?.delimited(),
                text = text.tight(),
            )));
        }
        Ok(text)
    }

    /// The awaited value of `future`, which stands in this function's body: a
    /// `Result`. Python and JavaScript start and resume what they await by
    /// different rules (`smelt-runtime`, `py_task.rs`).
    pub(super) fn awaited(&self, future: &RustExpr) -> RustExpr {
        if self.function.language == smelt_hir::Language::Python {
            RustExpr::chain(format!("{}.smelt_py_await().await", future.tight()))
        } else {
            RustExpr::chain(format!("{}.await", future.tight()))
        }
    }

    /// The constructor of what a call of this async function answers: in
    /// JavaScript its body starts at the call, in Python where it is awaited.
    pub(super) const fn called_body_constructor(language: smelt_hir::Language) -> &'static str {
        match language {
            smelt_hir::Language::Python => "smelt_py_coroutine",
            smelt_hir::Language::TypeScript => "SmeltFuture::from_future_primed",
        }
    }

    /// The future that is operand `index` of `args`.
    fn future_operand(&self, args: &[Operand], index: usize) -> Result<RustExpr, EmitError> {
        let future = args
            .get(index)
            .ok_or_else(|| EmitError::new("an async operation lacks its future operand"))?;
        self.await_operand_expr(future)
    }

    /// `asyncio.sleep`, whose answer is `None`.
    fn py_sleep_expr(&self, args: &[Operand], dest_ty: TypeId) -> Result<RustExpr, EmitError> {
        let [seconds] = args else {
            return Err(EmitError::new("asyncio.sleep requires a duration operand"));
        };
        let answer = match self.mir.types.get(dest_ty) {
            Some(Type::Future(item)) => self.default_value(*item)?,
            _ => RustExpr::atom("()"),
        };
        Ok(RustExpr::atom(format!(
            "smelt_py_sleep({}, {})",
            self.operand_expr(seconds)?.delimited(),
            answer.delimited()
        )))
    }

    /// `asyncio.gather`: every coroutine becomes a task now, and the answer is
    /// read once they all ended. `keeps_errors` is `return_exceptions=True`.
    fn py_gather_expr(
        &self,
        args: &[Operand],
        dest_ty: TypeId,
        keeps_errors: bool,
    ) -> Result<RustExpr, EmitError> {
        let Some(&Type::Future(output)) = self.mir.types.get(dest_ty) else {
            return Err(EmitError::new("asyncio.gather must answer a future"));
        };
        // One list of futures (`gather(*futures)`).
        if let [packed] = args
            && let Some(future) = self.async_list_operand_item_type(packed)?
        {
            let Some(&Type::List(item)) = self.mir.types.get(output) else {
                return Err(EmitError::new(
                    "asyncio.gather of a list must answer a list",
                ));
            };
            let answer =
                self.gathered_answer(&RustExpr::path("smelt_child"), future, item, keeps_errors)?;
            return Ok(RustExpr::atom(format!(
                "{{ let smelt_children: Vec<_> = IntoIterator::into_iter({list}).map(SmeltFuture::smelt_py_ensure).collect(); smelt_py_gather(smelt_children.iter().map(|smelt_child| ::std::rc::Rc::new(smelt_child.clone()) as ::std::rc::Rc<dyn SmeltPyAwaited>).collect(), {keeps_errors}, move || Ok(SmeltList::from(smelt_children.iter().map(|smelt_child| Ok({answer})).collect::<Result<Vec<_>, {ERROR_BOX}>>()?))) }}",
                list = self.await_operand_expr(packed)?.delimited(),
                answer = answer.delimited(),
            )));
        }
        let (is_list, items) = match self.mir.types.get(output) {
            Some(Type::List(item)) => (true, vec![*item; args.len()]),
            Some(Type::Tuple(items)) => (false, items.clone()),
            _ => {
                return Err(EmitError::new(
                    "asyncio.gather must answer a list or a tuple",
                ));
            }
        };
        let mut children = String::new();
        let mut handles = Vec::new();
        let mut answers = Vec::new();
        for (index, (arg, item)) in args.iter().zip(items).enumerate() {
            let child = RustExpr::path(format!("smelt_child_{index}"));
            let future = match arg {
                Operand::Copy(_) => self.await_operand_expr(arg)?.cloned_value(),
                Operand::Move(_) | Operand::Const(_) => self.await_operand_expr(arg)?,
            };
            children.push_str(&format!(
                "let {} = {}.smelt_py_ensure(); ",
                child.delimited(),
                future.tight()
            ));
            handles.push(format!(
                "::std::rc::Rc::new({}) as ::std::rc::Rc<dyn SmeltPyAwaited>",
                child.cloned_value().delimited()
            ));
            answers.push(
                self.gathered_answer(&child, self.operand_ty(arg)?, item, keeps_errors)?
                    .into_string(),
            );
        }
        let answer = match (is_list, answers.as_slice()) {
            (true, _) => format!("SmeltList::from(::std::vec![{}])", answers.join(", ")),
            (false, []) => "()".to_owned(),
            (false, _) => format!("({},)", answers.join(", ")),
        };
        Ok(RustExpr::atom(format!(
            "{{ {children}smelt_py_gather(::std::vec![{handles}], {keeps_errors}, move || Ok({answer})) }}",
            handles = handles.join(", "),
        )))
    }

    /// What `child`, a future of type `future` that ended, adds to the answer of
    /// a gather as an `item`: its value, or its exception where that is kept.
    fn gathered_answer(
        &self,
        child: &RustExpr,
        future: TypeId,
        item: TypeId,
        keeps_errors: bool,
    ) -> Result<RustExpr, EmitError> {
        let Some(&Type::Future(settled)) = self.mir.types.get(future) else {
            return Err(EmitError::new("asyncio.gather needs futures"));
        };
        let result = format!("{}.smelt_py_result()", child.tight());
        let scope = self.render_scope();
        if !keeps_errors {
            return self.rendered_at_type(
                &RustExpr::chain(format!("{result}?")),
                settled,
                item,
                &scope,
            );
        }
        let value = self.rendered_at_type(&RustExpr::path("smelt_value"), settled, item, &scope)?;
        let (present, ..) = smelt_hir::type_normalize::peel_optional(&self.mir.types, item);
        let exception = self
            .concrete_union_members(present)
            .map_or_else(|| vec![present], <[TypeId]>::to_vec)
            .into_iter()
            .find(|member| self.is_py_exception_type(*member))
            .ok_or_else(|| EmitError::new("a gather that keeps exceptions must answer them"))?;
        let error = self.rendered_at_type(
            &RustExpr::atom("SmeltPyException::from_error(&*smelt_error)"),
            exception,
            item,
            &scope,
        )?;
        Ok(RustExpr::atom(format!(
            "match {result} {{ Ok(smelt_value) => {}, Err(smelt_error) => {} }}",
            value.delimited(),
            error.delimited()
        )))
    }

    /// `Promise.all` and `Promise.allSettled`.
    fn promise_all_expr(&self, args: &[Operand]) -> Result<RustExpr, EmitError> {
        if let [arg] = args
            && let Some(item_ty) = self.async_list_operand_item_type(arg)?
        {
            let list = self.await_operand_expr(arg)?;
            // When the futures resolve to erased values, each settled
            // value may itself be a `SmeltUnknown::Promise` (an `async`
            // function that returns a `Promise`). Collect every future
            // first — so funnel/batch schedulers observe all requests
            // before any is driven — then flatten each erased promise to
            // its resolved value.
            let item_is_erased = self.is_erased_future_type(item_ty);
            if item_is_erased {
                return Ok(RustExpr::atom(format!(
                    "{{ let __smelt_inputs: Vec<_> = IntoIterator::into_iter({list}).map(SmeltFuture::smelt_observed).collect(); SmeltFuture::from_combinator(Box::pin(async move {{ let mut __smelt_pending = Vec::new(); for __smelt_future in __smelt_inputs {{ __smelt_pending.push(__smelt_future.await?); }} let mut __smelt_values = Vec::with_capacity(__smelt_pending.len()); for __smelt_value in __smelt_pending {{ __smelt_values.push(smelt_await_flatten(__smelt_value).await?); }} Ok::<_, {ERROR_BOX}>(SmeltList::from(__smelt_values)) }})) }}",
                    list = list.delimited()
                )));
            }
            return Ok(RustExpr::atom(format!(
                "{{ let __smelt_inputs: Vec<_> = IntoIterator::into_iter({list}).map(SmeltFuture::smelt_observed).collect(); SmeltFuture::from_combinator(Box::pin(async move {{ let mut __smelt_values = Vec::new(); for __smelt_future in __smelt_inputs {{ __smelt_values.push(__smelt_future.await?); }} Ok::<_, {ERROR_BOX}>(SmeltList::from(__smelt_values)) }})) }}",
                list = list.delimited()
            )));
        }
        let (hoisted, rendered_args) = self.hoisted_awaited_operands(args, true)?;
        // Per-element: an awaited erased value may settle to a nested
        // `SmeltUnknown::Promise` (an `async` fn returning a `Promise`),
        // so flatten those. `tokio::join!` still polls every future first,
        // so funnel/batch schedulers observe all requests before any
        // flattened element drives the scheduler.
        let erased: Vec<bool> = args
            .iter()
            .map(|arg| self.awaited_operand_is_erased(arg))
            .collect();
        let flatten = |slot: String, is_erased: bool| {
            if is_erased {
                format!("smelt_await_flatten({slot}?).await?")
            } else {
                format!("{slot}?")
            }
        };
        let body = match rendered_args.as_slice() {
            [] => "()".to_owned(),
            [single] => {
                let value = flatten(
                    format!("{single}.await", single = single.tight()),
                    erased.first().copied().unwrap_or(false),
                );
                format!("({value},)")
            }
            _ => {
                // `biased;`: each wake polls the branches in argument order.
                // The default rotates the first branch per poll for fairness,
                // so two tasks resuming at the same `await` ran in a
                // different order than Python's FIFO event loop (and than
                // JavaScript's microtask queue) runs them.
                let joined = format!("tokio::join!(biased; {})", rendered_args.join(", "));
                let values = (0..rendered_args.len())
                    .map(|index| {
                        flatten(
                            format!("__smelt_joined.{index}"),
                            erased.get(index).copied().unwrap_or(false),
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("{{ let __smelt_joined = {joined}; ({values}) }}")
            }
        };
        Ok(RustExpr::atom(format!(
            "{{ {hoisted}SmeltFuture::from_combinator(Box::pin(async move {{ Ok::<_, {ERROR_BOX}>({body}) }})) }}"
        )))
    }

    /// `Promise.allSettled`: waits for every input and answers one settled
    /// record per input, in input order, whether it fulfilled or rejected.
    ///
    /// A rejection is an entry, never the combinator's own rejection, and
    /// awaiting the input handles it, so no input is reported unhandled. Each
    /// record is built by `smelt_settled_result` over the erased value, then
    /// converted to the entry type the frontend gave the call (the lowered
    /// `PromiseSettledResult<T>`), which is the erased carrier itself wherever
    /// that spelling lowers to it.
    fn promise_all_settled_expr(
        &self,
        args: &[Operand],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let Some(Type::Future(output_ty)) = self.mir.types.get(dest_ty) else {
            return Err(EmitError::new("Promise.allSettled must produce a future"));
        };
        let unknown = self.type_id(Type::Unknown)?;
        // One settled input, `smelt_settled` of item type `item_ty`, as the
        // entry type `entry_ty`.
        let entry =
            |future: &RustExpr, item_ty: TypeId, entry_ty: TypeId| -> Result<RustExpr, EmitError> {
                let erased = self.erase_rendered(&RustExpr::bound("smelt_value"), item_ty)?;
                let record = RustExpr::atom(format!(
                    "smelt_settled_result({future}.await.map(|smelt_value| {erased}))",
                    future = future.tight(),
                    erased = erased.delimited(),
                ));
                self.rendered_at_type(&record, unknown, entry_ty, &self.render_scope())
            };
        match self.mir.types.get(*output_ty) {
            Some(Type::List(entry_ty)) => {
                let [list] = args else {
                    return Err(EmitError::new(
                        "Promise.allSettled over a list takes one operand",
                    ));
                };
                let Some(future_ty) = self.async_list_operand_item_type(list)? else {
                    return Err(EmitError::new(
                        "Promise.allSettled expects a list of promises",
                    ));
                };
                let Some(Type::Future(item_ty)) = self.mir.types.get(future_ty) else {
                    return Err(EmitError::new(
                        "Promise.allSettled expects a list of promises",
                    ));
                };
                let value = entry(&RustExpr::path("smelt_future"), *item_ty, *entry_ty)?;
                Ok(RustExpr::atom(format!(
                    "{{ let smelt_inputs: Vec<_> = IntoIterator::into_iter({list}).map(SmeltFuture::smelt_observed).collect(); SmeltFuture::from_combinator(Box::pin(async move {{ let mut smelt_entries = Vec::new(); for smelt_future in smelt_inputs {{ smelt_entries.push({value}); }} Ok::<_, {ERROR_BOX}>(SmeltList::from(smelt_entries)) }})) }}",
                    list = self.await_operand_expr(list)?.delimited(),
                    value = value.delimited(),
                )))
            }
            Some(Type::Tuple(entry_tys)) => {
                let (hoisted, awaited) = self.hoisted_awaited_operands(args, true)?;
                let values = args
                    .iter()
                    .zip(&awaited)
                    .zip(entry_tys)
                    .map(|((arg, future), entry_ty)| {
                        let Some(Type::Future(item_ty)) = self.mir.types.get(self.operand_ty(arg)?)
                        else {
                            return Err(EmitError::new(
                                "Promise.allSettled entries must be promises",
                            ));
                        };
                        Ok(entry(future, *item_ty, *entry_ty)?.into_string())
                    })
                    .collect::<Result<Vec<_>, EmitError>>()?;
                let tuple = match values.as_slice() {
                    [single] => format!("({single},)"),
                    _ => format!("({})", values.join(", ")),
                };
                Ok(RustExpr::atom(format!(
                    "{{ {hoisted}SmeltFuture::from_combinator(Box::pin(async move {{ Ok::<_, {ERROR_BOX}>({tuple}) }})) }}"
                )))
            }
            _ => Err(EmitError::new(
                "Promise.allSettled must produce a tuple or a list",
            )),
        }
    }

    /// The operands of a combinator (`Promise.race`, `Promise.all`), each
    /// bound to a local BEFORE the `async move` block that awaits them.
    ///
    /// A promise may be raced or collected and then awaited again (MIR keeps a
    /// `Copy` operand exactly where a later use exists), so a copied operand is
    /// bound to a handle clone of the same shared promise; cloning it inside
    /// the block would come too late, since `async move` has already captured,
    /// and so moved, the variable it clones. The last use moves it. Returns the
    /// bindings and the local each operand is then read through.
    ///
    /// `observe` marks each input handled from the call on
    /// (`SmeltFuture::smelt_observed`), as `Promise.all`/`allSettled` react
    /// to every input when called; the race helpers register their own
    /// reactions.
    fn hoisted_awaited_operands(
        &self,
        args: &[Operand],
        observe: bool,
    ) -> Result<(String, Vec<RustExpr>), EmitError> {
        let mut prelude = String::new();
        let mut locals = Vec::new();
        for (index, arg) in args.iter().enumerate() {
            let rendered = match arg {
                Operand::Copy(_) => self.await_operand_expr(arg)?.cloned_value(),
                // A move is the last use, and a constant owns no handle.
                Operand::Move(_) | Operand::Const(_) => self.await_operand_expr(arg)?,
            };
            let input = if observe {
                RustExpr::atom(format!("{}.smelt_observed()", rendered.tight()))
            } else {
                rendered
            };
            prelude.push_str(&format!(
                "let smelt_awaited_{index} = {input}; ",
                input = input.delimited()
            ));
            locals.push(RustExpr::path(format!("smelt_awaited_{index}")));
        }
        Ok((prelude, locals))
    }

    /// `Promise.race`.
    /// `Promise.race` and `Promise.any` (`combinator`, the runtime helper):
    /// both settle at the combinator's own item type, so each entry is
    /// converted as it settles.
    fn promise_race_expr(
        &self,
        args: &[Operand],
        dest_ty: TypeId,
        combinator: &str,
    ) -> Result<RustExpr, EmitError> {
        // `Promise.race([a, b])` settles with whichever racer wins, so its
        // result is `Promise<A | B>`: every racer settles AT the race's own
        // item type. A racer of another item type (`Promise<void>` against
        // `Promise<unknown>`, `Promise<string>` against `Promise<number>`) is
        // converted as it settles; one already at the item type races as is.
        let output_ty = match self.mir.types.get(dest_ty) {
            Some(Type::Future(item)) => Some(*item),
            _ => None,
        };
        // An array of promises has one item type, which is the race's.
        if let [arg] = args
            && self.async_list_operand_item_type(arg)?.is_some()
        {
            let racers = self.await_operand_expr(arg)?;
            return Ok(RustExpr::atom(format!(
                "{combinator}(IntoIterator::into_iter({}).collect())",
                racers.delimited()
            )));
        }
        let (hoisted, awaited) = self.hoisted_awaited_operands(args, false)?;
        let rendered_args = args
            .iter()
            .zip(awaited)
            .map(|(arg, future)| {
                let racer_ty = match self.mir.types.get(self.operand_ty(arg)?) {
                    Some(Type::Future(item)) => Some(*item),
                    _ => None,
                };
                match (racer_ty, output_ty) {
                    // A `Promise<never>` racer (a timeout that only rejects)
                    // never settles with a value, so it needs no conversion:
                    // it races its rejection and nothing else.
                    (Some(never_ty), Some(_))
                        if matches!(self.mir.types.get(never_ty), Some(Type::Never)) =>
                    {
                        Ok(RustExpr::atom(format!(
                            "SmeltFuture::from_future(Box::pin(async move {{ let _ = {future}.await?; Ok(::std::unreachable!(\"a promise of `never` settled with a value\")) }}))",
                            future = future.tight(),
                        )))
                    }
                    (Some(from_ty), Some(to_ty)) if from_ty != to_ty => {
                        let settled = self.rendered_at_type(
                            &RustExpr::path("smelt_raced"),
                            from_ty,
                            to_ty,
                            &self.render_scope(),
                        )?;
                        Ok(RustExpr::atom(format!(
                            "SmeltFuture::from_future(Box::pin(async move {{ let smelt_raced = {future}.await?; Ok::<_, {ERROR_BOX}>({settled}) }}))",
                            future = future.tight(),
                            settled = settled.delimited(),
                        )))
                    }
                    _ => Ok(future),
                }
            })
            .collect::<Result<Vec<_>, EmitError>>()?;
        if rendered_args.is_empty() {
            return Err(EmitError::new(
                "async race requires at least one future operand",
            ));
        }
        // Every racer keeps running on its own, as a JavaScript promise runs
        // whether or not a race watches it: `smelt_promise_race` registers a
        // reaction on each, and the first racer to settle settles the race
        // (its reaction runs first in the job queue). A racer of another item
        // type is converted as it settles.
        let racers = rendered_args
            .iter()
            .map(RustExpr::delimited)
            .collect::<Vec<_>>()
            .join(", ");
        Ok(RustExpr::atom(format!(
            "{{ {hoisted}{combinator}(::std::vec![{racers}]) }}",
        )))
    }

    /// A timed suspension.
    fn sleep_expr(&self, args: &[Operand]) -> Result<RustExpr, EmitError> {
        let Some(duration) = args.first() else {
            return Err(EmitError::new("async sleep requires a duration operand"));
        };
        Ok(RustExpr::atom(format!(
            "SmeltFuture::from_future(Box::pin(async move {{ {sleep_ms}({} as f64).await; Ok::<_, {ERROR_BOX}>(()) }}))",
            self.operand_expr(duration)?.as_cast_operand(),
            sleep_ms = smelt_stdlib::runtime_symbols::timers::SLEEP_MS,
        )))
    }

    /// `Promise.resolve`.
    fn promise_resolve_expr(
        &self,
        args: &[Operand],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        // `Promise.resolve(v)`: a future settled with the operand now, so a
        // reaction on it is queued at once; an `await` of it yields one
        // job turn, as every `await` does. The value is rendered at the future's own item type so
        // the emitted `Ok(..)` agrees with the declared `SmeltFuture<T>`;
        // with no operand (`Promise.resolve()`) the item type is unit.
        let Some(duration) = args.first() else {
            return Err(EmitError::new("async resolve requires a duration operand"));
        };
        // The zero duration was the microtask tick the old lowering slept;
        // every `await` now takes that tick itself.
        let _ = duration;
        let value_text = match args.get(1) {
            Some(value) => {
                let Some(Type::Future(item_ty)) = self.mir.types.get(dest_ty) else {
                    return Err(EmitError::new("async resolve must produce a future type"));
                };
                self.value_at_type(value, *item_ty)?
            }
            None => RustExpr::unit(),
        };
        Ok(RustExpr::atom(format!(
            "SmeltFuture::resolved({value_text})",
            value_text = value_text.delimited(),
        )))
    }

    /// `Promise.reject`.
    fn promise_reject_expr(&self, args: &[Operand]) -> Result<RustExpr, EmitError> {
        // `Promise.reject(reason)`: a promise rejected now, in the error
        // channel with the reason unchanged (an `await` of it takes its tick
        // as every `await` does, and an unhandled one is reported). The reason takes
        // the same `throw` path a `throw` statement takes, so a non-Error
        // reason keeps its own properties (JavaScript rejects with any
        // value) and a program with no erased values keeps the plain
        // string error form.
        let Some(duration) = args.first() else {
            return Err(EmitError::new("async reject requires a duration operand"));
        };
        let _ = duration;
        let payload = match args.get(1) {
            Some(reason) => self.thrown_payload_expr(reason)?,
            None => self.undefined_thrown_payload_expr(),
        };
        Ok(RustExpr::atom(format!(
            "SmeltFuture::rejected(&*{payload})",
            payload = payload.tight(),
        )))
    }

    /// `setTimeout`.
    fn set_timeout_expr(&self, args: &[Operand]) -> Result<RustExpr, EmitError> {
        let [callback, duration, extra @ ..] = args else {
            return Err(EmitError::new(
                "setTimeout requires callback and duration operands",
            ));
        };
        let callback_text = self.operand_expr(callback)?;
        let callback_call = self.timer_callback_call_expr(callback, extra.first())?;
        let extra_binding = self.timer_extra_args_binding(extra.first())?;
        Ok(RustExpr::atom(format!(
            "{{ let smelt_timer_callback = {callback_text}; {extra_binding}{set_timeout}(::std::rc::Rc::new(::std::cell::RefCell::new(move || {{ {callback_call} }})), {} as f64) }}",
            self.value_at_type(duration, self.type_id(Type::Float)?)?
                .as_cast_operand(),
            set_timeout = smelt_stdlib::runtime_symbols::timers::SET_TIMEOUT,
            callback_text = callback_text.cloned_value().tight(),
            callback_call = callback_call.delimited(),
        )))
    }

    /// `setInterval`.
    fn set_interval_expr(&self, args: &[Operand]) -> Result<RustExpr, EmitError> {
        // `setInterval(callback, period)` shares the timer-callback shape
        // with `setTimeout`: the only difference is that the runtime helper
        // re-arms the timer after each fire (see `smelt_set_interval`). The
        // callback-invocation snippet is identical to the timeout case.
        let [callback, duration, extra @ ..] = args else {
            return Err(EmitError::new(
                "setInterval requires callback and period operands",
            ));
        };
        let callback_text = self.operand_expr(callback)?;
        let callback_call = self.timer_callback_call_expr(callback, extra.first())?;
        let extra_binding = self.timer_extra_args_binding(extra.first())?;
        Ok(RustExpr::atom(format!(
            "{{ let smelt_timer_callback = {callback_text}; {extra_binding}{set_interval}(::std::rc::Rc::new(::std::cell::RefCell::new(move || {{ {callback_call} }})), {} as f64) }}",
            self.value_at_type(duration, self.type_id(Type::Float)?)?
                .as_cast_operand(),
            set_interval = smelt_stdlib::runtime_symbols::timers::SET_INTERVAL,
            callback_text = callback_text.cloned_value().tight(),
            callback_call = callback_call.delimited(),
        )))
    }

    /// `new Promise(executor)`.
    fn promise_constructor_expr(
        &self,
        args: &[Operand],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let [executor] = args else {
            return Err(EmitError::new("Promise requires an executor operand"));
        };
        let Some(&Type::Future(output_ty)) = self.mir.types.get(dest_ty) else {
            return Err(EmitError::new("Promise destination must be a future"));
        };
        let executor_text = self.operand_expr(executor)?;
        let direct_call = match self.mir.types.get(self.operand_ty(executor)?) {
            Some(Type::Function(function))
                if function.rest == Some(0) && function.params.len() == 1 =>
            {
                format!(
                    "({executor_text})(SmeltList::from(vec![smelt_resolve, smelt_reject]));",
                    executor_text = executor_text.delimited()
                )
            }
            // An executor that declares no parameters (e.g.
            // `new Promise(() => {})`) ignores both callbacks; calling it
            // with either would be an arity error, so invoke it with no
            // arguments and let both callbacks stay unused.
            Some(Type::Function(function))
                if function.rest.is_none() && function.params.is_empty() =>
            {
                format!(
                    "let _ = &smelt_resolve; let _ = &smelt_reject; ({executor_text})();",
                    executor_text = executor_text.delimited()
                )
            }
            // An executor that only declares `resolve` (e.g.
            // `new Promise(resolve => …)`) is a 1-arg closure; calling it
            // with both callbacks would be an arity error, so pass only
            // `resolve` and let `smelt_reject` stay unused.
            Some(Type::Function(function))
                if function.rest.is_none() && function.params.len() == 1 =>
            {
                format!(
                    "let _ = &smelt_reject; ({executor_text})(smelt_resolve);",
                    executor_text = executor_text.delimited()
                )
            }
            _ => format!(
                "({executor_text})(smelt_resolve, smelt_reject);",
                executor_text = executor_text.delimited()
            ),
        };
        // An `async` executor runs its first segment now; the rest has to stay
        // scheduled or a `resolve` after its first suspension never happens.
        let executor_is_async = matches!(
            self.mir.types.get(self.operand_ty(executor)?),
            Some(Type::Function(function))
                if function.is_async || matches!(self.mir.types.get(function.return_ty), Some(Type::Future(_)))
        );
        let executor_call = match direct_call.strip_suffix(';') {
            Some(call) if executor_is_async => format!(
                "{{ let smelt_executor_run = {{ {call} }}; smelt_spawn_promise_task(Box::pin(async move {{ let _ = smelt_executor_run.await; }})); }}"
            ),
            _ => direct_call,
        };
        let output_text = self.signature_type(output_ty)?;
        // `Promise<void>` still accepts an ignored optional value, but
        // a concrete `Promise<T>` exposes a typed resolver. Keeping the
        // resolver parameter at `T` lets named executors pass through
        // without erasing and reconstructing their argument.
        let resolve_input_ty = if self
            .mir
            .types
            .get(output_ty)
            .is_some_and(Type::is_bare_absent)
        {
            self.type_id(Type::Unknown)?
        } else {
            output_ty
        };
        let (resolve_input_text, resolve_source) =
            self.settler_parameter("smelt_value", resolve_input_ty)?;
        let resolve_value = self.rendered_at_type(
            &resolve_source,
            resolve_input_ty,
            output_ty,
            &self.render_scope(),
        )?;
        // `reject` takes what the executor says it passes on: `(reason: Error) => void`
        // is as common as the declared `(reason?: any) => void`.
        let unknown_ty = self.type_id(Type::Unknown)?;
        let reject_input_ty = match self.declared_settler(executor, 1)? {
            Some(FunctionType {
                rest: None, params, ..
            }) if let [input] = params[..] => input,
            _ => unknown_ty,
        };
        let (reject_input_text, reject_source) =
            self.settler_parameter("smelt_error", reject_input_ty)?;
        let reject_value = self.rendered_at_type(
            &reject_source,
            reject_input_ty,
            unknown_ty,
            &self.render_scope(),
        )?;
        let (resolve_answer_text, resolve_answer) = self.settler_answer(executor, 0)?;
        let (reject_answer_text, reject_answer) = self.settler_answer(executor, 1)?;
        // `reject(value)` is a `throw` that crosses a future boundary, so
        // it enters the error channel through the same payload-preserving
        // adapter as `Terminator::Throw` (see `crate::thrown`). The
        // rejection reason keeps its class, `name`, `message`, `cause` and
        // custom fields.
        Ok(RustExpr::atom(format!(
            "{{ let (smelt_promise, smelt_settle) = SmeltFuture::<{output_text}>::with_resolvers(); let smelt_resolve_result = smelt_settle.clone(); let smelt_reject_result = smelt_settle; let smelt_resolve: ::std::rc::Rc<dyn Fn({resolve_input_text}) -> {resolve_answer_text}> = ::std::rc::Rc::new(move |smelt_value: {resolve_input_text}| {{ smelt_resolve_result.smelt_settle(Ok({resolve_value}));{resolve_answer} }}); let smelt_reject: ::std::rc::Rc<dyn Fn({reject_input_text}) -> {reject_answer_text}> = ::std::rc::Rc::new(move |smelt_error: {reject_input_text}| {{ smelt_reject_result.smelt_settle_result(Err({throw_fn}({reject_value})));{reject_answer} }}); {executor_call} smelt_promise }}",
            throw_fn = crate::thrown::THROW_FN,
            resolve_value = resolve_value.delimited(),
            reject_value = reject_value.delimited(),
        )))
    }

    /// The type an executor declares the settling callback at `position` with: `resolve`
    /// is the first, `reject` the second.
    fn declared_settler(
        &self,
        executor: &Operand,
        position: usize,
    ) -> Result<Option<&FunctionType>, EmitError> {
        let types = &self.mir.types;
        let Some(Type::Function(declared)) = types.get(self.operand_ty(executor)?) else {
            return Ok(None);
        };
        if declared.rest.is_some() {
            return Ok(None);
        }
        let parameter = declared.params.get(position).and_then(|ty| types.get(*ty));
        Ok(match parameter {
            Some(Type::Function(settler)) => Some(settler),
            _ => None,
        })
    }

    /// The type of what the settling callback at `position` answers, and the `undefined`
    /// that ends its body: nothing where the executor declares no value of it.
    fn settler_answer(
        &self,
        executor: &Operand,
        position: usize,
    ) -> Result<(String, String), EmitError> {
        let Some(answer) = self
            .declared_settler(executor, position)?
            .map(|settler| settler.return_ty)
            .filter(|answer| !self.is_bare_absent(*answer))
        else {
            return Ok(("()".to_owned(), String::new()));
        };
        let value = self.absent_value_at(answer, smelt_hir::Absence::Undefined)?;
        Ok((
            self.signature_type(answer)?.into_string(),
            format!(" {}", value.delimited()),
        ))
    }

    /// How a synthesized settling callback spells its parameter `name` of type `input`, and the
    /// owned value its body reads. The spelling has to match the callback type the executor
    /// declares, which takes some types by shared reference.
    fn settler_parameter(
        &self,
        name: &'static str,
        input: TypeId,
    ) -> Result<(String, RustExpr), EmitError> {
        let text = self.signature_type(input)?;
        let value = RustExpr::path(name);
        Ok(
            if self.synthesized_callback_param_is_shared_reference(input) {
                (format!("&{text}"), value.cloned_value())
            } else {
                (text.into_string(), value)
            },
        )
    }

    /// `.then`.
    fn promise_then_expr(&self, args: &[Operand], dest_ty: TypeId) -> Result<RustExpr, EmitError> {
        let (future, callback, rejected) = match args {
            [future, callback] => (future, callback, None),
            [future, callback, rejected] => (future, callback, Some(rejected)),
            _ => {
                return Err(EmitError::new(
                    "Promise.then requires future and callback operands",
                ));
            }
        };
        let Some(Type::Future(value_ty)) = self.mir.types.get(self.operand_ty(future)?) else {
            return Err(EmitError::new("Promise.then receiver must be a future"));
        };
        let future_text = self.await_operand_expr(future)?;
        let (prelude, callback_expr) = self.promise_callback_hoist(callback)?;
        let Some(Type::Future(output_ty)) = self.mir.types.get(dest_ty) else {
            return Err(EmitError::new("Promise.then result must be a future"));
        };
        let value = RustExpr::path("smelt_value");
        let fulfilled = self.promise_reaction(
            (callback, &callback_expr),
            (&value, *value_ty),
            *output_ty,
            &self.passed_value(callback, *value_ty, *output_ty)?,
        )?;
        if let Some(on_rejected) = rejected {
            let (rejected_prelude, rejected_expr) =
                self.promise_callback_hoist_as(on_rejected, "smelt_promise_rejected")?;
            let recovered = self.promise_reaction(
                (on_rejected, &rejected_expr),
                (
                    &crate::thrown::thrown_value_expr(&RustExpr::path("smelt_error")),
                    self.type_id(Type::Unknown)?,
                ),
                *output_ty,
                "Err(smelt_error)",
            )?;
            return Ok(RustExpr::atom(format!(
                "{{ {prelude}{rejected_prelude}let smelt_reaction_source = {future_text}; let smelt_source = smelt_reaction_source.clone(); smelt_reaction_source.reaction(Box::pin(async move {{ match smelt_source.smelt_reaction_read().await {{ Ok(smelt_value) => {{ {fulfilled} }} Err(smelt_error) => {{ {recovered} }} }} }})) }}",
                future_text = future_text.tight(),
            )));
        }
        Ok(RustExpr::atom(format!(
            "{{ {prelude}let smelt_reaction_source = {future_text}; let smelt_source = smelt_reaction_source.clone(); smelt_reaction_source.reaction(Box::pin(async move {{ let smelt_value = smelt_source.smelt_reaction_read().await?; {fulfilled} }})) }}",
            future_text = future_text.tight(),
        )))
    }

    /// The value `smelt_value` of type `value_ty` as the `output_ty` a `then`
    /// settles with where `handler` is no function, for one that may be none.
    fn passed_value(
        &self,
        handler: &Operand,
        value_ty: TypeId,
        output_ty: TypeId,
    ) -> Result<String, EmitError> {
        if matches!(
            self.promise_handler(self.operand_ty(handler)?),
            Handler::Typed { absences: 0, .. }
        ) {
            return Ok(String::new());
        }
        let passed = self.rendered_at_type(
            &RustExpr::path("smelt_value"),
            value_ty,
            output_ty,
            &self.render_scope(),
        )?;
        Ok(format!("Ok::<_, {ERROR_BOX}>({})", passed.delimited()))
    }

    /// What a promise of a `value_ty` gives `function`: `value` as the type its
    /// parameter is declared with (`.then((user: unknown) => ..)`).
    fn promised_argument(
        &self,
        function: &FunctionType,
        value: &RustExpr,
        value_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        match function.params.first() {
            Some(parameter) if function.rest != Some(0) && *parameter != value_ty => {
                self.rendered_at_type(value, value_ty, *parameter, &self.render_scope())
            }
            _ => Ok(value.clone()),
        }
    }

    /// `.catch`: the promise settles with the receiver's value or the
    /// handler's, each rendered at the result's value type (`T | U` when
    /// they differ, see the frontend's `continuation_join`).
    fn promise_catch_expr(&self, args: &[Operand], dest_ty: TypeId) -> Result<RustExpr, EmitError> {
        let [future, callback] = args else {
            return Err(EmitError::new(
                "Promise.catch requires future and callback operands",
            ));
        };
        let Some(Type::Future(value_ty)) = self.mir.types.get(self.operand_ty(future)?) else {
            return Err(EmitError::new("Promise.catch receiver must be a future"));
        };
        let output_ty = match self.mir.types.get(dest_ty) {
            Some(Type::Future(output_ty)) => output_ty,
            _ => value_ty,
        };
        let fulfilled = self.rendered_at_type(
            &RustExpr::bound("smelt_value"),
            *value_ty,
            *output_ty,
            &self.render_scope(),
        )?;
        let future_text = self.await_operand_expr(future)?;
        let (prelude, callback_expr) = self.promise_callback_hoist(callback)?;
        // The handler receives the THROWN VALUE, recovered from the
        // error channel — not the rejection's message text. A `catch`
        // binding sees the value JavaScript threw, so `error instanceof
        // Error`, `error.name` and a non-`Error` rejection reason all
        // answer as they do in the source.
        //
        // `catch` RECOVERS: the promise it answers settles with the
        // handler's value, exactly as `then`'s does.
        let recovered = self.promise_reaction(
            (callback, &callback_expr),
            (
                &crate::thrown::thrown_value_expr(&RustExpr::path("smelt_error")),
                self.type_id(Type::Unknown)?,
            ),
            *output_ty,
            "Err(smelt_error)",
        )?;
        Ok(RustExpr::atom(format!(
            "{{ {prelude}let smelt_reaction_source = {future_text}; let smelt_source = smelt_reaction_source.clone(); smelt_reaction_source.reaction(Box::pin(async move {{ match smelt_source.smelt_reaction_read().await {{ Ok(smelt_value) => Ok::<_, {ERROR_BOX}>({fulfilled}), Err(smelt_error) => {{ {recovered} }} }} }})) }}",
            future_text = future_text.tight(),
            fulfilled = fulfilled.delimited(),
        )))
    }

    /// `.finally`.
    fn promise_finally_expr(&self, args: &[Operand]) -> Result<RustExpr, EmitError> {
        let [future, callback] = args else {
            return Err(EmitError::new(
                "Promise.finally requires future and callback operands",
            ));
        };
        let Some(Type::Future(_)) = self.mir.types.get(self.operand_ty(future)?) else {
            return Err(EmitError::new("Promise.finally receiver must be a future"));
        };
        let future_text = self.await_operand_expr(future)?;
        let (prelude, callback_expr) = self.promise_callback_hoist(callback)?;
        let ty = self.operand_ty(callback)?;
        // The settle step awaits a returned promise and propagates a
        // throw or rejection with `?` — which is exactly the case where
        // `finally`'s own rejection replaces the original outcome.
        // Otherwise the callback's value is discarded and the ORIGINAL
        // result (value or rejection) is the settled one.
        let ran = match self.promise_handler(ty) {
            Handler::Typed { function, absences } => {
                let called = if absences == 0 {
                    callback_expr.as_str()
                } else {
                    "smelt_handler"
                };
                // `onFinally` takes no argument; the invocation helper drops the
                // placeholder for a zero-parameter callback.
                let invocation = self.promise_callback_invocation(
                    function,
                    &RustExpr::opaque(called),
                    &RustExpr::unit(),
                )?;
                let (settle, _) = self.promise_callback_settle(function, &invocation);
                if absences == 0 {
                    format!("{settle} let _ = smelt_callback_value;")
                } else {
                    format!(
                        "if let {present} = {callback_expr} {{ {settle} let _ = smelt_callback_value; }}",
                        present = present_pattern(absences),
                    )
                }
            }
            Handler::Untyped => format!(
                "if let Some(smelt_handler) = smelt_erased_callable(&{handler}) {{ smelt_await_flatten((smelt_handler)(Vec::new())?).await?; }}",
                handler = self.untyped_handler(&callback_expr, ty)?.tight(),
            ),
            Handler::Absent => String::new(),
        };
        Ok(RustExpr::atom(format!(
            "{{ {prelude}let smelt_reaction_source = {future_text}; let smelt_source = smelt_reaction_source.clone(); smelt_reaction_source.reaction(Box::pin(async move {{ let smelt_outcome = smelt_source.smelt_reaction_read().await; {ran} smelt_outcome }})) }}",
            future_text = future_text.tight()
        )))
    }

    /// `fetch`.
    fn http_fetch_async_expr(&self, args: &[Operand]) -> Result<RustExpr, EmitError> {
        let Some(url) = args.first() else {
            return Err(EmitError::new("async fetch requires a URL operand"));
        };
        // `fetch(request)` — which `fetch(url, init)` is defined to be —
        // carries a method, a header list and a body, so it needs the
        // full client rather than the one-line GET.
        if self.is_request_class_type(self.operand_ty(url)?)? {
            return self.http_fetch_request_expr(url);
        }
        if !matches!(
            self.mir.types.get(self.operand_ty(url)?),
            Some(Type::String | Type::PyStr)
        ) {
            return Err(EmitError::new("async fetch URL must be a string"));
        }
        // The response is assembled from the parts the transport
        // actually reports, so nothing is invented: the status and its
        // canonical reason phrase, every response header in order, and
        // the body as RAW BYTES. Bytes rather than text is deliberate —
        // `SmeltBody::from_text` would stamp an implied
        // `text/plain;charset=UTF-8`, and a fetched response's content
        // type belongs to the server, not to how Smelt read it.
        Ok(RustExpr::atom(format!(
            "SmeltFuture::from_future(Box::pin(async move {{ let _smelt_io = SmeltIoGuard::new();                      let smelt_http = reqwest::get({}.to_string()).await.expect(\"HTTP request failed\");                      let smelt_status = f64::from(smelt_http.status().as_u16());                      let smelt_reason = smelt_http.status().canonical_reason().unwrap_or_default().to_owned();                      let smelt_pairs: Vec<(String, String)> = smelt_http.headers().iter().map(|(smelt_name, smelt_value)| (smelt_name.as_str().to_owned(), smelt_value.to_str().unwrap_or_default().to_owned())).collect();                      let smelt_bytes = smelt_http.bytes().await.expect(\"HTTP response body read failed\").to_vec();                      Ok::<_, {ERROR_BOX}>(SmeltResponse::from_parts(smelt_status, smelt_reason, SmeltHeaders::from_pairs(smelt_pairs), SmeltBody::from_bytes(smelt_bytes))) }}))",
            self.operand_expr(url)?.tight()
        )))
    }
}
