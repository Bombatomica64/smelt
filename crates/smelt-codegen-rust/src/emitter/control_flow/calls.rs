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
        if !self.local_has_uses(dest) && self.mir.types.get(local.ty) == Some(&Type::None) {
            // A discarded (void) call still needs the convert-in-place adapter
            // when it forwards a `&mut` list whose element type differs from the
            // callee's: the callee mutates the erased temporary and those
            // mutations must be written back through the reference even though
            // the returned value is dropped.
            if let Callee::Static(func) = callee
                && let Some(adapter) = self.static_call_mut_list_adapter(*func, args, local.ty)?
            {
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
            out.push_str(&format!(
                "    let _ = {call_text};\n",
                call_text = call_text.delimited()
            ));
            self.mark_local_declared(dest);
            return Ok(());
        }
        let mut call_text = self.call_expr_for_dest(callee, args, local.ty)?;
        // A fresh list the frame keeps in a plain `Vec<T>` takes the
        // returned list's elements (`emitter::vec_list_locals`).
        if self.local_is_vec_list(dest) {
            call_text = call_text.into_vec_elements();
        }
        if self.assign_escaping_result(dest, &call_text, out)? {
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
        let raw_value = RustExpr::loose(format!(
            "{}.await?",
            self.await_operand_expr(future)?.tight()
        ));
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
        if self.flow.catch_is_open(handler.catch_block) {
            return self.emit_call_in_open_try(
                callee,
                args,
                dest,
                target,
                handler,
                continuation,
                out,
            );
        }
        if let Some(loop_join) = self.throwing_loop_join(target, handler.catch_block, continuation)
        {
            let mut buffered = String::new();
            let attempt = self.loop_join_attempt(
                loop_join,
                continuation,
                |buffer| {
                    self.emit_throwing_call_terminator_at(
                        callee,
                        args,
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
            if attempt {
                out.push_str(&buffered);
                return Ok(());
            }
        }
        self.emit_throwing_call_terminator_at(
            callee,
            args,
            dest,
            target,
            handler,
            continuation,
            None,
            out,
        )
    }

    /// [`Self::emit_throwing_call_terminator`] with the arms' join inside an
    /// enclosing loop body (`loop_join`, registered as a pending join by the
    /// caller), or `None` for the region's own join rule.
    #[expect(
        clippy::too_many_arguments,
        reason = "the terminator's operands, its continuation, and the loop-body join"
    )]
    fn emit_throwing_call_terminator_at(
        &self,
        callee: &Callee,
        args: &[Operand],
        dest: LocalId,
        target: smelt_mir::BlockId,
        handler: smelt_mir::ExceptionHandler,
        continuation: &Continuation<'_>,
        loop_join: Option<smelt_mir::BlockId>,
        out: &mut String,
    ) -> Result<(), EmitError> {
        let local = self.local_decl(dest)?;
        // Rejoin the arms at their common tail when the region allows it (see
        // `throwing_join`): each arm stops there and the tail is emitted once.
        let declared_before_arms = self.declared_scope();
        let join = match continuation {
            Continuation::InLoop { .. } => loop_join,
            Continuation::Block | Continuation::Region { .. } | Continuation::Closure { .. } => {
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
            Continuation::Closure { active, .. } => Continuation::Closure {
                active,
                stop: Some(stop),
                in_loop: true,
            },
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
        let joined_tail = join;
        let hoist_dest = joined_tail.is_some_and(|tail| {
            !self.is_local_declared(dest) && self.join_tail_reads_local(tail, dest)
        });
        let assigns_dest = hoist_dest || self.flow.escapes_catch(dest);
        let rendered = self.rendered_call(callee, args, Some(local.ty))?;
        if !rendered.propagates() {
            // A native `async fn` call is wrapped in `SmeltFuture` here exactly
            // as at a plain call destination: a `Future`-typed local always
            // holds the shared, `Clone` promise handle, never Rust's anonymous
            // `impl Future`, so a later copy read or `await` can clone it.
            let call_text = self.wrap_native_async_call_expr(callee, rendered.into_call())?;
            let name = self.local_name(dest)?;
            let dest_type_text = if matches!(
                self.mir.types.get(local.ty),
                Some(Type::Function(_) | Type::Future(_))
            ) {
                None
            } else {
                Some(self.call_dest_type(callee, dest, local.ty)?)
            };
            if hoist_dest {
                out.push_str(&self.throwing_dest_predeclaration(dest, dest_type_text.as_deref())?);
                self.mark_local_declared(dest);
            }
            out.push_str(&format!(
                "    match {} {{\n",
                panic_guarded(&call_text).delimited()
            ));
            out.push_str("        Ok(__smelt_value) => {\n");
            let mutability = if self.local_binding_needs_mut(dest) {
                "mut "
            } else {
                ""
            };
            let value_text = self.infallible_result_value(callee, args, local.ty)?;
            if assigns_dest {
                out.push_str(&format!(
                    "            {name} = {value_text};\n",
                    value_text = value_text.delimited()
                ));
            } else if let Some(type_text) = &dest_type_text {
                out.push_str(&format!(
                    "            let {mutability}{name}: {type_text} = {value_text};\n",
                    value_text = value_text.delimited()
                ));
            } else {
                out.push_str(&format!(
                    "            let {mutability}{name} = {value_text};\n",
                    value_text = value_text.delimited()
                ));
            }
            self.mark_local_declared(dest);
            let __smelt_arm_declared = self.declared_scope();
            self.emit_continuation(target, arm_continuation, out)?;
            out.push_str("        }\n");
            // Each arm of the emitted `match` re-emits the SAME continuation,
            // and each is its own Rust lexical scope. Restoring the declaration
            // set before the next arm is what makes it declare its own copy of
            // a join temporary instead of assigning to the name the first arm
            // declared -- the E0425 in
            // `top-level-try-await-tail.md` (in git history). The same
            // snapshot-per-arm rule the closure emitter already follows.
            __smelt_arm_declared.reset();
            out.push_str("        Err(__smelt_panic) => {\n");
            out.push_str(&format!(
                "            let __smelt_error = {};\n",
                crate::thrown::caught_panic_message_expr("__smelt_panic").delimited()
            ));
            if let Some(exception_local) = handler.exception_local {
                let exception_name = self.local_name(exception_local)?;
                let exception_decl = self.local_decl(exception_local)?;
                let (value, _) = self.caught_panic_value(exception_decl.ty)?;
                out.push_str(
                    self.exception_binding_expr(exception_local, &exception_name, &value)
                        .as_str(),
                );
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
            return Ok(());
        }
        let suspends = rendered.suspends();
        let raw_call = rendered.into_call();
        let name = self.local_name(dest)?;
        let dest_type_text = if matches!(
            self.mir.types.get(local.ty),
            Some(Type::Future(_) | Type::Function(_))
        ) {
            None
        } else {
            Some(self.call_dest_type(callee, dest, local.ty)?)
        };
        if hoist_dest {
            out.push_str(&self.throwing_dest_predeclaration(dest, dest_type_text.as_deref())?);
            self.mark_local_declared(dest);
        }
        out.push_str(&format!(
            "    match {} {{\n",
            fallible_guarded(&raw_call, suspends).delimited()
        ));
        out.push_str("        Ok(Ok(__smelt_value)) => {\n");
        let value_text = self.fallible_result_value(callee, args, local.ty, suspends)?;
        let mutability = if self.local_binding_needs_mut(dest) {
            "mut "
        } else {
            ""
        };
        if assigns_dest {
            out.push_str(&format!(
                "            {name} = {value_text};\n",
                value_text = value_text.delimited()
            ));
        } else if let Some(type_text) = &dest_type_text {
            out.push_str(&format!(
                "            let {mutability}{name}: {type_text} = {value_text};\n",
                value_text = value_text.delimited()
            ));
        } else {
            out.push_str(&format!(
                "            let {mutability}{name} = {value_text};\n",
                value_text = value_text.delimited()
            ));
        }
        self.mark_local_declared(dest);
        // Each of the three arms re-emits the SAME continuation into its own
        // Rust lexical scope, so each needs its own declaration set — see the
        // note on the two-arm site above.
        let __smelt_arm_declared = self.declared_scope();
        self.emit_continuation(target, arm_continuation, out)?;
        out.push_str("        }\n");
        __smelt_arm_declared.reset();
        out.push_str("        Ok(Err(__smelt_error)) => {\n");
        if let Some(exception_local) = handler.exception_local {
            let exception_name = self.local_name(exception_local)?;
            let exception_decl = self.local_decl(exception_local)?;
            // This arm is the real Smelt error channel, so an erased catch
            // binding recovers the thrown payload rather than a rebuilt message
            // record. (The `Err(__smelt_panic)` arm below binds an `unknown`
            // catch variable through `smelt_panic_error_value`, which answers the
            // value a panic-routed throw parked in `SMELT_PANIC_VALUE`, and a
            // class-and-message record only for a panic with no parked value.)
            let value =
                self.caught_error_value(exception_decl.ty, &RustExpr::path("__smelt_error"))?;
            out.push_str(
                self.exception_binding_expr(exception_local, &exception_name, &value)
                    .as_str(),
            );
            self.mark_local_declared(exception_local);
        }
        self.emit_continuation(handler.catch_block, arm_continuation, out)?;
        out.push_str("        }\n");
        __smelt_arm_declared.reset();
        out.push_str("        Err(__smelt_panic) => {\n");
        out.push_str(&format!(
            "            let __smelt_error = {};\n",
            crate::thrown::caught_panic_message_expr("__smelt_panic").delimited()
        ));
        if let Some(exception_local) = handler.exception_local {
            let exception_name = self.local_name(exception_local)?;
            let exception_decl = self.local_decl(exception_local)?;
            let (value, _) = self.caught_panic_value(exception_decl.ty)?;
            out.push_str(
                self.exception_binding_expr(exception_local, &exception_name, &value)
                    .as_str(),
            );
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
        if self.flow.catch_is_open(handler.catch_block) {
            return self.emit_await_in_open_try(
                future,
                dest,
                target,
                handler,
                continuation,
                out,
            );
        }
        if let Some(loop_join) = self.throwing_loop_join(target, handler.catch_block, continuation)
        {
            let mut buffered = String::new();
            let attempt = self.loop_join_attempt(
                loop_join,
                continuation,
                |buffer| {
                    self.emit_throwing_await_terminator_at(
                        future,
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
            if attempt {
                out.push_str(&buffered);
                return Ok(());
            }
        }
        self.emit_throwing_await_terminator_at(
            future,
            dest,
            target,
            handler,
            continuation,
            None,
            out,
        )
    }

    /// [`Self::emit_throwing_await_terminator`] with the arms' join inside an
    /// enclosing loop body (`loop_join`, registered as a pending join by the
    /// caller), or `None` for the region's own join rule.
    #[expect(
        clippy::too_many_arguments,
        reason = "the terminator's operands, its continuation, and the loop-body join"
    )]
    fn emit_throwing_await_terminator_at(
        &self,
        future: &Operand,
        dest: LocalId,
        target: smelt_mir::BlockId,
        handler: smelt_mir::ExceptionHandler,
        continuation: &Continuation<'_>,
        loop_join: Option<smelt_mir::BlockId>,
        out: &mut String,
    ) -> Result<(), EmitError> {
        let local = self.local_decl(dest)?;
        // Rejoin the arms at their common tail when the region allows it (see
        // `throwing_join`): each arm stops there and the tail is emitted once.
        let declared_before_arms = self.declared_scope();
        let join = match continuation {
            Continuation::InLoop { .. } => loop_join,
            Continuation::Block | Continuation::Region { .. } | Continuation::Closure { .. } => {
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
            Continuation::Closure { active, .. } => Continuation::Closure {
                active,
                stop: Some(stop),
                in_loop: true,
            },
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
        let joined_tail = join;
        let hoist_dest = joined_tail.is_some_and(|tail| {
            !self.is_local_declared(dest) && self.join_tail_reads_local(tail, dest)
        });
        let assigns_dest = hoist_dest || self.flow.escapes_catch(dest);
        let future_text = self.await_operand_expr(future)?;
        let name = self.local_name(dest)?;
        let dest_type_text = if matches!(
            self.mir.types.get(local.ty),
            Some(Type::Future(_) | Type::Function(_))
        ) {
            None
        } else if self.mir.types.get(local.ty) == Some(&Type::None) {
            Some("()".to_owned())
        } else {
            Some(self.rendered_type(local.ty)?.into_string())
        };
        if hoist_dest {
            out.push_str(&self.throwing_dest_predeclaration(dest, dest_type_text.as_deref())?);
            self.mark_local_declared(dest);
        }
        out.push_str(&format!(
            "    match {future_text}.await {{\n",
            future_text = future_text.tight()
        ));
        out.push_str("        Ok(__smelt_value) => {\n");
        let mutability = if self.local_binding_needs_mut(dest) {
            "mut "
        } else {
            ""
        };
        // The awaited value carries the future's real emitted output type,
        // which may differ from the destination local's type (an erased callee
        // yields `SmeltUnknown`). A `void`/`()` destination discards its result
        // entirely, so no coercion is computed for it.
        let source_ty = self.awaited_output_ty(future)?;
        let value_text = if self.mir.types.get(local.ty) == Some(&Type::None) {
            "{ let _ = __smelt_value; }".to_owned()
        } else {
            self.rendered_at_type(
                &RustExpr::path("__smelt_value"),
                source_ty,
                local.ty,
                &self.render_scope(),
            )?
            .into_string()
        };
        if assigns_dest {
            out.push_str(&format!("            {name} = {value_text};\n"));
        } else if let Some(type_text) = &dest_type_text {
            out.push_str(&format!(
                "            let {mutability}{name}: {type_text} = {value_text};\n"
            ));
        } else {
            out.push_str(&format!(
                "            let {mutability}{name} = {value_text};\n"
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
        out.push_str("        Err(__smelt_error) => {\n");
        // A rejected future carries the same error channel as a throwing call, so
        // an erased catch binding recovers the rejection's payload here too
        // (`await` on a rejected promise is `throw` in JavaScript).
        if let Some(exception_local) = handler.exception_local {
            let exception_name = self.local_name(exception_local)?;
            let exception_decl = self.local_decl(exception_local)?;
            let value =
                self.caught_error_value(exception_decl.ty, &RustExpr::path("__smelt_error"))?;
            out.push_str(
                self.exception_binding_expr(exception_local, &exception_name, &value)
                    .as_str(),
            );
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

    /// The value a `catch` binding of type `ty` holds for a caught panic, from
    /// `__smelt_error` (the panic's message) or `__smelt_panic` (its payload).
    ///
    /// An `unknown` binding recovers the thrown value itself: the class comes
    /// from the payload, not a hard-coded `Error`, so a `URIError` routed
    /// through the panic channel still answers `error.name === 'URIError'`.
    /// See `runtime/thrown.rs` for why that record is a real dynamic boundary
    /// rather than avoidable erasure.
    fn caught_panic_value(&self, ty: TypeId) -> Result<(RustExpr, PanicPart), EmitError> {
        Ok(match self.mir.types.get(ty) {
            Some(Type::String) => (
                RustExpr::chain("JsString::from(__smelt_error.as_str())"),
                PanicPart::Message,
            ),
            Some(Type::PyStr) => (RustExpr::path("__smelt_error"), PanicPart::Message),
            Some(Type::Unknown) => (
                crate::thrown::caught_panic_error_value_expr("__smelt_panic"),
                PanicPart::Payload,
            ),
            // A panic is an error the runtime raised without a Python class.
            _ if self.is_py_exception_type(ty) => (
                RustExpr::atom("SmeltPyException::from_message(__smelt_error)"),
                PanicPart::Message,
            ),
            _ => (self.default_value(ty)?, PanicPart::Nothing),
        })
    }

    /// A throwing call inside the labelled block of its `try`
    /// (`catch_region`): a `match` answering the value, whose failing arms
    /// store the caught one and leave the block.
    fn emit_call_in_open_try(
        &self,
        callee: &Callee,
        args: &[Operand],
        dest: LocalId,
        target: smelt_mir::BlockId,
        handler: smelt_mir::ExceptionHandler,
        continuation: &Continuation<'_>,
        out: &mut String,
    ) -> Result<(), EmitError> {
        let ty = self.local_decl(dest)?.ty;
        let dest_type = if matches!(
            self.mir.types.get(ty),
            Some(Type::Function(_) | Type::Future(_))
        ) {
            None
        } else {
            Some(self.call_dest_type(callee, dest, ty)?)
        };
        let rendered = self.rendered_call(callee, args, Some(ty))?;
        let panic_arm = self.leave_try_arm("Err", "__smelt_panic", handler)?;
        let text = if rendered.propagates() {
            let suspends = rendered.suspends();
            let value = self.fallible_result_value(callee, args, ty, suspends)?;
            format!(
                "match {} {{\n        Ok(Ok(__smelt_value)) => {},\n{}{panic_arm}    }}",
                fallible_guarded(&rendered.into_call(), suspends).delimited(),
                value.delimited(),
                self.leave_try_arm("Ok(Err", "__smelt_error", handler)?,
            )
        } else {
            // A native `async fn` call is wrapped in `SmeltFuture`, as at a
            // plain call destination.
            let call = self.wrap_native_async_call_expr(callee, rendered.into_call())?;
            format!(
                "match {} {{\n        Ok(__smelt_value) => {},\n{panic_arm}    }}",
                panic_guarded(&call).delimited(),
                self.infallible_result_value(callee, args, ty)?.delimited(),
            )
        };
        self.bind_in_open_try(dest, dest_type.as_deref(), &RustExpr::loose(text), out)?;
        self.emit_continuation(target, continuation, out)
    }

    /// An `await` inside the labelled block of its `try`; see
    /// [`Self::emit_call_in_open_try`].
    fn emit_await_in_open_try(
        &self,
        future: &Operand,
        dest: LocalId,
        target: smelt_mir::BlockId,
        handler: smelt_mir::ExceptionHandler,
        continuation: &Continuation<'_>,
        out: &mut String,
    ) -> Result<(), EmitError> {
        let ty = self.local_decl(dest)?.ty;
        let future_text = self.await_operand_expr(future)?;
        let is_unit = self.mir.types.get(ty) == Some(&Type::None);
        let dest_type = if matches!(
            self.mir.types.get(ty),
            Some(Type::Future(_) | Type::Function(_))
        ) {
            None
        } else if is_unit {
            Some("()".to_owned())
        } else {
            Some(self.rendered_type(ty)?.into_string())
        };
        // A `void` destination discards the settled value.
        let (pattern, value) = if is_unit {
            ("_", "()".to_owned())
        } else {
            let source_ty = self.awaited_output_ty(future)?;
            let value = self.rendered_at_type(
                &RustExpr::path("__smelt_value"),
                source_ty,
                ty,
                &self.render_scope(),
            )?;
            ("__smelt_value", value.delimited().to_string())
        };
        let text = format!(
            "match {}.await {{\n        Ok({pattern}) => {value},\n{}    }}",
            future_text.tight(),
            self.leave_try_arm("Err", "__smelt_error", handler)?,
        );
        self.bind_in_open_try(dest, dest_type.as_deref(), &RustExpr::loose(text), out)?;
        self.emit_continuation(target, continuation, out)
    }

    /// `let dest: T = value;`, or the assignment when `dest` is declared ahead
    /// of the open `try`.
    fn bind_in_open_try(
        &self,
        dest: LocalId,
        dest_type: Option<&str>,
        value: &RustExpr,
        out: &mut String,
    ) -> Result<(), EmitError> {
        if self.assign_escaping_result(dest, value, out)? {
            return Ok(());
        }
        let name = self.local_name(dest)?;
        let mutability = if self.local_binding_needs_mut(dest) {
            "mut "
        } else {
            ""
        };
        let annotation = dest_type.map_or_else(String::new, |text| format!(": {text}"));
        out.push_str(&format!(
            "    let {mutability}{name}{annotation} = {};\n",
            value.delimited()
        ));
        self.mark_local_declared(dest);
        Ok(())
    }

    /// One failing arm of a throwing terminator inside the labelled block of
    /// its `try`: store the caught value in the `catch` binding, when the
    /// `catch` block reads it, and leave the block.
    ///
    /// `caught` names what the arm binds: `__smelt_error` from the error
    /// channel, `__smelt_panic` from the panic one; `constructor` is the
    /// pattern around it (`Err`, or `Ok(Err` for a fallible call's error).
    fn leave_try_arm(
        &self,
        constructor: &str,
        caught: &str,
        handler: smelt_mir::ExceptionHandler,
    ) -> Result<String, EmitError> {
        let close = ")".repeat(constructor.matches('(').count().saturating_add(1));
        let jump = flow_state::try_label(handler.catch_block);
        let Some(binding) = handler
            .exception_local
            .filter(|local| self.flow.escapes_catch(*local))
        else {
            return Ok(format!(
                "        {constructor}(_{close} => break {jump},\n"
            ));
        };
        let ty = self.local_decl(binding)?.ty;
        let (value, part) = if caught == "__smelt_panic" {
            self.caught_panic_value(ty)?
        } else {
            let value = self.caught_error_value(ty, &RustExpr::path(caught))?;
            (value, PanicPart::Payload)
        };
        let message = if part == PanicPart::Message {
            format!(
                "            let __smelt_error = {};\n",
                crate::thrown::caught_panic_message_expr(caught).delimited()
            )
        } else {
            String::new()
        };
        let pattern = if part == PanicPart::Nothing {
            "_"
        } else {
            caught
        };
        Ok(format!(
            "        {constructor}({pattern}{close} => {{\n{message}            {} = {};\n            break {jump};\n        }}\n",
            self.assignment_place_expr(&Place::Local(binding))?
                .delimited(),
            value.delimited()
        ))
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

/// What a `catch` binding's value is built from in a panic arm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PanicPart {
    /// The panic's message.
    Message,
    /// The payload itself.
    Payload,
    /// Neither: the binding's type holds no caught value.
    Nothing,
}

/// `call` run where a panic is caught, answering `Result<T, payload>`.
fn panic_guarded(call: &RustExpr) -> RustExpr {
    RustExpr::atom(format!(
        "{{ smelt_panic_catch_enter(); let smelt_caught = ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(|| {})); smelt_panic_catch_leave(); smelt_caught }}",
        call.delimited()
    ))
}

/// A fallible `call` answering `Result<Result<T, error>, payload>`.
///
/// A call that awaits (`suspends`) runs in place: its `Result` is the error
/// channel, and the panic arm is never taken.
fn fallible_guarded(call: &RustExpr, suspends: bool) -> RustExpr {
    if suspends {
        return RustExpr::atom(format!(
            "{{ let smelt_caught: ::std::result::Result<_, Box<dyn ::std::any::Any + Send>> = Ok({}); smelt_caught }}",
            call.delimited()
        ));
    }
    panic_guarded(call)
}
