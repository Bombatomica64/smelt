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

/// How a counting loop knows it has an element left.
enum Remaining {
    /// The counter is before (`Lt`) or after (`Gt`) the bound.
    Bound(BinOp, Operand),
    /// A count of the elements left.
    Count(LocalId),
}

impl LoweringCtx<'_> {
    /// The `range(...)`, or `reversed(range(...))`, that `iter` is.
    pub(super) fn range_source(&self, iter: ExprId) -> Result<Option<RangeSource>, LowerError> {
        Ok(match &self.hir_expr(iter)?.kind {
            ExprKind::ListRange { start, end, step } => Some(RangeSource {
                start: *start,
                stop: *end,
                step: *step,
                reversed: false,
            }),
            ExprKind::PyNumericCall {
                op: PyNumericOp::Range,
                args,
            } => match args.as_slice() {
                [start, stop, step] => Some(RangeSource {
                    start: *start,
                    stop: *stop,
                    step: *step,
                    reversed: false,
                }),
                _ => None,
            },
            ExprKind::ListReversed { list } => self.range_source(*list)?.map(|range| RangeSource {
                reversed: !range.reversed,
                ..range
            }),
            _ => None,
        })
    }

    /// Whether the constant `expr` counts up, `None` when it is zero or no
    /// constant.
    fn counts_up(&self, expr: ExprId) -> Result<Option<bool>, LowerError> {
        Ok(match &self.hir_expr(expr)?.kind {
            ExprKind::Literal(Literal::Int(value)) if *value != 0 => Some(*value > 0),
            ExprKind::UnaryOp {
                op: UnaryOp::Neg,
                operand,
            } => self.counts_up(*operand)?.map(|up| !up),
            _ => None,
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
        let mut held = Vec::new();
        for bound in [range.start, range.stop, range.step] {
            let value = self.lower_expr(bound)?;
            held.push(if value.local().is_some() {
                self.assign_temp(int_ty, span, Rvalue::Use(value))?
            } else {
                value
            });
        }
        let [start, stop, step] = held.as_slice() else {
            return Err(self.error("a range has a start, a stop and a step", Some(span)));
        };
        // An `int` slot can hold a `bool`, and a range counts from its number:
        // adding zero gives it, where a copy would print `True`.
        let start = &if start.local().is_some() {
            self.assign_temp(int_ty, span, binary(BinOp::Add, start.clone(), int(0)))?
        } else {
            start.clone()
        };
        let direction = if range.reversed {
            None
        } else {
            self.counts_up(range.step)?
        };
        let (first, step, remaining) = if let Some(up) = direction {
            let op = if up { BinOp::Lt } else { BinOp::Gt };
            (
                start.clone(),
                step.clone(),
                Remaining::Bound(op, stop.clone()),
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
                    self.assign_temp(int_ty, span, binary(BinOp::Add, start.clone(), distance))?,
                    self.assign_temp(int_ty, span, binary(BinOp::Sub, int(0), step.clone()))?,
                )
            } else {
                (start.clone(), step.clone())
            };
            (first, stride, Remaining::Count(left))
        };

        let copy = |local: LocalId| Operand::Copy(Place::Local(local));
        let at = self.push_temp(int_ty, span);
        self.block_mut()?.statements.push(Statement::Assign {
            dest: at,
            value: Rvalue::Use(first),
        });
        let header = self.function.push_block(self.block()?.span);
        self.terminate(Terminator::Goto(header))?;
        self.switch_to(header);
        let cond = self.assign_temp(
            self.loop_bool_ty,
            span,
            match &remaining {
                Remaining::Bound(op, bound) => binary(*op, copy(at), bound.clone()),
                Remaining::Count(left) => binary(BinOp::Lt, int(0), copy(*left)),
            },
        )?;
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
        advance(at, BinOp::Add, step)?;
        if let Remaining::Count(left) = remaining {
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
