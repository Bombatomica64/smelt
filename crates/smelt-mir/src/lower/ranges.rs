//! `for i in range(...)` counts instead of building the range's list.
//!
//! Python's `range` is a value that knows its bounds, and a loop over one is a
//! counter. The frontend types `range(...)` as the `list[int]` its other uses
//! read, so a loop recognises the expression it iterates, and no list is built:
//!
//! ```text
//! at = start; end = stop          # the step's sign is known
//! while at < end { i = at; at = at + step; <body> }     # `at > end` downwards
//!
//! left = range_len start, stop, step                    # any step; 0 raises
//! at = start
//! while 0 < left { i = at; at = at + step; left = left - 1; <body> }
//! ```
//!
//! `reversed(range(...))` is the second form from the last element with the step
//! negated. The bounds and the step are read once, before the first iteration,
//! so a body that rebinds a name they were written with changes nothing. `i` is
//! assigned from a counter of its own, so the body may rebind it too, and after
//! the loop it holds the last element, or nothing when there was none.

use smelt_hir::{BinOp, ExprId, ExprKind, Literal, PyNumericOp, Span, UnaryOp};

use super::LowerError;
use super::context::LoweringCtx;
use super::scope::LoopTargets;
use crate::{Constant, LocalId, Operand, Place, Rvalue, Statement, Terminator};

/// A `range(...)` a loop iterates.
#[derive(Debug, Clone, Copy)]
pub(super) struct RangeSource {
    /// The first element.
    start: ExprId,
    /// The bound no element reaches.
    stop: ExprId,
    /// The distance between elements.
    step: ExprId,
    /// Whether the elements are read last to first (`reversed`).
    reversed: bool,
}

impl LoweringCtx<'_> {
    /// The `range(...)`, or `reversed(range(...))`, that `iter` is.
    pub(super) fn range_source(&self, iter: ExprId) -> Result<Option<RangeSource>, LowerError> {
        let kind = &self.hir_expr(iter)?.kind;
        if let ExprKind::ListReversed { list } = kind {
            return Ok(self.range_source(*list)?.map(|range| RangeSource {
                reversed: !range.reversed,
                ..range
            }));
        }
        let (start, stop, step) = if let ExprKind::ListRange { start, end, step } = kind {
            (*start, *end, *step)
        } else if let ExprKind::PyNumericCall {
            op: PyNumericOp::Range,
            args,
        } = kind
            && let [start, stop, step] = args.as_slice()
        {
            (*start, *stop, *step)
        } else {
            return Ok(None);
        };
        Ok(Some(RangeSource {
            start,
            stop,
            step,
            reversed: false,
        }))
    }

    /// Whether the constant `expr` counts up, `None` when it is zero or no
    /// constant.
    fn counts_up(&self, expr: ExprId) -> Result<Option<bool>, LowerError> {
        let kind = &self.hir_expr(expr)?.kind;
        if let ExprKind::UnaryOp {
            op: UnaryOp::Neg,
            operand,
        } = kind
        {
            return Ok(self.counts_up(*operand)?.map(|up| !up));
        }
        Ok(if let ExprKind::Literal(Literal::Int(value)) = kind {
            (*value != 0).then_some(*value > 0)
        } else {
            None
        })
    }

    /// Lowers `for item in range` over the elements of `range`; see the module
    /// docs.
    pub(super) fn lower_range_loop(
        &mut self,
        range: RangeSource,
        item: LocalId,
        body_hir: smelt_hir::BlockId,
        span: Span,
    ) -> Result<(), LowerError> {
        let binary = |op, lhs, rhs| Rvalue::Binary { op, lhs, rhs };
        let int = |value: i64| Operand::Const(Constant::PyInt(value.to_string()));
        let int_ty = self.hir_expr(range.start)?.ty;
        // The source's order of evaluation, each value held for the whole loop.
        // Whatever reads a place is held, a field, an element or a global as much
        // as a name: the body may write any of them.
        let mut held = Vec::new();
        for bound in [range.start, range.stop, range.step] {
            let value = self.lower_expr(bound)?;
            held.push(if value.place().is_some() {
                self.assign_temp(int_ty, span, Rvalue::Use(value))?
            } else {
                value
            });
        }
        let [bound_start, stop, step] = held.as_slice() else {
            return Err(self.error("a range has a start, a stop and a step", Some(span)));
        };
        // An `int` slot can hold a `bool`, and a range counts from its number:
        // adding zero gives it, where a copy would print `True`.
        let start = if bound_start.place().is_some() {
            self.assign_temp(
                int_ty,
                span,
                binary(BinOp::Add, bound_start.clone(), int(0)),
            )?
        } else {
            bound_start.clone()
        };
        let copy = |local: LocalId| Operand::Copy(Place::Local(local));
        let at = self.push_temp(int_ty, span);
        let direction = if range.reversed {
            None
        } else {
            self.counts_up(range.step)?
        };
        let (first, stride, more, countdown) = if let Some(up) = direction {
            let op = if up { BinOp::Lt } else { BinOp::Gt };
            (
                start,
                step.clone(),
                binary(op, copy(at), stop.clone()),
                None,
            )
        } else {
            let count = self.finish_fallible_op(
                int_ty,
                span,
                Rvalue::PyNumericCall {
                    op: PyNumericOp::RangeLen,
                    args: vec![start.clone(), stop.clone(), step.clone()],
                },
            )?;
            let left = self.push_temp(int_ty, span);
            self.block_mut()?.statements.push(Statement::Assign {
                dest: left,
                value: Rvalue::Use(count.clone()),
            });
            let (first, stride) = if range.reversed {
                let steps = self.assign_temp(int_ty, span, binary(BinOp::Sub, count, int(1)))?;
                let distance =
                    self.assign_temp(int_ty, span, binary(BinOp::Mul, steps, step.clone()))?;
                (
                    self.assign_temp(int_ty, span, binary(BinOp::Add, start, distance))?,
                    self.assign_temp(int_ty, span, binary(BinOp::Sub, int(0), step.clone()))?,
                )
            } else {
                (start, step.clone())
            };
            (
                first,
                stride,
                binary(BinOp::Lt, int(0), copy(left)),
                Some(left),
            )
        };

        self.block_mut()?.statements.push(Statement::Assign {
            dest: at,
            value: Rvalue::Use(first),
        });
        let header = self.function.push_block(self.block()?.span);
        self.terminate(Terminator::Goto(header))?;
        self.switch_to(header);
        let cond = self.assign_temp(self.loop_bool_ty, span, more)?;
        let body_mir = self.function.push_block(self.hir_block(body_hir)?.span);
        let after = self.function.push_block(self.block()?.span);
        self.terminate(Terminator::Switch {
            cond,
            then_block: body_mir,
            else_block: after,
        })?;

        self.switch_to(body_mir);
        let mut advance = |local: LocalId, op: BinOp, by: Operand| {
            self.block_mut().map(|block| {
                block.statements.push(Statement::AssignPlace {
                    place: Place::Local(local),
                    value: binary(op, copy(local), by),
                });
            })
        };
        advance(at, BinOp::Add, stride)?;
        if let Some(left) = countdown {
            advance(left, BinOp::Sub, int(1))?;
        }
        self.block_mut()?.statements.insert(
            0,
            Statement::Assign {
                dest: item,
                value: Rvalue::Use(copy(at)),
            },
        );
        self.lower_loop_body(
            body_hir,
            LoopTargets {
                break_target: after,
                continue_target: header,
                label: None,
            },
            header,
        )?;
        self.switch_to(after);
        Ok(())
    }
}
