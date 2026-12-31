//! The statement dispatcher: one source statement into the current block, and the
//! statement forms too small for a module of their own.

use super::destructured_pattern::DestructuringPattern;
use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::peel::{Wrappers, peel};
use oxc::ast::ast::{AssignmentTarget, Expression, Statement};
use oxc::span::GetSpan;
use oxc::syntax::operator::{AssignmentOperator, BinaryOperator, UnaryOperator};
use smelt_hir::{AsyncOp, BinOp, Body, Expr, ExprKind, Literal, Stmt, Type, UnaryOp};

impl ModuleBuilder<'_> {
    /// What a constructor whose instance is `this_local` answers with `return given`: the
    /// instance where that is nothing.
    fn constructor_answer(
        &self,
        given: Option<smelt_hir::ExprId>,
        this_local: smelt_hir::LocalId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let own_ty = Self::local_ty(body, this_local);
        let own = body.push_expr(Expr {
            kind: ExprKind::Local(this_local),
            ty: own_ty,
            span,
        });
        let Some(optional) = given else {
            return own;
        };
        let ty = match self.ctx.krate.types.get(Self::expr_ty(body, optional)) {
            Some(Type::Optional(inner, _)) => *inner,
            Some(Type::Unknown) => Self::expr_ty(body, optional),
            _ => return optional,
        };
        let answer = body.push_expr(Expr {
            kind: ExprKind::OptionalCoalesce {
                optional,
                fallback: own,
            },
            ty,
            span,
        });
        if self.ctx.krate.types.get(ty) != Some(&Type::Unknown) {
            return answer;
        }
        body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value: answer },
            ty: own_ty,
            span,
        })
    }

    /// Type hint for the value of a `return` statement in the current function.
    ///
    /// For a synchronous function this is simply the declared return type. For
    /// an `async` function the declared return type is `Promise<Inner>`
    /// (`Type::Future`), yet the value produced by a `return X` statement is the
    /// resolved `Inner`, because the async lowering itself is responsible for
    /// wrapping the body into the promise. Hinting the raw `Future` type here
    /// makes literal returns (tuples, arrays, objects) get coerced into a
    /// promise around a non-future value; unwrapping one `Future` layer keeps
    /// the returned expression at the value type it actually has.
    pub(in crate::lowering) fn return_statement_value_hint(&self) -> Option<smelt_hir::TypeId> {
        let return_ty = self.fn_ctx.return_ty?;
        if self.fn_ctx.is_async
            && let Some(inner) = self.future_inner_type(return_ty)
        {
            return Some(inner);
        }
        // A generator's `return x` completes it with `x`; any other function
        // declaring an iterator (`Iterator<T>`, a generator type) returns
        // the iterator itself.
        if self.fn_ctx.generator.is_some()
            && let Some(Type::Generator { return_ty, .. }) = self.ctx.krate.types.get(return_ty)
        {
            return Some(*return_ty);
        }
        Some(return_ty)
    }

    /// `base` when no class, interface or type alias item of the crate carries
    /// it yet, else a compiler-minted `{base_text}R{n}` for the first free `n`.
    ///
    /// MIR resolves a class by its name symbol and refuses two classes (or two
    /// interfaces) of one name, so a declaration whose
    /// name is already held by a DIFFERENT declaration (a constructor function
    /// declared in two `it` callbacks of one file) takes its symbol from here.
    /// The caller interns `base` with the origin it has (a source spelling or
    /// a name the lowering minted); a rename is always a
    /// [`smelt_hir::SynthesizedName`], and the caller records the source
    /// spelling reflection should answer.
    pub(in crate::lowering) fn unclaimed_type_symbol(
        &mut self,
        base: smelt_hir::Symbol,
        base_text: &str,
    ) -> smelt_hir::Symbol {
        if !self.ctx.declares_type_named(base) {
            return base;
        }
        let mut round: u32 = 1;
        loop {
            let candidate = self.intern_synthesized_type_name(&smelt_hir::SynthesizedName::new(
                format!("{base_text}R{round}"),
            ));
            if !self.ctx.declares_type_named(candidate) {
                return candidate;
            }
            round = round.saturating_add(1);
        }
    }

    /// The class item already lowered from the declaration at `span`, if any.
    ///
    /// Test setup is lowered once per test it runs before, so one source
    /// declaration can reach class lowering several times. A declaration's
    /// span is unique to it, so an existing class item with the same span IS
    /// this declaration, and lowering it again would only mint a copy (es-toolkit's
    /// `isFile.spec.ts` minted six `File` classes from one `beforeAll`).
    pub(in crate::lowering) fn class_item_lowered_at(
        &self,
        span: smelt_hir::Span,
    ) -> Option<(smelt_hir::ItemId, smelt_hir::Symbol)> {
        self.ctx
            .krate
            .items
            .iter()
            .enumerate()
            .find_map(|(index, item)| match item {
                smelt_hir::Item::Class(class) if class.span == span => {
                    Some((smelt_hir::ItemId(u32::try_from(index).ok()?), class.name))
                }
                _ => None,
            })
    }

    /// Give a block-local class its own identity when its name is already taken.
    ///
    /// Two functions may each declare `class Data`: they are different classes,
    /// and the name means this one until the enclosing lexical scope ends.
    pub(in crate::lowering) fn shadow_outer_class(&mut self, class: &oxc::ast::ast::Class<'_>) {
        if let Some(id) = &class.id {
            self.shadow_outer_class_named(class, id.name.as_str());
        }
    }

    /// [`Self::shadow_outer_class`] for a class that declares `name`, which a
    /// `const` holding a class expression does as well.
    pub(in crate::lowering) fn shadow_outer_class_named(
        &mut self,
        class: &oxc::ast::ast::Class<'_>,
        name: &str,
    ) {
        let plain = self.intern_type_name(name);
        let taken = self.classes.item(name).is_some()
            || (self.classes.in_body()
                && (self.classes.declared_in_module(name)
                    || self.ctx.top_level_type_names.contains(name)))
            // An earlier type or interface of the name renders as the same
            // Rust struct name, so it takes the name as a class does.
            || self.ctx.declares_type_named(plain);
        if !taken {
            return;
        }
        let internal_name = format!("{}SmeltSuiteF{}S{}", name, self.file_id.0, class.span.start);
        let symbol = self.intern_type_name(&internal_name);
        if self.classes.scoped_type_name(name) == Some(symbol) {
            return;
        }
        self.classes.open_shadow(name);
        self.classes.bind_scoped_type_name(name.to_owned(), symbol);
    }

    /// Give a block-local `type` or `interface` named like a type the crate
    /// already declares its own scoped symbol, as [`Self::shadow_outer_class`]
    /// does for a class: successive tests declaring `type Input` each mean their
    /// own type, and one crate-level item per spelling made every later `Input`
    /// the first one's struct.
    pub(in crate::lowering) fn shadow_outer_type(&mut self, name: &str, start: u32) {
        let plain = self.intern_type_name(name);
        let taken = self.classes.scoped_type_name(name).is_some()
            || (self.classes.in_body() && self.ctx.top_level_type_names.contains(name))
            || self.ctx.declares_type_named(plain);
        if !taken {
            return;
        }
        let internal_name = format!("{}SmeltSuiteF{}S{}", name, self.file_id.0, start);
        let symbol = self.intern_type_name(&internal_name);
        if self.classes.scoped_type_name(name) == Some(symbol) {
            return;
        }
        self.classes.open_shadow(name);
        self.classes.bind_scoped_type_name(name.to_owned(), symbol);
    }

    /// Lower a statement within a specific block.
    pub(in crate::lowering) fn statement_in_block(
        &mut self,
        statement: &Statement<'_>,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let anchor = self.statement_span(statement);
        // An unlabelled `break` inside a loop is that loop's, whatever
        // `switch` encloses the loop.
        let loops = matches!(
            statement,
            Statement::WhileStatement(_)
                | Statement::DoWhileStatement(_)
                | Statement::ForStatement(_)
                | Statement::ForInStatement(_)
                | Statement::ForOfStatement(_)
        );
        let enclosing_switch = if loops {
            self.switch_break_label.take()
        } else {
            None
        };
        // The other loops run their head once, before any of these.
        if matches!(
            statement,
            Statement::WhileStatement(_) | Statement::DoWhileStatement(_)
        ) {
            self.admit_reassigned(statement, body);
        }
        let lowered = self.with_erasure_anchor(anchor, |this| {
            this.with_stmt_block(block, |this| {
                this.with_statement_reads_checked(statement, body, block, |this, body| {
                    this.statement_in_sink(statement, body, block)
                })
            })
        });
        if loops {
            self.switch_break_label = enclosing_switch;
        }
        if matches!(statement, Statement::SwitchStatement(_)) {
            self.admit_reassigned(statement, body);
        }
        lowered
    }

    /// [`Self::statement_in_block`] with the statement sink already pointing at
    /// `block` and the erasure anchor at the statement. Every `?` below may
    /// return early: the caller restores both on every exit path.
    fn statement_in_sink(
        &mut self,
        statement: &Statement<'_>,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        match statement {
            Statement::EmptyStatement(_) => Ok(()),
            Statement::VariableDeclaration(decl) => self.variable_declaration(decl, body, block),
            Statement::FunctionDeclaration(function) => {
                self.local_function_declaration(function, body, block)
            }
            Statement::ClassDeclaration(class) => {
                self.shadow_outer_class(class);
                if !self.conditional_class_declaration(class, body)? {
                    let item = self.class_declaration_in(class, body)?;
                    self.touch_class_static_initializers(item, body, block);
                    self.evaluate_class_statics(item, class, body)?;
                }
                Ok(())
            }
            Statement::TSTypeAliasDeclaration(alias) => {
                self.shadow_outer_type(alias.id.name.as_str(), alias.span.start);
                self.type_alias_declaration(alias)?;
                Ok(())
            }
            Statement::TSInterfaceDeclaration(interface) => {
                self.shadow_outer_type(interface.id.name.as_str(), interface.span.start);
                self.interface_declaration(interface)?;
                Ok(())
            }
            Statement::TSNamespaceDeclaration(_) => Ok(()),
            // A block-local enum folds like a module-level one, and like a
            // block-local class or type alias it is registered under its name
            // for the rest of the module; it is not published to importers.
            Statement::TSEnumDeclaration(decl) => {
                self.collect_enum_members(decl, false);
                Ok(())
            }
            Statement::ExpressionStatement(expr_stmt) => {
                self.expression_statement(&expr_stmt.expression, expr_stmt.span, body, block)
            }
            Statement::ReturnStatement(return_stmt) => {
                // Inside an `async` function the declared return type is
                // `Promise<Inner>` (a `Type::Future`), but a `return X` statement
                // yields the *resolved* value `Inner`, not the promise itself:
                // the async lowering wraps the whole body into the future. Hint
                // the returned expression with the unwrapped inner type so a
                // tuple/array/object literal lowers to `Inner` directly instead
                // of being coerced into a `SmeltPromise::from_future(..)` around
                // a non-future value.
                let return_hint = self.return_statement_value_hint();
                let value = return_stmt
                    .argument
                    .as_ref()
                    .map(|argument| self.expression_at_slot(argument, body, return_hint))
                    .transpose()?
                    .map(|value| self.absent_static_at_slot(value, return_hint, body))
                    .transpose()?;
                let is_async_generator = self
                    .fn_ctx
                    .generator
                    .is_some_and(|generator| generator.is_async);
                let returned = match value {
                    Some(given) if is_async_generator => {
                        let span = self.span(return_stmt.span.start, return_stmt.span.end);
                        Some(self.awaited_value(given, return_hint, span, body)?)
                    }
                    given => given,
                };
                let answer = match self.fn_ctx.constructor_this {
                    Some(this_local) => {
                        let span = self.span(return_stmt.span.start, return_stmt.span.end);
                        Some(self.constructor_answer(returned, this_local, span, body))
                    }
                    None => returned,
                };
                if self.fn_ctx.verifies_assertion_plan {
                    self.verify_planned_assertions(return_stmt.span, body);
                }
                body.push_stmt_to_block(block, Stmt::Return(answer));
                Ok(())
            }
            Statement::IfStatement(if_stmt) => {
                let cond = self.condition_expression(&if_stmt.test, body)?;
                let then_narrowing = self.guard_narrowing(&if_stmt.test, body);
                let mut branches = vec![&if_stmt.consequent];
                branches.extend(&if_stmt.alternate);
                let mut join = self.open_join(&branches);
                // Assignments performed only within this branch are flow facts
                // for the branch, not for statements reached from either path.
                let then_block =
                    self.with_narrowing(Some(then_narrowing.unwrap_or_default()), |this| {
                        let then_block = this.block_from_statement(&if_stmt.consequent, body)?;
                        this.end_branch(&mut join, Some(&if_stmt.consequent), body);
                        Ok::<_, SmeltError>(then_block)
                    })?;
                let else_narrowing = self.inverse_guard_narrowing(&if_stmt.test, body);
                let else_block =
                    self.with_narrowing(Some(else_narrowing.unwrap_or_default()), |this| {
                        let alternate = if_stmt.alternate.as_ref();
                        let else_block = alternate
                            .map(|branch| this.block_from_statement(branch, body))
                            .transpose()?;
                        this.end_branch(&mut join, alternate, body);
                        Ok::<_, SmeltError>(else_block)
                    })?;
                self.close_join(join, body);
                body.push_stmt_to_block(
                    block,
                    Stmt::If {
                        cond,
                        then_block,
                        else_block,
                    },
                );
                if if_stmt.alternate.is_none()
                    && Self::statement_must_exit(&if_stmt.consequent)
                    && let Some(narrowing) = self.inverse_guard_narrowing(&if_stmt.test, body)
                {
                    #[expect(
                        clippy::iter_over_hash_type,
                        reason = "keyed inserts into the narrowing scope"
                    )]
                    for (name, target) in narrowing {
                        self.apply_narrowing(name, target);
                    }
                }
                // Default-initialization idiom `if (x == null) { x = <value>; }`:
                // both paths leave `x` non-null (the not-taken path by the nullish
                // guard's inverse, the taken path by the reassignment), so narrow
                // `x` to its non-null type after the `if`. This runs alongside the
                // must-exit case above (a reassigning branch does not exit) and lets
                // later reads/writes such as `x[i] = ...` see the concrete list.
                if if_stmt.alternate.is_none()
                    && let Some((name, non_null_ty)) =
                        self.optional_none_inverse_guard(&if_stmt.test, body)
                    && Self::branch_reassigns_to_nonnull(&if_stmt.consequent, &name)
                {
                    self.apply_narrowing(name, non_null_ty);
                }
                // Branch-join narrowing for the two-armed form
                // `if (cond) { x = <nonnull>; } else { x = <nonnull>; }`: both
                // arms leave `x` non-null on their respective paths, so `x` is
                // non-null after the join regardless of which arm ran. Narrow
                // every optional local that is reassigned to a non-null value at
                // the top level of *both* arms to its non-null type; this lets
                // later reads/writes see the concrete type instead of the
                // declared `Optional<T>` (e.g. `fromIndex?: number` reassigned in
                // both arms then indexed as `f64`).
                if let Some(alternate) = &if_stmt.alternate {
                    for name in Self::branch_top_level_assigned_names(&if_stmt.consequent) {
                        if Self::branch_reassigns_to_nonnull(&if_stmt.consequent, &name)
                            && Self::branch_reassigns_to_nonnull(alternate, &name)
                            && let Some(non_null_ty) = self.optional_local_nonnull_type(&name, body)
                        {
                            self.apply_narrowing(name, non_null_ty);
                        }
                    }
                }
                Ok(())
            }
            Statement::WhileStatement(while_stmt) => {
                if let Some((cond, loop_body, update_target, update_value)) =
                    self.while_assignment_condition_body(while_stmt, body, block)?
                {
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
                let cond = self.condition_expression(&while_stmt.test, body)?;
                let loop_narrowing = self.guard_narrowing(&while_stmt.test, body);
                let loop_body = self
                    .with_narrowing(Some(loop_narrowing.unwrap_or_default()), |this| {
                        this.block_from_statement(&while_stmt.body, body)
                    })?;
                body.push_stmt_to_block(
                    block,
                    Stmt::While {
                        cond,
                        body: loop_body,
                    },
                );
                Ok(())
            }
            Statement::DoWhileStatement(do_while) => {
                // The test runs after the body and after each `continue`: it is
                // the loop's update block, which leaves the loop when it fails.
                let loop_body = self.block_from_statement(&do_while.body, body)?;
                let test_span = self.expression_span(&do_while.test);
                let test_block = body.push_block(test_span);
                let cond = self.with_stmt_block(test_block, |this| {
                    this.condition_expression(&do_while.test, body)
                })?;
                let bool_ty = self.ctx.krate.types.intern(Type::Bool);
                let negated = body.push_expr(Expr {
                    kind: ExprKind::UnaryOp {
                        op: UnaryOp::Not,
                        operand: cond,
                    },
                    ty: bool_ty,
                    span: test_span,
                });
                let span = self.span(do_while.span.start, do_while.span.end);
                let break_block = body.push_block(span);
                body.push_stmt_to_block(break_block, Stmt::Break);
                body.push_stmt_to_block(
                    test_block,
                    Stmt::If {
                        cond: negated,
                        then_block: break_block,
                        else_block: None,
                    },
                );
                let true_expr = body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::Bool(true)),
                    ty: bool_ty,
                    span,
                });
                body.push_stmt_to_block(
                    block,
                    Stmt::WhileUpdateBlock {
                        cond: true_expr,
                        body: loop_body,
                        update: test_block,
                    },
                );
                Ok(())
            }
            Statement::ForOfStatement(for_stmt) => {
                let lowered = self.with_lexical_scope(|this| {
                    let iterated = this.expression(&for_stmt.right, body)?;
                    // A narrowed local is walked as the arm it holds, not
                    // through the optional union it is declared as.
                    let mut iter = this.narrowed_receiver(iterated, body);
                    this.admit_reassigned(statement, body);
                    if for_stmt.r#await
                        && let Some(Type::Future(inner)) =
                            this.ctx.krate.types.get(Self::expr_ty(body, iter)).cloned()
                    {
                        iter = body.push_expr(Expr {
                            kind: ExprKind::Await(iter),
                            ty: inner,
                            span: this.span(for_stmt.right.span().start, for_stmt.right.span().end),
                        });
                    }
                    // A Map or Set, or a fresh iterator over one
                    // (`map.entries()`), is walked live by position: no
                    // iterator object, and entries added meanwhile are seen.
                    if let Some(walk) = this.collection_walk(iter, body) {
                        let (pat, loop_body) = this.for_binding_and_body(
                            &for_stmt.left,
                            for_stmt.r#await,
                            &for_stmt.body,
                            walk,
                            body,
                        )?;
                        return Ok(Some((pat, walk, loop_body)));
                    }
                    // A fresh iterator over an array (`xs.entries()`) is
                    // walked by position too, with nothing copied first.
                    iter = this.list_walk(iter, body).unwrap_or(iter);
                    // An object iterates through its `[Symbol.iterator]()`:
                    // a generator, or a hand-written iterator driven as one
                    // (`iteration_generator`).
                    let right_span =
                        this.span(for_stmt.right.span().start, for_stmt.right.span().end);
                    let async_iterator = if for_stmt.r#await {
                        this.async_iterator_call(iter, right_span, body)
                    } else {
                        None
                    };
                    iter = match async_iterator {
                        Some(iterator) => iterator,
                        None => this.iterated_value(iter, right_span, body)?,
                    };
                    let iter = this.for_of_iterable(iter, &for_stmt.right, for_stmt.r#await, body);
                    // A generator receiver has no indexable Rust
                    // representation, so it cannot flow through the index-based
                    // `Stmt::For` lowering. Drain it through the resume protocol
                    // instead. An async one is iterated by `for await` alone.
                    if let Some(Type::Generator {
                        is_async,
                        yield_ty,
                        return_ty,
                        ..
                    }) = this.ctx.krate.types.get(Self::expr_ty(body, iter)).cloned()
                        && (!is_async || for_stmt.r#await)
                    {
                        this.lower_generator_for_of(
                            for_stmt, iter, yield_ty, return_ty, body, block,
                        )?;
                        return Ok(None);
                    }
                    let (pat, loop_body) = this.for_binding_and_body(
                        &for_stmt.left,
                        for_stmt.r#await,
                        &for_stmt.body,
                        iter,
                        body,
                    )?;
                    Ok::<_, SmeltError>(Some((pat, iter, loop_body)))
                })?;
                let Some((pat, iter, loop_body)) = lowered else {
                    return Ok(());
                };
                body.push_stmt_to_block(
                    block,
                    Stmt::For {
                        pat,
                        iter,
                        body: loop_body,
                        walk: smelt_hir::ListWalk::Iterator,
                    },
                );
                Ok(())
            }
            Statement::ForInStatement(for_stmt) => {
                let (pat, iter, loop_body) = self.with_lexical_scope(|this| {
                    let iter = this.for_in_iterable(&for_stmt.right, body)?;
                    this.admit_reassigned(statement, body);
                    let (pat, loop_body) = this.for_binding_and_body(
                        &for_stmt.left,
                        false,
                        &for_stmt.body,
                        iter,
                        body,
                    )?;
                    Ok::<_, SmeltError>((pat, iter, loop_body))
                })?;
                body.push_stmt_to_block(
                    block,
                    Stmt::For {
                        pat,
                        iter,
                        body: loop_body,
                        walk: smelt_hir::ListWalk::Iterator,
                    },
                );
                Ok(())
            }
            Statement::ForStatement(for_stmt) => {
                self.c_for_statement((statement, for_stmt), body, block)
            }
            Statement::SwitchStatement(switch_stmt) => {
                // A switch with real fallthrough (a case body that can reach
                // the next case) cannot lower to a HIR `Match`; route it
                // through the general `===` chain, in a labelled region its
                // `break` leaves.
                let scrutinee = self.expression(&switch_stmt.discriminant, body)?;
                // A label is compared with the value the place holds now.
                let scrutinee = body.unnarrowed(scrutinee);
                let scrutinee = self.asserted_read_or_absent(scrutinee, body);
                // The cases share one scope, which ends with the switch.
                let saved = self.scope.snapshot_bindings();
                let statements = switch_stmt.cases.iter().flat_map(|case| &case.consequent);
                self.predeclare_block_forward_reads(statements.clone(), body, block)?;
                // The `Match` arms compare by literal label against a text,
                // number or boolean scrutinee. A switch the labels cannot
                // express that way (an erased or union discriminant, a label
                // that is no literal: `case undefined`, `case Kind.A`) is a
                // chain of `===` tests, exactly JavaScript's definition of
                // `switch`, through the same chain lowering.
                if Self::switch_has_fallthrough(switch_stmt)
                    || !self.switch_matches_by_label(switch_stmt, Self::expr_ty(body, scrutinee))
                {
                    // Every `break` of it, top-level or nested, leaves the
                    // chain's labelled region.
                    let break_label = Self::switch_breaks(switch_stmt, true)
                        .then(|| self.switch_break_symbol(switch_stmt));
                    let enclosing_switch =
                        std::mem::replace(&mut self.switch_break_label, break_label);
                    let lowered =
                        self.switch_fallthrough_statement(switch_stmt, scrutinee, body, block);
                    self.switch_break_label = enclosing_switch;
                    self.scope
                        .close_lexical_block(&saved, &Self::lexically_declared_names(statements));
                    return lowered;
                }
                // A `break` below a case's top level (`case 1: if (c) break;
                // ..`) leaves the switch: the `Match` is lowered inside a
                // labelled region that `break` targets. A top-level `break`
                // ends its case by ending the arm (below).
                let break_label = Self::switch_has_nested_break(switch_stmt)
                    .then(|| self.switch_break_symbol(switch_stmt));
                let enclosing_switch = std::mem::replace(&mut self.switch_break_label, break_label);
                let lowered = self.match_switch_statement(switch_stmt, scrutinee, body, block);
                self.switch_break_label = enclosing_switch;
                self.scope
                    .close_lexical_block(&saved, &Self::lexically_declared_names(statements));
                lowered
            }
            Statement::BreakStatement(break_stmt) => {
                let stmt = match &break_stmt.label {
                    Some(label) => {
                        Stmt::BreakLabel(self.ctx.krate.symbols.intern(label.name.as_str()))
                    }
                    None => self
                        .switch_break_label
                        .map_or(Stmt::Break, Stmt::BreakLabel),
                };
                body.push_stmt_to_block(block, stmt);
                Ok(())
            }
            Statement::ContinueStatement(continue_stmt) => {
                let stmt = match &continue_stmt.label {
                    Some(label) => {
                        Stmt::ContinueLabel(self.ctx.krate.symbols.intern(label.name.as_str()))
                    }
                    None => Stmt::Continue,
                };
                body.push_stmt_to_block(block, stmt);
                Ok(())
            }
            // `label: statement`. The labelled statement lowers into this same
            // block between two markers, so it is lowered exactly as it would
            // be without its label; MIR resolves `break label` to the end
            // marker and `continue label` to the loop the region opens.
            Statement::LabeledStatement(labeled) => {
                let label = self.ctx.krate.symbols.intern(labeled.label.name.as_str());
                let loops = matches!(
                    labeled.body,
                    Statement::ForStatement(_)
                        | Statement::ForInStatement(_)
                        | Statement::ForOfStatement(_)
                        | Statement::WhileStatement(_)
                        | Statement::DoWhileStatement(_)
                );
                body.push_stmt_to_block(block, Stmt::LabelStart { label, loops });
                self.statement_in_block(&labeled.body, body, block)?;
                body.push_stmt_to_block(block, Stmt::LabelEnd(label));
                Ok(())
            }
            Statement::ThrowStatement(throw_stmt) => {
                let expr = self.expression(&throw_stmt.argument, body)?;
                body.push_stmt_to_block(block, Stmt::Throw(expr));
                Ok(())
            }
            Statement::TryStatement(try_stmt) => {
                // Neither block is known to run to its end: a throw leaves the
                // `try` part-way, and the `catch` runs only on a throw. So a
                // narrowing either block establishes ends with it, and a name
                // either block assigns loses the narrowing it had before the
                // `try` (`let x: T | undefined; try { x = f() } catch {}` leaves
                // `x` possibly absent).
                let try_body = self
                    .with_narrowing(Some(std::collections::HashMap::new()), |this| {
                        this.block_from_block_statement(&try_stmt.block, body)
                    })?;
                let (catch_binding, catch_body) = if let Some(handler) = &try_stmt.handler {
                    let (catch_binding, catch_body) = self.with_lexical_scope(|this| {
                        this.with_narrowing(Some(std::collections::HashMap::new()), |this| {
                            let catch_binding = handler
                                .param
                                .as_ref()
                                .map(|param| this.catch_binding(param, body))
                                .transpose()?;
                            let catch_body =
                                this.block_from_block_statement(&handler.body, body)?;
                            Ok::<_, SmeltError>((catch_binding, catch_body))
                        })
                    })?;
                    (catch_binding, Some(catch_body))
                } else {
                    (None, None)
                };
                let mut assigned = AssignedNames::default();
                oxc::ast_visit::Visit::visit_block_statement(&mut assigned, &try_stmt.block);
                if let Some(handler) = &try_stmt.handler {
                    oxc::ast_visit::Visit::visit_block_statement(&mut assigned, &handler.body);
                }
                for name in assigned.names {
                    if self.narrowed_type(&name).is_some()
                        && let Some(local) = self.scope.lookup(&name)
                    {
                        let declared = Self::local_ty(body, local);
                        self.apply_narrowing(name, declared);
                    }
                }
                let finally_body = try_stmt
                    .finalizer
                    .as_ref()
                    .map(|finalizer| self.block_from_block_statement(finalizer, body))
                    .transpose()?;

                body.push_stmt_to_block(
                    block,
                    Stmt::TryCatch {
                        body: try_body,
                        catch_binding,
                        catch_body,
                        finally_body,
                    },
                );
                Ok(())
            }
            Statement::BlockStatement(block_stmt) => {
                // A nested `function` declaration is bound for its whole BLOCK,
                // not just from its textual position, so it lowers before the
                // first sibling that mentions it (`lowering::hoisting`).
                let saved = self.scope.snapshot_bindings();
                let lowered = self
                    .predeclare_block_forward_reads(&block_stmt.body, body, block)
                    .and_then(|()| {
                        crate::lowering::hoisting::hoisted_statements(&block_stmt.body)
                            .into_iter()
                            .try_for_each(|child| self.statement_in_block(child, body, block))
                    });
                // Its `let`/`const` bindings end with it, like any block's.
                self.scope
                    .close_lexical_block(&saved, &Self::lexically_declared_names(&block_stmt.body));
                lowered
            }
            // A value namespace of the module is resolved already
            // (`module_shapes`): what is left names a declaration of another
            // module.
            Statement::TSImportEqualsDeclaration(import) => Err(SmeltError::unsupported(
                self.statement_span(statement),
                format!(
                    "`import {} = ...` of a namespace another module declares is not lowered yet",
                    self.spelled(import.id.span.start, import.id.span.end, &import.id.name)
                ),
            )),
            _ => Err(SmeltError::unsupported(
                self.statement_span(statement),
                format!(
                    "statement kind `{}` is not lowered yet",
                    format!("{statement:?}")
                        .split(['(', ' ', '{'])
                        .next()
                        .unwrap_or_default()
                ),
            )),
        }
    }

    /// Bind a `for` loop's left side and lower its body, as `(pattern, body block)`.
    ///
    /// A destructuring left side binds a synthetic pattern and destructures it as
    /// the first statements of the loop body.
    fn for_binding_and_body(
        &mut self,
        left: &oxc::ast::ast::ForStatementLeft<'_>,
        awaits_items: bool,
        loop_statement: &Statement<'_>,
        iter: smelt_hir::ExprId,
        body: &mut Body,
    ) -> Result<(smelt_hir::PatternId, smelt_hir::BlockId), SmeltError> {
        // A loop body's flow facts hold inside one iteration: the loop may run
        // none, so a fact the body proves (the default-initialization idiom
        // `if (x == null) x = v`) must not reach the code after the loop. A
        // `while` body gets the same scope.
        self.with_narrowing(Some(std::collections::HashMap::default()), |this| {
            let iter_ty = Self::expr_ty(body, iter);
            let Some((pat, value, head)) =
                this.for_left_destructuring(left, awaits_items, loop_statement, iter_ty, body)?
            else {
                let pat = this.for_left_pattern(left, iter_ty, body)?;
                return Ok((pat, this.block_from_statement(loop_statement, body)?));
            };
            let loop_body = body.push_block(this.statement_span(loop_statement));
            this.bind_loop_item(&head, value, body, loop_body)?;
            this.statement_into_block(loop_statement, body, loop_body)?;
            Ok((pat, loop_body))
        })
    }

    /// Lower an expression in statement position: an expression statement, or
    /// one element of a statement-position comma expression.
    ///
    /// The one definition of the expression-statement dispatch. Each element of
    /// a comma expression is a complete JavaScript expression statement for
    /// side-effect purposes, so it takes the same interceptors as an ordinary
    /// statement: assignments, updates, test assertions, async spawning and
    /// narrowing keep their normal semantics and source order. A copy of this
    /// dispatch for comma elements once lacked the logical-assignment branch,
    /// so `(d ??= side(), b = 1)` ran `side()` even when `d` was set and
    /// `(rec[k] ??= 2, b = 1)` never stored.
    ///
    /// `expression_span` locates the statement (the whole expression statement
    /// at top level, the element inside a comma expression).
    pub(in crate::lowering) fn expression_statement(
        &mut self,
        expression: &Expression<'_>,
        expression_span: oxc::span::Span,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let expression = peel(expression, Wrappers::Parens);
        // `void X;` discards X's result, which a statement does anyway: lower
        // it as the statement `X;`, so a floating promise it starts
        // (`void handle(req, res);`) is driven exactly as a bare `handle(..);`
        // is, instead of being built and dropped unpolled.
        if let Expression::UnaryExpression(unary) = expression
            && unary.operator == UnaryOperator::Void
        {
            return self.expression_statement(&unary.argument, unary.argument.span(), body, block);
        }
        if let Expression::SequenceExpression(sequence) = expression {
            for child in &sequence.expressions {
                self.expression_statement(child, child.span(), body, block)?;
            }
            return Ok(());
        }
        // `Foo.prototype.x = …` assignments for a constructor function were
        // folded into the synthesized class during the block prepass, so the
        // assignment statement itself is dropped.
        if self.is_synthesized_prototype_assignment(expression, body)
            || self.inline_runtime_lifecycle_setup(expression, body, block)?
            || self.is_test_framework_statement(expression)
            || Self::is_vitest_mock_statement(expression)
        {
            return Ok(());
        }
        if let Expression::CallExpression(call) = expression {
            if self.for_each_statement(call, body, block)?
                || self.expect_matcher_statement(call, body)?
                || self.node_assert_statement(call, body)?
            {
                return Ok(());
            }
            if let Some(assigned) = self.object_assign_statement(call, body)? {
                body.push_stmt_to_block(block, Stmt::Expr(assigned));
                return Ok(());
            }
        }
        if self.assertion_library_statement(expression, body)? {
            return Ok(());
        }
        if let Expression::AssignmentExpression(assign) = expression {
            // A write to a lifted mutable global desugars to a `GlobalSet`
            // expression statement; it must intercept before the discard-only
            // module-global path below.
            if let Some(set) = self.try_global_assignment_expression(assign, body)? {
                body.push_stmt_to_block(block, Stmt::Expr(set));
                return Ok(());
            }
            if block == body.root && self.module_global_assignment_statement(assign, body, block)? {
                return Ok(());
            }
            if self.try_lower_negative_bracket_write_statement(assign, body, block)?
                || self.try_asserted_record_key_write(assign, body, block)?
                || self.destructuring_assignment_statement(assign, body, block)?
                || self.try_collect_callable_local_prop(assign, body, block)?
            {
                return Ok(());
            }
            // A logical assignment stores conditionally; in statement position
            // its value is discarded, so it needs neither a result temporary nor
            // an else arm.
            if Self::is_logical_assignment_operator(assign.operator) {
                self.lower_logical_assignment(assign, body, Some(block), false)?;
                return Ok(());
            }
            let (target, value) = self.assignment_parts(assign, body)?;
            let store = self.store_statement(target, value, body);
            body.push_stmt_to_block(block, store);
            return Ok(());
        }
        if let Expression::UnaryExpression(unary) = expression
            && self.try_asserted_record_key_delete(unary, body, block)?
        {
            return Ok(());
        }
        if let Expression::UpdateExpression(update) = expression {
            // Statement-position `++`/`--` of a lifted mutable global discards
            // its result, so the old-value temp is skipped.
            if let Some(set) = self.try_global_update_expression(update, body, false)? {
                body.push_stmt_to_block(block, Stmt::Expr(set));
                return Ok(());
            }
            let (target, value) = self.update_parts(update, body)?;
            let store = self.store_statement(target, value, body);
            body.push_stmt_to_block(block, store);
            return Ok(());
        }
        if let Expression::YieldExpression(yield_expr) = expression
            && self.generator_yield_statement(yield_expr, body, block)?
        {
            return Ok(());
        }
        let assertion_narrowing = self.assertion_call_narrowing(expression, body);
        let value = self.expression(expression, body)?;
        let value = self.inspected_value(body, value);
        // A property read of an erased receiver can run a getter or a proxy
        // trap, so a bare `value.x;` is bound rather than dropped as unused.
        if matches!(
            expression.get_inner_expression(),
            Expression::StaticMemberExpression(_) | Expression::ComputedMemberExpression(_)
        ) && matches!(
            self.ctx.krate.types.get(Self::expr_ty(body, value)),
            Some(Type::Unknown)
        ) {
            let ty = Self::expr_ty(body, value);
            let span = self.span(expression_span.start, expression_span.end);
            let name = self.intern_source_name("smelt_discarded_read");
            let local = body.push_local(smelt_hir::LocalDecl {
                name: Some(name),
                ty,
                mutable: false,
                span,
            });
            let pat = body.push_pattern(smelt_hir::Pattern::Binding(local));
            body.push_stmt_to_block(
                block,
                Stmt::Let {
                    pat,
                    ty,
                    value: Some(value),
                },
            );
            return Ok(());
        }
        let value = if matches!(
            self.ctx.krate.types.get(Self::expr_ty(body, value)),
            Some(Type::Future(_))
        ) {
            let none_ty = self.ctx.krate.types.intern(Type::UNDEFINED);
            body.push_expr(Expr {
                kind: ExprKind::AsyncOp {
                    op: AsyncOp::SpawnLocal,
                    args: vec![value],
                },
                ty: none_ty,
                span: self.span(expression_span.start, expression_span.end),
            })
        } else {
            value
        };
        body.push_stmt_to_block(block, Stmt::Expr(value));
        if let Some((name, target)) = assertion_narrowing {
            self.apply_narrowing(name, target);
        }
        Ok(())
    }

    /// Lower writes to known module-level variables without requiring a local target.
    pub(in crate::lowering) fn module_global_assignment_statement(
        &mut self,
        assign: &oxc::ast::ast::AssignmentExpression<'_>,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<bool, SmeltError> {
        let AssignmentTarget::AssignmentTargetIdentifier(target) = &assign.left else {
            return Ok(false);
        };
        if assign.operator != AssignmentOperator::Assign {
            return Ok(false);
        }
        if !self.module_globals.contains_key(target.name.as_str()) {
            return Ok(false);
        }
        // `module_globals` records the declared TYPE of every annotated or
        // literal-initialized module-level binding so a function body can look
        // it up; membership does NOT mean the name has no storage. When the
        // module body has a local for it -- which is the case for every
        // module-scope `let`/`var` -- the write must be a real assignment to
        // that local. Discarding it unconditionally made
        // `let n: number | undefined; n = 5; console.log(n)` print `undefined`,
        // and `let m: number = 0; m = 6` print `0`: the RHS was evaluated for
        // its side effects and thrown away. Only a name with no local binding
        // (an inlined const item, an ambient declaration) reaches the discard,
        // which is what the path was for.
        if self.scope.is_bound(target.name.as_str()) {
            return Ok(false);
        }
        let value = self.expression(&assign.right, body)?;
        body.push_stmt_to_block(block, Stmt::Expr(value));
        Ok(true)
    }

    /// Lower `while ((target = value) !== null)` without dropping the assignment.
    pub(in crate::lowering) fn while_assignment_condition_body(
        &mut self,
        while_stmt: &oxc::ast::ast::WhileStatement<'_>,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<
        Option<(
            smelt_hir::ExprId,
            smelt_hir::BlockId,
            smelt_hir::ExprId,
            smelt_hir::ExprId,
        )>,
        SmeltError,
    > {
        let test = peel(&while_stmt.test, Wrappers::Parens);
        let Expression::BinaryExpression(binary) = test else {
            return Ok(None);
        };
        if !matches!(
            binary.operator,
            BinaryOperator::StrictInequality | BinaryOperator::Inequality
        ) || !matches!(&binary.right, Expression::NullLiteral(_))
        {
            return Ok(None);
        }
        let left = peel(&binary.left, Wrappers::Parens);
        let Expression::AssignmentExpression(assign) = left else {
            return Ok(None);
        };
        if DestructuringPattern::assigned(&assign.left).is_some() {
            return Ok(None);
        }
        let (target, value) = self.assignment_parts(assign, body)?;
        let store = self.store_statement(target, value, body);
        body.push_stmt_to_block(block, store);
        let null_expr = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::None),
            ty: self.ctx.krate.types.intern(Type::UNDEFINED),
            span: self.span(binary.right.span().start, binary.right.span().end),
        });
        let cond = body.push_expr(Expr {
            kind: ExprKind::BinOp {
                op: BinOp::NotEq,
                lhs: target,
                rhs: null_expr,
            },
            ty: self.ctx.krate.types.intern(Type::Bool),
            span: self.span(binary.span.start, binary.span.end),
        });
        let loop_body = body.push_block(self.statement_span(&while_stmt.body));
        self.statement_into_block(&while_stmt.body, body, loop_body)?;
        let (update_target, update_value) = self.assignment_parts(assign, body)?;
        Ok(Some((cond, loop_body, update_target, update_value)))
    }

    /// Lower a statement in the current scope.
    pub(in crate::lowering) fn statement(
        &mut self,
        statement: &Statement<'_>,
        body: &mut Body,
    ) -> Result<(), SmeltError> {
        self.statement_in_block(statement, body, body.root)
    }
}

/// The identifiers an assignment to `target` writes: the target itself, or the
/// leaves of a destructuring pattern.
pub(in crate::lowering) fn assigned_names(target: &AssignmentTarget<'_>) -> Vec<String> {
    let mut assigned = AssignedNames::default();
    oxc::ast_visit::Visit::visit_assignment_target(&mut assigned, target);
    assigned.names
}

/// Every identifier an AST subtree assigns or updates, at any depth.
#[derive(Default)]
struct AssignedNames {
    /// The assigned names, without duplicates.
    names: Vec<String>,
}

impl<'a> oxc::ast_visit::Visit<'a> for AssignedNames {
    /// Records the identifier an assignment, an update (`x++`), an element of a
    /// destructuring assignment or a loop head writes.
    fn visit_simple_assignment_target(
        &mut self,
        target: &oxc::ast::ast::SimpleAssignmentTarget<'a>,
    ) {
        if let oxc::ast::ast::SimpleAssignmentTarget::AssignmentTargetIdentifier(written) = target {
            let name = written.name.to_string();
            if !self.names.contains(&name) {
                self.names.push(name);
            }
        }
        oxc::ast_visit::walk::walk_simple_assignment_target(self, target);
    }
}
