//! `AbortController` and `AbortSignal` (`smelt_hir::AbortOp`).

use oxc::ast::ast::{CallExpression, Expression, NewExpression};
use smelt_hir::{AbortOp, Body, Expr, ExprId, ExprKind, Type, TypeId};
use smelt_stdlib::{RuleId, StdlibClass};

use crate::SmeltError;
use crate::lowering::ModuleBuilder;

impl ModuleBuilder<'_> {
    /// The type of the host class `name`, `AbortController` or `AbortSignal`.
    fn abort_class_type(&mut self, name: &str) -> TypeId {
        let name = self.intern_type_name(name);
        self.ctx.krate.types.intern(Type::Class {
            name,
            args: Vec::new(),
        })
    }

    /// The type `AbortSignal`.
    pub(in crate::lowering) fn abort_signal_type(&mut self) -> TypeId {
        self.abort_class_type("AbortSignal")
    }

    /// Lower `new AbortController()`.
    pub(in crate::lowering) fn abort_controller_construction(
        &mut self,
        new_expr: &NewExpression<'_>,
        body: &mut Body,
    ) -> ExprId {
        let ty = self.abort_class_type("AbortController");
        body.push_expr(Expr {
            kind: ExprKind::AbortOp {
                op: AbortOp::Controller,
                args: Vec::new(),
            },
            ty,
            span: self.span(new_expr.span.start, new_expr.span.end),
        })
    }

    /// Lower `AbortSignal.abort(reason?)`, `.timeout(ms)` and `.any(signals)`.
    pub(in crate::lowering) fn abort_signal_static_call(
        &mut self,
        rule: RuleId,
        call: &CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<ExprId>, SmeltError> {
        let op = match rule {
            RuleId::TsAbortSignalAbort => AbortOp::Aborted,
            RuleId::TsAbortSignalTimeout => AbortOp::Timeout,
            RuleId::TsAbortSignalAny => AbortOp::Any,
            _ => return Ok(None),
        };
        let ty = self.abort_signal_type();
        let args = match (op, call.arguments.first()) {
            (AbortOp::Any, Some(signals)) => {
                let list = self.ctx.krate.types.intern(Type::List(ty));
                Vec::from([self.argument_with_hint(signals, body, Some(list))?])
            }
            _ => self.arguments_up_to(call, 1, body)?,
        };
        if args.is_empty() && op != AbortOp::Aborted {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                format!("`AbortSignal.{op}` needs its argument"),
            ));
        }
        Ok(Some(self.push_abort_op(op, args, ty, call, body)))
    }

    /// Lower a method call on a value typed `AbortController` or `AbortSignal`.
    pub(in crate::lowering) fn dispatch_abort_method(
        &mut self,
        call: &CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        let (class, op, arity) = match member.property.name.as_str() {
            "abort" => (StdlibClass::AbortController, AbortOp::Fire, 1),
            "addEventListener" => (StdlibClass::AbortSignal, AbortOp::Listen, 2),
            "removeEventListener" => (StdlibClass::AbortSignal, AbortOp::Unlisten, 2),
            "dispatchEvent" => (StdlibClass::AbortSignal, AbortOp::Dispatch, 1),
            "throwIfAborted" => (StdlibClass::AbortSignal, AbortOp::Check, 0),
            _ => return Ok(None),
        };
        if self
            .receiver_class_hint(&member.object, body)
            .is_some_and(|hint| hint != class)
        {
            return Ok(None);
        }
        let Some(receiver) = self.dispatched_receiver(&member.object, body)? else {
            return Ok(None);
        };
        if !self.is_modeled_class(Self::expr_ty(body, receiver), class) {
            return Ok(None);
        }
        let mut args = Vec::from([receiver]);
        args.extend(self.arguments_up_to(call, arity, body)?);
        let ty = self.ctx.krate.types.intern(if op == AbortOp::Dispatch {
            Type::Bool
        } else {
            Type::UNDEFINED
        });
        Ok(Some(self.push_abort_op(op, args, ty, call, body)))
    }

    /// The values of the first `count` arguments of `call`. A further
    /// one changes nothing: a listener is called once, whatever its `once` says.
    fn arguments_up_to(
        &mut self,
        call: &CallExpression<'_>,
        count: usize,
        body: &mut Body,
    ) -> Result<Vec<ExprId>, SmeltError> {
        call.arguments
            .iter()
            .take(count)
            .map(|argument| self.argument(argument, body))
            .collect()
    }

    /// The expression of `op` for `call`.
    fn push_abort_op(
        &self,
        op: AbortOp,
        args: Vec<ExprId>,
        ty: TypeId,
        call: &CallExpression<'_>,
        body: &mut Body,
    ) -> ExprId {
        body.push_expr(Expr {
            kind: ExprKind::AbortOp { op, args },
            ty,
            span: self.span(call.span.start, call.span.end),
        })
    }
}
