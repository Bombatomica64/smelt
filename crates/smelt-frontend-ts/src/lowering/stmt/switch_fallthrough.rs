//! `switch` statements whose cases fall through.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::support::statement_terminates;
use oxc::ast::ast::{Statement, SwitchCase};
use oxc::span::GetSpan as _;
use smelt_hir::{
    BinOp, BlockId, Body, Expr, ExprId, ExprKind, Literal, LocalDecl, LocalId, Pattern, Stmt, Type,
    TypeId,
};

impl ModuleBuilder<'_> {
    /// Return whether a switch contains a case body that can reach the next
    /// case (genuine fallthrough), which the strict `Match` lowering rejects.
    pub(in crate::lowering) fn switch_has_fallthrough(
        switch_stmt: &oxc::ast::ast::SwitchStatement<'_>,
    ) -> bool {
        let case_count = switch_stmt.cases.len();
        for (case_index, case) in switch_stmt.cases.iter().enumerate() {
            if case.consequent.is_empty() || case_index + 1 == case_count {
                continue;
            }
            // What makes a case FALL THROUGH is control reaching the next case,
            // so any statement that leaves the case body answers the question —
            // a `break` leaves the switch and a `continue` leaves for the
            // enclosing loop's next iteration. Counting only `break` sent a
            // switch whose non-last case ends in `continue` down the `===`
            // chain lowering instead of the `Match` one.
            // `statement_terminates` deliberately does not call `break`/
            // `continue` terminating — they leave a statement sequence without
            // leaving the function — hence the explicit check here.
            let has_top_level_exit = case.consequent.iter().any(|statement| match statement {
                Statement::BreakStatement(_) | Statement::ContinueStatement(_) => true,
                Statement::BlockStatement(block_stmt) => block_stmt.body.iter().any(|nested| {
                    matches!(
                        nested,
                        Statement::BreakStatement(_) | Statement::ContinueStatement(_)
                    )
                }),
                _ => false,
            });
            if !has_top_level_exit && !case.consequent.iter().any(statement_terminates) {
                return true;
            }
        }
        false
    }

    /// Whether a switch lowers to a HIR `Match` on literal labels: its
    /// discriminant has a type the arms compare by label (text, a number, a
    /// boolean, or optional text) and every label is a literal.
    pub(in crate::lowering) fn switch_matches_by_label(
        &mut self,
        switch_stmt: &oxc::ast::ast::SwitchStatement<'_>,
        scrutinee_ty: TypeId,
    ) -> bool {
        let types = &self.ctx.krate.types;
        let label_comparable = match types.get(scrutinee_ty) {
            Some(Type::Unknown | Type::Union(_) | Type::TypeParam { .. } | Type::Mapped(_)) => {
                false
            }
            Some(Type::Optional(inner, _)) => types.get(*inner).is_some_and(Type::is_text),
            _ => true,
        };
        label_comparable
            && switch_stmt
                .cases
                .iter()
                .filter_map(|case| case.test.as_ref())
                .all(|test| self.literal_case_label(test).is_ok())
    }

    /// Lower a switch statement as a chain of `===` tests: one with genuine
    /// fallthrough, or one [`Self::switch_matches_by_label`] rejects.
    ///
    /// Each case lowers to
    /// `if matched || scrutinee === label { matched = true; <body> }`, and a trailing `default` body runs whenever control reaches
    /// the end of the chain — exactly when JavaScript reaches it (no label
    /// matched, or an earlier case fell through without breaking).
    ///
    /// A `default` that is not last takes [`Self::switch_from_entry`] instead.
    ///
    /// When a case holds a `break` of this switch, the chain sits in a
    /// labelled region (`'label: { .. }`) that `break` leaves
    /// (`switch_break_label`). A `continue` is not the switch's: it stays the
    /// enclosing loop's, at any depth, exactly as in JavaScript. The chain was
    /// a single-iteration `while (true) { ..; break }` loop, which captured a
    /// nested `continue` (`case 0: if (c) continue;` re-ran the chain instead
    /// of the enclosing loop's next iteration) and had to refuse a top-level
    /// one.
    pub(in crate::lowering) fn switch_fallthrough_statement(
        &mut self,
        switch_stmt: &oxc::ast::ast::SwitchStatement<'_>,
        scrutinee: ExprId,
        body: &mut Body,
        block: BlockId,
    ) -> Result<(), SmeltError> {
        let span = self.span(switch_stmt.span.start, switch_stmt.span.end);
        let scrutinee_ty = Self::expr_ty(body, scrutinee);
        let scrutinee_name = self.intern_synthesized_name("__switch_value");
        let scrutinee_local = body.push_local(LocalDecl {
            name: Some(scrutinee_name),
            ty: scrutinee_ty,
            mutable: false,
            span,
        });
        let scrutinee_pat = body.push_pattern(Pattern::Binding(scrutinee_local));
        body.push_stmt_to_block(
            block,
            Stmt::Let {
                pat: scrutinee_pat,
                ty: scrutinee_ty,
                value: Some(scrutinee),
            },
        );
        let scrutinee_read = (scrutinee_local, scrutinee_ty);
        let default_index = switch_stmt
            .cases
            .iter()
            .position(|case| case.test.is_none());
        if default_index.is_some_and(|index| index + 1 != switch_stmt.cases.len()) {
            return self.switch_from_entry(switch_stmt, scrutinee_read, body, block);
        }
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        let matched_name = self.intern_synthesized_name("__switch_matched");
        let matched_local = body.push_local(LocalDecl {
            name: Some(matched_name),
            ty: bool_ty,
            mutable: true,
            span,
        });
        let matched_pat = body.push_pattern(Pattern::Binding(matched_local));
        let false_expr = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Bool(false)),
            ty: bool_ty,
            span,
        });
        body.push_stmt_to_block(
            block,
            Stmt::Let {
                pat: matched_pat,
                ty: bool_ty,
                value: Some(false_expr),
            },
        );
        let label = self.switch_break_label;
        if let Some(label) = label {
            body.push_stmt_to_block(
                block,
                Stmt::LabelStart {
                    label,
                    loops: false,
                },
            );
        }
        let mut pending_label_conds: Vec<ExprId> = Vec::new();
        for case in &switch_stmt.cases {
            let Some(test) = &case.test else {
                // Trailing default: runs whenever the chain reaches it.
                for case_statement in &case.consequent {
                    self.statement_in_block(case_statement, body, block)?;
                }
                continue;
            };
            let cmp = self.switch_label_test(scrutinee_read, test, body)?;
            if case.consequent.is_empty() {
                pending_label_conds.push(cmp);
                continue;
            }
            let mut cond = body.push_expr(Expr {
                kind: ExprKind::Local(matched_local),
                ty: bool_ty,
                span,
            });
            for pending in std::mem::take(&mut pending_label_conds)
                .into_iter()
                .chain(std::iter::once(cmp))
            {
                cond = body.push_expr(Expr {
                    kind: ExprKind::BinOp {
                        op: BinOp::Or,
                        lhs: cond,
                        rhs: pending,
                    },
                    ty: bool_ty,
                    span,
                });
            }
            let case_block = body.push_block(span);
            let matched_target = body.push_expr(Expr {
                kind: ExprKind::Local(matched_local),
                ty: bool_ty,
                span,
            });
            let true_expr = body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::Bool(true)),
                ty: bool_ty,
                span,
            });
            body.push_stmt_to_block(
                case_block,
                Stmt::Assign {
                    target: matched_target,
                    value: true_expr,
                },
            );
            for case_statement in &case.consequent {
                self.statement_in_block(case_statement, body, case_block)?;
            }
            body.push_stmt_to_block(
                block,
                Stmt::If {
                    cond,
                    then_block: case_block,
                    else_block: None,
                },
            );
        }
        if let Some(label) = label {
            body.push_stmt_to_block(block, Stmt::LabelEnd(label));
        }
        Ok(())
    }

    /// The test of one label: any expression, evaluated as `===`'s right operand
    /// (`case undefined`, `case Kind.A`, a literal).
    fn switch_label_test(
        &mut self,
        (scrutinee, ty): (LocalId, TypeId),
        label: &oxc::ast::ast::Expression<'_>,
        body: &mut Body,
    ) -> Result<ExprId, SmeltError> {
        let span = self.span(label.span().start, label.span().end);
        let rhs = self.equality_operand(BinOp::JsStrictEq, label, body)?;
        let lhs = body.push_expr(Expr {
            kind: ExprKind::Local(scrutinee),
            ty,
            span,
        });
        Ok(body.push_expr(Expr {
            kind: ExprKind::BinOp {
                op: BinOp::JsStrictEq,
                lhs,
                rhs,
            },
            ty: self.ctx.krate.types.intern(Type::Bool),
            span,
        }))
    }

    /// Lower a chain whose `default` is not last: the labels are tested first, in
    /// source order, and say which body runs first (`default`'s where none is
    /// equal). Then each body runs from there on, in source order, until one
    /// leaves the `switch`:
    /// `if entry <= 0 { <body 0> } if entry <= 1 { <body 1> } <last body>`.
    fn switch_from_entry(
        &mut self,
        switch_stmt: &oxc::ast::ast::SwitchStatement<'_>,
        scrutinee: (LocalId, TypeId),
        body: &mut Body,
        block: BlockId,
    ) -> Result<(), SmeltError> {
        let span = self.span(switch_stmt.span.start, switch_stmt.span.end);
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        let entry_ty = self.ctx.krate.types.intern(Type::Int);
        // The labels before a body share it. Labels at the end have none.
        let mut bodies: Vec<&[SwitchCase<'_>]> = Vec::new();
        let mut rest = switch_stmt.cases.as_slice();
        while !rest.is_empty() {
            let end = rest
                .iter()
                .position(|case| !case.consequent.is_empty())
                .map_or(rest.len(), |last| last + 1);
            let (shared, following) = rest.split_at(end);
            bodies.push(shared);
            rest = following;
        }
        let bodies: Vec<(i64, _)> = (0_i64..).zip(bodies).collect();
        let default_body = bodies
            .iter()
            .find(|(_, cases)| cases.iter().any(|case| case.test.is_none()))
            .map_or_default(|(index, _)| *index);
        let entry_name = self.intern_synthesized_name("__switch_entry");
        let entry = body.push_local(LocalDecl {
            name: Some(entry_name),
            ty: entry_ty,
            mutable: true,
            span,
        });
        let pat = body.push_pattern(Pattern::Binding(entry));
        let first = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Int(default_body)),
            ty: entry_ty,
            span,
        });
        body.push_stmt_to_block(
            block,
            Stmt::Let {
                pat,
                ty: entry_ty,
                value: Some(first),
            },
        );
        let mut tests = block;
        for (index, cases) in &bodies {
            let tests_of_body = cases
                .iter()
                .filter_map(|case| case.test.as_ref())
                .map(|test| self.switch_label_test(scrutinee, test, body))
                .collect::<Result<Vec<_>, _>>()?;
            let cond = tests_of_body.into_iter().reduce(|lhs, rhs| {
                body.push_expr(Expr {
                    kind: ExprKind::BinOp {
                        op: BinOp::Or,
                        lhs,
                        rhs,
                    },
                    ty: bool_ty,
                    span,
                })
            });
            let Some(cond) = cond else { continue };
            let then_block = body.push_block(span);
            let target = body.push_expr(Expr {
                kind: ExprKind::Local(entry),
                ty: entry_ty,
                span,
            });
            let value = body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::Int(*index)),
                ty: entry_ty,
                span,
            });
            body.push_stmt_to_block(then_block, Stmt::Assign { target, value });
            let others = body.push_block(span);
            body.push_stmt_to_block(
                tests,
                Stmt::If {
                    cond,
                    then_block,
                    else_block: Some(others),
                },
            );
            tests = others;
        }
        let label = self.switch_break_label;
        if let Some(label) = label {
            body.push_stmt_to_block(
                block,
                Stmt::LabelStart {
                    label,
                    loops: false,
                },
            );
        }
        for (index, cases) in &bodies {
            // Whatever the entry is, it is not after the last body.
            let is_last = bodies.last().is_some_and(|(last, _)| last == index);
            let case_block = if is_last {
                block
            } else {
                body.push_block(span)
            };
            for statement in cases.iter().flat_map(|case| &case.consequent) {
                self.statement_in_block(statement, body, case_block)?;
            }
            if is_last {
                continue;
            }
            let lhs = body.push_expr(Expr {
                kind: ExprKind::Local(entry),
                ty: entry_ty,
                span,
            });
            let rhs = body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::Int(*index)),
                ty: entry_ty,
                span,
            });
            let cond = body.push_expr(Expr {
                kind: ExprKind::BinOp {
                    op: BinOp::Lte,
                    lhs,
                    rhs,
                },
                ty: bool_ty,
                span,
            });
            body.push_stmt_to_block(
                block,
                Stmt::If {
                    cond,
                    then_block: case_block,
                    else_block: None,
                },
            );
        }
        if let Some(label) = label {
            body.push_stmt_to_block(block, Stmt::LabelEnd(label));
        }
        Ok(())
    }
}
