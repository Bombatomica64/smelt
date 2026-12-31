//! Generator operations: yielding, resuming, reading a result and `yield*`
//! delegation inside the emitted coroutine body.

use super::carrier_use::Moves;
use super::*;
use crate::runtime_demand::Need;
use crate::rust::RustExpr;

impl FunctionEmitter<'_> {
    /// Suspend the generator at a `yield` and resume on the command sent back.
    ///
    /// With `delegate` (one step of `yield*`) the command is forwarded to the
    /// delegate instead, see [`Self::delegated_resume_text`].
    pub(super) fn generator_yield_expr(
        &self,
        value: &Operand,
        unwind: Option<&smelt_mir::ExceptionHandler>,
        cleanup: Option<&smelt_mir::GeneratorCleanup>,
        delegate: Option<&Operand>,
    ) -> Result<RustExpr, EmitError> {
        self.binding_uses.record_early_return();
        let returned = if self.function.is_async || self.function.can_throw {
            "return Ok(smelt_value)"
        } else {
            "return smelt_value"
        };
        let cleanup_text = if let Some(cleanup) = cleanup {
            let declared = self.declared_scope();
            let mut cleanup_text = String::new();
            self.emit_block_until_goto(
                self.block(cleanup.block)?,
                cleanup.after,
                control_flow::RegionExit::Join,
                &mut cleanup_text,
            )?;
            declared.close();
            cleanup_text
        } else {
            String::new()
        };
        let returned = if cleanup.is_some() {
            self.binding_uses.record_early_return();
            let final_return = if self.function.is_async || self.function.can_throw {
                "return Ok(smelt_forced_return)"
            } else {
                "return smelt_forced_return"
            };
            // The `finally` may complete the generator with a value of its own.
            let (own, restored) = if self.records_completion() {
                (
                    "let smelt_completion = smelt_generator_completion.replace(SmeltCompletion::Own);",
                    "smelt_generator_completion.set(smelt_completion);",
                )
            } else {
                ("", "")
            };
            format!(
                "{{ let smelt_forced_return = smelt_value; {own} {cleanup_text} {restored} {final_return} }}"
            )
        } else {
            returned.to_owned()
        };
        let thrown = if let Some(handler) = unwind {
            let declared = self.declared_scope();
            let mut catch_text = String::new();
            if let Some(exception_local) = handler.exception_local {
                let exception_name = self.local_name(exception_local)?;
                let exception_decl = self.local_decl(exception_local)?;
                // The injected error binds as a caught one does: a Python
                // handler recovers its `SmeltPyException`, any other the
                // thrown payload, converted to the binding's type.
                let exception_value = if self.is_py_exception_type(exception_decl.ty) {
                    self.caught_error_value(exception_decl.ty, &RustExpr::path("smelt_error"))?
                } else {
                    let unknown_ty = self.type_id(Type::Unknown)?;
                    self.rendered_at_type(
                        &crate::thrown::thrown_value_expr(&RustExpr::path("smelt_error")),
                        unknown_ty,
                        exception_decl.ty,
                        &self.render_scope(),
                    )?
                };
                // The handler's binding shadows the function's local for the
                // continuation the handler inlines, which may assign it
                // again (the pending throw of a `try`/`finally` inside a
                // loop around the `yield`), so it is `mut`.
                //
                // Inside the labelled block of its `try` (`catch_region`) the
                // `catch` block is a jump instead, and the binding it reads is
                // declared ahead of the block: it is assigned, not shadowed.
                if self.flow.catch_is_open(handler.catch_block) {
                    if self.flow.escapes_catch(exception_local) {
                        catch_text.push_str(&format!(
                            "{} = {};\n",
                            self.assignment_place_expr(&Place::Local(exception_local))?
                                .delimited(),
                            exception_value.delimited()
                        ));
                    }
                } else {
                    catch_text.push_str(&format!(
                        "#[allow(unused_mut)] let mut {exception_name}: {} = {exception_value};\n",
                        self.rendered_type(exception_decl.ty)?,
                        exception_value = exception_value.delimited()
                    ));
                    self.mark_local_declared(exception_local);
                }
            }
            self.emit_block(self.block(handler.catch_block)?, &mut catch_text)?;
            declared.close();
            format!("{{ {catch_text} }}")
        } else if cleanup.is_some() {
            format!("{{ {cleanup_text} smelt_panic_throw(smelt_error) }}")
        } else {
            "smelt_panic_throw(smelt_error)".to_owned()
        };
        // The value takes the type the generator yields. One whose declared
        // return type is erased (`unknown`) pins every protocol channel to
        // `SmeltUnknown` (see the erased-slot construction in `closures.rs`).
        let yield_text = self.value_at_type(value, self.body_yield_ty()?)?;
        if let Some(delegate_operand) = delegate {
            // Without a catch around the step, the delegate's throw ends this
            // generator with it: returned as its `Err` (the step makes the
            // generator fallible, `passes::throwing`), after the `finally`
            // blocks, rather than unwinding through the producer, which would
            // leave it unresumable.
            let delegate_thrown =
                if unwind.is_some() || !(self.function.is_async || self.function.can_throw) {
                    thrown
                } else if cleanup.is_some() {
                    format!("{{ {cleanup_text} return Err(smelt_error) }}")
                } else {
                    "return Err(smelt_error)".to_owned()
                };
            let resume =
                self.delegated_resume_text(delegate_operand, &returned, &delegate_thrown)?;
            return Ok(RustExpr::atom(format!(
                "{{ smelt_co.yield_({yield_text}).await; let smelt_command = smelt_generator_input.borrow_mut().take().unwrap_or(SmeltGeneratorCommand::Next(None)); {resume} }}",
                yield_text = yield_text.delimited()
            )));
        }
        Ok(RustExpr::atom(format!(
            "{{ smelt_co.yield_({yield_text}).await; let smelt_command = smelt_generator_input.borrow_mut().take().unwrap_or(SmeltGeneratorCommand::Next(None)); match smelt_command {{ SmeltGeneratorCommand::Next(smelt_value) => smelt_value.unwrap_or_default(), SmeltGeneratorCommand::Return(smelt_value) => {{ let smelt_value = smelt_value.unwrap_or_default(); {returned} }}, SmeltGeneratorCommand::Throw(smelt_error) => {thrown} }} }}",
            yield_text = yield_text.delimited()
        )))
    }

    /// The resume of one `yield*` step: the command `smelt_command` the
    /// outer generator received, forwarded to `delegate` as ECMA-262's
    /// `yield*` does, evaluating to the delegate's next step.
    ///
    /// * `next(v)` and `throw(e)` go to the delegate (`v` converted to its
    ///   resume type); its step is the result, and its throw leaves through
    ///   `thrown` (the catch or `finally` around the suspension).
    /// * `return(v)` goes to the delegate's `return(v)` when `v` converts to
    ///   its return type; a delegate that then completes ends the outer
    ///   generator with its value through `returned` (the `finally` blocks
    ///   run, as for a `return`), and one that yields instead continues.
    ///   Otherwise the delegate is closed and the outer generator returns `v`.
    fn delegated_resume_text(
        &self,
        delegate: &Operand,
        returned: &str,
        thrown: &str,
    ) -> Result<String, EmitError> {
        let Some(Type::Generator {
            is_async,
            return_ty,
            next_ty,
            ..
        }) = self.mir.types.get(self.operand_ty(delegate)?).cloned()
        else {
            return Err(EmitError::new("a yield* step delegates to a generator"));
        };
        // An asynchronous delegate answers a promise of each step.
        let (method, settled) = if is_async {
            ("resume", ".await")
        } else {
            ("try_resume", "")
        };
        let Some(&Type::Generator {
            next_ty: outer_next_ty,
            return_ty: outer_return_ty,
            ..
        }) = self.mir.types.get(self.function.return_ty)
        else {
            return Err(EmitError::new("yield* emitted outside generator body"));
        };
        let value = RustExpr::bound("smelt_value");
        let scope = self.render_scope();
        let sent = self.rendered_at_type(&value, outer_next_ty, next_ty, &scope)?;
        let returned_command = self.rendered_at_type(&value, outer_return_ty, return_ty, &scope)?;
        let completed = self.delegate_return_value(return_ty, outer_return_ty)?;
        let delegate_text = self.operand_expr(delegate)?;
        // Until the delegate completes, nothing the caller handed over does.
        let (own, answered) = if self.records_completion() {
            (
                "smelt_generator_completion.set(SmeltCompletion::Own); ",
                format!(
                    "smelt_generator_completion.set({}.answered()); ",
                    delegate_text.parenthesized_if_needed()
                ),
            )
        } else {
            ("", String::new())
        };
        let forward_return = if self.converts_between(
            &returned_command,
            outer_return_ty,
            return_ty,
        )? {
            format!(
                "{{ {own}SmeltGeneratorCommand::Return(smelt_value.map(|smelt_value: {}| {})) }}",
                self.rendered_type(outer_return_ty)?,
                returned_command.delimited()
            )
        } else {
            format!(
                "{{ let _ = {}.{method}(SmeltGeneratorCommand::Return(None)){settled}; let smelt_value = smelt_value.unwrap_or_default(); {returned} }}",
                delegate_text.parenthesized_if_needed()
            )
        };
        Ok(format!(
            "let smelt_returning = matches!(smelt_command, SmeltGeneratorCommand::Return(_)); let smelt_command = match smelt_command {{ SmeltGeneratorCommand::Next(smelt_value) => SmeltGeneratorCommand::Next(smelt_value.map(|smelt_value: {outer_next}| {sent})), SmeltGeneratorCommand::Return(smelt_value) => {forward_return}, SmeltGeneratorCommand::Throw(smelt_error) => SmeltGeneratorCommand::Throw(smelt_error) }}; match {receiver}.{method}(smelt_command){settled} {{ Ok(SmeltGeneratorResult::Complete(smelt_value)) if smelt_returning => {{ {answered}let smelt_value = {completed}; {returned} }}, Ok(smelt_step) => smelt_step, Err(smelt_error) => {thrown} }}",
            sent = sent.delimited(),
            outer_next = self.rendered_type(outer_next_ty)?,
            receiver = delegate_text.parenthesized_if_needed(),
            completed = completed.delimited(),
        ))
    }

    /// Resume a generator with `next`, `return` or `throw`, calling the
    /// handle's `method` (`resume` or `try_resume`).
    fn generator_next_expr(
        &self,
        generator: &Operand,
        value: Option<&Operand>,
        kind: smelt_hir::GeneratorResumeKind,
        receiver: &RustExpr,
        method: &str,
    ) -> Result<RustExpr, EmitError> {
        // The value `next(value)` sends is converted to the generator's
        // resume type (`TNext`), as any argument is to its parameter's type:
        // `next(5)` into a `number | undefined` channel is `Some(5.0)`, and
        // into an erased one the erased number.
        // `return(v)` sends `v` at the return type (`TReturn`), likewise.
        let next_ty = match self.mir.types.get(self.operand_ty(generator)?) {
            Some(Type::Generator { next_ty, .. })
                if kind == smelt_hir::GeneratorResumeKind::Next =>
            {
                Some(*next_ty)
            }
            Some(Type::Generator { return_ty, .. })
                if kind == smelt_hir::GeneratorResumeKind::Return =>
            {
                Some(*return_ty)
            }
            _ => None,
        };
        // `next(v)` / `return(v)` send `Some(v)`, `next()` / `return()` send
        // `None`: a hand-written iterator sees the difference (`undefined`).
        let raw_value = value
            .map(|sent| match next_ty {
                Some(sent_ty) => self.value_at_type(sent, sent_ty),
                None => self.operand_expr(sent),
            })
            .transpose()?
            .map_or_else(
                || RustExpr::atom("None"),
                |sent| RustExpr::atom(format!("Some({})", sent.delimited())),
            );
        let command = match kind {
            smelt_hir::GeneratorResumeKind::Next => {
                format!(
                    "SmeltGeneratorCommand::Next({raw_value})",
                    raw_value = raw_value.delimited()
                )
            }
            smelt_hir::GeneratorResumeKind::Return => {
                format!(
                    "SmeltGeneratorCommand::Return({raw_value})",
                    raw_value = raw_value.delimited()
                )
            }
            smelt_hir::GeneratorResumeKind::Throw => {
                // The injected error is the error-channel box a throw of the
                // value raises: a Python exception's own `into_error`, any
                // other value through `smelt_throw`.
                let thrown = match value {
                    Some(exception) if self.is_py_exception_type(self.operand_ty(exception)?) => {
                        self.operand_expr(exception)?.postfix(".into_error()")
                    }
                    Some(payload) => {
                        let unknown_ty = self.type_id(Type::Unknown)?;
                        crate::thrown::throw_expr(&self.value_at_type(payload, unknown_ty)?)
                    }
                    None => crate::thrown::throw_expr(
                        &self.carrier_expr(self.carrier()?, &RustExpr::undefined()),
                    ),
                };
                format!(
                    "SmeltGeneratorCommand::Throw({thrown})",
                    thrown = thrown.delimited()
                )
            }
        };
        Ok(receiver.postfix(format!(".{method}({command})")))
    }

    /// A generator resume as the fallible call its terminator makes, with the
    /// result type it answers.
    ///
    /// A synchronous generator's `try_resume` returns its body's throw, so a
    /// `try` around `.next()` catches it. An asynchronous one returns a future
    /// whose `await` already carries the throw, so the resume itself cannot
    /// fail.
    pub(super) fn generator_next_call(
        &self,
        generator: &Operand,
        value: Option<&Operand>,
        kind: smelt_hir::GeneratorResumeKind,
    ) -> Result<(call::RenderedCall, TypeId), EmitError> {
        let Some(Type::Generator {
            is_async,
            yield_ty,
            return_ty,
            ..
        }) = self.mir.types.get(self.operand_ty(generator)?).cloned()
        else {
            return Err(EmitError::new("a generator resume needs a generator"));
        };
        let result_ty = self.type_id(Type::GeneratorResult {
            yield_ty,
            return_ty,
        })?;
        // The body the resume runs may reach the generator again, so no borrow
        // of a cell that holds it may last through it.
        let receiver = self.operand_expr(generator)?.read_in_place();
        if is_async {
            let resume = self.generator_next_expr(generator, value, kind, &receiver, "resume")?;
            let future_ty = self.type_id(Type::Future(result_ty))?;
            return Ok((call::RenderedCall::plain(resume), future_ty));
        }
        let resume = self.generator_next_expr(generator, value, kind, &receiver, "try_resume")?;
        Ok((call::RenderedCall::propagating(resume), result_ty))
    }

    /// A step of a built-in iterator, or the values left in one, at `dest_ty`:
    /// the resumes above for an iterator that runs no program code, whose steps
    /// answer the value itself where the others answer a `Result`.
    pub(super) fn builtin_iterator_step_expr(
        &self,
        step: &Rvalue,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let (Rvalue::GeneratorNext { generator, .. }
        | Rvalue::GeneratorCollect { generator, .. }
        | Rvalue::GeneratorTake { generator, .. }) = step
        else {
            return Err(EmitError::new("a step needs an iterator to take it of"));
        };
        let Some(Type::Generator {
            yield_ty,
            return_ty,
            ..
        }) = self.mir.types.get(self.operand_ty(generator)?).cloned()
        else {
            return Err(EmitError::new("an iterator step needs an iterator"));
        };
        let receiver = self.operand_borrow_expr(generator)?;
        let list = |method: String| -> Result<(RustExpr, TypeId), EmitError> {
            let items = receiver.postfix(method);
            Ok((
                RustExpr::atom(format!("SmeltList::new({})", items.delimited())),
                self.type_id(Type::List(yield_ty))?,
            ))
        };
        let (answer, answer_ty) = if let Rvalue::GeneratorNext { value, kind, .. } = step {
            (
                self.generator_next_expr(generator, value.as_ref(), *kind, &receiver, "resume")?,
                self.type_id(Type::GeneratorResult {
                    yield_ty,
                    return_ty,
                })?,
            )
        } else if let Rvalue::GeneratorTake { count, .. } = step {
            list(format!(".take_yields({count})"))?
        } else {
            list(".collect_yields()".to_owned())?
        };
        self.rendered_at_type(&answer, answer_ty, dest_ty, &self.render_scope())
    }

    /// Whether a generator step result is the completed one.
    pub(super) fn generator_done_expr(&self, result: &Operand) -> Result<RustExpr, EmitError> {
        Ok(RustExpr::atom(format!(
            "matches!({}, SmeltGeneratorResult::Complete(_))",
            self.operand_borrow_expr(result)?.delimited()
        )))
    }

    /// Whether `rendered`, `smelt_value` of type `source` rendered at
    /// `target` (`rendered_at_type`), is a value of `target`: the types are
    /// one Rust type, or the rendering converted the value. A rendering that
    /// left `smelt_value` as it is between two different Rust types found no
    /// conversion.
    fn converts_between(
        &self,
        rendered: &RustExpr,
        source: TypeId,
        target: TypeId,
    ) -> Result<bool, EmitError> {
        Ok(source == target
            || rendered.as_str() != "smelt_value"
            || self.rendered_type(source)?.as_str() == self.rendered_type(target)?.as_str())
    }

    /// The value a generator step result carries, at the destination type.
    pub(super) fn generator_value_expr(
        &self,
        result: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let result_ty = self.operand_ty(result)?;
        let Some(Type::GeneratorResult {
            yield_ty,
            return_ty,
        }) = self.mir.types.get(result_ty)
        else {
            return Err(EmitError::new(
                "generator value read has non-result operand",
            ));
        };
        let yielded = self.rendered_at_type(
            &RustExpr::bound("smelt_value"),
            *yield_ty,
            dest_ty,
            &self.render_scope(),
        )?;
        // A return value with no rendering at the read's type (a `None`
        // return read at a tuple holding a generator, which has no default to
        // stand in for it) is the unreachable arm below.
        let returned_render = self.rendered_at_type(
            &RustExpr::bound("smelt_value"),
            *return_ty,
            dest_ty,
            &self.render_scope(),
        );
        // A step read at the type of one arm, when the other arm's value has
        // no conversion to it, is a read the frontend guarded by a `done`
        // test (Python's `next(g)` raises `StopIteration` on completion, a
        // TypeScript read after narrowing `!step.done`): the other arm is
        // unreachable, and spelling its value would not type-check.
        let unreachable =
            RustExpr::atom("unreachable!(\"a generator step read at the type of its other arm\")");
        let yielded_arm = if self.converts_between(&yielded, *yield_ty, dest_ty)? {
            yielded
        } else {
            unreachable.clone()
        };
        let returned_arm = match returned_render {
            Ok(returned) if self.converts_between(&returned, *return_ty, dest_ty)? => returned,
            Ok(_) | Err(_) => unreachable,
        };
        Ok(RustExpr::atom(format!(
            "match {} {{ SmeltGeneratorResult::Yielded(smelt_value) => {yielded}, SmeltGeneratorResult::Complete(smelt_value) => {returned} }}",
            self.operand_expr(result)?.delimited(),
            yielded = yielded_arm.delimited(),
            returned = returned_arm.delimited()
        )))
    }

    /// The step `{ value, done: false }` a hand-written iterator's `next()`
    /// answers, as the `SmeltGeneratorResult<T, R>` it is typed at: `value`
    /// converted to the yield type `T`.
    pub(super) fn generator_yielded_expr(
        &self,
        value: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let Some(&Type::GeneratorResult { yield_ty, .. }) = self.mir.types.get(dest_ty) else {
            return Err(EmitError::new(
                "a yielded step needs an iterator-result type",
            ));
        };
        let value_ty = self.operand_ty(value)?;
        let value_text = self.operand_expr(value)?;
        let yielded =
            self.rendered_at_type(&value_text, value_ty, yield_ty, &self.render_scope())?;
        Ok(RustExpr::atom(format!(
            "SmeltGeneratorResult::Yielded({})",
            yielded.delimited()
        )))
    }

    /// The step `{ value, done: true }` as the `SmeltGeneratorResult<T, R>`
    /// it is typed at: `value` converted to the return type `R`. When `R` is
    /// `undefined` the step carries nothing, so a spelled `value` is evaluated
    /// for its effects only (`IteratorResult<T>` leaves `TReturn` at the lib's
    /// `any`, which Smelt reads as `undefined`, see
    /// `docs/design/iterator-protocol.md`).
    pub(super) fn generator_completed_expr(
        &self,
        value: Option<&Operand>,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let Some(&Type::GeneratorResult { return_ty, .. }) = self.mir.types.get(dest_ty) else {
            return Err(EmitError::new(
                "a completed step needs an iterator-result type",
            ));
        };
        let returns_nothing = matches!(self.mir.types.get(return_ty), Some(Type::None(_)));
        match value {
            Some(spelled) if returns_nothing => Ok(RustExpr::atom(format!(
                "{{ let _ = {}; SmeltGeneratorResult::Complete(()) }}",
                self.operand_expr(spelled)?.delimited()
            ))),
            Some(spelled) => {
                let value_ty = self.operand_ty(spelled)?;
                let value_text = self.operand_expr(spelled)?;
                let completed =
                    self.rendered_at_type(&value_text, value_ty, return_ty, &self.render_scope())?;
                Ok(RustExpr::atom(format!(
                    "SmeltGeneratorResult::Complete({})",
                    completed.delimited()
                )))
            }
            None if returns_nothing => Ok(RustExpr::atom("SmeltGeneratorResult::Complete(())")),
            None => Ok(RustExpr::atom(
                "SmeltGeneratorResult::Complete(Default::default())",
            )),
        }
    }

    /// A hand-written iterator as the carrier `dest_ty`
    /// (`SmeltGenerator::from_protocol`). Each protocol closure is rendered at
    /// the function type the runtime calls it at: `() => Step` for `next` and
    /// `return`, `(sent: N) => Step`, `(value: R) => Step` and
    /// `(error: unknown) => Step` for the ones that take an argument, all
    /// fallible (a hand-written method may throw) and answering the carrier's
    /// own step `IteratorResult<T, R>` (the closure's step converts through
    /// the ordinary function adapter). `source`, when it is a reference
    /// class's handle, gives the carrier that object's identity.
    pub(super) fn generator_from_protocol_expr(
        &self,
        source: Option<&Operand>,
        next: &Operand,
        [next_with, close, close_with, throw_with]: [Option<&Operand>; 4],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let Some(Type::Generator {
            is_async: false,
            yield_ty,
            return_ty,
            next_ty,
        }) = self.mir.types.get(dest_ty).cloned()
        else {
            return Err(EmitError::new(
                "a hand-written iterator adapts to a synchronous generator",
            ));
        };
        let step_ty = self.type_id(Type::GeneratorResult {
            yield_ty,
            return_ty,
        })?;
        let unknown_ty = self.type_id(Type::Unknown)?;
        let method_ty = |param: Option<TypeId>| {
            self.type_id(Type::Function(smelt_hir::FunctionType {
                may_throw: true,
                ..smelt_hir::FunctionType::new(param.into_iter().collect(), step_ty)
            }))
        };
        // A closure of another step type (`IteratorResult<T, number>` where
        // the carrier's `TReturn` is `undefined`) goes through the function
        // adapter, which converts its step; the plain coercion adapts only
        // arity and fallibility.
        let at_method_type = |operand: &Operand, target: TypeId| -> Result<RustExpr, EmitError> {
            if self.operand_ty(operand)? != target
                && let Some(adapted) = self.function_shape_adapter(operand, target, false, None)?
            {
                return Ok(adapted);
            }
            self.value_at_type(operand, target)
        };
        // The runtime calls a method that takes the value with it owned; a
        // callback type that passes its parameter by shared reference
        // (`callback_param_is_shared_reference`) is called through a closure
        // that lends it. `throw` receives the command's error box, whose
        // thrown value the closure passes on (`smelt_thrown_value`).
        let step_rust = self.rendered_type(step_ty)?;
        let method = |method_closure: Option<&Operand>,
                      param: Option<TypeId>,
                      thrown: bool|
         -> Result<String, EmitError> {
            let Some(closure) = method_closure else {
                return Ok("None".to_owned());
            };
            let target = method_ty(param)?;
            let adapted = at_method_type(closure, target)?;
            let lends = match (param, self.mir.types.get(target)) {
                (Some(sent_ty), Some(Type::Function(function))) => {
                    self.callback_param_is_shared_reference(function, 0, sent_ty)
                }
                _ => false,
            };
            let lend = if lends { "&" } else { "" };
            if thrown {
                let value = crate::thrown::thrown_value_expr(&RustExpr::path("smelt_error"));
                return Ok(format!(
                    "Some({{ let smelt_method = {adapted}; ::std::rc::Rc::new(move |smelt_error: Box<dyn ::std::error::Error>| smelt_method({lend}{value})) as ::std::rc::Rc<dyn Fn(Box<dyn ::std::error::Error>) -> Result<{step_rust}, Box<dyn ::std::error::Error>>> }})",
                    adapted = adapted.delimited(),
                    value = value.delimited()
                ));
            }
            let Some(lent_ty) = param.filter(|_| lends) else {
                return Ok(format!("Some({})", adapted.delimited()));
            };
            let param_rust = self.rendered_type(lent_ty)?;
            Ok(format!(
                "Some({{ let smelt_method = {adapted}; ::std::rc::Rc::new(move |smelt_sent: {param_rust}| smelt_method(&smelt_sent)) as ::std::rc::Rc<dyn Fn({param_rust}) -> Result<{step_rust}, Box<dyn ::std::error::Error>>> }})",
                adapted = adapted.delimited()
            ))
        };
        let identity = match source {
            Some(object) if self.is_view_target_type(self.operand_ty(object)?) => format!(
                "Some({}.0.clone().smelt_any())",
                self.operand_expr(object)?.tight()
            ),
            Some(object) if self.is_reference_class_type(self.operand_ty(object)?) => format!(
                "Some(::std::rc::Rc::clone(&({}).0) as ::std::rc::Rc<dyn ::std::any::Any>)",
                self.operand_expr(object)?.delimited()
            ),
            _ => "None".to_owned(),
        };
        let next_call = at_method_type(next, method_ty(None)?)?;
        Ok(RustExpr::atom(format!(
            "SmeltGenerator::from_protocol({identity}, {next_call}, {next_with}, {close}, {close_with}, {throw_with})",
            next_call = next_call.delimited(),
            next_with = method(next_with, Some(next_ty), false)?,
            close = method(close, None, false)?,
            close_with = method(close_with, Some(return_ty), false)?,
            throw_with = method(throw_with, Some(unknown_ty), true)?,
        )))
    }

    /// A delegate's completion value `smelt_value` (of `return_ty`) as the
    /// outer generator's return value (`outer_return_ty`), for a delegate
    /// that completed after a forwarded `return(v)`; the outer return type's
    /// default when no conversion exists (the forwarding then closed the
    /// delegate and returned `v` itself, so this arm is not reached).
    fn delegate_return_value(
        &self,
        return_ty: TypeId,
        outer_return_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        // An outer return type of `undefined` keeps nothing of the value.
        if return_ty != outer_return_ty
            && matches!(self.mir.types.get(outer_return_ty), Some(Type::None(_)))
        {
            return Ok(RustExpr::atom("{ let _ = smelt_value; }"));
        }
        let returned = self.rendered_at_type(
            &RustExpr::bound("smelt_value"),
            return_ty,
            outer_return_ty,
            &self.render_scope(),
        )?;
        Ok(
            if self.converts_between(&returned, return_ty, outer_return_ty)? {
                returned
            } else {
                RustExpr::atom("Default::default()")
            },
        )
    }

    /// The values the operation `value` of a Python generator, whose result goes to a
    /// `slot`, moves; `None` for one that needs the erased runtime or is not known to
    /// do without.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "`moves_of` names every operation and sends the ones of a generator here"
    )]
    pub(super) fn generator_moves(
        &self,
        value: &Rvalue,
        slot: TypeId,
    ) -> Result<Option<Moves>, EmitError> {
        let types = &self.mir.types;
        let ty = |operand: &Operand| self.operand_ty(operand);
        // What a generator yields, takes and returns.
        let ends_of = |generator| match types.get(generator) {
            Some(&Type::Generator {
                yield_ty,
                next_ty,
                return_ty,
                ..
            }) => Some((yield_ty, next_ty, return_ty)),
            _ => None,
        };
        Ok(match value {
            Rvalue::GeneratorDone { .. } | Rvalue::GeneratorStarted { .. } => Some(Moves::new()),
            // A step is of the generator's own types.
            Rvalue::GeneratorNext {
                generator,
                value: sent,
                kind,
                ..
            } => {
                let Some((_, next, returned)) = ends_of(ty(generator)?) else {
                    return Ok(None);
                };
                let taken = match kind {
                    smelt_hir::GeneratorResumeKind::Next => next,
                    smelt_hir::GeneratorResumeKind::Return => returned,
                    // An exception is thrown as it is, any other value erased.
                    smelt_hir::GeneratorResumeKind::Throw => {
                        let thrown = sent.as_ref().map(ty).transpose()?;
                        let is_typed = thrown.is_some_and(|given| self.is_py_exception_type(given));
                        return Ok(is_typed.then(Moves::new));
                    }
                };
                let given = sent.as_ref().map(ty).transpose()?;
                Some(given.into_iter().map(|own| (own, taken)).collect())
            }
            Rvalue::GeneratorValue { result } => match types.get(ty(result)?) {
                Some(&Type::GeneratorResult {
                    yield_ty,
                    return_ty,
                }) => Some(vec![(yield_ty, slot), (return_ty, slot)]),
                _ => None,
            },
            Rvalue::GeneratorYield {
                value: given,
                delegate: None,
                ..
            } if self.default_is_typed(slot) => Some(vec![(ty(given)?, self.body_yield_ty()?)]),
            Rvalue::GeneratorCollect { generator, .. } => ends_of(ty(generator)?)
                .zip(self.element_of(slot))
                .map(|((yielded, ..), item)| vec![(yielded, item)]),
            Rvalue::GeneratorDelegate { generator } => {
                let iterable = ty(generator)?;
                let Some((yielded, sent, returned)) = ends_of(self.function.return_ty) else {
                    return Ok(None);
                };
                match types.get(iterable) {
                    Some(&Type::Generator {
                        yield_ty,
                        next_ty,
                        return_ty,
                        ..
                    }) => Some(vec![
                        (yield_ty, yielded),
                        (sent, next_ty),
                        (returned, return_ty),
                        (return_ty, slot),
                    ]),
                    Some(Type::List(item) | Type::Set(item)) => Some(vec![(*item, yielded)]),
                    Some(Type::PyStr) => Some(vec![(iterable, yielded)]),
                    Some(Type::Tuple(items)) => {
                        Some(items.iter().map(|item| (*item, yielded)).collect())
                    }
                    _ => None,
                }
            }
            _ => None,
        })
    }

    /// `yield*`: forward every step of the delegate, then evaluate to its return.
    pub(super) fn generator_delegate_expr(
        &self,
        generator: &Operand,
        dest_ty: TypeId,
        result_valued: bool,
    ) -> Result<RustExpr, EmitError> {
        // In `result_valued` form the whole delegation is a `Result`: a throw
        // from a delegate generator ends the loop as `Err` instead of
        // unwinding, so a `try` around the `yield*` catches it (see
        // `generator_delegate_call`). Every other arm is `Ok` of its value.
        let ok = |text: String| {
            if result_valued {
                format!("Ok::<_, Box<dyn std::error::Error>>({text})")
            } else {
                text
            }
        };
        let delegate_loop = |receiver: &str,
                             is_async: bool,
                             forwarded: &RustExpr,
                             delegate_command: &str,
                             completed: &RustExpr| {
            if result_valued {
                let resume = if is_async {
                    format!("{receiver}.resume(smelt_delegate_command).await")
                } else {
                    format!("{receiver}.try_resume(smelt_delegate_command)")
                };
                format!(
                    "loop {{ match {resume} {{ Ok(SmeltGeneratorResult::Yielded(smelt_value)) => {{ smelt_co.yield_({forwarded}).await; smelt_delegate_command = {delegate_command}; }}, Ok(SmeltGeneratorResult::Complete(smelt_value)) => break Ok({completed}), Err(smelt_error) => break Err(smelt_error) }} }}",
                    forwarded = forwarded.delimited(),
                    completed = completed.delimited()
                )
            } else {
                let resume = if is_async {
                    format!("{receiver}.resume(smelt_delegate_command).await?")
                } else {
                    format!("{receiver}.resume(smelt_delegate_command)")
                };
                format!(
                    "loop {{ match {resume} {{ SmeltGeneratorResult::Yielded(smelt_value) => {{ smelt_co.yield_({forwarded}).await; smelt_delegate_command = {delegate_command}; }}, SmeltGeneratorResult::Complete(smelt_value) => break {completed} }} }}",
                    forwarded = forwarded.delimited(),
                    completed = completed.delimited()
                )
            }
        };
        let generator_ty = self.operand_ty(generator)?;
        let Some(Type::Generator {
            yield_ty: outer_yield_ty,
            next_ty: outer_next_ty,
            return_ty: outer_return_ty,
            ..
        }) = self.mir.types.get(self.function.return_ty)
        else {
            return Err(EmitError::new("yield* emitted outside generator body"));
        };
        let operand = self.operand_expr(generator)?;
        self.binding_uses.record_early_return();
        let return_command = if self.function.is_async || self.function.can_throw {
            "return Ok(smelt_value)"
        } else {
            "return smelt_value"
        };
        // `SmeltGeneratorCommand::Throw` carries the error-channel box, which
        // enters the panic route as it is.
        let consume_outer_sent = format!(
            "{{ let smelt_command = smelt_generator_input.borrow_mut().take().unwrap_or(SmeltGeneratorCommand::Next(None)); match smelt_command {{ SmeltGeneratorCommand::Next(_) => {{}}, SmeltGeneratorCommand::Return(smelt_value) => {{ let smelt_value = smelt_value.unwrap_or_default(); {return_command} }}, SmeltGeneratorCommand::Throw(smelt_error) => smelt_panic_throw(smelt_error) }} }}"
        );
        match self.mir.types.get(generator_ty) {
            Some(Type::Generator {
                is_async,
                yield_ty,
                return_ty,
                next_ty,
            }) => {
                let forwarded = self.rendered_at_type(
                    &RustExpr::path("smelt_value"),
                    *yield_ty,
                    *outer_yield_ty,
                    &self.render_scope(),
                )?;
                let completed = self.rendered_at_type(
                    &RustExpr::path("smelt_value"),
                    *return_ty,
                    dest_ty,
                    &self.render_scope(),
                )?;
                let sent = self.rendered_at_type(
                    &RustExpr::path("smelt_value"),
                    *outer_next_ty,
                    *next_ty,
                    &self.render_scope(),
                )?;
                let returned_command = self.rendered_at_type(
                    &RustExpr::path("smelt_value"),
                    *outer_return_ty,
                    *return_ty,
                    &self.render_scope(),
                )?;
                // A `return(v)` the outer generator receives is forwarded to
                // the delegate when `v` is a value of the delegate's return
                // type. Otherwise (`yield from` of a generator returning
                // another type) the delegate is closed with its default return
                // value, so its pending `finally` blocks run, and the outer
                // generator completes with `v`: the completion JavaScript's
                // `yield*` reaches once the delegate's `return()` is done.
                let forward_return = if self.converts_between(
                    &returned_command,
                    *outer_return_ty,
                    *return_ty,
                )? {
                    format!(
                        "SmeltGeneratorCommand::Return(smelt_value.map(|smelt_value| {returned_command}))",
                        returned_command = returned_command.delimited()
                    )
                } else {
                    let close = if *is_async {
                        "smelt_delegate.resume(SmeltGeneratorCommand::Return(None)).await"
                    } else {
                        "smelt_delegate.try_resume(SmeltGeneratorCommand::Return(None))"
                    };
                    format!(
                        "{{ let _ = {close}; let smelt_value = smelt_value.unwrap_or_default(); {return_command} }}"
                    )
                };
                let delegate_command = format!(
                    "{{ let smelt_command = smelt_generator_input.borrow_mut().take().unwrap_or(SmeltGeneratorCommand::Next(None)); match smelt_command {{ SmeltGeneratorCommand::Next(smelt_value) => SmeltGeneratorCommand::Next(smelt_value.map(|smelt_value| {sent})), SmeltGeneratorCommand::Return(smelt_value) => {forward_return}, SmeltGeneratorCommand::Throw(smelt_error) => SmeltGeneratorCommand::Throw(smelt_error) }} }}",
                    sent = sent.delimited(),
                );
                let delegation = delegate_loop(
                    "smelt_delegate",
                    *is_async,
                    &forwarded,
                    &delegate_command,
                    &completed,
                );
                Ok(RustExpr::atom(format!(
                    "{{ let smelt_delegate = {operand}; let mut smelt_delegate_command = SmeltGeneratorCommand::Next(None); {delegation} }}",
                    operand = operand.delimited()
                )))
            }
            Some(Type::List(item_ty) | Type::Set(item_ty)) => {
                let forwarded = self.rendered_at_type(
                    &RustExpr::path("smelt_value"),
                    *item_ty,
                    *outer_yield_ty,
                    &self.render_scope(),
                )?;
                Ok(RustExpr::atom(ok(format!(
                    "{{ let smelt_iterable = {operand}; for smelt_value in smelt_iterable.clone().into_iter() {{ smelt_co.yield_({forwarded}).await; {consume_outer_sent}; }} }}",
                    operand = operand.delimited(),
                    forwarded = forwarded.delimited()
                ))))
            }
            // A JavaScript string yields its code points, each as a string.
            Some(Type::String) => {
                let forwarded = self.rendered_at_type(
                    &RustExpr::path("smelt_value"),
                    generator_ty,
                    *outer_yield_ty,
                    &self.render_scope(),
                )?;
                Ok(RustExpr::atom(ok(format!(
                    "{{ let smelt_iterable = {operand}; for smelt_value in smelt_iterable.code_point_strings() {{ smelt_co.yield_({forwarded}).await; {consume_outer_sent}; }} }}",
                    operand = operand.delimited(),
                    forwarded = forwarded.delimited()
                ))))
            }
            Some(Type::PyStr) => {
                let forwarded = self.rendered_at_type(
                    &RustExpr::path("smelt_value"),
                    generator_ty,
                    *outer_yield_ty,
                    &self.render_scope(),
                )?;
                Ok(RustExpr::atom(ok(format!(
                    "{{ let smelt_iterable = {operand}; for smelt_char in smelt_iterable.chars() {{ let smelt_value = smelt_char.to_string(); smelt_co.yield_({forwarded}).await; {consume_outer_sent}; }} }}",
                    operand = operand.delimited(),
                    forwarded = forwarded.delimited()
                ))))
            }
            Some(Type::Tuple(items)) => {
                let mut yields = String::new();
                for (index, item_ty) in items.iter().copied().enumerate() {
                    let tuple_value =
                        RustExpr::path(format!("smelt_iterable.{index}")).cloned_value();
                    let forwarded = self.rendered_at_type(
                        &tuple_value,
                        item_ty,
                        *outer_yield_ty,
                        &self.render_scope(),
                    )?;
                    yields.push_str(&format!(
                        "smelt_co.yield_({forwarded}).await; {consume_outer_sent}; ",
                        forwarded = forwarded.delimited()
                    ));
                }
                Ok(RustExpr::atom(ok(format!(
                    "{{ let smelt_iterable = {operand}; {yields}}}",
                    operand = operand.delimited()
                ))))
            }
            Some(Type::Union(members)) => {
                let mut arms = Vec::with_capacity(members.len());
                let stored = self.context.arms_as_stored(self.mir, generator_ty, members);
                for (index, member_ty) in stored.iter().copied().enumerate() {
                    let body = match self.mir.types.get(member_ty) {
                        Some(Type::Generator {
                            is_async,
                            yield_ty,
                            return_ty,
                            next_ty,
                        }) => {
                            let forwarded = self.rendered_at_type(
                                &RustExpr::path("smelt_value"),
                                *yield_ty,
                                *outer_yield_ty,
                                &self.render_scope(),
                            )?;
                            let completed = self.rendered_at_type(
                                &RustExpr::path("smelt_value"),
                                *return_ty,
                                dest_ty,
                                &self.render_scope(),
                            )?;
                            let sent = self.rendered_at_type(
                                &RustExpr::path("smelt_value"),
                                *outer_next_ty,
                                *next_ty,
                                &self.render_scope(),
                            )?;
                            let returned_command = self.rendered_at_type(
                                &RustExpr::path("smelt_value"),
                                *outer_return_ty,
                                *return_ty,
                                &self.render_scope(),
                            )?;
                            let delegate_command = format!(
                                "{{ let smelt_command = smelt_generator_input.borrow_mut().take().unwrap_or(SmeltGeneratorCommand::Next(None)); match smelt_command {{ SmeltGeneratorCommand::Next(smelt_value) => SmeltGeneratorCommand::Next(smelt_value.map(|smelt_value| {sent})), SmeltGeneratorCommand::Return(smelt_value) => SmeltGeneratorCommand::Return(smelt_value.map(|smelt_value| {returned_command})), SmeltGeneratorCommand::Throw(smelt_error) => SmeltGeneratorCommand::Throw(smelt_error) }} }}",
                                sent = sent.delimited(),
                                returned_command = returned_command.delimited()
                            );
                            let delegation = delegate_loop(
                                "smelt_arm",
                                *is_async,
                                &forwarded,
                                &delegate_command,
                                &completed,
                            );
                            format!(
                                "{{ let mut smelt_delegate_command = SmeltGeneratorCommand::Next(None); {delegation} }}"
                            )
                        }
                        Some(Type::List(item_ty) | Type::Set(item_ty)) => {
                            let forwarded = self.rendered_at_type(
                                &RustExpr::path("smelt_value"),
                                *item_ty,
                                *outer_yield_ty,
                                &self.render_scope(),
                            )?;
                            format!(
                                "{{ for smelt_value in smelt_arm.clone().into_iter() {{ smelt_co.yield_({forwarded}).await; {consume_outer_sent}; }} {default} }}",
                                forwarded = forwarded.delimited(),
                                default = ok("Default::default()".to_owned())
                            )
                        }
                        Some(Type::String | Type::PyStr) => {
                            let forwarded = self.rendered_at_type(
                                &RustExpr::path("smelt_value"),
                                member_ty,
                                *outer_yield_ty,
                                &self.render_scope(),
                            )?;
                            format!(
                                "{{ for smelt_char in smelt_arm.chars() {{ let smelt_value = smelt_char.to_string(); smelt_co.yield_({forwarded}).await; {consume_outer_sent}; }} {default} }}",
                                forwarded = forwarded.delimited(),
                                default = ok("Default::default()".to_owned())
                            )
                        }
                        _ => {
                            return Err(EmitError::new(
                                "yield* union contains a non-iterable member",
                            ));
                        }
                    };
                    arms.push(format!(
                        "{}::M{index}(smelt_arm) => {{ {body} }}",
                        self.union_name(generator_ty)
                    ));
                }
                Ok(RustExpr::atom(format!(
                    "match {operand} {{ {} }}",
                    arms.join(", "),
                    operand = operand.delimited()
                )))
            }
            _ => Err(EmitError::new("yield* has non-iterable operand")),
        }
    }

    /// `yield* operand` as the fallible call its terminator makes: the
    /// delegation loop as a `Result` (a delegate's throw is its `Err`),
    /// completing at `dest_ty`. Its text awaits, so a `try` matches it in place.
    pub(super) fn generator_delegate_call(
        &self,
        generator: &Operand,
        dest_ty: Option<TypeId>,
    ) -> Result<(call::RenderedCall, TypeId), EmitError> {
        let completion_ty = dest_ty
            .ok_or_else(|| EmitError::new("yield* needs the type its completion is bound at"))?;
        let delegation = self.generator_delegate_expr(generator, completion_ty, true)?;
        Ok((
            call::RenderedCall::propagating_suspending(delegation),
            completion_ty,
        ))
    }

    /// `[...gen]` / `Array.from(gen)` over a synchronous generator as the
    /// fallible call its terminator makes: the yields as a fresh list of the
    /// yield type (the destination's coercion converts the items), or the
    /// body's throw.
    pub(super) fn generator_collect_call(
        &self,
        generator: &Operand,
    ) -> Result<(call::RenderedCall, TypeId), EmitError> {
        let Some(Type::Generator {
            is_async: false,
            yield_ty,
            ..
        }) = self.mir.types.get(self.operand_ty(generator)?).cloned()
        else {
            return Err(EmitError::new(
                "draining a generator needs a synchronous generator",
            ));
        };
        let list_ty = self.type_id(Type::List(yield_ty))?;
        let receiver = self.operand_expr(generator)?;
        Ok((
            call::RenderedCall::propagating(
                receiver.postfix(".try_collect_yields().map(SmeltList::new)"),
            ),
            list_ty,
        ))
    }

    /// `const [a, b] = gen` over a synchronous generator as the fallible call
    /// its terminator makes: at most `count` yields as a fresh list of the
    /// yield type, after which the generator is closed (`IteratorClose`), or
    /// the throw of its body or its close.
    pub(super) fn generator_take_call(
        &self,
        generator: &Operand,
        count: usize,
    ) -> Result<(call::RenderedCall, TypeId), EmitError> {
        let Some(Type::Generator {
            is_async: false,
            yield_ty,
            ..
        }) = self.mir.types.get(self.operand_ty(generator)?).cloned()
        else {
            return Err(EmitError::new(
                "taking from a generator needs a synchronous generator",
            ));
        };
        let list_ty = self.type_id(Type::List(yield_ty))?;
        let receiver = self.operand_expr(generator)?;
        Ok((
            call::RenderedCall::propagating(
                receiver.postfix(format!(".try_take_yields({count}).map(SmeltList::new)")),
            ),
            list_ty,
        ))
    }

    /// Whether this generator's body records how it completes
    /// (`SmeltCompletion`). A `finally` or a `yield*` around a suspension may
    /// end a `return(v)` with another value; any other body ends with `v`. Only an
    /// untyped caller asks.
    fn records_completion(&self) -> bool {
        self.context.demand().has(Need::Unknown)
            && self.function.is_generator
            && !self.function.is_async
            && self.function.blocks.iter().any(|block| {
                block.statements.iter().any(|statement| {
                    matches!(
                        statement.value(),
                        Some(
                            Rvalue::GeneratorYield {
                                cleanup: Some(_),
                                ..
                            } | Rvalue::GeneratorYield {
                                delegate: Some(_),
                                ..
                            }
                        )
                    )
                })
            })
    }

    /// What a synchronous generator that records how it completes adds to its
    /// construction: the cell, before the producer; the body's handle on it, in
    /// the producer; and the generator's own. All empty for any other body.
    pub(super) fn completion_cell(&self) -> [&'static str; 3] {
        if !self.records_completion() {
            return [""; 3];
        }
        [
            "let smelt_generator_completion = ::std::rc::Rc::new(::std::cell::Cell::new(SmeltCompletion::Own)); let smelt_generator_producer_completion = smelt_generator_completion.clone(); ",
            "let smelt_generator_completion = smelt_generator_producer_completion; ",
            ".completing(smelt_generator_completion)",
        ]
    }

    /// The generator `value` of type `ty` as the object an untyped caller
    /// drives, each value that crosses converted by its type.
    pub(super) fn erased_generator(
        &self,
        value: &RustExpr,
        ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let Some(&Type::Generator {
            yield_ty,
            return_ty,
            next_ty,
            ..
        }) = self.mir.types.get(ty)
        else {
            return Err(EmitError::new("an erased generator is a generator"));
        };
        let unknown = self.type_id(Type::Unknown)?;
        let scope = self.render_scope();
        let crossing = |from: TypeId, to: TypeId| {
            let converted =
                self.rendered_at_type(&RustExpr::bound("smelt_value"), from, to, &scope)?;
            Ok::<_, EmitError>(format!(
                "|smelt_value: {}| {}",
                self.collected_container_type(from, &scope)?,
                converted.delimited()
            ))
        };
        let conversions = [
            crossing(unknown, next_ty)?,
            crossing(unknown, return_ty)?,
            crossing(yield_ty, unknown)?,
            crossing(return_ty, unknown)?,
        ];
        Ok(value.postfix(self.carrier_format(
            self.carrier()?,
            format_args!(".into_erased({})", conversions.join(", ")),
        )))
    }

    /// The resume closure a synchronous generator's `SmeltGenerator::new`
    /// takes, over the `genawaiter` producer `smelt_generator`.
    ///
    /// It answers the step, or the body's throw as `Err` when `can_throw`, so
    /// `try_resume` delivers the throw to a `try` around the `.next()` that
    /// resumed it.
    pub(super) fn sync_generator_resume_closure(can_throw: bool) -> &'static str {
        if can_throw {
            "move |smelt_value| { *smelt_generator_input.borrow_mut() = Some(smelt_value); match smelt_generator.resume() { genawaiter::GeneratorState::Yielded(smelt_value) => Ok(SmeltGeneratorResult::Yielded(smelt_value)), genawaiter::GeneratorState::Complete(smelt_value) => smelt_value.map(SmeltGeneratorResult::Complete) } }"
        } else {
            "move |smelt_value| { *smelt_generator_input.borrow_mut() = Some(smelt_value); match smelt_generator.resume() { genawaiter::GeneratorState::Yielded(smelt_value) => Ok(SmeltGeneratorResult::Yielded(smelt_value)), genawaiter::GeneratorState::Complete(smelt_value) => Ok(SmeltGeneratorResult::Complete(smelt_value)) } }"
        }
    }
}
