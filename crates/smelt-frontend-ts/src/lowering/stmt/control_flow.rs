//! Control-flow statement lowering (C-style `for`, `for-of`, `for-in`, switch case labels).

use crate::lowering::body_arena::BodyArena;
use crate::lowering::js_text::js_str_literal;
use crate::lowering::stmt::destructured_pattern::DestructuringPattern;
use oxc::span::GetSpan;

use crate::lowering::erasure::NotNewErasure;
use crate::lowering::{
    BindingPattern, Body, DictProjectionOp, Expr, ExprKind, Expression, ForStatementInit,
    ForStatementLeft, Literal, LocalDecl, ModuleBuilder, Pattern, SetProjectionOp, SmeltError,
    Span, Statement, Stmt, Type,
};
use smelt_hir::ErasureReason;

/// What the head of a loop over values does with each item.
pub(in crate::lowering) struct LoopHead<'a> {
    /// The names it declares, or the places it writes.
    pub(in crate::lowering) pattern: DestructuringPattern<'a, 'a>,
    /// The item's declared type.
    pub(in crate::lowering) annotated_ty: Option<smelt_hir::TypeId>,
    /// Whether the names can be written.
    pub(in crate::lowering) mutable: bool,
    /// Whether the items are awaited: `for await` over an iterable of values,
    /// each of which may be a promise. An async generator's step is awaited
    /// instead.
    pub(in crate::lowering) awaits_items: bool,
}

impl ModuleBuilder<'_> {
    /// Lower a C-style TypeScript `for` statement into HIR control-flow blocks.
    pub(in crate::lowering) fn c_for_statement(
        &mut self,
        (statement, for_stmt): (&Statement<'_>, &oxc::ast::ast::ForStatement<'_>),
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        // The head's `let`/`const` bindings are scoped to the loop (init, test,
        // body AND update); an outer same-named binding comes back after it.
        let saved = self.scope.snapshot_bindings();
        let mut head_names = Vec::new();
        if let Some(ForStatementInit::VariableDeclaration(decl)) = &for_stmt.init
            && !matches!(decl.kind, oxc::ast::ast::VariableDeclarationKind::Var)
        {
            for declarator in &decl.declarations {
                Self::binding_pattern_names(&declarator.id, &mut head_names);
            }
        }
        let lowered = self.c_for_statement_in_scope((statement, for_stmt), body, block);
        self.scope.close_lexical_block(&saved, &head_names);
        lowered
    }

    /// [`Self::c_for_statement`] with the loop's lexical scope already open.
    fn c_for_statement_in_scope(
        &mut self,
        (statement, for_stmt): (&Statement<'_>, &oxc::ast::ast::ForStatement<'_>),
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        if let Some(init) = &for_stmt.init {
            match init {
                ForStatementInit::VariableDeclaration(decl) => {
                    self.variable_declaration(decl, body, block)?;
                }
                ForStatementInit::AssignmentExpression(assign) => {
                    if let Some(set) = self.try_global_assignment_expression(assign, body)? {
                        body.push_stmt_to_block(block, Stmt::Expr(set));
                    } else if !self.destructuring_assignment_statement(assign, body, block)? {
                        let (target, value) = self.assignment_parts(assign, body)?;
                        let store = self.store_statement(target, value, body);
                        body.push_stmt_to_block(block, store);
                    }
                }
                _ => {
                    return Err(SmeltError::unsupported(
                        self.span(init.span().start, init.span().end),
                        "for-loop init must be a variable declaration or assignment",
                    ));
                }
            }
        }

        self.admit_reassigned(statement, body);
        let cond = if let Some(test) = &for_stmt.test {
            self.expression(test, body)?
        } else {
            let ty = self.ctx.krate.types.intern(Type::Bool);
            body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::Bool(true)),
                ty,
                span: self.span(for_stmt.span.start, for_stmt.span.end),
            })
        };
        let loop_body = body.push_block(self.statement_span(&for_stmt.body));
        let iteration = self.open_per_iteration_bindings(for_stmt, body, loop_body)?;
        // The body's flow facts stay inside the loop (see `for_binding_and_body`).
        let lowered_body = self
            .with_narrowing(Some(std::collections::HashMap::default()), |this| {
                this.statement_into_block(&for_stmt.body, body, loop_body)
            });
        self.close_per_iteration_bindings(&iteration);
        lowered_body?;
        if for_stmt.update.is_some() || !iteration.is_empty() {
            // Lower the update into its OWN block rather than appending it to the
            // loop body. MIR turns that update block into a latch that becomes
            // the `continue` target, so a `continue` inside the body re-runs the
            // update before re-testing the condition. Appending to the body would
            // make `continue` skip the update and spin forever. The latch is also
            // where each per-iteration copy flows back into the head binding, so
            // a loop without an update still gets one when it has copies.
            let update_span = for_stmt.update.as_ref().map_or_else(
                || self.statement_span(&for_stmt.body),
                |update| self.expression_span(update),
            );
            let update_block = body.push_block(update_span);
            Self::push_per_iteration_copy_back(&iteration, body, update_block);
            if let Some(update) = &for_stmt.update {
                self.push_for_update(update, body, update_block)?;
            }
            body.push_stmt_to_block(
                block,
                Stmt::WhileUpdateBlock {
                    cond,
                    body: loop_body,
                    update: update_block,
                },
            );
        } else {
            body.push_stmt_to_block(
                block,
                Stmt::While {
                    cond,
                    body: loop_body,
                },
            );
        }
        Ok(())
    }

    /// Open ECMAScript's per-iteration environment
    /// (`CreatePerIterationEnvironment`) for the head `let` bindings that a
    /// closure in the loop body captures.
    ///
    /// Every iteration of `for (let i = ..; ..; ..)` has its own `i`: a closure
    /// created in iteration `k` keeps reading iteration `k`'s value after the
    /// loop has moved on, so `for (let i = 0; i < 3; i++) fns.push(() => i)`
    /// collects closures answering `0, 1, 2`, not `3, 3, 3`. The head binding
    /// itself stays the carrier between iterations (the test and the update
    /// read and write it); the body gets a fresh local, declared by a `let` at
    /// the top of `loop_body` so each iteration's captures see their own cell,
    /// and [`Self::push_per_iteration_copy_back`] stores it back into the
    /// carrier on the latch, before the update runs. A body that does not
    /// capture a head binding cannot observe the difference and keeps the one
    /// local. `const` heads are never written, so sharing them is exact.
    ///
    /// Returns the copies made, for [`Self::close_per_iteration_bindings`] and
    /// [`Self::push_per_iteration_copy_back`].
    fn open_per_iteration_bindings(
        &mut self,
        for_stmt: &oxc::ast::ast::ForStatement<'_>,
        body: &mut Body,
        loop_body: smelt_hir::BlockId,
    ) -> Result<Vec<PerIterationCopy>, SmeltError> {
        let Some(ForStatementInit::VariableDeclaration(decl)) = &for_stmt.init else {
            return Ok(Vec::new());
        };
        if !matches!(decl.kind, oxc::ast::ast::VariableDeclarationKind::Let) {
            return Ok(Vec::new());
        }
        let mut head_names = Vec::new();
        for declarator in &decl.declarations {
            Self::binding_pattern_names(&declarator.id, &mut head_names);
        }
        let asked: std::collections::HashSet<&str> =
            head_names.iter().map(String::as_str).collect();
        let captured =
            crate::lowering::scoped_references::statement_name_uses(&for_stmt.body, &asked)
                .captured;
        let mut copies = Vec::new();
        for name in head_names {
            if !captured.contains(&name) {
                continue;
            }
            let Some(carrier) = self.scope.lookup(&name) else {
                continue;
            };
            let Some(declared) = usize::try_from(carrier.0)
                .ok()
                .and_then(|index| body.locals.get(index))
                .cloned()
            else {
                continue;
            };
            let fresh = body.push_local(LocalDecl {
                name: declared.name,
                ty: declared.ty,
                mutable: true,
                span: declared.span,
            });
            if self.scope.is_date_value(carrier) {
                self.scope.mark_date_value(fresh);
            }
            if self.scope.is_explicit_any(carrier) {
                self.scope.mark_explicit_any(fresh);
            }
            let read = body.push_expr(Expr {
                kind: ExprKind::Local(carrier),
                ty: declared.ty,
                span: declared.span,
            });
            let pat = body.push_pattern(Pattern::Binding(fresh));
            body.push_stmt_to_block(
                loop_body,
                Stmt::Let {
                    pat,
                    ty: declared.ty,
                    value: Some(read),
                },
            );
            self.scope.bind(name.clone(), fresh);
            // A class in the body that reads the binding the body also writes
            // keeps it in its frame, so the iteration's binding is a cell the
            // frames share (`decls::shared_bindings`) and the latch reads it.
            let cell = if self
                .source_facts
                .class_shares_written_binding(&name, for_stmt.body.span())
            {
                Some(self.move_binding_into_cell(&name, fresh, declared.span, body, loop_body)?)
            } else {
                None
            };
            copies.push(PerIterationCopy {
                name,
                carrier,
                fresh,
                cell,
                ty: declared.ty,
                span: declared.span,
            });
        }
        Ok(copies)
    }

    /// Rebind each copied head name to its carrier once the body is lowered,
    /// so the update clause (and code after the loop) reads the carrier.
    fn close_per_iteration_bindings(&mut self, copies: &[PerIterationCopy]) {
        for copy in copies {
            self.scope.bind(copy.name.clone(), copy.carrier);
        }
    }

    /// Store each iteration's copy back into its carrier at the top of the
    /// latch block, so the update (and the next iteration's copy) starts from
    /// the value the body left.
    fn push_per_iteration_copy_back(
        copies: &[PerIterationCopy],
        body: &mut Body,
        latch: smelt_hir::BlockId,
    ) {
        for copy in copies {
            let target = body.push_expr(Expr {
                kind: ExprKind::Local(copy.carrier),
                ty: copy.ty,
                span: copy.span,
            });
            let value = match copy.cell {
                Some(cell) => Self::frame_alias_expr(cell, copy.span, body),
                None => body.push_expr(Expr {
                    kind: ExprKind::Local(copy.fresh),
                    ty: copy.ty,
                    span: copy.span,
                }),
            };
            body.push_stmt_to_block(latch, Stmt::Assign { target, value });
        }
    }

    /// Lower a C-style `for` loop update clause into assignment statements
    /// appended to the given `loop_body` block (in practice the dedicated update
    /// block created by [`Self::c_for_statement`]).
    ///
    /// The update is either a single assignment (`i += 2`), an increment or
    /// decrement (`i++`, `--j`), or a comma sequence of those forms
    /// (`step++, resultIndex++`). A sequence evaluates each sub-expression
    /// left-to-right, so each one is lowered into its own `Assign` statement in
    /// source order.
    pub(in crate::lowering) fn push_for_update(
        &mut self,
        update: &Expression<'_>,
        body: &mut Body,
        loop_body: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        match update {
            Expression::SequenceExpression(sequence) => {
                for sub_update in &sequence.expressions {
                    self.push_for_update(sub_update, body, loop_body)?;
                }
                Ok(())
            }
            Expression::AssignmentExpression(assign) => {
                if let Some(set) = self.try_global_assignment_expression(assign, body)? {
                    body.push_stmt_to_block(loop_body, Stmt::Expr(set));
                    return Ok(());
                }
                // A logical update (`i ||= 1`) stores conditionally through its
                // own rule, which pushes the branch into the loop body itself.
                if Self::is_logical_assignment_operator(assign.operator) {
                    self.lower_logical_assignment(assign, body, Some(loop_body), false)?;
                    return Ok(());
                }
                if self.destructuring_assignment_statement(assign, body, loop_body)? {
                    return Ok(());
                }
                let (target, value) = self.assignment_parts(assign, body)?;
                let store = self.store_statement(target, value, body);
                body.push_stmt_to_block(loop_body, store);
                Ok(())
            }
            Expression::UpdateExpression(update_expr) => {
                if let Some(set) = self.try_global_update_expression(update_expr, body, false)? {
                    body.push_stmt_to_block(loop_body, Stmt::Expr(set));
                    return Ok(());
                }
                let (target, value) = self.update_parts(update_expr, body)?;
                let store = self.store_statement(target, value, body);
                body.push_stmt_to_block(loop_body, store);
                Ok(())
            }
            _ => Err(SmeltError::unsupported(
                self.expression_span(update),
                "for-loop update must be assignment or increment/decrement",
            )),
        }
    }

    /// Extract pattern from for-of left side.
    pub(in crate::lowering) fn for_left_pattern(
        &mut self,
        left: &ForStatementLeft<'_>,
        iter_ty: smelt_hir::TypeId,
        body: &mut Body,
    ) -> Result<smelt_hir::PatternId, SmeltError> {
        let ForStatementLeft::VariableDeclaration(decl) = left else {
            return Err(SmeltError::unsupported(
                self.span(left.span().start, left.span().end),
                "for...of targets must be variable declarations for now",
            ));
        };
        if decl.declarations.len() != 1 {
            return Err(SmeltError::unsupported(
                self.span(decl.span.start, decl.span.end),
                "for...of currently supports exactly one loop binding",
            ));
        }
        let Some(declarator) = decl.declarations.first() else {
            return Err(SmeltError::unsupported(
                self.span(decl.span.start, decl.span.end),
                "for...of currently supports exactly one loop binding",
            ));
        };
        let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
            return Err(SmeltError::unsupported(
                self.span(declarator.span.start, declarator.span.end),
                "destructured for...of bindings are not lowered yet",
            ));
        };
        let ty = if let Some(annotation) = &declarator.type_annotation {
            self.ts_type_to_hir(&annotation.type_annotation)?
        } else {
            self.loop_item_type(iter_ty)?
        };
        let name = binding.name.as_str();
        let symbol = self.intern_source_name(name);
        let local = body.push_local(LocalDecl {
            name: Some(symbol),
            ty,
            mutable: true,
            span: self.span(binding.span.start, binding.span.end),
        });
        self.scope.bind(name.to_owned(), local);
        Ok(body.push_pattern(Pattern::Binding(local)))
    }

    /// Extract a destructured for-of binding, lowering the loop item into a temp local.
    ///
    /// MIR for-loops currently assign each iteration item into a single binding
    /// pattern. For destructuring, Smelt binds that item to a compiler-generated
    /// local and inserts ordinary destructuring `let` statements at the start of
    /// the loop body.
    ///
    /// A plain `let x` head takes the same path when a closure in the loop body
    /// captures `x`: each iteration has its own `x` in ECMAScript, and the body's
    /// `let` is what gives a captured binding fresh storage per iteration (MIR's
    /// `StorageLive`), so a closure keeps its iteration's value even after the
    /// body writes `x`. A `const` head is never written, and a `var` head is one
    /// function-scoped binding, so both keep the single pattern local.
    pub(in crate::lowering) fn for_left_destructuring<'a>(
        &mut self,
        left: &'a ForStatementLeft<'a>,
        awaits_items: bool,
        loop_statement: &Statement<'_>,
        iter_ty: smelt_hir::TypeId,
        body: &mut Body,
    ) -> Result<Option<(smelt_hir::PatternId, smelt_hir::ExprId, LoopHead<'a>)>, SmeltError> {
        let head = self.loop_head(left, awaits_items)?;
        if let DestructuringPattern::Declared(BindingPattern::BindingIdentifier(binding)) =
            head.pattern
            && !head.awaits_items
            && !(head.mutable
                && crate::lowering::scoped_references::statement_uses_captured(
                    loop_statement,
                    binding.name.as_str(),
                ))
        {
            return Ok(None);
        }
        let item_ty = match head.annotated_ty {
            Some(annotated) if !head.awaits_items => annotated,
            _ => self.loop_item_type(iter_ty)?,
        };
        let head_span = head.pattern.span();
        let symbol = self.intern_synthesized_name("__smelt_for_item");
        let local = body.push_local(LocalDecl {
            name: Some(symbol),
            ty: item_ty,
            mutable: true,
            span: self.span(head_span.start, head_span.end),
        });
        let value = body.push_expr(Expr {
            kind: ExprKind::Local(local),
            ty: item_ty,
            span: self.span(head_span.start, head_span.end),
        });
        let pat = body.push_pattern(Pattern::Binding(local));
        let annotated_ty = if head.awaits_items {
            head.annotated_ty
        } else {
            Some(item_ty)
        };
        Ok(Some((
            pat,
            value,
            LoopHead {
                annotated_ty,
                ..head
            },
        )))
    }

    /// What the head of a `for...of` or `for...in` loop does with each item:
    /// declares it (`for (const [k, v] of ..)`), or writes places that exist
    /// (`for (i of ..)`, `for ([a, box.b] of ..)`).
    fn loop_head<'a>(
        &mut self,
        left: &'a ForStatementLeft<'a>,
        awaits_items: bool,
    ) -> Result<LoopHead<'a>, SmeltError> {
        let ForStatementLeft::VariableDeclaration(decl) = left else {
            return Ok(LoopHead {
                pattern: DestructuringPattern::Assigned(left.to_assignment_target()),
                annotated_ty: None,
                mutable: false,
                awaits_items,
            });
        };
        let [declarator] = decl.declarations.as_slice() else {
            return Err(SmeltError::unsupported(
                self.span(decl.span.start, decl.span.end),
                "for...of currently supports exactly one loop binding",
            ));
        };
        Ok(LoopHead {
            pattern: DestructuringPattern::Declared(&declarator.id),
            annotated_ty: declarator
                .type_annotation
                .as_ref()
                .map(|annotation| self.ts_type_to_hir(&annotation.type_annotation))
                .transpose()?,
            mutable: decl.kind == oxc::ast::ast::VariableDeclarationKind::Let,
            awaits_items,
        })
    }

    /// Gives `item` to the head of its loop, at the start of `loop_body`.
    pub(in crate::lowering) fn bind_loop_item(
        &mut self,
        head: &LoopHead<'_>,
        item: smelt_hir::ExprId,
        body: &mut Body,
        loop_body: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let item = if head.awaits_items {
            let span = Self::body_expr_span(body, item);
            self.with_stmt_block(loop_body, |this| {
                this.awaited_value(item, head.annotated_ty, span, body)
            })?
        } else {
            item
        };
        self.destructure(
            head.pattern,
            Some(item),
            head.annotated_ty,
            head.mutable,
            body,
            loop_body,
        )
    }

    /// Lower a `for…of` over a generator via the resume protocol.
    ///
    /// A generator has no indexable Rust representation, so the ordinary
    /// index-based [`Stmt::For`] lowering cannot drive it. Instead desugar the
    /// loop to the standard iterator protocol reusing the same
    /// `GeneratorNext`/`GeneratorDone`/`GeneratorValue` machinery that `.next()`
    /// lowers to: the generator handle is stored in a stable local (so it is
    /// resumed, not re-created), one resume is primed before the loop, the
    /// condition tests "not done", each iteration binds the yielded value, and
    /// the latch resumes again. Wiring the resume onto the latch — which
    /// `WhileUpdate` makes the `continue` target — keeps `continue` advancing
    /// the generator rather than spinning on a stale step.
    ///
    /// Only concrete `Generator` receivers reach here. `for await` over an async
    /// generator is the same loop with each resume awaited.
    pub(in crate::lowering) fn lower_generator_for_of(
        &mut self,
        for_stmt: &oxc::ast::ast::ForOfStatement<'_>,
        iter: smelt_hir::ExprId,
        yield_ty: smelt_hir::TypeId,
        return_ty: smelt_hir::TypeId,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let iter_span = self.expression_span(&for_stmt.right);
        let generator_ty = Self::expr_ty(body, iter);
        let steps_are_promises = matches!(
            self.ctx.krate.types.get(generator_ty),
            Some(Type::Generator { is_async: true, .. })
        );
        let head = self.loop_head(&for_stmt.left, for_stmt.r#await && !steps_are_promises)?;
        let result_ty = self.ctx.krate.types.intern(Type::GeneratorResult {
            yield_ty,
            return_ty,
        });
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);

        // Store the generator handle so every resume drives the same state
        // machine rather than re-evaluating the producing call.
        let generator_symbol = self.intern_synthesized_name("__smelt_generator");
        let generator_local = body.push_local(LocalDecl {
            name: Some(generator_symbol),
            ty: generator_ty,
            mutable: false,
            span: iter_span,
        });
        let generator_pat = body.push_pattern(Pattern::Binding(generator_local));
        body.push_stmt_to_block(
            block,
            Stmt::Let {
                pat: generator_pat,
                ty: generator_ty,
                value: Some(iter),
            },
        );

        // Prime the first resume before the loop so the initial condition test
        // sees a real step.
        let step_symbol = self.intern_synthesized_name("__smelt_generator_step");
        let first_resume =
            self.generator_resume_expr(generator_local, generator_ty, iter_span, body);
        let step_local = body.push_local(LocalDecl {
            name: Some(step_symbol),
            ty: result_ty,
            mutable: true,
            span: iter_span,
        });
        let step_pat = body.push_pattern(Pattern::Binding(step_local));
        body.push_stmt_to_block(
            block,
            Stmt::Let {
                pat: step_pat,
                ty: result_ty,
                value: Some(first_resume),
            },
        );

        // Loop body: bind the yielded value, then run the source statements.
        let loop_body = body.push_block(self.statement_span(&for_stmt.body));
        let step_expr = body.push_expr(Expr {
            kind: ExprKind::Local(step_local),
            ty: result_ty,
            span: iter_span,
        });
        let value_expr = body.push_expr(Expr {
            kind: ExprKind::GeneratorValue { result: step_expr },
            ty: yield_ty,
            span: iter_span,
        });
        // The body's flow facts stay inside the loop (see `for_binding_and_body`).
        self.with_narrowing(Some(std::collections::HashMap::default()), |this| {
            this.bind_loop_item(&head, value_expr, body, loop_body)?;
            this.statement_into_block(&for_stmt.body, body, loop_body)
        })?;

        // The loop goes on while a step has not completed.
        let goes_on = |arena: &mut Body, step: smelt_hir::LocalId| {
            let read = arena.push_expr(Expr {
                kind: ExprKind::Local(step),
                ty: result_ty,
                span: iter_span,
            });
            let done = arena.push_expr(Expr {
                kind: ExprKind::GeneratorDone { result: read },
                ty: bool_ty,
                span: iter_span,
            });
            arena.push_expr(Expr {
                kind: ExprKind::UnaryOp {
                    op: smelt_hir::UnaryOp::Not,
                    operand: done,
                },
                ty: bool_ty,
                span: iter_span,
            })
        };

        // Latch: resume the generator into the step local before re-testing.
        let update_target = body.push_expr(Expr {
            kind: ExprKind::Local(step_local),
            ty: result_ty,
            span: iter_span,
        });
        // A built-in iterator has no `return()` for `IteratorClose` to call, so
        // leaving the loop early only stops stepping it.
        if Self::builtin_iterator(iter, body) {
            let cond = goes_on(body, step_local);
            let update_value =
                self.generator_resume_expr(generator_local, generator_ty, iter_span, body);
            body.push_stmt_to_block(
                block,
                Stmt::WhileUpdate {
                    cond,
                    body: loop_body,
                    update_target,
                    update_value,
                },
            );
            return Ok(());
        }

        // Whether the iterator has a step for the body, which is also what the
        // loop runs on: cleared around each resume, so a `next()` that throws
        // leaves the iterator unclosed, as `IteratorClose` specifies (only an
        // abrupt exit of the body closes it). A generator that threw is
        // finished anyway, but a hand-written iterator's `return()` would run.
        // Leaving the loop asks this flag, not the step, whose value the body
        // has taken.
        let open_symbol = self.intern_synthesized_name("__smelt_generator_open");
        let open_local = body.push_local(LocalDecl {
            name: Some(open_symbol),
            ty: bool_ty,
            mutable: true,
            span: iter_span,
        });
        let open_pat = body.push_pattern(Pattern::Binding(open_local));
        let open_init = goes_on(body, step_local);
        body.push_stmt_to_block(
            block,
            Stmt::Let {
                pat: open_pat,
                ty: bool_ty,
                value: Some(open_init),
            },
        );
        let read_open = |arena: &mut Body| {
            arena.push_expr(Expr {
                kind: ExprKind::Local(open_local),
                ty: bool_ty,
                span: iter_span,
            })
        };
        let resume_block = body.push_block(iter_span);
        let resuming = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Bool(false)),
            ty: bool_ty,
            span: iter_span,
        });
        let closed = read_open(body);
        body.push_stmt_to_block(
            resume_block,
            Stmt::Assign {
                target: closed,
                value: resuming,
            },
        );
        let resumed = self.generator_resume_expr(generator_local, generator_ty, iter_span, body);
        let next_symbol = self.intern_synthesized_name("__smelt_generator_next");
        let next_local = body.push_local(LocalDecl {
            name: Some(next_symbol),
            ty: result_ty,
            mutable: false,
            span: iter_span,
        });
        let next_pat = body.push_pattern(Pattern::Binding(next_local));
        body.push_stmt_to_block(
            resume_block,
            Stmt::Let {
                pat: next_pat,
                ty: result_ty,
                value: Some(resumed),
            },
        );
        let stepped = goes_on(body, next_local);
        let reopened = read_open(body);
        body.push_stmt_to_block(
            resume_block,
            Stmt::Assign {
                target: reopened,
                value: stepped,
            },
        );
        let next_read = body.push_expr(Expr {
            kind: ExprKind::Local(next_local),
            ty: result_ty,
            span: iter_span,
        });
        if let Some(slot) = usize::try_from(resume_block.0)
            .ok()
            .and_then(|index| body.blocks.get_mut(index))
        {
            slot.tail = Some(next_read);
        }
        let update_value = body.push_expr(Expr {
            kind: ExprKind::Block(resume_block),
            ty: result_ty,
            span: iter_span,
        });

        let cond = read_open(body);
        let protected = body.push_block(self.statement_span(&for_stmt.body));
        body.push_stmt_to_block(
            protected,
            Stmt::WhileUpdate {
                cond,
                body: loop_body,
                update_target,
                update_value,
            },
        );
        self.closed_when_left(
            (protected, open_local),
            (generator_local, result_ty),
            iter_span,
            body,
            block,
        );
        Ok(())
    }

    /// Run the loop in the block `protected` over the iterator `generator`, whose
    /// steps are of type `result_ty`, and close the iterator when the loop is left
    /// while `open` says that it has a step: `IteratorClose` calls its `return()`,
    /// which runs a generator's pending `finally` blocks.
    ///
    /// What `return()` throws is thrown on after a `break` or a `return`. After a
    /// throw out of the body it is dropped: the body's error is the one thrown.
    fn closed_when_left(
        &mut self,
        (protected, open): (smelt_hir::BlockId, smelt_hir::LocalId),
        (generator, result_ty): (smelt_hir::LocalId, smelt_hir::TypeId),
        span: Span,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) {
        let close = |this: &mut Self, arena: &mut Body, into: smelt_hir::BlockId| {
            let generator = arena.push_expr(Expr {
                kind: ExprKind::Local(generator),
                ty: Self::local_ty(arena, generator),
                span,
            });
            let kind = smelt_hir::GeneratorResumeKind::Return;
            let returned = this.awaited_resume(generator, kind, result_ty, span, arena);
            arena.push_stmt_to_block(into, Stmt::Expr(returned));
        };
        let when_open = |arena: &mut Body, then_block: smelt_hir::BlockId| {
            let cond = arena.push_expr(Expr {
                kind: ExprKind::Local(open),
                ty: Self::local_ty(arena, open),
                span,
            });
            let left = arena.push_block(span);
            arena.push_stmt_to_block(
                left,
                Stmt::If {
                    cond,
                    then_block,
                    else_block: None,
                },
            );
            left
        };
        let closing = body.push_block(span);
        close(self, body, closing);
        let leave_body = when_open(body, closing);

        let closing = body.push_block(span);
        close(self, body, closing);
        let [quiet, nothing] = [(), ()].map(|()| body.push_block(span));
        body.push_stmt_to_block(
            quiet,
            Stmt::TryCatch {
                body: closing,
                catch_binding: None,
                catch_body: Some(nothing),
                finally_body: None,
            },
        );
        let catch_body = when_open(body, quiet);
        // not a new erasure: a thrown value has no static type
        let thrown_ty = self.unknown_type(NotNewErasure::ErasedUpstream);
        let name = self.intern_synthesized_name("__smelt_loop_error");
        let caught = body.push_local(LocalDecl {
            name: Some(name),
            ty: thrown_ty,
            mutable: false,
            span,
        });
        let error = body.push_expr(Expr {
            kind: ExprKind::Local(caught),
            ty: thrown_ty,
            span,
        });
        body.push_stmt_to_block(catch_body, Stmt::Throw(error));
        body.push_stmt_to_block(
            block,
            Stmt::Managed {
                body: protected,
                caught,
                catch_body,
                leave_body,
            },
        );
    }

    /// `iter` as the live walk a `for...of` over a `Map` or `Set` is: its
    /// default iterator (a `Map`'s entries, a `Set`'s values), or the fresh
    /// iterator the source makes (`map.keys()`). `None` for any other iterable.
    ///
    /// A loop over it steps through the collection's positions, with no iterator
    /// object, and sees the entries added while it runs
    /// (`LoweringCtx::lower_collection_walk` in `smelt-mir`).
    pub(in crate::lowering) fn collection_walk(
        &mut self,
        iter: smelt_hir::ExprId,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let fresh = body.expr_at(iter)?;
        if matches!(fresh.kind, ExprKind::CollectionIterator { .. }) {
            return Some(iter);
        }
        let span = fresh.span;
        match self.ctx.krate.types.get(fresh.ty).cloned() {
            Some(Type::Set(_)) => {
                Some(self.collection_iterator(DictProjectionOp::Values, iter, span, body))
            }
            Some(Type::JsMap(..) | Type::Dict(..)) => {
                Some(self.collection_iterator(DictProjectionOp::Entries, iter, span, body))
            }
            _ => None,
        }
    }

    /// `iter`, a fresh iterator over an array (`xs.values()`, `xs.entries()`),
    /// as the projection of the array a loop over it reads item by item, with
    /// no iterator object, the positions being the loop's own count. `None` for
    /// any other iterable.
    pub(in crate::lowering) fn list_walk(
        &mut self,
        iter: smelt_hir::ExprId,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let fresh = body.expr_at(iter)?;
        let ExprKind::ListIterator { op, list } = fresh.kind else {
            return None;
        };
        // A constant holds a snapshot for this one loop
        // ([`Self::collection_iterated_once`]), so nothing else reaches it.
        let made = match body.expr_at(list)?.kind {
            ExprKind::Local(local) => Self::const_initializer(body, local).unwrap_or(list),
            _ => list,
        };
        if op == smelt_hir::ListProjectionOp::Values && Self::is_fresh_snapshot(made, body) {
            return Some(list);
        }
        let span = fresh.span;
        let list_ty = self.sync_generator_list_ty(fresh.ty)?;
        let types = &mut self.ctx.krate.types;
        let Some(&Type::List(item_ty)) = types.get(list_ty) else {
            return None;
        };
        let count_ty = types.intern(Type::Float);
        let item_ty = match (op, types.get(item_ty)) {
            (smelt_hir::ListProjectionOp::Keys, _) => count_ty,
            (smelt_hir::ListProjectionOp::Entries, Some(Type::Tuple(parts))) => {
                let element_ty = *parts.last()?;
                types.intern(Type::Tuple(vec![count_ty, element_ty]))
            }
            _ => item_ty,
        };
        let ty = types.intern(Type::List(item_ty));
        Some(body.push_expr(Expr {
            kind: ExprKind::ListProjection { op, list },
            ty,
            span,
        }))
    }

    /// What a constant declared as `declarator` holds for its lowered
    /// initializer `value`: the collection itself, when `value` makes a built-in
    /// iterator over one (`const it = xs.values()`) and the constant's one use
    /// iterates it. The iterator is then made at that use
    /// ([`Self::iterator_of_constant`]), so a loop walks the collection and a
    /// spread copies it as if the source had made the iterator there.
    ///
    /// Nothing can tell the difference: nothing steps the iterator before its
    /// one use, an iterator not stepped yet sees every change of its collection
    /// whenever it was made, and the collection is evaluated where it was.
    pub(in crate::lowering) fn collection_iterated_once(
        &mut self,
        declarator: &oxc::ast::ast::VariableDeclarator<'_>,
        value: smelt_hir::ExprId,
        body: &Body,
    ) -> smelt_hir::ExprId {
        let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
            return value;
        };
        let Some(place) = self
            .source_facts
            .iterated_once(binding.name.as_str(), binding.span)
        else {
            return value;
        };
        // One declaration can be lowered more than once, not always alike.
        self.iterated_constants.remove(&place);
        let Some(made) = body.expr_at(value) else {
            return value;
        };
        let (ExprKind::ListIterator {
            list: collection, ..
        }
        | ExprKind::CollectionIterator {
            collection,
            checked: false,
            ..
        }) = made.kind
        else {
            return value;
        };
        if declarator.type_annotation.is_some() {
            return value;
        }
        self.iterated_constants.insert(place, made.clone());
        collection
    }

    /// The built-in iterator the constant `name` stands for, made at this its
    /// one use over the collection the constant holds
    /// ([`Self::collection_iterated_once`]). `None` for any other name.
    ///
    /// # Errors
    /// As [`Self::identifier_expression`].
    pub(in crate::lowering) fn iterator_of_constant(
        &mut self,
        name: &oxc::ast::ast::IdentifierReference<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(mut iterator) = self.iterated_constants.get(&name.span.start).cloned() else {
            return Ok(None);
        };
        let held =
            self.identifier_expression(name.name.as_str(), name.span.start, name.span.end, body)?;
        if let ExprKind::ListIterator {
            list: collection, ..
        }
        | ExprKind::CollectionIterator { collection, .. } = &mut iterator.kind
        {
            *collection = held;
        }
        Ok(Some(body.push_expr(iterator)))
    }

    /// The live iterator over the keys, values or entries of the `Map` or `Set`
    /// in `collection`.
    pub(in crate::lowering) fn collection_iterator(
        &mut self,
        op: DictProjectionOp,
        collection: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let types = &mut self.ctx.krate.types;
        let (set, key_ty, value_ty) = match types.get(Self::expr_ty(body, collection)) {
            Some(Type::Set(item)) => (true, *item, *item),
            Some(Type::JsMap(key, value) | Type::Dict(key, value)) => (false, *key, *value),
            _ => (
                false,
                types.intern(Type::UNDEFINED),
                types.intern(Type::UNDEFINED),
            ),
        };
        let yield_ty = match op {
            DictProjectionOp::Entries => types.intern(Type::Tuple(vec![key_ty, value_ty])),
            DictProjectionOp::Values => value_ty,
            _ => key_ty,
        };
        let ty = self.collection_iterator_type(yield_ty);
        body.push_expr(Expr {
            kind: ExprKind::CollectionIterator {
                op,
                set,
                checked: false,
                collection,
            },
            ty,
            span,
        })
    }

    /// Binds `value` to a new local named `name`, at this point of `block`: what
    /// runs later reads the local and does not evaluate `value` again.
    pub(in crate::lowering) fn evaluated_once(
        &mut self,
        name: &'static str,
        value: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> smelt_hir::LocalId {
        let ty = Self::expr_ty(body, value);
        let symbol = self.intern_synthesized_name(name);
        let local = body.push_local(LocalDecl {
            name: Some(symbol),
            ty,
            mutable: false,
            span,
        });
        let pat = body.push_pattern(Pattern::Binding(local));
        body.push_stmt_to_block(
            block,
            Stmt::Let {
                pat,
                ty,
                value: Some(value),
            },
        );
        local
    }

    /// The type of the items a loop over `iter_ty` binds.
    fn loop_item_type(
        &mut self,
        iter_ty: smelt_hir::TypeId,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        match self.ctx.krate.types.get(iter_ty) {
            Some(Type::Generator { yield_ty, .. }) => Ok(*yield_ty),
            _ => self.index_type(iter_ty),
        }
    }

    /// Build a `generator.next()` HIR expression resuming the stored handle.
    ///
    /// Shared by the primed resume before a generator `for…of` loop and the
    /// latch resume that advances it; both read the generator local and emit a
    /// `Next` command carrying no sent value (the loop never passes one).
    fn generator_resume_expr(
        &mut self,
        generator_local: smelt_hir::LocalId,
        generator_ty: smelt_hir::TypeId,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let result_ty = match self.ctx.krate.types.get(generator_ty) {
            Some(Type::Generator {
                yield_ty,
                return_ty,
                ..
            }) => {
                let (yield_ty, return_ty) = (*yield_ty, *return_ty);
                self.ctx.krate.types.intern(Type::GeneratorResult {
                    yield_ty,
                    return_ty,
                })
            }
            _ => self.callback_erase_unless_unknown(
                generator_ty,
                ErasureReason::ByName,
                "generator next",
            ),
        };
        let generator_expr = body.push_expr(Expr {
            kind: ExprKind::Local(generator_local),
            ty: generator_ty,
            span,
        });
        self.awaited_resume(
            generator_expr,
            smelt_hir::GeneratorResumeKind::Next,
            result_ty,
            span,
            body,
        )
    }

    /// Resume `generator`, and await the step when it is an async generator.
    pub(in crate::lowering) fn awaited_resume(
        &mut self,
        generator: smelt_hir::ExprId,
        kind: smelt_hir::GeneratorResumeKind,
        result_ty: smelt_hir::TypeId,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let is_async = matches!(
            self.ctx.krate.types.get(Self::expr_ty(body, generator)),
            Some(Type::Generator { is_async: true, .. })
        );
        let ty = if is_async {
            self.ctx.krate.types.intern(Type::Future(result_ty))
        } else {
            result_ty
        };
        let builtin = matches!(kind, smelt_hir::GeneratorResumeKind::Next)
            && Self::builtin_iterator(generator, body);
        let resumed = body.push_expr(Expr {
            kind: ExprKind::GeneratorNext {
                generator,
                value: None,
                kind,
                builtin,
            },
            ty,
            span,
        });
        if !is_async {
            return resumed;
        }
        body.push_expr(Expr {
            kind: ExprKind::Await(resumed),
            ty: result_ty,
            span,
        })
    }

    /// Whether `iterator` is one of the language's own iterators, an array's, a
    /// `Map`'s or a `Set`'s: one made right here, or held by a constant of this
    /// body made as one.
    ///
    /// Such an iterator runs no program code, so stepping it cannot throw, and
    /// it has no `return()`, so there is nothing to close. Any other iterator,
    /// one reached through a parameter or a field for instance, answers `false`
    /// and keeps the full protocol, which is right for a built-in one too.
    pub(in crate::lowering) fn builtin_iterator(iterator: smelt_hir::ExprId, body: &Body) -> bool {
        match body.expr_at(iterator).map(|expr| &expr.kind) {
            // A `checked` one is Python's, which raises when resized.
            Some(
                ExprKind::ListIterator { .. } | ExprKind::CollectionIterator { checked: false, .. },
            ) => true,
            Some(ExprKind::Local(local)) => Self::const_initializer(body, *local)
                .is_some_and(|made| Self::builtin_iterator(made, body)),
            _ => false,
        }
    }

    /// Adapt TypeScript for-of iterables whose Rust representation is not indexable.
    pub(in crate::lowering) fn for_of_iterable(
        &mut self,
        iter: smelt_hir::ExprId,
        source: &Expression<'_>,
        awaited: bool,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let iter_ty = Self::expr_ty(body, iter);
        // A typed-array view iterates its ELEMENTS at its own width and
        // signedness. Asked before the `Type::Class` arm below, which would
        // otherwise assert the view into an erased list and lose both the
        // element type and the decode.
        if self.is_modeled_class(iter_ty, smelt_stdlib::StdlibClass::TypedArray) {
            let span = self.expression_span(source);
            return self.typed_array_elements_expression(iter, span, body);
        }
        // A regex match iterates its numbered groups, `undefined` for one that
        // did not participate. Asked before the `Type::Class` arm below, which
        // would erase the match into an `unknown` list.
        let span = self.expression_span(source);
        if let Some(view) = self.match_array_view(iter, span, body) {
            return view;
        }
        // A `Headers` iterates its `[name, value]` entries (its default
        // iterator IS `entries()`), typed as the method is. Asked before the
        // `Type::Class` arm below, which asserted the modeled value into an
        // erased list: Hono's `for (const [k, v] of new Headers(init))` in
        // `Context#newResponse` then panicked "unknown is not iterable" on the
        // erased record.
        if self.is_modeled_class(iter_ty, smelt_stdlib::StdlibClass::Headers) {
            let ty = self.headers_op_result_type(smelt_hir::HeadersOp::Entries);
            return body.push_expr(Expr {
                kind: ExprKind::HeadersOp {
                    op: smelt_hir::HeadersOp::Entries,
                    headers: iter,
                    args: Vec::new(),
                },
                ty,
                span,
            });
        }
        match self.ctx.krate.types.get(iter_ty).cloned() {
            Some(Type::Set(item_ty)) => {
                let ty = self.ctx.krate.types.intern(Type::List(item_ty));
                body.push_expr(Expr {
                    kind: ExprKind::SetProjection {
                        op: SetProjectionOp::Values,
                        set: iter,
                    },
                    ty,
                    span: self.expression_span(source),
                })
            }
            Some(Type::Dict(key_ty, value_ty) | Type::JsMap(key_ty, value_ty)) => {
                let entry_ty = self
                    .ctx
                    .krate
                    .types
                    .intern(Type::Tuple(vec![key_ty, value_ty]));
                let ty = self.ctx.krate.types.intern(Type::List(entry_ty));
                body.push_expr(Expr {
                    kind: ExprKind::DictProjection {
                        op: DictProjectionOp::Entries,
                        dict: iter,
                    },
                    ty,
                    span: self.expression_span(source),
                })
            }
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Mapped(_) | Type::Class { .. }) => {
                let item_ty = self.callback_erase_unless_unknown(
                    iter_ty,
                    ErasureReason::ByName,
                    "for-of iterable",
                );
                self.untyped_items(iter, (item_ty, awaited), span, body)
            }
            // A union with an arm no typed iterator steps
            // (`ModuleBuilder::union_iterator`) and one that has no index is
            // read as an erased iterable, never position by position.
            Some(Type::Union(arms))
                if arms.iter().any(|arm| {
                    !matches!(
                        self.ctx.krate.types.get(*arm),
                        Some(Type::List(_) | Type::Tuple(_) | Type::String)
                    )
                }) =>
            {
                let item_ty = self.erase_with(ErasureReason::ByName, "for-of iterable");
                self.untyped_items(iter, (item_ty, awaited), span, body)
            }
            _ => iter,
        }
    }

    /// What a `for...of` over the untyped `value` walks: the list of its items,
    /// or, in a program that makes iterators of its own, the iterator it gives.
    ///
    /// Such an iterator is stepped once per pass and closed when the loop is
    /// left early, so an endless one ends with its `break`. With `awaited`, a `for
    /// await`, it is the asynchronous iterator the value gives, if it gives one.
    fn untyped_items(
        &mut self,
        value: smelt_hir::ExprId,
        (item_ty, awaited): (smelt_hir::TypeId, bool),
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let assert = |asserted, ty, into: &mut Body| {
            into.push_expr(Expr {
                kind: ExprKind::TypeAssert { value: asserted },
                ty,
                span,
            })
        };
        if !self.ctx.makes_iterators {
            let items_ty = self.ctx.krate.types.intern(Type::List(item_ty));
            return assert(value, items_ty, body);
        }
        let unknown = self.unknown_type(NotNewErasure::ErasedUpstream);
        let untyped = if Self::expr_ty(body, value) == unknown {
            value
        } else {
            assert(value, unknown, body)
        };
        let none = self.ctx.krate.types.intern(Type::UNDEFINED);
        self.untyped_iterator(untyped, (item_ty, none), awaited, span, body)
    }

    /// The iterator the untyped `value` gives, stepped as a generator: its items
    /// of type `item_ty`, what it is sent and what it completes with of type
    /// `other_ty`.
    pub(in crate::lowering) fn untyped_iterator(
        &mut self,
        value: smelt_hir::ExprId,
        (item_ty, other_ty): (smelt_hir::TypeId, smelt_hir::TypeId),
        is_async: bool,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let ty = self.ctx.krate.types.intern(Type::Generator {
            is_async,
            yield_ty: item_ty,
            return_ty: other_ty,
            next_ty: other_ty,
        });
        body.push_expr(Expr {
            kind: ExprKind::ErasedIterate { value },
            ty,
            span,
        })
    }

    /// Lower a TypeScript `for...in` object into an iterable list of keys.
    ///
    /// JavaScript iterates enumerable property names. Smelt models record-like
    /// objects with dictionaries, so `for (const key in object)` becomes a
    /// dictionary key projection and then reuses the ordinary HIR `For` loop.
    pub(in crate::lowering) fn for_in_iterable(
        &mut self,
        source: &Expression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let object = self.expression(source, body)?;
        if !self.ctx.prototype_members.listed {
            return self.enumerated_keys(source, object, body);
        }
        // The members its prototypes list follow, so the object is read twice.
        let ty = Self::expr_ty(body, object);
        let span = self.expression_span(source);
        let name = self.intern_synthesized_name("__smelt_enumerated");
        let local = self.capture_bind_value(object, ty, name, span, body);
        let [visited, read] = [(), ()].map(|()| {
            body.push_expr(Expr {
                kind: ExprKind::Local(local),
                ty,
                span,
            })
        });
        let keys = self.enumerated_keys(source, visited, body)?;
        Ok(self.with_listed_members(keys, read, body))
    }

    /// The names a `for...in` over `object`, the value of `source`, visits that
    /// are not of a built-in's prototype.
    fn enumerated_keys(
        &mut self,
        source: &Expression<'_>,
        mut object: smelt_hir::ExprId,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        // JavaScript iterates nothing over `undefined` or `null`, which is what
        // an empty record gives: the present record keeps its type.
        if let Some(&Type::Optional(present, _)) =
            self.ctx.krate.types.get(Self::expr_ty(body, object))
            && matches!(self.ctx.krate.types.get(present), Some(Type::Dict(..)))
        {
            let span = self.expression_span(source);
            let fallback = body.push_expr(Expr {
                kind: ExprKind::DictLit(Vec::new()),
                ty: present,
                span,
            });
            object = body.push_expr(Expr {
                kind: ExprKind::OptionalCoalesce {
                    optional: object,
                    fallback,
                },
                ty: present,
                span,
            });
        }
        let object_ty = self.type_param_constraint_or_self(Self::expr_ty(body, object));
        match self.ctx.krate.types.get(object_ty).cloned() {
            Some(Type::Dict(key_ty, _)) => {
                let key_ty = self.enumerated_key_type(key_ty);
                let list_ty = self.ctx.krate.types.intern(Type::List(key_ty));
                Ok(body.push_expr(Expr {
                    kind: ExprKind::DictProjection {
                        op: DictProjectionOp::ForInKeys,
                        dict: object,
                    },
                    ty: list_ty,
                    span: self.expression_span(source),
                }))
            }
            Some(Type::Function(_)) => {
                // A `for...in` over a function value (`function fn() {}; fn.a = 1;
                // for (const key in fn)`, the lodash-compat idiom es-toolkit's
                // `defaultsDeep` spec iterates). Smelt models a function as a
                // property-less closure, so it exposes no enumerable own string
                // keys: the loop iterates the empty list. This is the sound
                // projection for Smelt's function representation and compiles
                // cleanly (a closure has no `SmeltUnknown`/record view to cast
                // into); attaching enumerable properties to a function is a
                // dynamic-JS shape Smelt does not yet model.
                let key_ty = self.ctx.krate.types.intern(Type::String);
                let list_ty = self.ctx.krate.types.intern(Type::List(key_ty));
                Ok(body.push_expr(Expr {
                    kind: ExprKind::ListLit(Vec::new()),
                    ty: list_ty,
                    span: self.expression_span(source),
                }))
            }
            Some(
                Type::Unknown
                | Type::Class { .. }
                | Type::TypeParam { .. }
                | Type::Mapped(_)
                | Type::Optional(..)
                | Type::List(_)
                | Type::Tuple(_),
            ) => {
                // A `for...in` over an erased object surface — an unconstrained
                // generic `T`, an erased object, or an optional object —
                // iterates string-keyed properties, so it is cast to
                // `Record<string, unknown>`. An array's property names are its
                // indices, which the erased array answers.
                if matches!(
                    self.ctx.krate.types.get(object_ty),
                    Some(Type::List(_) | Type::Tuple(_))
                ) {
                    let ty = self.erase_with(ErasureReason::DynamicOperator, "for-in");
                    object = body.push_expr(Expr {
                        kind: ExprKind::TypeAssert { value: object },
                        ty,
                        span: self.expression_span(source),
                    });
                }
                let key_ty = self.ctx.krate.types.intern(Type::String);
                let value_ty = self.callback_erase_unless_unknown(
                    object_ty,
                    ErasureReason::DynamicOperator,
                    "for-in",
                );
                let dict_ty = self.ctx.krate.types.intern(Type::Dict(key_ty, value_ty));
                object = body.push_expr(Expr {
                    kind: ExprKind::UnknownCast {
                        value: object,
                        target: dict_ty,
                    },
                    ty: dict_ty,
                    span: self.expression_span(source),
                });
                let list_ty = self.ctx.krate.types.intern(Type::List(key_ty));
                Ok(body.push_expr(Expr {
                    kind: ExprKind::DictProjection {
                        op: DictProjectionOp::ForInKeys,
                        dict: object,
                    },
                    ty: list_ty,
                    span: self.expression_span(source),
                }))
            }
            // A UNION of record-like arms. `for...in` yields property NAMES, and
            // every arm here spells its own names with the same key type, so the
            // projection is the same operation whichever arm the value holds at
            // run time — there is nothing to narrow. Hono's `HeaderRecord` is
            // three `Record<..., ...>` arms and `for (const k in headers)` was
            // rejected outright; the arms differ only in their VALUE types,
            // which this loop never reads (`headers[k]` is a separate,
            // union-typed expression).
            Some(Type::Union(arms))
                if !arms.is_empty()
                    && arms.iter().all(|arm| {
                        matches!(
                            self.ctx.krate.types.get(*arm),
                            Some(Type::Dict(key, _))
                                if self.ctx.krate.types.get(*key) == Some(&Type::String)
                        )
                    }) =>
            {
                let key_ty = self.ctx.krate.types.intern(Type::String);
                let value_ty = self.erase_with(ErasureReason::DynamicOperator, "for-in");
                let dict_ty = self.ctx.krate.types.intern(Type::Dict(key_ty, value_ty));
                object = body.push_expr(Expr {
                    kind: ExprKind::UnknownCast {
                        value: object,
                        target: dict_ty,
                    },
                    ty: dict_ty,
                    span: self.expression_span(source),
                });
                let list_ty = self.ctx.krate.types.intern(Type::List(key_ty));
                Ok(body.push_expr(Expr {
                    kind: ExprKind::DictProjection {
                        op: DictProjectionOp::ForInKeys,
                        dict: object,
                    },
                    ty: list_ty,
                    span: self.expression_span(source),
                }))
            }
            _ => Err(SmeltError::unsupported(
                self.expression_span(source),
                "for...in is only lowered for record-like objects",
            )),
        }
    }

    /// Convert a switch case label expression to a literal.
    ///
    /// Beyond direct literals, lodash/es-toolkit compat code labels cases with
    /// references to module string constants such as `case stringTag:` where
    /// `export const stringTag = '[object String]'`. These fold to the same
    /// literal at compile time, so resolve any constant-foldable label through
    /// the shared exported-const folder before failing.
    pub(in crate::lowering) fn literal_case_label(
        &mut self,
        expression: &Expression<'_>,
    ) -> Result<Literal, SmeltError> {
        match expression {
            Expression::StringLiteral(lit) => Ok(js_str_literal(lit.value)),
            Expression::NumericLiteral(lit) => Ok(Literal::Float(lit.value)),
            Expression::BooleanLiteral(lit) => Ok(Literal::Bool(lit.value)),
            Expression::NullLiteral(_) => Ok(Literal::None),
            _ => match self.literal_const_expression(expression) {
                Ok(value) => Ok(value.literal),
                Err(_) => Err(SmeltError::unsupported(
                    self.expression_span(expression),
                    "switch case labels must be string, number, boolean, or null literals",
                )),
            },
        }
    }

    /// Lower an expression without type hint.
    ///
    /// When the node is the receiver of an array-method call being lowered
    /// (listed in `array_view_receivers`, see
    /// [`Self::call_expression`]) and it lowers to a regex match
    /// value, the result is the match's array view rather than the match itself.
    pub(in crate::lowering) fn expression(
        &mut self,
        expression: &Expression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if let Some(kept) = self.kept_receiver(expression, body) {
            return Ok(kept);
        }
        let lowered = self.expression_with_hint(expression, body, None)?;
        if !self.array_view_receivers.is_empty()
            && self
                .array_view_receivers
                .contains(&std::ptr::from_ref(expression).addr())
        {
            let span = self.expression_span(expression);
            return Ok(self
                .match_array_view(lowered, span, body)
                .unwrap_or(lowered));
        }
        Ok(lowered)
    }
}

/// One head `let` binding given a per-iteration copy by
/// [`ModuleBuilder::open_per_iteration_bindings`].
struct PerIterationCopy {
    /// The source name, rebound to `fresh` while the body is lowered.
    name: String,
    /// The head binding, which carries the value from one iteration to the next.
    carrier: smelt_hir::LocalId,
    /// This iteration's own binding, which the body's closures capture.
    fresh: smelt_hir::LocalId,
    /// The cell holding this iteration's binding instead, when a class in
    /// the body shares it ([`ModuleBuilder::move_binding_into_cell`]).
    cell: Option<crate::lowering::state::local_scope::FrameAlias>,
    /// The binding's type, shared by both locals.
    ty: smelt_hir::TypeId,
    /// The head declarator's span.
    span: Span,
}
