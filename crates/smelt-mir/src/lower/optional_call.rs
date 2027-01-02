//! Optional-chained calls lowered as presence branches: a method call that must
//! reach an enclosing `catch`, and a call of an `Option<Fn>` callee whose
//! arguments must not run when it is absent.
//!
//! `receiver?.method(args)` on a class instance normally lowers to a single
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
//! Such a call is therefore lowered as the control flow it denotes: test the
//! receiver for presence, make the ordinary method call on the unwrapped
//! receiver (with the handler as its unwind edge), and join the two arms with
//! the optional result. So is one whose receiver dispatches by itself (a union,
//! a bounded type parameter), and one whose arguments run code, which an absent
//! receiver must skip.

use smelt_hir::{BinOp, ExprId, Span, Symbol, Type, TypeArguments, TypeId};

use crate::{Callee, Constant, Operand, Place, Rvalue, Statement, Terminator};

use super::LowerError;
use super::context::LoweringCtx;

/// The parts of one method call beside its receiver.
pub(super) struct MethodCall<'a> {
    /// The called method's name.
    pub(super) method: Symbol,
    /// The method's own type arguments.
    pub(super) type_args: &'a TypeArguments,
    /// The call's argument expressions.
    pub(super) args: &'a [ExprId],
    /// The type the call's answer is stored at.
    pub(super) returns: TypeId,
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
    /// Lower `receiver.method(args)` on the evaluated `receiver`, of type
    /// `receiver_ty`: through the bound of a type parameter, an arm per member
    /// of a union, or the resolved method of a class. Each runs a method body,
    /// whose throw an enclosing `try` catches. `through_getter` says that the
    /// receiver expression reads a getter, which runs once.
    pub(super) fn lower_method_call(
        &mut self,
        call: &MethodCall<'_>,
        receiver: Operand,
        receiver_ty: TypeId,
        through_getter: bool,
    ) -> Result<Operand, LowerError> {
        let &MethodCall {
            method,
            type_args,
            args,
            returns,
            span,
        } = call;
        if let Some(bound) = self.type_param_bound(receiver_ty) {
            let passed = self.lower_arguments(args)?;
            return self.place_source_call_op(
                returns,
                span,
                Rvalue::BoundMethod {
                    receiver,
                    bound,
                    method,
                    type_args: type_args.clone(),
                    args: passed,
                },
            );
        }
        if matches!(self.krate.types.get(receiver_ty), Some(Type::Union(_))) {
            let passed = self.lower_arguments(args)?;
            return self.place_source_call_op(
                returns,
                span,
                Rvalue::UnionMethod {
                    receiver,
                    method,
                    type_args: type_args.clone(),
                    args: passed,
                },
            );
        }
        let base = self.materialize_operand_local(receiver.clone(), receiver_ty, span)?;
        let materialized_receiver_ty = self.mir_local(base)?.ty;
        let callee_id = self.resolve_method(materialized_receiver_ty, method, span)?;
        // A getter-backed receiver is evaluated once, into `base`
        // (see `receiver_reads_through_getter`).
        let receiver_arg = if through_getter {
            Operand::Copy(Place::Local(base))
        } else {
            receiver
        };
        let mut lowered_args = vec![receiver_arg];
        lowered_args.extend(self.lower_arguments(args)?);
        let dest = self.push_temp(returns, span);
        let target = self.function.push_block(span);
        self.terminate(Terminator::Call {
            callee: Callee::Static(callee_id, type_args.clone()),
            args: lowered_args,
            dest,
            target,
            unwind: self.current_exception_handler(),
        })?;
        self.switch_to(target);
        Ok(Operand::Copy(Place::Local(dest)))
    }

    /// Lower `receiver?.method(args)`: a presence branch whose present arm is
    /// the ordinary method call ([`Self::lower_method_call`]) on the unwrapped
    /// receiver, for every receiver such a call takes.
    ///
    /// The arguments are evaluated only in the present arm, which is
    /// JavaScript's short-circuit: `a?.m(f())` never calls `f` when `a` is
    /// nullish. A receiver whose method is the runtime's (a string, a list)
    /// has no call of its own to make: its present arm keeps the single
    /// [`Rvalue::OptionalMethod`].
    ///
    /// Outside a `catch`, a class method whose arguments run no code
    /// (`argument_runs_no_code`) has nothing to skip and nothing to unwind to,
    /// and keeps that single rvalue without a branch.
    pub(super) fn lower_optional_method(
        &mut self,
        receiver: ExprId,
        call: &MethodCall<'_>,
    ) -> Result<Operand, LowerError> {
        let &MethodCall {
            method,
            type_args,
            args,
            returns,
            span,
        } = call;
        let receiver_ty = self.hir_expr(receiver)?.ty;
        let inner_ty = match self.krate.types.get(receiver_ty) {
            Some(Type::Optional(inner, _)) => *inner,
            _ => receiver_ty,
        };
        let optional = inner_ty != receiver_ty;
        let dispatched = self.type_param_bound(inner_ty).is_some()
            || matches!(self.krate.types.get(inner_ty), Some(Type::Union(_)));
        let resolved = matches!(self.krate.types.get(inner_ty), Some(Type::Class { .. }))
            && self.resolve_method(inner_ty, method, span).is_ok();
        // A receiver the program tested before the chain is present already.
        if !optional && (dispatched || resolved) {
            let operand = self.lower_expr(receiver)?;
            let through_getter = self.receiver_reads_through_getter(receiver);
            let present = MethodCall {
                returns: self.optional_method_answer_type(inner_ty, method, returns),
                ..*call
            };
            let answer = self.lower_method_call(&present, operand, inner_ty, through_getter)?;
            return self.assign_temp(returns, span, Rvalue::Use(answer));
        }
        let mut runs_code = false;
        for arg in args {
            runs_code |= !self.argument_runs_no_code(*arg)?;
        }
        let catches = resolved && self.current_exception_handler().is_some();
        let receiver_operand = self.lower_expr(receiver)?;
        let branches = dispatched || catches || (optional && runs_code);
        if !branches {
            let passed = self.lower_arguments(args)?;
            return self.assign_temp(
                returns,
                span,
                Rvalue::OptionalMethod {
                    receiver: receiver_operand,
                    method,
                    type_args: type_args.clone(),
                    args: passed,
                },
            );
        }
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
        let dest = self.push_temp(returns, span);
        let present_block = self.function.push_block(span);
        let absent_block = self.function.push_block(span);
        self.terminate(Terminator::Switch {
            cond: present,
            then_block: present_block,
            else_block: absent_block,
        })?;

        self.switch_to(present_block);
        let answer = if dispatched || resolved {
            let unwrapped = self.assign_temp(
                inner_ty,
                span,
                Rvalue::Use(Operand::Copy(Place::Local(receiver_local))),
            )?;
            let present_call = MethodCall {
                returns: self.optional_method_answer_type(inner_ty, method, returns),
                ..*call
            };
            self.lower_method_call(&present_call, unwrapped, inner_ty, false)?
        } else {
            let passed = self.lower_arguments(args)?;
            self.assign_temp(
                returns,
                span,
                Rvalue::OptionalMethod {
                    receiver: Operand::Copy(Place::Local(receiver_local)),
                    method,
                    type_args: type_args.clone(),
                    args: passed,
                },
            )?
        };
        self.block_mut()?.statements.push(Statement::Assign {
            dest,
            value: Rvalue::Use(answer),
        });
        let present_tail = self.current_block;

        // Absent arm: the chain short-circuits to `undefined`.
        self.switch_to(absent_block);
        self.block_mut()?.statements.push(Statement::Assign {
            dest,
            value: Rvalue::Use(Operand::Const(Constant::Undefined)),
        });

        // The join is allocated last so every `goto` into it is a forward
        // edge (see the ordering note on `ExprKind::Conditional`).
        let join_block = self.function.push_block(span);
        self.terminate(Terminator::Goto(join_block))?;
        self.switch_to(present_tail);
        self.terminate(Terminator::Goto(join_block))?;
        self.switch_to(join_block);
        Ok(Operand::Copy(Place::Local(dest)))
    }

    /// The type to store the answer of `method` at, called on the present
    /// receiver of type `inner_ty` by a chain of type `chain_ty`.
    ///
    /// The frontend flattens a chain over a method that already returns an
    /// optional (`Optional<Optional<T>>` is `Optional<T>`), so the answer has
    /// the chain's type when the declared return is optional and the chain's
    /// payload otherwise. A declared return that may be either (a type
    /// parameter, `unknown`, a union), and a method each member of a union or a
    /// bound declares for itself, is stored at the chain's type, which the call
    /// converts its answer to.
    fn optional_method_answer_type(
        &self,
        inner_ty: TypeId,
        method: Symbol,
        chain_ty: TypeId,
    ) -> TypeId {
        let Some(Type::Optional(payload, _)) = self.krate.types.get(chain_ty) else {
            return chain_ty;
        };
        let Some(Type::Class { name, .. }) = self.krate.types.get(inner_ty) else {
            return chain_ty;
        };
        let declared = self.krate.items.iter().find_map(|item| {
            let smelt_hir::Item::Class(class_item) = item else {
                return None;
            };
            if class_item.name != *name {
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
        });
        match declared.and_then(|ty| self.krate.types.get(ty)) {
            None
            | Some(Type::Optional(..) | Type::TypeParam { .. } | Type::Unknown | Type::Union(_)) => {
                chain_ty
            }
            Some(_) => *payload,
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
        if let smelt_hir::ExprKind::Field { receiver, .. } = callee_expr.kind
            && self.volatile_locals.is_early_read(self.body.id, callee)
        {
            return self.lower_early_member_call(callee, receiver, args);
        }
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
            callee: self.lower_expr(callee)?,
            args: self.lower_arguments(args)?,
        })
    }

    /// A call of the member `callee` of `receiver`, which is read ahead of `args`
    /// (`router.redirect(path, router.asked)`, where `asked` is a getter). The call no
    /// longer names the object, so the function is bound to it. That runs nothing, and
    /// it comes last, so that the emitter can make one call of the two.
    fn lower_early_member_call(
        &mut self,
        callee: ExprId,
        receiver: ExprId,
        args: &[ExprId],
    ) -> Result<CalledValue, LowerError> {
        let expr = self.hir_expr(callee)?;
        let (ty, span) = (expr.ty, expr.span);
        // The receiver is evaluated once, for the read and for the call.
        let object = self.lower_expr(receiver)?;
        let object_ty = self.hir_expr(receiver)?.ty;
        // An argument may assign the variable that holds it.
        let base = self.assign_temp(object_ty, span, Rvalue::Use(object))?;
        self.exprs.insert(receiver, base.clone());
        let held = self.lower_expr(callee)?;
        let args = self.lower_arguments(args)?;
        let bound = Rvalue::BindThis {
            callee: held,
            receiver: base,
        };
        Ok(CalledValue {
            callee: self.assign_temp(ty, span, bound)?,
            args,
        })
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
