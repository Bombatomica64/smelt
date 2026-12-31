//! Call and `await` terminators: the plain statement form, and the throwing form
//! that routes `Ok` and `Err` to their continuations.

use super::*;
use crate::rust::{RustExpr, RustType};

impl FunctionEmitter<'_> {
    /// Emits the assignment part of a call terminator without following it.
    pub(in crate::emitter) fn emit_call_terminator_statement(
        &self,
        callee: &Callee,
        args: &[Operand],
        dest: LocalId,
        out: &mut String,
    ) -> Result<(), EmitError> {
        self.give_back_before(callee, out)?;
        let _reads = self.enter_statement(Some(dest));
        let local = self.local_decl(dest)?;
        let name = self.local_name(dest)?;
        // A `Function`-typed call result whose only consumer erases it back to
        // `SmeltUnknown` re-renders the call at the erase site (see
        // `coercion::erased_call_assignment_expr`). Emitting the typed-callback
        // binding here would be a dead store that also evaluates the call a
        // second time, double-moving its arguments. Suppress it so the single
        // re-inlined erase is the lone evaluation.
        if self.function_call_result_dead_when_erased(dest)? {
            self.mark_local_declared(dest);
            return Ok(());
        }
        if !self.local_has_uses(dest)
            && self
                .mir
                .types
                .get(local.ty)
                .is_some_and(Type::is_bare_absent)
        {
            // A discarded (void) call still needs the convert-in-place adapter
            // when it forwards a `&mut` list whose element type differs from the
            // callee's: the callee mutates the erased temporary and those
            // mutations must be written back through the reference even though
            // the returned value is dropped.
            if let Some(adapter) = self.static_call_mut_list_adapter(callee, args, local.ty)? {
                out.push_str(&format!(
                    "    let _ = {adapter};\n",
                    adapter = adapter.delimited()
                ));
                self.mark_local_declared(dest);
                return Ok(());
            }
            let call_text = self
                .rendered_call(callee, args, Some(local.ty))?
                .into_expression();
            let call_text = self.counted_answer(callee, args, call_text, local.ty)?;
            out.push_str(&format!(
                "    let _ = {call_text};\n",
                call_text = call_text.delimited()
            ));
            self.mark_local_declared(dest);
            return Ok(());
        }
        let mut call_text = if self.in_closure {
            self.closure_call_expr_for_dest(callee, args, local.ty)?
        } else {
            self.call_expr_for_dest(callee, args, local.ty)?
        };
        // A fresh list the frame keeps in a plain `Vec<T>` takes the
        // returned list's elements (`emitter::vec_list_locals`).
        if self.local_is_vec_list(dest) {
            call_text = call_text.into_vec_elements();
        }
        if self.hold_claimed_answer(dest, &call_text)
            || self.assign_escaping_result(dest, &call_text, out)?
        {
            return Ok(());
        }
        let mutability = if self.local_binding_needs_mut(dest) {
            "mut "
        } else {
            ""
        };
        if matches!(
            self.mir.types.get(local.ty),
            Some(Type::Future(_) | Type::Function(_))
        ) {
            out.push_str(&format!(
                "    let {mutability}{name} = {call_text};\n",
                call_text = call_text.delimited()
            ));
        } else {
            out.push_str(&format!(
                "    let {mutability}{name}: {} = {call_text};\n",
                self.call_dest_type(callee, dest, local.ty)?,
                call_text = call_text.delimited()
            ));
        }
        self.mark_local_declared(dest);
        Ok(())
    }

    /// The Rust type a call's destination binding is declared at.
    ///
    /// A base initializer answers the receiver it was handed, which is `Self`:
    /// the derived instance under construction. Its MIR type names the class
    /// whose constructor issued the `super(..)`, and inside an initializer copy
    /// re-emitted further down the chain (`Point3`'s constructor inside `impl
    /// Point4`) that class is NOT the impl's type.
    fn call_dest_type(
        &self,
        callee: &Callee,
        dest: LocalId,
        ty: TypeId,
    ) -> Result<RustType, EmitError> {
        if matches!(callee, Callee::BaseInit(_)) {
            return Ok(RustType::raw("Self"));
        }
        self.local_declaration_type(dest, ty)
    }

    /// Emits the binding part of a non-throwing `await` without following it.
    ///
    /// Extracted from [`Self::emit_terminator`] so the loop-body emitters can
    /// bind the awaited value and then continue in loop context instead of
    /// delegating to `emit_terminator`, which would emit the successor region as
    /// a fresh top-level block and lose the surrounding loop's back edge.
    pub(super) fn emit_await_terminator_statement(
        &self,
        future: &Operand,
        dest: LocalId,
        out: &mut String,
    ) -> Result<(), EmitError> {
        let local = self.local_decl(dest)?;
        let name = self.local_name(dest)?;
        let mutability = if self.local_binding_needs_mut(dest) {
            "mut "
        } else {
            ""
        };
        let awaited = self.awaited(&self.await_operand_expr(future)?);
        let raw_value = RustExpr::loose(format!("{}?", awaited.tight()));
        let source_ty = self.awaited_output_ty(future)?;
        let value = self.rendered_at_type(&raw_value, source_ty, local.ty, &self.render_scope())?;
        if self.assign_escaping_result(dest, &value, out)? {
            return Ok(());
        }
        if matches!(
            self.mir.types.get(local.ty),
            Some(Type::Future(_) | Type::Function(_))
        ) {
            out.push_str(&format!(
                "    let {mutability}{name} = {value};\n",
                value = value.delimited()
            ));
        } else {
            out.push_str(&format!(
                "    let {mutability}{name}: {} = {value};\n",
                self.rendered_type(local.ty)?,
                value = value.delimited()
            ));
        }
        self.mark_local_declared(dest);
        Ok(())
    }

    /// Emits a throwing call with explicit normal and exception continuations.
    pub(in crate::emitter) fn emit_throwing_call_terminator(
        &self,
        callee: &Callee,
        args: &[Operand],
        dest: LocalId,
        target: smelt_mir::BlockId,
        handler: smelt_mir::ExceptionHandler,
        continuation: &Continuation<'_>,
        out: &mut String,
    ) -> Result<(), EmitError> {
        let _reads = self.enter_statement(Some(dest));
        // As before a member read that is a statement (`emit_statement`).
        if let Some(snapshot) = self.receiver_snapshot_statement(dest)? {
            out.push_str(&snapshot);
        }
        let attempt = self.call_attempt(callee, args, dest)?;
        self.emit_attempt(&attempt, dest, target, handler, continuation, out)
    }

    /// Emits an awaited rejecting future with explicit normal and exception continuations.
    pub(in crate::emitter) fn emit_throwing_await_terminator(
        &self,
        future: &Operand,
        dest: LocalId,
        target: smelt_mir::BlockId,
        handler: smelt_mir::ExceptionHandler,
        continuation: &Continuation<'_>,
        out: &mut String,
    ) -> Result<(), EmitError> {
        let attempt = self.await_attempt(future, dest)?;
        self.emit_attempt(&attempt, dest, target, handler, continuation, out)
    }

    /// A call that has an unwind edge, as an [`Attempt`].
    fn call_attempt(
        &self,
        callee: &Callee,
        args: &[Operand],
        dest: LocalId,
    ) -> Result<Attempt, EmitError> {
        let ty = self.local_decl(dest)?.ty;
        let dest_type = if matches!(
            self.mir.types.get(ty),
            Some(Type::Function(_) | Type::Future(_))
        ) {
            None
        } else {
            Some(self.call_dest_type(callee, dest, ty)?.into_string())
        };
        if let Some((function, given)) = self.called_value(callee, args)?
            && self.may_be_counted(&function, given)?
        {
            // One of two calls runs, each with its own way to fail.
            let counted = self.call_expr_for_dest(callee, args, ty)?;
            let answer = self.rendered_type(ty)?;
            return Ok(Attempt {
                result: panic_guarded(&RustExpr::atom(format!(
                    "(|| -> Result<{answer}, {ERROR_BOX}> {{ Ok({}) }})()",
                    counted.delimited()
                ))),
                value: RustExpr::path("__smelt_value"),
                dest_type,
                failures: Failures::ErrorOrPanic,
                borrows: false,
            });
        }
        let rendered = self.rendered_call(callee, args, Some(ty))?;
        if !rendered.propagates() {
            // A native `async fn` call is wrapped in `SmeltFuture` here exactly
            // as at a plain call destination: a `Future`-typed local always
            // holds the shared, `Clone` promise handle, never Rust's anonymous
            // `impl Future`, so a later copy read or `await` can clone it.
            let call = self.wrap_native_async_call_expr(callee, rendered.into_call())?;
            return Ok(Attempt {
                result: panic_guarded(&call),
                value: self.infallible_result_value(callee, args, ty)?,
                dest_type,
                failures: Failures::Panic,
                borrows: false,
            });
        }
        let suspends = rendered.suspends();
        let in_place = rendered.runs_in_place();
        let call = rendered.into_call();
        Ok(Attempt {
            // A call that awaits, or that cannot panic, runs in place, outside
            // any `catch_unwind`: its `Result` is its only failure channel.
            result: if in_place { call } else { panic_guarded(&call) },
            value: self.fallible_result_value(callee, args, ty, suspends)?,
            dest_type,
            failures: if in_place {
                Failures::Error
            } else {
                Failures::ErrorOrPanic
            },
            borrows: in_place && self.call_reads_through_ref_cell(callee, args),
        })
    }

    /// An `await` that has an unwind edge, as an [`Attempt`].
    ///
    /// The awaited value carries the future's real emitted output type, which
    /// may differ from the destination local's type (an erased callee yields
    /// `SmeltUnknown`). A `void`/`()` destination discards its result entirely,
    /// so no coercion is computed for it.
    fn await_attempt(&self, future: &Operand, dest: LocalId) -> Result<Attempt, EmitError> {
        let ty = self.local_decl(dest)?.ty;
        let awaited = self.await_operand_expr(future)?;
        let is_unit = self.mir.types.get(ty).is_some_and(Type::is_bare_absent);
        let value = if is_unit {
            // The block answers `()`; a bare `null` destination its `JsNull`.
            let unit = self.default_value(ty)?;
            if unit.as_str() == "()" {
                RustExpr::atom("{ let _ = __smelt_value; }")
            } else {
                RustExpr::atom(format!("{{ let _ = __smelt_value; {} }}", unit.as_str()))
            }
        } else {
            self.rendered_at_type(
                &RustExpr::path("__smelt_value"),
                self.awaited_output_ty(future)?,
                ty,
                &self.render_scope(),
            )?
        };
        let dest_type = if matches!(
            self.mir.types.get(ty),
            Some(Type::Future(_) | Type::Function(_))
        ) {
            None
        } else {
            Some(self.rendered_type(ty)?.into_string())
        };
        Ok(Attempt {
            result: self.awaited(&awaited),
            value,
            dest_type,
            failures: Failures::Error,
            borrows: self.operand_reads_through_ref_cell(future),
        })
    }

    /// Whether what a call is given is read through a cell it leaves borrowed
    /// ([`Self::operand_reads_through_ref_cell`]).
    fn call_reads_through_ref_cell(&self, callee: &Callee, args: &[Operand]) -> bool {
        let mut found = args
            .iter()
            .any(|operand| self.operand_reads_through_ref_cell(operand));
        let mut read = |operand: &Operand| found |= self.operand_reads_through_ref_cell(operand);
        match callee {
            Callee::Op(op, _) => op.reads(&mut read),
            Callee::Indirect(function) => read(function),
            Callee::Static(..) | Callee::Builtin(_) | Callee::BaseInit(_) => {}
        }
        found
    }

    /// Emit `attempt` as the terminator whose normal successor is `target`
    /// and whose unwind edge enters `handler`.
    fn emit_attempt(
        &self,
        attempt: &Attempt,
        dest: LocalId,
        target: smelt_mir::BlockId,
        handler: smelt_mir::ExceptionHandler,
        continuation: &Continuation<'_>,
        out: &mut String,
    ) -> Result<(), EmitError> {
        if self.flow.catch_is_open(handler.catch_block) {
            self.emit_attempt_in_open_try(attempt, dest, handler, out)?;
            return self.emit_continuation(target, continuation, out);
        }
        if let Some(loop_join) = self.throwing_loop_join(target, handler.catch_block, continuation)
        {
            let mut buffered = String::new();
            let joined = self.loop_join_attempt(
                loop_join,
                continuation,
                |buffer| {
                    self.emit_attempt_match(
                        attempt,
                        dest,
                        target,
                        handler,
                        continuation,
                        Some(loop_join),
                        buffer,
                    )
                },
                &mut buffered,
            )?;
            if joined {
                out.push_str(&buffered);
                return Ok(());
            }
        }
        self.emit_attempt_match(attempt, dest, target, handler, continuation, None, out)
    }

    /// `attempt` as a two-arm `match`: the normal continuation under `Ok`, the
    /// `catch` block under `Err`.
    ///
    /// The arms' join is `loop_join` inside an enclosing loop body (registered
    /// as a pending join by the caller), and the region's own join rule
    /// otherwise.
    #[expect(
        clippy::too_many_arguments,
        reason = "the terminator's operands, its continuation, and the loop-body join"
    )]
    fn emit_attempt_match(
        &self,
        attempt: &Attempt,
        dest: LocalId,
        target: smelt_mir::BlockId,
        handler: smelt_mir::ExceptionHandler,
        continuation: &Continuation<'_>,
        loop_join: Option<smelt_mir::BlockId>,
        out: &mut String,
    ) -> Result<(), EmitError> {
        // Rejoin the arms at their common tail when the region allows it (see
        // `throwing_join`): each arm stops there and the tail is emitted once.
        let declared_before_arms = self.declared_scope();
        let join = match continuation {
            Continuation::InLoop { .. } => loop_join,
            Continuation::Block | Continuation::Region { .. } => {
                self.throwing_continuation_join(target, handler.catch_block, continuation)
            }
        };
        let fresh_visited = BlockIdSet::default();
        let joined_continuation = join.map(|stop| match continuation {
            Continuation::Block => Continuation::Region {
                stop,
                visited: &fresh_visited,
            },
            Continuation::Region { visited, .. } => Continuation::Region { stop, visited },
            // The arms end at the join through the pending loop-body join
            // the caller registered (`loop_join_stop_hit`).
            Continuation::InLoop {
                continue_target,
                break_target,
                visited,
            } => Continuation::InLoop {
                continue_target: *continue_target,
                break_target: *break_target,
                visited,
            },
        });
        let arm_continuation = joined_continuation.as_ref().unwrap_or(continuation);
        let hoist_dest = join.is_some_and(|tail| {
            !self.is_local_declared(dest) && self.join_tail_reads_local(tail, dest)
        });
        let name = self.local_name(dest)?;
        if hoist_dest {
            out.push_str(&self.throwing_dest_predeclaration(dest, attempt.dest_type.as_deref())?);
            self.mark_local_declared(dest);
        }
        let (success_head, failure_head) = self.match_heads(attempt, handler)?;
        out.push_str(&success_head);
        let value = attempt.value.delimited();
        if hoist_dest || self.flow.escapes_catch(dest) {
            out.push_str(&format!("            {name} = {value};\n"));
        } else {
            let mutability = if self.local_binding_needs_mut(dest) {
                "mut "
            } else {
                ""
            };
            let annotation = attempt
                .dest_type
                .as_ref()
                .map_or_else(String::new, |text| format!(": {text}"));
            out.push_str(&format!(
                "            let {mutability}{name}{annotation} = {value};\n"
            ));
        }
        self.mark_local_declared(dest);
        let __smelt_arm_declared = self.declared_scope();
        self.emit_continuation(target, arm_continuation, out)?;
        out.push_str("        }\n");
        // Each arm of the emitted `match` re-emits the SAME continuation, and
        // each is its own Rust lexical scope. Restoring the declaration set
        // before the next arm is what makes it declare its own copy of a join
        // temporary instead of assigning to the name the first arm declared --
        // the E0425 in `top-level-try-await-tail.md` (in git history). The same
        // snapshot-per-arm rule the closure emitter already follows.
        __smelt_arm_declared.reset();
        out.push_str(&failure_head);
        if let Some(exception_local) = handler.exception_local {
            self.mark_local_declared(exception_local);
        }
        self.emit_continuation(handler.catch_block, arm_continuation, out)?;
        __smelt_arm_declared.close();
        out.push_str("        }\n");
        out.push_str("    }\n");
        if let Some(rejoin) = join {
            declared_before_arms.close();
            if hoist_dest {
                self.mark_local_declared(dest);
            }
            self.emit_throwing_continuation_tail(rejoin, continuation, out)?;
        } else {
            // No join: the continuation was emitted inside the arms, and the
            // declarations stay as the arms left them.
            declared_before_arms.keep();
        }
        Ok(())
    }

    /// `attempt` inside the labelled block of its `try` (`catch_region`): a
    /// `match` answering the value, whose failing arms store the caught one
    /// and leave the block.
    fn emit_attempt_in_open_try(
        &self,
        attempt: &Attempt,
        dest: LocalId,
        handler: smelt_mir::ExceptionHandler,
        out: &mut String,
    ) -> Result<(), EmitError> {
        let jump = flow_state::try_label(handler.catch_block);
        // A binding nothing reads has no declaration to store into.
        let binding = handler
            .exception_local
            .filter(|local| self.flow.escapes_catch(*local));
        let mut arms = String::new();
        if let Some(local) = binding {
            let place = self.assignment_place_expr(&Place::Local(local))?;
            for failure in self.failing_arms(attempt, local)? {
                arms.push_str(&format!(
                    "        {} => {{\n{}            {} = {};\n            break {jump};\n        }}\n",
                    failure.pattern,
                    failure.message,
                    place.delimited(),
                    failure.caught.delimited()
                ));
            }
        } else {
            arms.push_str(&format!(
                "        {} => break {jump},\n",
                attempt.failures.any_failure_pattern()
            ));
        }
        let text = RustExpr::loose(format!(
            "match {} {{\n        {} => {},\n{arms}    }}",
            attempt.result.delimited(),
            attempt.failures.success_pattern(),
            attempt.value.delimited(),
        ));
        if self.assign_escaping_result(dest, &text, out)? {
            return Ok(());
        }
        let name = self.local_name(dest)?;
        let mutability = if self.local_binding_needs_mut(dest) {
            "mut "
        } else {
            ""
        };
        let annotation = attempt
            .dest_type
            .as_ref()
            .map_or_else(String::new, |ty| format!(": {ty}"));
        out.push_str(&format!(
            "    let {mutability}{name}{annotation} = {};\n",
            text.delimited()
        ));
        self.mark_local_declared(dest);
        Ok(())
    }

    /// The text opening `attempt`'s `match` and its success arm, and the text
    /// opening its one failing arm, which binds the `catch` parameter.
    ///
    /// A call whose two failure channels give the parameter its value in two
    /// ways is settled into one `Result` first, so the `catch` block has one
    /// arm to stand in.
    fn match_heads(
        &self,
        attempt: &Attempt,
        handler: smelt_mir::ExceptionHandler,
    ) -> Result<(String, String), EmitError> {
        // A `match` keeps what its subject borrows until the last arm ends, and the
        // arms are the rest of the `try`, which may assign the same variable.
        let (computed, result) = if attempt.borrows {
            let result = attempt.result.delimited();
            (
                format!("    let smelt_outcome = {result};\n"),
                "smelt_outcome",
            )
        } else {
            (String::new(), attempt.result.delimited())
        };
        let opening = |subject: &str, success: &str| {
            format!("{computed}    match {subject} {{\n        {success} => {{\n")
        };
        let success = attempt.failures.success_pattern();
        let Some(binding) = handler.exception_local else {
            return Ok((
                opening(result, success),
                format!("        {} => {{\n", attempt.failures.any_failure_pattern()),
            ));
        };
        let name = self.local_name(binding)?;
        let failures = self.failing_arms(attempt, binding)?;
        if let [failure] = failures.as_slice() {
            return Ok((
                opening(result, success),
                format!(
                    "        {} => {{\n{}{}",
                    failure.pattern,
                    failure.message,
                    self.exception_binding_expr(binding, &name, &failure.caught)
                        .delimited()
                ),
            ));
        }
        let mut arms = String::new();
        for failure in &failures {
            let caught = failure.caught.delimited();
            arms.push_str(&if failure.message.is_empty() {
                format!("        {} => Err({caught}),\n", failure.pattern)
            } else {
                format!(
                    "        {} => {{\n{}            Err({caught})\n        }}\n",
                    failure.pattern, failure.message
                )
            });
        }
        Ok((
            format!(
                "    let smelt_outcome = match {result} {{\n        {success} => Ok(__smelt_value),\n{arms}    }};\n{}",
                opening("smelt_outcome", "Ok(__smelt_value)")
            ),
            if self.is_local_declared(binding) {
                format!("        Err(__smelt_error) => {{\n            {name} = __smelt_error;\n")
            } else {
                format!("        Err({name}) => {{\n")
            },
        ))
    }

    /// The failing arms of `attempt`, each with the value the `catch` parameter
    /// `binding` holds for it.
    fn failing_arms(
        &self,
        attempt: &Attempt,
        binding: LocalId,
    ) -> Result<Vec<FailingArm>, EmitError> {
        let ty = self.local_decl(binding)?.ty;
        let error = |pattern: &str| -> Result<FailingArm, EmitError> {
            Ok(FailingArm {
                pattern: pattern.to_owned(),
                message: String::new(),
                caught: self.caught_error_value(ty, &RustExpr::path("__smelt_error"))?,
            })
        };
        Ok(match attempt.failures {
            Failures::Error => vec![error("Err(__smelt_error)")?],
            Failures::Panic => vec![self.panic_arm(ty)?],
            Failures::ErrorOrPanic => {
                vec![error("Ok(Err(__smelt_error))")?, self.panic_arm(ty)?]
            }
        })
    }

    /// The arm of a caught panic, with the value a `catch` binding of type
    /// `ty` holds for it, from its message or its payload.
    ///
    /// An `unknown` binding recovers the thrown value itself: the class comes
    /// from the payload, not a hard-coded `Error`, so a `URIError` routed
    /// through the panic channel still answers `error.name === 'URIError'`.
    /// See `runtime/thrown.rs` for why that record is a real dynamic boundary
    /// rather than avoidable erasure.
    fn panic_arm(&self, ty: TypeId) -> Result<FailingArm, EmitError> {
        let from_message = match self.mir.types.get(ty) {
            Some(Type::String) => RustExpr::chain("JsString::from(__smelt_error.as_str())"),
            Some(Type::PyStr) => RustExpr::path("__smelt_error"),
            _ if self.is_py_exception_type(ty) => {
                return Ok(FailingArm {
                    pattern: "Err(__smelt_panic)".to_owned(),
                    message: String::new(),
                    caught: RustExpr::atom("SmeltPyException::from_panic(&*__smelt_panic)"),
                });
            }
            Some(Type::Unknown) => {
                return Ok(FailingArm {
                    pattern: "Err(__smelt_panic)".to_owned(),
                    message: String::new(),
                    caught: crate::thrown::caught_panic_error_value_expr("__smelt_panic"),
                });
            }
            _ => {
                return Ok(FailingArm {
                    pattern: "Err(_)".to_owned(),
                    message: String::new(),
                    caught: self.default_value(ty)?,
                });
            }
        };
        Ok(FailingArm {
            pattern: "Err(__smelt_panic)".to_owned(),
            message: format!(
                "            let __smelt_error = {};\n",
                crate::thrown::caught_panic_message_expr("__smelt_panic").delimited()
            ),
            caught: from_message,
        })
    }

    /// Assign the result of a call or `await` to `dest` when `dest` is
    /// declared ahead of an open `try` (`catch_region`), and answer whether it
    /// was: a `let` here would shadow the declaration the `catch` block and
    /// the code after the `try` read.
    fn assign_escaping_result(
        &self,
        dest: LocalId,
        value: &RustExpr,
        out: &mut String,
    ) -> Result<bool, EmitError> {
        if !self.flow.escapes_catch(dest) {
            return Ok(false);
        }
        let place = self.assignment_place_expr(&Place::Local(dest))?;
        out.push_str(&format!(
            "    {} = {};\n",
            place.delimited(),
            value.delimited()
        ));
        self.mark_local_declared(dest);
        Ok(true)
    }

    /// The caught `__smelt_value` of an infallible call, at the destination's
    /// type.
    ///
    /// A fully-erased callee returns its future/handle at the erased item
    /// type (e.g. `SmeltFuture<SmeltUnknown>`) while a specialized call site
    /// declares a concrete `Future<T>`. Coerce the caught value from the
    /// call's actual emitted type to the destination so a later `await` yields
    /// `T` directly; when they already match, `rendered_at_type` returns the
    /// value unchanged. A function-typed destination is moved as it is unless
    /// the call emits another callable shape: an erased callee returns
    /// `SmeltErasedFunction` where the call site holds a typed callable
    /// (radash `tryit(func)(cb)` inside a `try`), which is adapted.
    fn infallible_result_value(
        &self,
        callee: &Callee,
        args: &[Operand],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let value = RustExpr::path("__smelt_value");
        let function_kept = matches!(self.mir.types.get(dest_ty), Some(Type::Function(_)))
            && self.rendered_type(self.call_emitted_source_ty(callee, args, dest_ty)?)?
                == self.rendered_type(dest_ty)?;
        if function_kept {
            return Ok(value);
        }
        self.call_result_at(&value, callee, args, dest_ty)
    }

    /// The caught `__smelt_value` of a fallible call, at the destination's
    /// type.
    ///
    /// It is the value the EMITTED call produced, so it is coerced from the
    /// type that call evaluates to, not from the callee's DECLARED return
    /// (Seam 3, `emitter::seam_assertions`): a generic callee monomorphized at
    /// this call site (`firstK<T>(..): T[]` called with numbers) evaluates to
    /// `SmeltList<f64>` where the declared return renders
    /// `SmeltList<SmeltUnknown>`. A call that suspends runs in place, so its
    /// value is the settled one, not the future.
    fn fallible_result_value(
        &self,
        callee: &Callee,
        args: &[Operand],
        dest_ty: TypeId,
        suspends: bool,
    ) -> Result<RustExpr, EmitError> {
        let emitted = self.call_emitted_source_ty(callee, args, dest_ty)?;
        let source_ty = match self.mir.types.get(emitted) {
            Some(Type::Future(settled))
                if suspends && !matches!(self.mir.types.get(dest_ty), Some(Type::Future(_))) =>
            {
                *settled
            }
            _ => emitted,
        };
        self.rendered_at_type(
            &RustExpr::path("__smelt_value"),
            source_ty,
            dest_ty,
            &self.render_scope(),
        )
    }

    /// The statement binding a `catch` parameter to the caught `value`.
    ///
    /// A catch parameter that is already declared — predeclared at function
    /// scope because the code after the `try` reads it — is ASSIGNED: the
    /// rejoined continuation (`throwing_join`) runs after the `match`, outside
    /// the arm, so a `let` in the arm would shadow it and the tail would read
    /// the unassigned outer binding. Otherwise it is a fresh `let`.
    fn exception_binding_expr(&self, local: LocalId, name: &str, value: &RustExpr) -> RustExpr {
        if self.is_local_declared(local) {
            RustExpr::loose(format!(
                "            {name} = {value};\n",
                value = value.delimited()
            ))
        } else {
            RustExpr::loose(format!(
                "            let {name} = {value};\n",
                value = value.delimited()
            ))
        }
    }
}

/// A throwing call or `await` of a `try` body, ready to be matched on.
struct Attempt {
    /// The expression answering the `Result` (or nested `Result`s).
    result: RustExpr,
    /// The produced `__smelt_value`, at the destination's type.
    value: RustExpr,
    /// The annotation of the destination's `let`, when it carries one.
    dest_type: Option<String>,
    /// How the expression fails.
    failures: Failures,
    /// Whether computing it leaves a cell borrowed until the statement ends. Under
    /// `catch_unwind` a call lets go of it at the end of its closure.
    borrows: bool,
}

/// The channels an [`Attempt`] can fail through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Failures {
    /// `Err(error)`: a suspended call or an `await`.
    Error,
    /// `Err(payload)`: an infallible call run where a panic is caught.
    Panic,
    /// `Ok(Err(error))` or `Err(payload)`: a fallible call run there.
    ErrorOrPanic,
}

impl Failures {
    /// The pattern binding the value of an attempt that did not fail.
    const fn success_pattern(self) -> &'static str {
        match self {
            Self::Error | Self::Panic => "Ok(__smelt_value)",
            Self::ErrorOrPanic => "Ok(Ok(__smelt_value))",
        }
    }

    /// The pattern of every failure, binding nothing.
    const fn any_failure_pattern(self) -> &'static str {
        match self {
            Self::Error | Self::Panic => "Err(_)",
            Self::ErrorOrPanic => "Ok(Err(_)) | Err(_)",
        }
    }
}

/// One failing arm of an [`Attempt`].
struct FailingArm {
    /// The arm's pattern.
    pattern: String,
    /// The statement computing the panic's message, when `caught` reads it.
    message: String,
    /// The caught value at the type of the `catch` binding.
    caught: RustExpr,
}

/// `call` run where a panic is caught, answering `Result<T, payload>`.
fn panic_guarded(call: &RustExpr) -> RustExpr {
    RustExpr::atom(format!(
        "{{ smelt_panic_catch_enter(); let smelt_caught = ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(|| {})); smelt_panic_catch_leave(); smelt_caught }}",
        call.delimited()
    ))
}
