//! Optional-chained calls lowered as presence branches: a method call that must
//! reach an enclosing `catch`, and a call of an `Option<Fn>` callee whose
//! arguments must not run when it is absent.
//!
//! `receiver?.method(args)` normally lowers to a single
//! [`Rvalue::OptionalMethod`], which the emitter renders as a
//! `match receiver { Some(value) => Some(value.method(args)?), None => None }`.
//! That spelling propagates a thrown error with `?` straight out of the Rust
//! function: it is an rvalue, not a [`Terminator::Call`], so it carries no
//! unwind edge. Outside a `try` that is exactly JavaScript's behaviour — the
//! throw leaves the function — but inside one it skips the `catch` entirely
//! (Hono's `#insertPath` wraps `this.#tries![method].insert(..)` in a
//! `try`/`catch` that rethrows a sentinel as `UnsupportedPathError`, and the
//! sentinel escaped unconverted).
//!
//! Inside an active exception handler the call is therefore lowered as the
//! control flow it denotes: test the receiver for presence, call the resolved
//! method on the unwrapped receiver through an ordinary `Terminator::Call`
//! (which records the handler as its unwind edge), and join the two arms with
//! the optional result.

use smelt_hir::{BinOp, ExprId, Span, Symbol, Type, TypeArguments, TypeId};

use crate::{Callee, Constant, Operand, Place, Rvalue, Statement, Terminator};

use super::LowerError;
use super::context::LoweringCtx;

/// The parts of one `receiver?.method(args)` expression.
pub(super) struct OptionalMethodCall<'a> {
    /// The optional receiver expression.
    pub(super) receiver: ExprId,
    /// The called method's name.
    pub(super) method: Symbol,
    /// The method's own type arguments.
    pub(super) type_args: &'a TypeArguments,
    /// The call's argument expressions.
    pub(super) args: &'a [ExprId],
    /// The chain's result type (`Optional<..>`).
    pub(super) result_ty: TypeId,
    /// The whole expression's span.
    pub(super) span: Span,
}

/// A function value about to be called, with its evaluated arguments.
pub(super) struct CalledValue {
    /// The function.
    pub(super) callee: Operand,
    /// The arguments, in order.
    pub(super) args: Vec<Operand>,
}

impl LoweringCtx<'_> {
    /// Lower `receiver?.method(args)` as a presence branch plus a real call
    /// terminator when a `catch` is active, or answer `None` to keep the
    /// single-rvalue lowering.
    ///
    /// Applies only when the receiver's type is `Optional<Class>` whose method
    /// resolves to a known function: that is the shape a direct method call
    /// (`ExprKind::Method`) lowers, so the present arm reuses exactly that call
    /// ABI (the unwrapped receiver is the leading argument). Any other shape
    /// (no handler, an erased or union payload, an unresolvable method) keeps
    /// the existing [`Rvalue::OptionalMethod`], so this changes nothing outside
    /// a `try` body.
    ///
    /// Arguments are evaluated only in the present arm, which is JavaScript's
    /// optional-chain short-circuit: `a?.m(f())` never calls `f` when `a` is
    /// nullish.
    pub(super) fn lower_optional_method_with_unwind(
        &mut self,
        call: &OptionalMethodCall<'_>,
    ) -> Result<Option<Operand>, LowerError> {
        let &OptionalMethodCall {
            receiver,
            method,
            type_args,
            args,
            result_ty,
            span,
        } = call;
        let Some(unwind) = self.current_exception_handler() else {
            return Ok(None);
        };
        let receiver_ty = self.hir_expr(receiver)?.ty;
        let Some(Type::Optional(inner_ty, _)) = self.krate.types.get(receiver_ty).cloned() else {
            return Ok(None);
        };
        let Some(Type::Class { name, .. }) = self.krate.types.get(inner_ty).cloned() else {
            return Ok(None);
        };
        let Ok(callee_id) = self.resolve_method_on_class(name, method, span) else {
            return Ok(None);
        };
        let Some(call_ty) = self.optional_method_call_type(name, method, result_ty) else {
            return Ok(None);
        };
        let receiver_operand = self.lower_expr(receiver)?;
        let receiver_local = self.materialize_operand_local(receiver_operand, receiver_ty, span)?;
        let bool_ty = self.loop_bool_ty;
        let present = self.assign_temp(
            bool_ty,
            span,
            Rvalue::Binary {
                op: BinOp::NotEq,
                lhs: Operand::Copy(Place::Local(receiver_local)),
                rhs: Operand::Const(Constant::None),
            },
        )?;
        let dest = self.push_temp(result_ty, span);
        let present_block = self.function.push_block(span);
        let absent_block = self.function.push_block(span);
        self.terminate(Terminator::Switch {
            cond: present,
            then_block: present_block,
            else_block: absent_block,
        })?;

        // Present arm: unwrap, call with the handler as the unwind edge, and
        // wrap the result back into the optional destination.
        self.switch_to(present_block);
        let unwrapped = self.assign_temp(
            inner_ty,
            span,
            Rvalue::Use(Operand::Copy(Place::Local(receiver_local))),
        )?;
        let mut lowered_args = vec![unwrapped];
        for arg in args {
            lowered_args.push(self.lower_expr(*arg)?);
        }
        let call_dest = self.push_temp(call_ty, span);
        let after_call = self.function.push_block(span);
        self.terminate(Terminator::Call {
            callee: Callee::Static(callee_id, type_args.clone()),
            args: lowered_args,
            dest: call_dest,
            target: after_call,
            unwind: Some(unwind),
        })?;
        self.switch_to(after_call);
        self.block_mut()?.statements.push(Statement::Assign {
            dest,
            value: Rvalue::Use(Operand::Copy(Place::Local(call_dest))),
        });
        let present_tail = self.current_block;

        // Absent arm: the chain short-circuits to `undefined`.
        self.switch_to(absent_block);
        self.block_mut()?.statements.push(Statement::Assign {
            dest,
            value: Rvalue::Use(Operand::Const(Constant::None)),
        });

        // The join is allocated last so every `goto` into it is a forward
        // edge (see the ordering note on `ExprKind::Conditional`).
        let join_block = self.function.push_block(span);
        self.terminate(Terminator::Goto(join_block))?;
        self.switch_to(present_tail);
        self.terminate(Terminator::Goto(join_block))?;
        self.switch_to(join_block);
        Ok(Some(Operand::Copy(Place::Local(dest))))
    }

    /// The type the resolved method call itself produces, given the optional
    /// chain's result type.
    ///
    /// The frontend flattens an optional chain over a method that already
    /// returns an optional (`Optional<Optional<T>>` is `Optional<T>`), so the
    /// call's own type is the chain's type when the declared return is optional
    /// and the chain's payload otherwise. A declared return that is a type
    /// parameter could be either, so it answers `None` and the caller keeps the
    /// rvalue lowering.
    fn optional_method_call_type(
        &self,
        class: Symbol,
        method: Symbol,
        result_ty: TypeId,
    ) -> Option<TypeId> {
        let Some(Type::Optional(payload, _)) = self.krate.types.get(result_ty).cloned() else {
            return None;
        };
        let declared = self.krate.items.iter().find_map(|item| {
            let smelt_hir::Item::Class(class_item) = item else {
                return None;
            };
            if class_item.name != class {
                return None;
            }
            class_item.methods.iter().find_map(|method_item| {
                if let smelt_hir::Item::Function(function) = self.hir_item(*method_item).ok()?
                    && function.name == method
                {
                    Some(function.return_ty)
                } else {
                    None
                }
            })
        })?;
        match self.krate.types.get(declared) {
            Some(Type::Optional(..)) => Some(result_ty),
            Some(Type::TypeParam { .. } | Type::Unknown | Type::Union(_)) => None,
            _ => Some(payload),
        }
    }
}

impl LoweringCtx<'_> {
    /// Lower `f?.(args)` (a call whose callee is `Option<Fn>`) as a presence
    /// branch, or answer `None` to keep the single call lowering.
    ///
    /// JavaScript's optional call short-circuits before its arguments:
    /// `o.m?.(sideEffect())` never calls `sideEffect` when `o.m` is nullish.
    /// The single lowering evaluated every argument first and let the emitter
    /// skip only the call. The branch tests the callee, and only its present
    /// arm evaluates the arguments and makes the call. Absent
    /// arm, the result is `undefined`.
    ///
    /// The present arm calls the unwrapped function, so it is the same call
    /// `f(args)` is, with the enclosing `catch` as its unwind edge.
    ///
    /// Outside a `catch`, a call whose arguments run no code
    /// (`argument_runs_no_code`) has nothing to skip and nothing to unwind to:
    /// it keeps the single lowering, one `f.map(|f| f(args))`.
    pub(super) fn lower_optional_closure_call(
        &mut self,
        callee: ExprId,
        args: &[ExprId],
        result_ty: TypeId,
        span: Span,
    ) -> Result<Option<Operand>, LowerError> {
        let callee_ty = self.hir_expr(callee)?.ty;
        let Some(Type::Optional(inner_ty, _)) = self.krate.types.get(callee_ty).cloned() else {
            return Ok(None);
        };
        let Some(Type::Function(function)) = self.krate.types.get(inner_ty).cloned() else {
            return Ok(None);
        };
        let mut effectful = false;
        for arg in args {
            effectful |= !self.argument_runs_no_code(*arg)?;
        }
        let unwind = self.current_exception_handler();
        if !effectful && unwind.is_none() {
            return Ok(None);
        }
        let callee_operand = self.lower_expr(callee)?;
        let callee_local = self.materialize_operand_local(callee_operand, callee_ty, span)?;
        let bool_ty = self.loop_bool_ty;
        let present = self.assign_temp(
            bool_ty,
            span,
            Rvalue::Binary {
                op: BinOp::NotEq,
                lhs: Operand::Copy(Place::Local(callee_local)),
                rhs: Operand::Const(Constant::None),
            },
        )?;
        let dest = self.push_temp(result_ty, span);
        let present_block = self.function.push_block(span);
        let absent_block = self.function.push_block(span);
        self.terminate(Terminator::Switch {
            cond: present,
            then_block: present_block,
            else_block: absent_block,
        })?;

        // Present arm: unwrap the function, evaluate the arguments, make the
        // call, and store its answer at the chain's own type.
        self.switch_to(present_block);
        let function_value = self.assign_temp(
            inner_ty,
            span,
            Rvalue::Use(Operand::Copy(Place::Local(callee_local))),
        )?;
        let mut lowered_args = Vec::with_capacity(args.len());
        for arg in args {
            lowered_args.push(self.lower_expr(*arg)?);
        }
        let returns_future = function.is_async
            || matches!(
                self.krate.types.get(function.return_ty),
                Some(Type::Future(_))
            );
        let answer = self.push_temp(function.return_ty, span);
        if function.may_throw || (!returns_future && unwind.is_some()) {
            let after_call = self.function.push_block(span);
            self.terminate(Terminator::Call {
                callee: Callee::Indirect(function_value),
                args: lowered_args,
                dest: answer,
                target: after_call,
                unwind,
            })?;
            self.switch_to(after_call);
        } else {
            self.block_mut()?.statements.push(Statement::Assign {
                dest: answer,
                value: Rvalue::ClosureCall {
                    callee: function_value,
                    args: lowered_args,
                },
            });
        }
        self.block_mut()?.statements.push(Statement::Assign {
            dest,
            value: Rvalue::Use(Operand::Copy(Place::Local(answer))),
        });
        let present_tail = self.current_block;

        // Absent arm: the chain short-circuits to `undefined`.
        self.switch_to(absent_block);
        self.block_mut()?.statements.push(Statement::Assign {
            dest,
            value: Rvalue::Use(Operand::Const(Constant::Undefined)),
        });

        // The join is allocated last so every `goto` into it is a forward edge.
        let join_block = self.function.push_block(span);
        self.terminate(Terminator::Goto(join_block))?;
        self.switch_to(present_tail);
        self.terminate(Terminator::Goto(join_block))?;
        self.switch_to(join_block);
        Ok(Some(Operand::Copy(Place::Local(dest))))
    }

    /// The callee and arguments of a call, evaluated in JavaScript's order: a
    /// callee that has to be present ([`smelt_hir::ExprKind::PresentValue`]) is
    /// read first and tested last, so the arguments of an absent one still run.
    pub(super) fn lower_called_value(
        &mut self,
        callee: ExprId,
        args: &[ExprId],
        span: Span,
    ) -> Result<CalledValue, LowerError> {
        let mut runs_code = false;
        for arg in args {
            runs_code |= !self.argument_runs_no_code(*arg)?;
        }
        let callee_expr = self.hir_expr(callee)?.clone();
        if let smelt_hir::ExprKind::PresentValue { value, message } = callee_expr.kind
            && runs_code
        {
            let value_ty = self.hir_expr(value)?.ty;
            let read = self.lower_expr(value)?;
            let held = self.assign_temp(value_ty, span, Rvalue::Use(read))?;
            let lowered = self.lower_arguments(args)?;
            let present = Rvalue::PresentValue {
                value: held,
                message,
            };
            return Ok(CalledValue {
                callee: self.place_callback_op(callee_expr.ty, span, present)?,
                args: lowered,
            });
        }
        Ok(CalledValue {
            callee: self.lower_member_callee(callee)?,
            args: self.lower_arguments(args)?,
        })
    }

    /// The function `callee` reads. One held ahead of the arguments, the answer of
    /// a getter (`router.redirect(path, router.asked)`), is bound to the object it
    /// was read from, which the call no longer names.
    fn lower_member_callee(&mut self, callee: ExprId) -> Result<Operand, LowerError> {
        let expr = self.hir_expr(callee)?;
        let (ty, span) = (expr.ty, expr.span);
        let smelt_hir::ExprKind::Field { receiver, .. } = expr.kind else {
            return self.lower_expr(callee);
        };
        if !self.volatile_locals.is_early_read(self.body.id, callee) {
            return self.lower_expr(callee);
        }
        // The receiver is evaluated once, for the read and for the call.
        let object = self.lower_expr(receiver)?;
        let object_ty = self.hir_expr(receiver)?.ty;
        let base = Operand::Copy(Place::Local(
            self.materialize_operand_local(object, object_ty, span)?,
        ));
        self.exprs.insert(receiver, base.clone());
        let bound = Rvalue::BindThis {
            callee: self.lower_expr(callee)?,
            receiver: base,
        };
        self.assign_temp(ty, span, bound)
    }

    /// The values of `args`, evaluated in order.
    fn lower_arguments(&mut self, args: &[ExprId]) -> Result<Vec<Operand>, LowerError> {
        args.iter().map(|arg| self.lower_expr(*arg)).collect()
    }

    /// Whether evaluating `expr` runs no source code: a literal, a read of a
    /// binding or item, or a type-level cast of one (`key as string` is erased
    /// in JavaScript). A member read is not one, since it may run a getter.
    pub(super) fn argument_runs_no_code(&self, expr: ExprId) -> Result<bool, LowerError> {
        let kind = &self.hir_expr(expr)?.kind;
        if let smelt_hir::ExprKind::TypeAssert { value }
        | smelt_hir::ExprKind::UnknownCast { value, .. } = kind
        {
            return self.argument_runs_no_code(*value);
        }
        Ok(matches!(
            kind,
            smelt_hir::ExprKind::Literal(_)
                | smelt_hir::ExprKind::Local(_)
                | smelt_hir::ExprKind::Item(_, _)
                | smelt_hir::ExprKind::GlobalGet { .. }
        ))
    }
}
