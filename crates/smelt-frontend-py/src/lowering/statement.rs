// Statement lowering for `ModuleBuilder`.
// Included into lowering.rs via include!, so this file uses plain comments.
impl ModuleBuilder<'_> {
    // -----------------------------------------------------------------------
    // Statement lowering
    // -----------------------------------------------------------------------

    /// Lower one statement into the body's root block.
    fn statement(&mut self, stmt: &Stmt, body: &mut Body) -> Result<(), SmeltError> {
        self.statement_in_block(stmt, body, body.root)
    }

    /// Lower one statement into a specific target block. A diagnostic that
    /// carries no position of its own is placed on the statement.
    fn statement_in_block(
        &mut self,
        stmt: &Stmt,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        // A loop body runs again after its own stores, and a handler after
        // some of the stores of the body it guards. A `:=` stores in the test.
        let binds = |test: &Expr| ruff_python_ast::helpers::any_over_expr(test, Expr::is_named_expr);
        let stores_before_its_end = match stmt {
            Stmt::For(_) | Stmt::While(_) | Stmt::Try(_) => true,
            Stmt::If(if_stmt) => binds(&if_stmt.test) || if_stmt.elif_else_clauses.iter().filter_map(|clause| clause.test.as_ref()).any(binds),
            _ => false,
        };
        if stores_before_its_end {
            self.forget_stored(std::slice::from_ref(stmt));
            self.doubt_after_calls(std::slice::from_ref(stmt));
        }
        let lowered = self.statement_shape_in_block(stmt, body, block);
        // An `if`, a `while` and a `try` do this themselves, before they add what their
        // test proves about the statements after them.
        if !matches!(stmt, Stmt::If(_) | Stmt::While(_) | Stmt::Try(_)) {
            self.forget_stored(std::slice::from_ref(stmt));
        }
        if lowered.is_ok() {
            self.stored_fact(stmt, body, block);
        }
        lowered.map_err(|error| error.at_if_unplaced(self.span(stmt.range())))
    }

    /// Lower one statement; see [`Self::statement_in_block`].
    fn statement_shape_in_block(
        &mut self,
        stmt: &Stmt,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        match stmt {
            // `x: T = value` — typed variable declaration.
            Stmt::AnnAssign(ann) => self.ann_assign(ann, body, block),

            // `x = value` — assignment to an already-declared local.
            Stmt::Assign(s) => {
                if self.record_lambda_template(s) {
                    return Ok(());
                }
                if self.record_partial_binding(s, body, block)? {
                    return Ok(());
                }
                if s.targets.len() != 1 {
                    return Err(SmeltError::unsupported(
                        self.span(s.range),
                        "multiple assignment targets are not supported",
                    ));
                }
                let [target_expr] = s.targets.as_slice() else {
                    return Err(SmeltError::unsupported(
                        self.span(s.range),
                        "multiple assignment targets are not supported",
                    ));
                };
                if Self::is_starred_unpacking(target_expr) {
                    return self.starred_unpacking_assign(target_expr, &s.value, s.range, body, block);
                }
                if Self::is_destructuring_target(target_expr) && self.destructuring_stores(target_expr) {
                    let written = self.expression(&s.value, body)?;
                    let value = self.named_tuple_as_tuple(written, body)?.unwrap_or(written);
                    return self.destructuring_assign(target_expr, value, body, block);
                }
                if Self::is_destructuring_target(target_expr) {
                    let written = self.expression(&s.value, body)?;
                    let value = self.named_tuple_as_tuple(written, body)?.unwrap_or(written);
                    let value_ty = Self::expr_ty(body, value);
                    let pat =
                        self.binding_pattern_from_target(target_expr, body, Some(value_ty))?;
                    body.push_stmt_to_block(
                        block,
                        HirStmt::Let {
                            pat,
                            ty: value_ty,
                            value: Some(value),
                        },
                    );
                    return Ok(());
                }
                if let Expr::Name(target_name) = target_expr
                    && let Some(result) =
                        self.module_variable_assign(target_name.id.as_str(), &s.value, s.range, body, block)
                {
                    return result;
                }
                if let Expr::Name(target_name) = target_expr
                    && !self.scope.locals.contains_key(target_name.id.as_str())
                {
                    let value = self.expression(&s.value, body)?;
                    let value_ty = Self::expr_ty(body, value);
                    let pat =
                        self.binding_pattern_from_target(target_expr, body, Some(value_ty))?;
                    body.push_stmt_to_block(
                        block,
                        HirStmt::Let {
                            pat,
                            ty: value_ty,
                            value: Some(value),
                        },
                    );
                    return Ok(());
                }
                if let Expr::Subscript(sub) = target_expr
                    && matches!(sub.slice.as_ref(), Expr::Slice(_))
                {
                    return self.slice_assign(sub, &s.value, body, block);
                }
                if let Some(result) = self.class_variable_assign(target_expr, &s.value, body, block) {
                    return result;
                }
                if let Some(result) = self.union_attribute_store(stmt, target_expr, body, block) {
                    return result;
                }
                if self.py_collection_subscript_assign(target_expr, &s.value, body, block)? {
                    return Ok(());
                }
                let element = self.store_place(target_expr, body)?;
                let target = self.subscript_store_target(element, body)?;
                let slot = self.place_value_type(element, body);
                let written = self.expression_with_hint(&s.value, body, Some(slot))?;
                let given = self.at_dynamic_slot(written, slot, body)?;
                let value = self.stored_in(given, target, body);
                body.push_stmt_to_block(block, HirStmt::Assign { target, value });
                Ok(())
            }

            // `x += value` — augmented assignment.
            Stmt::AugAssign(aug) => self
                .module_variable_aug_assign(aug, body, block)
                .or_else(|| self.class_variable_aug_assign(aug, body, block))
                .or_else(|| self.union_attribute_store(stmt, &aug.target, body, block))
                .unwrap_or_else(|| self.aug_assign(aug, body, block)),

            Stmt::Global(global) => self.global_statement(global),

            // `return [value]`
            Stmt::Return(ret) => {
                // A generator's `return value` completes it with the value
                // `StopIteration` carries: its annotated `R`.
                if let Some(generator) = self.scope.generator
                    && let Some(returned) = ret.value.as_deref()
                {
                    let value = self.expression_with_hint(returned, body, Some(generator.returned))?;
                    if Self::expr_ty(body, value) != generator.returned {
                        return Err(SmeltError::unsupported(
                            self.span(ret.range),
                            "a generator's return value must have the return type its `Generator[Y, S, R]` annotation names",
                        ));
                    }
                    body.push_stmt_to_block(block, HirStmt::Return(Some(value)));
                    return Ok(());
                }
                let value = ret
                    .value
                    .as_deref()
                    .map(|v| self.expression_with_hint(v, body, self.scope.returned))
                    .transpose()?;
                body.push_stmt_to_block(block, HirStmt::Return(value));
                Ok(())
            }

            // `if … elif … else …`
            Stmt::If(if_stmt) => self.if_statement(if_stmt, body, block),

            // `while test: …`
            Stmt::While(while_stmt) => {
                let span = self.span(while_stmt.range);
                let flag = self.enter_loop(&while_stmt.orelse, span, body, block);
                let lowered = (|| {
                    let cond = self.python_condition(&while_stmt.test, body)?;
                    let facts = self.narrowing_facts(&while_stmt.test, body);
                    self.with_narrowings(&facts.then_facts, |this| this.block_from_stmts(&while_stmt.body, body)).map(|loop_block| (cond, loop_block, facts.else_facts))
                })();
                let left = self.enclosing_loops.pop().unwrap_or_default();
                let (cond, loop_block, ended) = lowered?;
                body.push_stmt_to_block(
                    block,
                    HirStmt::While {
                        cond,
                        body: loop_block,
                    },
                );
                self.loop_else(flag, &while_stmt.orelse, span, body, block)?;
                self.after_while(while_stmt, &ended, left.facts);
                Ok(())
            }

            // `for target in iter: …`
            Stmt::For(for_stmt) => self.for_statement(for_stmt, body, block),

            // `match subject: …`
            Stmt::Match(match_stmt) => self.match_statement(match_stmt, body, block),

            // `raise ExceptionType(…)`
            Stmt::Raise(raise_stmt) => self.raise_statement(raise_stmt, body, block),

            // `assert expr[, message]`
            Stmt::Assert(assert_stmt) => self.assert_statement(assert_stmt, body, block),

            // `with pytest.raises(...): ...` or targeted static context managers.
            Stmt::With(with_stmt) => {
                if Self::with_is_pytest_raises(with_stmt) {
                    self.pytest_raises_with_statement(with_stmt, body, block)
                } else {
                    self.context_manager_with_statement(with_stmt, body, block)
                }
            }

            // Standalone expression statement (e.g. a function call).
            Stmt::Expr(s) => {
                if let Expr::Call(call) = s.value.as_ref()
                    && self.pytest_raises_callable_statement(call, body, block)?
                {
                    return Ok(());
                }
                if let Expr::Call(call) = s.value.as_ref()
                    && self.super_init_statement(call, body, block)?
                {
                    return Ok(());
                }
                if let Expr::Yield(yield_expr) = s.value.as_ref() {
                    return self.yield_statement(yield_expr, body, block);
                }
                let expr_id = self.expression(&s.value, body)?;
                body.push_stmt_to_block(block, HirStmt::Expr(expr_id));
                Ok(())
            }

            Stmt::Break(break_stmt) => {
                // A `break` out of a loop with an `else` records that the
                // `else` must not run.
                if let Some(left) = self.enclosing_loops.last_mut() {
                    left.facts = Self::join_branches(left.facts.take(), Some(self.scope.narrowed.clone()));
                }
                if let Some(flag) = self.enclosing_loops.last().and_then(|left| left.broke) {
                    let span = self.span(break_stmt.range);
                    let bool_ty = self.intern_type(Type::Bool);
                    let target = body.push_expr(HirExpr { kind: ExprKind::Local(flag), ty: bool_ty, span });
                    let broke = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Bool(true)), ty: bool_ty, span });
                    body.push_stmt_to_block(block, HirStmt::Assign { target, value: broke });
                }
                body.push_stmt_to_block(block, HirStmt::Break);
                Ok(())
            }
            Stmt::Continue(_) => {
                body.push_stmt_to_block(block, HirStmt::Continue);
                Ok(())
            }

            // `pass` — no HIR equivalent; silently skip.
            Stmt::Pass(_) => Ok(()),

            // A function-level import binds its names for stdlib recognition;
            // module metadata is collected at the module level.
            Stmt::Import(import) => {
                self.record_import_aliases(import);
                Ok(())
            }
            Stmt::ImportFrom(import) => {
                self.record_import_from_aliases(import);
                Ok(())
            }

            // Nested functions become local closure values when their
            // signature and body can be represented by the closure IR.
            Stmt::FunctionDef(f) => self.nested_function_closure(f, body, block),
            Stmt::ClassDef(c) => Err(SmeltError::unsupported(
                self.span(c.range),
                "nested class definitions are not yet supported",
            )),

            // `del target[, target]...` — currently only `del dict[key]` is lowered.
            Stmt::Delete(delete_stmt) => self.delete_statement(delete_stmt, body, block),

            // `try: … except …: … else: … finally: …`
            Stmt::Try(try_stmt) => self.try_statement(try_stmt, body, block),

            Stmt::TypeAlias(_)
            | Stmt::Nonlocal(_)
            | Stmt::IpyEscapeCommand(_) => Err(SmeltError::unsupported(
                self.span(stmt.range()),
                format!("unsupported statement: {}", stmt_kind_name(stmt)),
            )),
        }
    }

    /// `xs[a:b] = value` / `xs[a:b:c] = value` on a list, `sub` the
    /// subscript target whose index is the slice
    /// (`ExprKind::PythonSliceAssign`). As in `CPython` the value is evaluated
    /// first (and materialized as a list of the target's item type), then the
    /// target list, then the bounds.
    fn slice_assign(
        &mut self,
        sub: &ruff_python_ast::ExprSubscript,
        value: &Expr,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let span = self.span(sub.range);
        let Expr::Slice(slice) = sub.slice.as_ref() else {
            return Err(SmeltError::unsupported(span, "slice assignment needs a slice target (`xs[a:b] = ..`)"));
        };
        // An empty display (`xs[a:b] = []`) evaluates nothing and takes the
        // target's type, so it is built after the target is read.
        let empty_display = matches!(value, Expr::List(list) if list.elts.is_empty())
            || matches!(value, Expr::Tuple(tuple) if tuple.elts.is_empty());
        let evaluated = if empty_display {
            None
        } else {
            // The right side is drained into a list before the target is
            // touched (`drained_iterable`; a generator object is collected).
            let drained = self.drained_iterable(value, body)?;
            let collected = self.generator_as_list(drained, body).unwrap_or(drained);
            let items = self.iterable_as_list(collected, body);
            let items_ty = Self::expr_ty(body, items);
            let items_local = body.push_local(self.synthetic_local("__smelt_slice_items", items_ty, false, span));
            let items_pat = body.push_pattern(HirPattern::Binding(items_local));
            body.push_stmt_to_block(block, HirStmt::Let { pat: items_pat, ty: items_ty, value: Some(items) });
            Some((items_local, items_ty))
        };
        let list = self.expression(&sub.value, body)?;
        let list_ty = Self::expr_ty(body, list);
        let (items_local, items_ty) = evaluated.unwrap_or_else(|| {
            let empty = body.push_expr(HirExpr { kind: ExprKind::ListLit(Vec::new()), ty: list_ty, span });
            let items_local = body.push_local(self.synthetic_local("__smelt_slice_items", list_ty, false, span));
            let items_pat = body.push_pattern(HirPattern::Binding(items_local));
            body.push_stmt_to_block(block, HirStmt::Let { pat: items_pat, ty: list_ty, value: Some(empty) });
            (items_local, list_ty)
        });
        if !matches!(self.ctx.krate.types.get(list_ty), Some(Type::List(_))) {
            return Err(SmeltError::unsupported(
                span,
                "slice assignment (`seq[a:b] = ..`) needs a list (a str or tuple raises TypeError)",
            ));
        }
        if items_ty != list_ty {
            return Err(SmeltError::unsupported(
                self.span(value.range()),
                "slice assignment needs an iterable of the list's item type",
            ));
        }
        let mut bound = |bound_ast: Option<&Expr>, this: &mut Self| {
            bound_ast.map(|bound_expr| this.slice_bound(bound_expr, body)).transpose()
        };
        let start = bound(slice.lower.as_deref(), self)?;
        let end = bound(slice.upper.as_deref(), self)?;
        let step = bound(slice.step.as_deref(), self)?;
        let items = body.push_expr(HirExpr { kind: ExprKind::Local(items_local), ty: items_ty, span });
        let none_ty = self.intern_type(Type::UNDEFINED);
        let assign = body.push_expr(HirExpr {
            kind: ExprKind::PythonSliceAssign { list, start, end, step, items },
            ty: none_ty,
            span,
        });
        body.push_stmt_to_block(block, HirStmt::Expr(assign));
        Ok(())
    }

    /// Lower a Python `del target[, target]...` statement.
    ///
    /// Only subscript deletion against a statically-known `dict` receiver is
    /// supported, lowering `del d[key]` to a [`ExprKind::DictRemoveKey`] whose
    /// (unused) `bool` result is discarded through an expression statement —
    /// the same HIR shape TypeScript's `Map.delete(key)` produces. Other forms
    /// (`del name`, `del list[i]`, `del obj.attr`, slice deletion) have no
    /// general HIR lowering yet and are rejected with a specific message so the
    /// blocker class stays narrow.
    fn delete_statement(
        &mut self,
        delete_stmt: &ruff_python_ast::StmtDelete,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        for target in &delete_stmt.targets {
            let Expr::Subscript(sub) = target else {
                return Err(SmeltError::unsupported(
                    self.span(target.range()),
                    "only `del dict[key]` deletion is supported",
                ));
            };
            if self.py_collection_delete(sub, body, block)? {
                continue;
            }
            if let Expr::Slice(slice) = sub.slice.as_ref() {
                // `del xs[a:b:c]` removes what `xs[a:b:c]` reads, in place.
                let list = self.expression(&sub.value, body)?;
                if !matches!(self.ctx.krate.types.get(Self::expr_ty(body, list)), Some(Type::List(_))) {
                    return Err(SmeltError::unsupported(
                        self.span(sub.range),
                        "slice deletion (`del seq[a:b]`) needs a list (a str or tuple raises TypeError)",
                    ));
                }
                let mut bound = |bound_ast: Option<&Expr>, this: &mut Self| {
                    bound_ast.map(|bound_expr| this.slice_bound(bound_expr, body)).transpose()
                };
                let start = bound(slice.lower.as_deref(), self)?;
                let end = bound(slice.upper.as_deref(), self)?;
                let step = bound(slice.step.as_deref(), self)?;
                let none_ty = self.intern_type(Type::UNDEFINED);
                let delete = body.push_expr(HirExpr {
                    kind: ExprKind::PythonSliceDelete { list, start, end, step },
                    ty: none_ty,
                    span: self.span(sub.range),
                });
                body.push_stmt_to_block(block, HirStmt::Expr(delete));
                continue;
            }
            let dict = self.expression(&sub.value, body)?;
            let dict_ty = Self::expr_ty(body, dict);
            if matches!(self.ctx.krate.types.get(dict_ty), Some(Type::List(_))) {
                // `del xs[i]` removes one item in place, `IndexError` past either end.
                let index = self.expression(&sub.slice, body)?;
                if !matches!(self.ctx.krate.types.get(Self::expr_ty(body, index)), Some(Type::PyInt)) {
                    return Err(SmeltError::unsupported(self.span(sub.range), "`del list[i]` index must be an int"));
                }
                // A position past a machine word is out of range, which the
                // saturated bound reports as `IndexError` like any other.
                let position = self.py_int_as_clamped_bound(index, body);
                let none_ty = self.intern_type(Type::UNDEFINED);
                let delete = body.push_expr(HirExpr {
                    kind: ExprKind::PyListDeleteAt { list: dict, index: position },
                    ty: none_ty,
                    span: self.span(sub.range),
                });
                body.push_stmt_to_block(block, HirStmt::Expr(delete));
                continue;
            }
            let Some(&Type::Dict(key_ty, value_ty)) = self.ctx.krate.types.get(dict_ty) else {
                return Err(SmeltError::unsupported(
                    self.span(sub.range),
                    "`del receiver[key]` requires a dict or list receiver",
                ));
            };
            let key = self.compared_item(&sub.slice, key_ty, body)?;
            if Self::expr_ty(body, key) != key_ty {
                return Err(SmeltError::unsupported(
                    self.span(sub.range),
                    "`del dict[key]` key must match the dict key type",
                ));
            }
            // A missing key raises, as in `d.pop(key)`.
            let remove = body.push_expr(HirExpr {
                kind: ExprKind::DictPop { dict, key, default: None },
                ty: value_ty,
                span: self.span(sub.range),
            });
            body.push_stmt_to_block(block, HirStmt::Expr(remove));
        }
        Ok(())
    }

    /// `x: T [= value]` → `Stmt::Let { pat, ty, value }`.
    ///
    /// An *attribute* target (`self.field: T = value`) is not a new binding —
    /// the field is already declared, either by a class-level annotation or by
    /// this very statement via
    /// [`Self::implicit_constructor_fields`](crate::lowering::ModuleBuilder::implicit_constructor_fields).
    /// It therefore lowers as an ordinary assignment to the field place, with
    /// the annotation supplying the expected type for the value.
    fn ann_assign(
        &mut self,
        ann: &StmtAnnAssign,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        if matches!(ann.target.as_ref(), Expr::Attribute(_)) {
            let ty = self.annotation_to_hir(&ann.annotation)?;
            let target = self.store_place(&ann.target, body)?;
            let Some(written) = ann.value.as_deref() else {
                return Err(SmeltError::unsupported(
                    self.span(ann.range()),
                    "an annotated attribute declaration requires a value",
                ));
            };
            let given = self.expression_with_hint(written, body, Some(ty))?;
            let value = self.stored_in(given, target, body);
            body.push_stmt_to_block(block, HirStmt::Assign { target, value });
            return Ok(());
        }
        let Expr::Name(target_name) = ann.target.as_ref() else {
            return Err(SmeltError::unsupported(
                self.span(ann.range()),
                "annotated assignment target must be a simple name",
            ));
        };
        if let Some(value) = ann.value.as_deref()
            && let Some(result) = self.module_variable_assign(target_name.id.as_str(), value, ann.range, body, block)
        {
            return result;
        }

        let ty = self.annotation_to_hir(&ann.annotation)?;
        if let Some(value) = ann.value.as_deref()
            && let Expr::Lambda(lambda) = value
        {
            return self.ann_lambda_assign(
                (target_name.id.as_str(), lambda, ty, self.span(ann.range)),
                body,
                block,
            );
        }
        let value = ann
            .value
            .as_deref()
            .map(|v| self.expression_with_hint(v, body, Some(ty)))
            .transpose()?;

        let name_str = target_name.id.as_str();
        let name_sym = self.intern_name(name_str);
        let local = body.push_local(LocalDecl {
            name: Some(name_sym),
            ty,
            mutable: true,
            span: self.span(target_name.range),
        });
        self.scope.locals.insert(name_str.to_owned(), local);

        let pat = body.push_pattern(HirPattern::Binding(local));
        body.push_stmt_to_block(block, HirStmt::Let { pat, ty, value });
        Ok(())
    }

    /// Lower `name: Callable[[...], R] = lambda ...` as a closure local.
    fn ann_lambda_assign(
        &mut self,
        assignment: (&str, &ruff_python_ast::ExprLambda, TypeId, Span),
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let (name, lambda, ty, span) = assignment;
        let Some(Type::Function(function)) = self.ctx.krate.types.get(ty).cloned() else {
            return Err(SmeltError::unsupported(
                span,
                "local lambda assignments require a Callable annotation",
            ));
        };
        let closure =
            self.lambda_closure(lambda, &function.params, Some(function.return_ty), body)?;
        if closure.return_ty != function.return_ty {
            return Err(SmeltError::unsupported(
                self.span(lambda.range),
                "local lambda return type does not match Callable annotation",
            ));
        }
        let mut defaults = self.lambda_defaults(lambda, body)?;
        defaults.resize(function.params.len(), None);
        let callback = LocalCallback {
            defaults,
            vararg: Self::lambda_vararg_metadata(lambda, &function.params, &self.ctx.krate.types),
            kwarg: Self::lambda_kwarg_metadata(lambda, &function.params, &self.ctx.krate.types),
        };
        self.bind_callable_local(name, closure.expr, ty, callback, (span, body, block));
        Ok(())
    }

    /// Bind a callable local to its closure value and record how calls pack.
    #[expect(clippy::too_many_arguments, reason = "the binding's facts beside the lowering position")]
    fn bind_callable_local(
        &mut self,
        name: &str,
        value: smelt_hir::ExprId,
        ty: TypeId,
        callback: LocalCallback,
        (span, body, block): (Span, &mut Body, smelt_hir::BlockId),
    ) {
        let name_sym = self.intern_name(name);
        let local = body.push_local(LocalDecl {
            name: Some(name_sym),
            ty,
            mutable: true,
            span,
        });
        self.scope.locals.insert(name.to_owned(), local);
        self.scope.local_callbacks.insert(name.to_owned(), callback);
        let pat = body.push_pattern(HirPattern::Binding(local));
        body.push_stmt_to_block(block, HirStmt::Let { pat, ty, value: Some(value) });
    }

    /// Lower `super().__init__(args)` inside a derived class's `__init__`.
    ///
    /// Rust has no class inheritance, so Smelt flattens a derived class's struct
    /// to carry its base's fields ahead of its own (`effective_class_fields` in
    /// `smelt-codegen-rust`). The call therefore has no callee to defer to:
    /// nothing runs the base's initialization unless it is emitted here against
    /// the derived `self`.
    ///
    /// The lowering matches the TypeScript frontend's `super(...)` handling
    /// (`decls/super_call.rs`) and emits only ordinary HIR — no dedicated node:
    ///
    /// ```text
    /// let __smelt_super: Base = Base(args);   // the base's own constructor
    /// self.<field> = __smelt_super.<field>;   // for each inherited field
    /// ```
    ///
    /// Because the base is built through its *own* constructor, everything that
    /// constructor does runs exactly once and in order — including its own
    /// `super().__init__(..)`. Multi-level inheritance therefore needs no
    /// special handling: each level only ever reproduces its immediate base, and
    /// the flattened layouts agree because a base struct's fields are a prefix
    /// of the derived struct's.
    ///
    /// Returns `false` when the statement is not a `super().__init__(..)` call,
    /// leaving it to the ordinary expression path.
    fn super_init_statement(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<bool, SmeltError> {
        let Some(method) = Self::super_receiver_method(call) else {
            return Ok(false);
        };
        let span = self.span(call.range());
        if method != "__init__" {
            // Ordinary super-method calls are expressions targeting the base
            // aliases emitted on flattened subclasses; leave them to call
            // lowering even when their result is discarded as a statement.
            return Ok(false);
        }

        // The enclosing class comes from the `self` receiver's type, which is
        // the owning class for every method body.
        let Some(&self_local) = self.scope.locals.get("self") else {
            return Err(SmeltError::unsupported(
                span,
                "super().__init__() requires a `self` receiver",
            ));
        };
        let class_ty = Self::local_ty(body, self_local);
        let Some(Type::Class { name: class_sym, .. }) =
            self.ctx.krate.types.get(class_ty).cloned()
        else {
            return Err(SmeltError::unsupported(
                span,
                "super().__init__() requires a class receiver",
            ));
        };
        let class_name = self.ctx.krate.symbols.get(class_sym).unwrap_or_default().to_owned();
        if self.super_init_reaches_base_exception(&class_name) {
            self.exception_root_super_init(call, (self_local, class_ty), body, block)?;
            return Ok(true);
        }
        // Where `__init__` is a method, `super().__init__(..)` is an ordinary
        // `super()` call on `self`.
        if self.has_method_init(&class_name) {
            let call_expr = self.super_method_call_expression(call, "__init__", body)?;
            body.push_stmt_to_block(block, HirStmt::Expr(call_expr));
            return Ok(true);
        }
        let Some(base_sym) = self.class_base_symbol(class_sym) else {
            return Err(SmeltError::unsupported(
                span,
                "super().__init__() requires the enclosing class to declare a base class",
            ));
        };
        let Some(base_name) = self.ctx.krate.symbols.get(base_sym).map(ToOwned::to_owned) else {
            return Err(SmeltError::unsupported(
                span,
                "super().__init__() base class name is not resolvable",
            ));
        };

        let base_init = self.constructor_of(base_sym);
        let mut args = self.member_call_args(call, MemberCallee { item: base_init, label: "super().__init__()", is_bound: true, receiver: Some(class_ty) }, body)?;
        // A program exception base that keeps its constructor arguments takes
        // them as its hidden first parameter: `BaseException.__new__` already
        // ran for this instance, so they are the instance's current `args`
        // (`docs/design/python-exceptions.md` §3).
        if self
            .exception_constructors
            .get(&base_name)
            .is_some_and(|constructor| constructor.keeps_args)
        {
            let args_ty = self.py_exception_args_type();
            let args_sym = self.intern_name("args");
            let receiver = body.push_expr(HirExpr { kind: ExprKind::Local(self_local), ty: class_ty, span });
            let current = body.push_expr(HirExpr {
                kind: ExprKind::Field { receiver, field: args_sym },
                ty: args_ty,
                span,
            });
            args.insert(0, current);
        }

        self.pass_class_values(class_sym, base_sym, &mut args, span, body)?;

        let own_base = self.own_class_type(base_sym);
        let base_ty = self.member_type(class_ty, base_sym, own_base);
        let constructed = body.push_expr(HirExpr {
            kind: ExprKind::New {
                class: base_sym,
                args, type_args: smelt_hir::TypeArguments::NOT_ASKED },
            ty: base_ty,
            span,
        });
        let base_local_name = self.intern_synthesized_name("__smelt_super");
        let base_local = body.push_local(LocalDecl {
            name: Some(base_local_name),
            ty: base_ty,
            mutable: false,
            span,
        });
        let pat = body.push_pattern(HirPattern::Binding(base_local));
        body.push_stmt_to_block(
            block,
            HirStmt::Let {
                pat,
                ty: base_ty,
                value: Some(constructed),
            },
        );

        let kept = self.fields_kept_from_base(class_sym, base_sym);
        for field in self.inherited_base_fields(class_ty, &base_name).into_iter().filter(|field| !kept.contains(&field.name)) {
            let receiver = body.push_expr(HirExpr {
                kind: ExprKind::Local(self_local),
                ty: class_ty,
                span,
            });
            let target = body.push_expr(HirExpr {
                kind: ExprKind::Field {
                    receiver,
                    field: field.name,
                },
                ty: field.ty,
                span,
            });
            let source = body.push_expr(HirExpr {
                kind: ExprKind::Local(base_local),
                ty: base_ty,
                span,
            });
            let value = body.push_expr(HirExpr {
                kind: ExprKind::Field {
                    receiver: source,
                    field: field.name,
                },
                ty: field.ty,
                span,
            });
            body.push_stmt_to_block(block, HirStmt::Assign { target, value });
        }
        Ok(true)
    }

    /// Read a call whose callee is `super().<method>`, returning the method name.
    ///
    /// Only the zero-argument `super()` spelling is recognized: the explicit
    /// two-argument `super(Class, self)` form selects a different MRO entry and
    /// is not modelled.
    fn super_receiver_method(call: &ruff_python_ast::ExprCall) -> Option<&str> {
        let Expr::Attribute(attribute) = call.func.as_ref() else {
            return None;
        };
        Self::super_attribute(attribute)
    }

    /// The name `super().name` reads, when `attribute` is that.
    fn super_attribute(attribute: &ruff_python_ast::ExprAttribute) -> Option<&str> {
        let Expr::Call(receiver) = attribute.value.as_ref() else {
            return None;
        };
        let Expr::Name(callee) = receiver.func.as_ref() else {
            return None;
        };
        if callee.id.as_str() != "super"
            || !receiver.arguments.args.is_empty()
            || !receiver.arguments.keywords.is_empty()
        {
            return None;
        }
        Some(attribute.attr.as_str())
    }

    /// The base-class symbol declared by a lowered class, if it has one.
    fn class_base_symbol(&self, class_sym: Symbol) -> Option<Symbol> {
        self.ctx.krate.items.iter().find_map(|item| match item {
            Item::Class(class) if class.name == class_sym => class.base,
            _ => None,
        })
    }

    /// The instance fields a derived class inherits, walking the base chain so
    /// a multi-level base contributes its own inherited slots too.
    ///
    /// Ordering matches the flattened struct layout (`effective_class_fields`):
    /// base-most fields first. A name redeclared further down the chain keeps
    /// the nearest declaration, mirroring how the layout replaces the inherited
    /// slot. Each has the type an instance of `class_ty` has there.
    fn inherited_base_fields(&mut self, class_ty: TypeId, base_name: &str) -> Vec<Field> {
        let base_sym = self.ctx.krate.items.iter().find_map(|item| match item {
            Item::Class(class) if self.ctx.krate.symbols.get(class.name) == Some(base_name) => {
                Some(class.name)
            }
            _ => None,
        });
        // The base's MRO, nearest first (its base chain under single
        // inheritance).
        let mut chain: Vec<Vec<Field>> = Vec::new();
        for class in base_sym.map_or_default(|base| self.class_mro(base)) {
            let mut level = self.class_item_named(class).map_or_default(|found| found.fields.clone());
            for field in &mut level {
                field.ty = self.member_type(class_ty, class, field.ty);
            }
            chain.push(level);
        }
        // `chain` runs derived-to-base; the layout is base-first.
        let mut fields: Vec<Field> = Vec::new();
        for level in chain.into_iter().rev() {
            for field in level {
                match fields
                    .iter_mut()
                    .find(|existing| existing.name == field.name)
                {
                    Some(existing) => *existing = field,
                    None => fields.push(field),
                }
            }
        }
        fields
    }

    /// Lower a nested Python function definition as a local closure value.
    ///
    /// # Return type
    ///
    /// The closure's return type is *not* required to be annotated: the body is a
    /// single `return <expr>` and that expression's lowered type is the closure's
    /// return (idiomatic Python omits annotations). A declared `-> T` still wins
    /// when present and is checked against the lowered body, so an explicit source
    /// contract is never silently widened.
    ///
    /// # Parameter types
    ///
    /// Parameter types must be known *before* the body is lowered, so they come
    /// from the annotation when present and otherwise from `ty`'s resolved type
    /// for that parameter node. A parameter `ty` cannot resolve stays an explicit
    /// error rather than being routed through an erased ABI.
    fn nested_function_closure(
        &mut self,
        func: &StmtFunctionDef,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        if func.is_async {
            return Err(SmeltError::unsupported(
                self.span(func.range),
                "async nested closures need async closure-body lowering",
            ));
        }
        let declared_return_ty = func
            .returns
            .as_deref()
            .map(|annotation| self.annotation_to_hir(annotation))
            .transpose()?;
        let mut params = Vec::new();
        let mut names = Vec::new();
        let mut defaults = Vec::new();
        for param_with_default in func.parameters.iter_non_variadic_params() {
            let param = &param_with_default.parameter;
            let param_ty = match param.annotation.as_deref() {
                Some(annotation) => self.annotation_to_hir(annotation)?,
                // No annotation: consult `ty` before erroring.
                None => self.resolved_param_ty(param).ok_or_else(|| {
                    SmeltError::type_constraint(
                        self.span(param.range),
                        "nested closure parameters must have explicit type annotations",
                    )
                })?,
            };
            params.push(param_ty);
            names.push(Some(param.name.as_str()));
            defaults.push(
                param_with_default
                    .default
                    .as_ref()
                    .map(|default| self.expression(default, body))
                    .transpose()?,
            );
        }
        let vararg = if let Some(vararg) = &func.parameters.vararg {
            let item_ty = vararg
                .annotation
                .as_deref()
                .ok_or_else(|| {
                    SmeltError::type_constraint(
                        self.span(vararg.range),
                        "*args nested closure parameters must have explicit type annotations",
                    )
                })
                .and_then(|annotation| self.annotation_to_hir(annotation))?;
            let list_ty = self.intern_type(Type::List(item_ty));
            let index = params.len();
            params.push(list_ty);
            names.push(Some(vararg.name.as_str()));
            defaults.push(None);
            Some(VarArgParam { index, item_ty })
        } else {
            None
        };
        let kwarg = if let Some(kwarg) = &func.parameters.kwarg {
            let value_ty = kwarg
                .annotation
                .as_deref()
                .ok_or_else(|| {
                    SmeltError::unsupported(
                        self.span(kwarg.range),
                        "**kwargs nested closure parameters must have explicit value type annotations",
                    )
                })
                .and_then(|annotation| self.annotation_to_hir(annotation))?;
            let string_ty = self.intern_type(Type::PyStr);
            let dict_ty = self.intern_type(Type::Dict(string_ty, value_ty));
            let index = params.len();
            params.push(dict_ty);
            names.push(Some(kwarg.name.as_str()));
            defaults.push(None);
            Some(KwArgParam { index, value_ty })
        } else {
            None
        };
        let [Stmt::Return(return_stmt)] = func.body.as_slice() else {
            return Err(SmeltError::unsupported(
                self.span(func.range),
                "nested closure bodies need a single return expression",
            ));
        };
        let return_expr = return_stmt.value.as_deref().ok_or_else(|| {
            SmeltError::unsupported(
                self.span(return_stmt.range),
                "nested closure return statements must return a value",
            )
        })?;
        let span = self.span(func.range);
        let closure = self.python_closure(
            &PythonClosure {
                params: &params,
                names,
                packed_rest: None,
                body: return_expr,
                expected_return: declared_return_ty,
                span,
            },
            body,
        )?;
        if declared_return_ty.is_some_and(|declared| declared != closure.return_ty) {
            return Err(SmeltError::unsupported(
                self.span(return_stmt.range),
                "nested closure return type does not match its annotation",
            ));
        }
        let ty = Self::expr_ty(body, closure.expr);
        let callback = LocalCallback {
            defaults,
            vararg,
            kwarg,
        };
        self.bind_callable_local(func.name.as_str(), closure.expr, ty, callback, (span, body, block));
        Ok(())
    }

    /// Return call-packing metadata for lambda `*args` when Callable uses one list.
    fn lambda_vararg_metadata(
        lambda: &ruff_python_ast::ExprLambda,
        params: &[TypeId],
        types: &smelt_hir::TypeInterner,
    ) -> Option<VarArgParam> {
        let lambda_params = lambda.parameters.as_ref()?;
        lambda_params.vararg.as_ref()?;
        let [param_ty] = params else {
            return None;
        };
        let Some(Type::List(item_ty)) = types.get(*param_ty) else {
            return None;
        };
        Some(VarArgParam {
            index: 0,
            item_ty: *item_ty,
        })
    }

    /// Return call-packing metadata for lambda `**kwargs` when Callable uses one dict.
    fn lambda_kwarg_metadata(
        lambda: &ruff_python_ast::ExprLambda,
        params: &[TypeId],
        types: &smelt_hir::TypeInterner,
    ) -> Option<KwArgParam> {
        let lambda_params = lambda.parameters.as_ref()?;
        lambda_params.kwarg.as_ref()?;
        let [param_ty] = params else {
            return None;
        };
        let Some(Type::Dict(_, value_ty)) = types.get(*param_ty) else {
            return None;
        };
        Some(KwArgParam {
            index: 0,
            value_ty: *value_ty,
        })
    }

    /// Lower a Python assert statement to a conditional failure path.
    fn assert_statement(
        &mut self,
        assert_stmt: &StmtAssert,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let cond = self.python_condition(&assert_stmt.test, body)?;
        let bool_ty = self.intern_type(Type::Bool);
        let negated = body.push_expr(HirExpr {
            kind: ExprKind::UnaryOp {
                op: UnaryOp::Not,
                operand: cond,
            },
            ty: bool_ty,
            span: self.span(assert_stmt.range),
        });
        let failure_block = body.push_block(self.span(assert_stmt.range));
        let message = assert_stmt
            .msg
            .as_deref()
            .map(|expr| self.expression(expr, body))
            .transpose()?
            .unwrap_or_else(|| {
                self.string_literal_expr("assertion failed", assert_stmt.range, body)
            });
        body.push_stmt_to_block(failure_block, HirStmt::Throw(message));
        body.push_stmt_to_block(
            block,
            HirStmt::If {
                cond: negated,
                then_block: failure_block,
                else_block: None,
            },
        );
        // The rest of the block runs only where the test held.
        let facts = self.narrowing_facts(&assert_stmt.test, body);
        self.scope.narrowed.prove(&facts.then_facts);
        Ok(())
    }

    /// Return whether a `with` statement targets the pytest.raises special form.
    fn with_is_pytest_raises(with_stmt: &StmtWith) -> bool {
        let [item] = with_stmt.items.as_slice() else {
            return false;
        };
        Self::pytest_raises_call(&item.context_expr).is_some()
    }

    /// Lower a statically-known Python context manager protocol use.
    ///
    /// This supports the Rich-style shape `with value as name:` by emitting a
    /// direct `__enter__` method call, lowering the lexical body, then emitting
    /// a direct `__exit__` method call.  Exception suppression is intentionally
    /// not modelled in this slice.
    fn context_manager_with_statement(
        &mut self,
        with_stmt: &StmtWith,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        if with_stmt.is_async {
            return Err(SmeltError::unsupported(
                self.span(with_stmt.range),
                "async context managers are not supported",
            ));
        }
        let [item] = with_stmt.items.as_slice() else {
            return Err(SmeltError::unsupported(
                self.span(with_stmt.range),
                "context manager lowering supports exactly one context manager",
            ));
        };
        let manager = self.expression(&item.context_expr, body)?;
        let entered = self.protocol_method_expr(
            ProtocolMethodCall {
                receiver: manager,
                method: "__enter__".to_owned(),
                args: Vec::new(),
            },
            body,
        )?;
        let enter = self.at_own_class(entered, Self::expr_ty(body, manager), "__enter__", body);
        if let Some(vars) = &item.optional_vars {
            let enter_ty = Self::expr_ty(body, enter);
            let pat = self.binding_pattern_from_target(vars, body, Some(enter_ty))?;
            body.push_stmt_to_block(
                block,
                HirStmt::Let {
                    pat,
                    ty: enter_ty,
                    value: Some(enter),
                },
            );
        } else {
            body.push_stmt_to_block(block, HirStmt::Expr(enter));
        }
        for stmt in &with_stmt.body {
            self.statement_in_block(stmt, body, block)?;
        }
        let exit = self.protocol_method_expr(
            ProtocolMethodCall {
                receiver: manager,
                method: "__exit__".to_owned(),
                args: Vec::new(),
            },
            body,
        )?;
        body.push_stmt_to_block(block, HirStmt::Expr(exit));
        Ok(())
    }

    /// Lower `with pytest.raises(...): ...` to native try/catch assertion flow.
    fn pytest_raises_with_statement(
        &mut self,
        with_stmt: &StmtWith,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        if with_stmt.is_async {
            return Err(SmeltError::unsupported(
                self.span(with_stmt.range),
                "async pytest.raises context managers are not supported",
            ));
        }
        let [item] = with_stmt.items.as_slice() else {
            return Err(SmeltError::unsupported(
                self.span(with_stmt.range),
                "pytest.raises lowering supports exactly one context manager",
            ));
        };
        let Some(raises_call) = Self::pytest_raises_call(&item.context_expr) else {
            return Err(SmeltError::unsupported(
                self.span(item.range),
                "only pytest.raises context managers are supported",
            ));
        };
        if raises_call.arguments.args.is_empty() {
            return Err(SmeltError::unsupported(
                self.span(raises_call.range()),
                "pytest.raises requires an expected exception type",
            ));
        }
        let match_expr = self.pytest_raises_match_argument(raises_call, body)?;
        let explicit_catch_binding = item
            .optional_vars
            .as_ref()
            .map(|vars| self.pytest_raises_context_binding(vars, body))
            .transpose()?;
        let catch_binding = explicit_catch_binding.or_else(|| {
            match_expr
                .is_some()
                .then(|| self.pytest_raises_hidden_exception_local(item.range, body))
        });

        let bool_ty = self.intern_type(Type::Bool);
        let raised_sym = self.intern_synthesized_name("__smelt_pytest_raised");
        let raised_local = body.push_local(LocalDecl {
            name: Some(raised_sym),
            ty: bool_ty,
            mutable: true,
            span: self.span(with_stmt.range),
        });
        let false_expr = body.push_expr(HirExpr {
            kind: ExprKind::Literal(Literal::Bool(false)),
            ty: bool_ty,
            span: self.span(with_stmt.range),
        });
        let raised_pat = body.push_pattern(HirPattern::Binding(raised_local));
        body.push_stmt_to_block(
            block,
            HirStmt::Let {
                pat: raised_pat,
                ty: bool_ty,
                value: Some(false_expr),
            },
        );

        let try_body = self.block_from_stmts(&with_stmt.body, body)?;
        let catch_body = body.push_block(self.span(item.range));
        let raised_target = body.push_expr(HirExpr {
            kind: ExprKind::Local(raised_local),
            ty: bool_ty,
            span: self.span(item.range),
        });
        let true_expr = body.push_expr(HirExpr {
            kind: ExprKind::Literal(Literal::Bool(true)),
            ty: bool_ty,
            span: self.span(item.range),
        });
        body.push_stmt_to_block(
            catch_body,
            HirStmt::Assign {
                target: raised_target,
                value: true_expr,
            },
        );
        if let (Some(exception_local), Some(pattern)) = (catch_binding, match_expr) {
            self.push_pytest_raises_match_assert(
                (exception_local, pattern),
                item.range,
                body,
                catch_body,
            );
        }
        body.push_stmt_to_block(
            block,
            HirStmt::TryCatch {
                body: try_body,
                catch_binding,
                catch_body: Some(catch_body),
                finally_body: None,
            },
        );

        let raised_check = body.push_expr(HirExpr {
            kind: ExprKind::Local(raised_local),
            ty: bool_ty,
            span: self.span(with_stmt.range),
        });
        let missing_raise = body.push_expr(HirExpr {
            kind: ExprKind::UnaryOp {
                op: UnaryOp::Not,
                operand: raised_check,
            },
            ty: bool_ty,
            span: self.span(with_stmt.range),
        });
        let failure_block = body.push_block(self.span(with_stmt.range));
        let message =
            self.string_literal_expr("pytest.raises(...) did not raise", with_stmt.range, body);
        body.push_stmt_to_block(failure_block, HirStmt::Throw(message));
        body.push_stmt_to_block(
            block,
            HirStmt::If {
                cond: missing_raise,
                then_block: failure_block,
                else_block: None,
            },
        );
        Ok(())
    }

    /// Lower a `with pytest.raises(...) as excinfo` binding to a catch local.
    fn pytest_raises_context_binding(
        &mut self,
        vars: &Expr,
        body: &mut Body,
    ) -> Result<smelt_hir::LocalId, SmeltError> {
        let Expr::Name(name) = vars else {
            return Err(SmeltError::unsupported(
                self.span(vars.range()),
                "pytest.raises context variables must be simple names",
            ));
        };
        let ty = self.intern_type(Type::PyStr);
        let symbol = self.intern_name(name.id.as_str());
        let local = body.push_local(LocalDecl {
            name: Some(symbol),
            ty,
            mutable: false,
            span: self.span(name.range),
        });
        self.scope.locals.insert(name.id.to_string(), local);
        Ok(local)
    }

    // Pytest callable-form raises lowering continues in `control_flow.rs`.
}
