impl ModuleBuilder<'_> {
    /// Lower a callable-form `pytest.raises` assertion statement when present.
    fn pytest_raises_callable_statement(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<bool, SmeltError> {
        if !Self::is_pytest_raises_call(call) || call.arguments.args.len() < 2 {
            return Ok(false);
        }
        let match_expr = self.pytest_raises_match_argument(call, body)?;

        let bool_ty = self.intern_type(Type::Bool);
        let raised_sym = self.intern_synthesized_name("__smelt_pytest_raised");
        let raised_local = body.push_local(LocalDecl {
            name: Some(raised_sym),
            ty: bool_ty,
            mutable: true,
            span: self.span(call.range()),
        });
        let false_expr = body.push_expr(HirExpr {
            kind: ExprKind::Literal(Literal::Bool(false)),
            ty: bool_ty,
            span: self.span(call.range()),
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

        let try_body = body.push_block(self.span(call.range()));
        let callee = self.expression(&call.arguments.args[1], body)?;
        let args = call
            .arguments
            .args
            .iter()
            .skip(2)
            .map(|arg| self.expression(arg, body))
            .collect::<Result<Vec<_>, _>>()?;
        let value = body.push_expr(HirExpr {
            kind: ExprKind::Call { callee, args },
            ty: self.intern_type(Type::UNDEFINED),
            span: self.span(call.range()),
        });
        body.push_stmt_to_block(try_body, HirStmt::Expr(value));

        let catch_binding = match_expr
            .is_some()
            .then(|| self.pytest_raises_hidden_exception_local(call.range(), body));
        let catch_body = body.push_block(self.span(call.range()));
        let raised_target = body.push_expr(HirExpr {
            kind: ExprKind::Local(raised_local),
            ty: bool_ty,
            span: self.span(call.range()),
        });
        let true_expr = body.push_expr(HirExpr {
            kind: ExprKind::Literal(Literal::Bool(true)),
            ty: bool_ty,
            span: self.span(call.range()),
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
                call.range(),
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
            span: self.span(call.range()),
        });
        let missing_raise = body.push_expr(HirExpr {
            kind: ExprKind::UnaryOp {
                op: UnaryOp::Not,
                operand: raised_check,
            },
            ty: bool_ty,
            span: self.span(call.range()),
        });
        let failure_block = body.push_block(self.span(call.range()));
        let message =
            self.string_literal_expr("pytest.raises(...) did not raise", call.range(), body);
        body.push_stmt_to_block(failure_block, HirStmt::Throw(message));
        body.push_stmt_to_block(
            block,
            HirStmt::If {
                cond: missing_raise,
                then_block: failure_block,
                else_block: None,
            },
        );
        Ok(true)
    }

    /// Lower the optional `match=` keyword from `pytest.raises`.
    fn pytest_raises_match_argument(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let mut match_expr = None;
        for keyword in &call.arguments.keywords {
            let Some(arg) = keyword.arg.as_ref().map(|arg| arg.as_str()) else {
                return Err(SmeltError::unsupported(
                    self.span(keyword.range),
                    "pytest.raises **kwargs are not supported yet",
                ));
            };
            if arg != "match" {
                return Err(SmeltError::unsupported(
                    self.span(keyword.range),
                    format!("pytest.raises keyword argument '{arg}' is not supported yet"),
                ));
            }
            if match_expr.is_some() {
                return Err(SmeltError::unsupported(
                    self.span(keyword.range),
                    "pytest.raises match keyword may only be provided once",
                ));
            }
            let pattern = self.expression(&keyword.value, body)?;
            if self.ctx.krate.types.get(Self::expr_ty(body, pattern)) != Some(&Type::PyStr) {
                return Err(SmeltError::unsupported(
                    self.span(keyword.value.range()),
                    "pytest.raises match keyword must lower to a string regex pattern",
                ));
            }
            match_expr = Some(pattern);
        }
        Ok(match_expr)
    }

    /// Create the synthetic catch local used for `pytest.raises(match=...)`.
    fn pytest_raises_hidden_exception_local(
        &mut self,
        range: TextRange,
        body: &mut Body,
    ) -> smelt_hir::LocalId {
        let ty = self.intern_type(Type::PyStr);
        let symbol = self.intern_synthesized_name("__smelt_pytest_exception");
        body.push_local(LocalDecl {
            name: Some(symbol),
            ty,
            mutable: false,
            span: self.span(range),
        })
    }

    /// Add a pytest `match=` regex assertion against a caught exception string.
    fn push_pytest_raises_match_assert(
        &mut self,
        match_values: (smelt_hir::LocalId, smelt_hir::ExprId),
        range: TextRange,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) {
        let (exception_local, pattern) = match_values;
        let string_ty = self.intern_type(Type::PyStr);
        let bool_ty = self.intern_type(Type::Bool);
        let caught = body.push_expr(HirExpr {
            kind: ExprKind::Local(exception_local),
            ty: string_ty,
            span: self.span(range),
        });
        let matched = body.push_expr(HirExpr {
            kind: ExprKind::RegexIsMatch {
                op: RegexMatchOp::Search,
                pattern,
                haystack: caught,
            },
            ty: bool_ty,
            span: self.span(range),
        });
        let mismatch = body.push_expr(HirExpr {
            kind: ExprKind::UnaryOp {
                op: UnaryOp::Not,
                operand: matched,
            },
            ty: bool_ty,
            span: self.span(range),
        });
        let failure_block = body.push_block(self.span(range));
        let message = self.string_literal_expr("pytest.raises(...) match failed", range, body);
        body.push_stmt_to_block(failure_block, HirStmt::Throw(message));
        body.push_stmt_to_block(
            block,
            HirStmt::If {
                cond: mismatch,
                then_block: failure_block,
                else_block: None,
            },
        );
    }

    /// Return the call expression for a supported `pytest.raises(...)` call.
    fn pytest_raises_call(expr: &Expr) -> Option<&ruff_python_ast::ExprCall> {
        let Expr::Call(call) = expr else {
            return None;
        };
        Self::is_pytest_raises_call(call).then_some(call)
    }

    /// Return whether a call is `pytest.raises(...)` or imported `raises(...)`.
    fn is_pytest_raises_call(call: &ruff_python_ast::ExprCall) -> bool {
        match call.func.as_ref() {
            Expr::Attribute(attr) if attr.attr.as_str() == "raises" => {
                matches!(attr.value.as_ref(), Expr::Name(name) if name.id.as_str() == "pytest")
            }
            Expr::Name(name) => name.id.as_str() == "raises",
            _ => false,
        }
    }

    /// Create a string literal expression for synthesized diagnostics.
    fn string_literal_expr(
        &mut self,
        value: &str,
        range: TextRange,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let ty = self.intern_type(Type::PyStr);
        body.push_expr(HirExpr {
            kind: ExprKind::Literal(Literal::String(value.to_owned())),
            ty,
            span: self.span(range),
        })
    }

    /// Return whether an assignment target needs pattern-based binding.
    fn is_destructuring_target(target: &Expr) -> bool {
        matches!(target, Expr::Tuple(_) | Expr::List(_))
    }

    /// Lower a Python binding target into a HIR pattern and declare its locals.
    fn binding_pattern_from_target(
        &mut self,
        target: &Expr,
        body: &mut Body,
        type_hint: Option<TypeId>,
    ) -> Result<smelt_hir::PatternId, SmeltError> {
        match target {
            Expr::Name(target_name) => {
                let name_str = target_name.id.as_str();
                let name_sym = self.intern_name(name_str);
                let ty = type_hint.unwrap_or_else(|| self.intern_type(Type::UNDEFINED));
                let local = body.push_local(LocalDecl {
                    name: Some(name_sym),
                    ty,
                    mutable: true,
                    span: self.span(target_name.range),
                });
                self.scope.locals.insert(name_str.to_owned(), local);
                Ok(body.push_pattern(HirPattern::Binding(local)))
            }
            Expr::Tuple(tuple) => {
                let patterns = tuple
                    .elts
                    .iter()
                    .enumerate()
                    .map(|(index, element)| {
                        let element_hint =
                            type_hint.and_then(|hint| self.tuple_element_type(hint, index));
                        self.binding_pattern_from_target(element, body, element_hint)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(body.push_pattern(HirPattern::Tuple(patterns)))
            }
            Expr::List(list) => {
                let patterns = list
                    .elts
                    .iter()
                    .enumerate()
                    .map(|(index, element)| {
                        let element_hint = type_hint.and_then(|hint| {
                            self.tuple_element_type(hint, index)
                                .or_else(|| self.list_element_type(hint))
                        });
                        self.binding_pattern_from_target(element, body, element_hint)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(body.push_pattern(HirPattern::Tuple(patterns)))
            }
            Expr::BoolOp(_)
            | Expr::Named(_)
            | Expr::BinOp(_)
            | Expr::UnaryOp(_)
            | Expr::Lambda(_)
            | Expr::If(_)
            | Expr::Dict(_)
            | Expr::Set(_)
            | Expr::ListComp(_)
            | Expr::SetComp(_)
            | Expr::DictComp(_)
            | Expr::Generator(_)
            | Expr::Await(_)
            | Expr::Yield(_)
            | Expr::YieldFrom(_)
            | Expr::Compare(_)
            | Expr::Call(_)
            | Expr::FString(_)
            | Expr::TString(_)
            | Expr::StringLiteral(_)
            | Expr::BytesLiteral(_)
            | Expr::NumberLiteral(_)
            | Expr::BooleanLiteral(_)
            | Expr::NoneLiteral(_)
            | Expr::EllipsisLiteral(_)
            | Expr::Attribute(_)
            | Expr::Subscript(_)
            | Expr::Starred(_)
            | Expr::Slice(_)
            | Expr::IpyEscapeCommand(_) => Err(SmeltError::unsupported(
                self.span(target.range()),
                "destructuring targets may only contain names, tuples, or lists",
            )),
        }
    }

    /// `x op= value` → `Stmt::Assign { target, value: BinOp(target, op, rhs) }`.
    fn aug_assign(
        &mut self,
        aug: &StmtAugAssign,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        if self.item_method_update(aug, body, block)? || self.py_collection_aug_assign(aug, body, block)? {
            return Ok(());
        }
        let span = self.span(aug.range);
        let read_items = self.expression(&aug.target, body)?;
        let place = self.whole_tuple(read_items, body);
        let written = self.named_update_read(place, body, block);
        let read = self.place_read(written, body)?;
        let current = self.subscript_update_read(read, body);
        self.note_operand(&aug.value);
        let rhs = self.expression(&aug.value, body)?;
        let in_place = !self.is_reflected_by(aug.op, rhs, body);
        if in_place && let Some(update) = self.set_in_place_update(aug.op, current, rhs, span, body)? {
            body.push_stmt_to_block(block, HirStmt::Expr(update));
            return Ok(());
        }
        if in_place && let Some(update) = self.dict_in_place_update(aug.op, (current, rhs), span, body)? {
            body.push_stmt_to_block(block, HirStmt::Expr(update));
            return Ok(());
        }
        if in_place && self.list_in_place_update(aug.op, current, rhs, span, body, block)? {
            return Ok(());
        }
        let op = Self::python_arithmetic_op(aug.op).ok_or_else(|| {
            let op = aug.op;
            SmeltError::unsupported(
                span,
                format!("augmented assignment operator '{op:?}' is not supported"),
            )
        })?;
        let target_ty = Self::expr_ty(body, current);
        let compound = match self.dynamic_arithmetic(op, true, current, rhs, span, body) {
            Some(dynamic) => self.at_dynamic_slot(dynamic, target_ty, body)?,
            None => self.updated_value(op, (current, rhs), span, body)?,
        };
        let compound_ty = Self::expr_ty(body, compound);
        let is_float_of_int = matches!(self.ctx.krate.types.get(target_ty), Some(Type::PyInt)) && matches!(self.ctx.krate.types.get(compound_ty), Some(Type::Float));
        let is_another = self.class_source_name(target_ty).is_some() && self.read_at_type(compound, target_ty, body)?.is_none();
        if is_float_of_int || is_another {
            // `x /= 2` rebinds `x` to a `float`, and a method of `x` may answer
            // with a value of another type. On the straight line of a body a
            // new binding is exactly that. Under a branch or loop, `x` is an `int`
            // on the paths that skip it, which one Rust type cannot say.
            if block.0 != 0 || !matches!(aug.target.as_ref(), Expr::Name(_)) {
                let message = if is_another {
                    "this augmented assignment gives the name a value of another type only on some paths; declare its wider type"
                } else {
                    "this augmented assignment makes an `int` variable a `float` only on some paths; declare it `float`"
                };
                return Err(SmeltError::unsupported(span, message));
            }
            let pat = self.binding_pattern_from_target(&aug.target, body, Some(compound_ty))?;
            body.push_stmt_to_block(
                block,
                HirStmt::Let {
                    pat,
                    ty: compound_ty,
                    value: Some(compound),
                },
            );
            return Ok(());
        }
        // A key the store converts is converted after the new value is computed.
        let updated = if written == place {
            compound
        } else {
            let name = self.bind_temporary(compound, span, body, block);
            body.push_expr(HirExpr { kind: ExprKind::Local(name), ty: compound_ty, span })
        };
        let stored = if self.is_narrowed(&aug.target) { self.store_place(&aug.target, body)? } else { written };
        let target = self.subscript_store_target(stored, body)?;
        let value = self.stored_in(updated, target, body);
        body.push_stmt_to_block(block, HirStmt::Assign { target, value });
        Ok(())
    }

    /// A named condition stores its value once, even on the false branch.
    /// Place the store in the test's own block so skipped elifs do no work.
    fn named_condition(&mut self, test: &Expr, body: &mut Body, block: smelt_hir::BlockId) -> Result<Option<Expr>, SmeltError> {
        let Expr::Named(binding) = test else { return Ok(None) };
        let Expr::Name(target) = binding.target.as_ref() else { return Ok(None) };
        let store = Stmt::Assign(StmtAssign {
            node_index: ruff_python_ast::AtomicNodeIndex::default(),
            range: binding.range,
            targets: vec![binding.target.as_ref().clone()],
            value: binding.value.clone(),
        });
        self.statement_in_block(&store, body, block)?;
        Ok(Some(name_expr(target.id.as_str(), target.range)))
    }

    /// Lower an `if` with optional `elif`/`else` clauses.
    ///
    /// `elif` clauses are flattened into nested `Stmt::If` in new blocks,
    /// mirroring how the TS frontend handles chained conditionals.
    fn if_statement(
        &mut self,
        if_stmt: &StmtIf,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let read = self.named_condition(&if_stmt.test, body, block)?;
        let test = read.as_ref().unwrap_or(&if_stmt.test);
        let cond = self.python_condition(test, body)?;
        let facts = self.narrowing_facts(test, body);
        let (then_block, then_end) = self.branch(&facts.then_facts, &if_stmt.body, body)?;
        let (else_block, else_end) = self.elif_else_chain(&facts.else_facts, &if_stmt.elif_else_clauses, body)?;
        if let Some(after) = Self::join_branches(then_end, else_end) {
            self.scope.narrowed = after;
        }

        body.push_stmt_to_block(
            block,
            HirStmt::If {
                cond,
                then_block,
                else_block,
            },
        );
        Ok(())
    }

    /// Lower the branch `stmts` of an `if`, where `facts` hold. Gives its block
    /// and the facts at its end, or no facts for one that always leaves.
    fn branch(&mut self, facts: &[(NarrowKey, Fact)], stmts: &[Stmt], body: &mut Body) -> Result<(smelt_hir::BlockId, Option<Facts>), SmeltError> {
        let enclosing = self.scope.narrowed.clone();
        self.scope.narrowed.prove(facts);
        let lowered = self.block_from_stmts(stmts, body);
        self.scope.narrowed = enclosing;
        let end = std::mem::take(&mut self.scope.block_end);
        Ok((lowered?, (!Self::always_leaves(stmts)).then_some(end)))
    }

    /// Recursively lower the `elif`/`else` clauses after a test whose failure
    /// proves `facts` into nested `If` blocks. Gives the block, or none when
    /// there is no clause, and the facts at the end of them, as
    /// [`Self::branch`] does.
    fn elif_else_chain(
        &mut self,
        facts: &[(NarrowKey, Fact)],
        clauses: &[ElifElseClause],
        body: &mut Body,
    ) -> Result<(Option<smelt_hir::BlockId>, Option<Facts>), SmeltError> {
        let Some(first) = clauses.first() else {
            let mut end = self.scope.narrowed.clone();
            end.prove(facts);
            return Ok((None, Some(end)));
        };
        let Some(test) = &first.test else {
            return self.branch(facts, &first.body, body).map(|(block, end)| (Some(block), end));
        };

        let block = body.push_block(self.span(first.range));

        let enclosing = self.scope.narrowed.clone();
        self.scope.narrowed.prove(facts);
        let lowered = (|| {
            let read = self.named_condition(test, body, block)?;
            let condition = read.as_ref().unwrap_or(test);
            let cond = self.python_condition(condition, body)?;
            let proved = self.narrowing_facts(condition, body);
            let (then_block, then_end) = self.branch(&proved.then_facts, &first.body, body)?;
            let (else_block, else_end) = self.elif_else_chain(&proved.else_facts, clauses.get(1..).unwrap_or(&[]), body)?;
            body.push_stmt_to_block(block, HirStmt::If { cond, then_block, else_block });
            Ok((Some(block), Self::join_branches(then_end, else_end)))
        })();
        self.scope.narrowed = enclosing;
        lowered
    }

    /// `for target in iter` — supports simple and tuple/list binding targets.
    fn for_statement(
        &mut self,
        for_stmt: &StmtFor,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        if for_stmt.is_async {
            return Err(SmeltError::unsupported(
                self.span(for_stmt.range),
                "async for is not supported",
            ));
        }
        let span = self.span(for_stmt.range);
        let written = self.expression(&for_stmt.iter, body)?;
        let raw_iter = self.stepped(written, body)?;
        let flag = self.enter_loop(&for_stmt.orelse, span, body, block);
        let lowered = self.for_loop(for_stmt, raw_iter, body, block);
        self.enclosing_loops.pop();
        lowered?;
        self.loop_else(flag, &for_stmt.orelse, span, body, block)
    }

    /// The loop of a `for` statement whose iterable is lowered; see
    /// [`Self::for_statement`].
    fn for_loop(
        &mut self,
        for_stmt: &StmtFor,
        raw_iter: smelt_hir::ExprId,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let steps_ty = Self::expr_ty(body, raw_iter);
        if let Some(item) = self.iter_item_type(steps_ty, self.span(for_stmt.range))?
            && let Some(plain) = self.with_assigned_target(for_stmt, item)?
        {
            return self.for_loop(&plain, raw_iter, body, block);
        }
        if self.class_method_dispatch(steps_ty, "__iter__").is_some() {
            return self.protocol_for_statement(for_stmt, raw_iter, body, block);
        }
        if let Some(Type::Generator { is_async: false, .. }) = self.ctx.krate.types.get(Self::expr_ty(body, raw_iter)) {
            return self.generator_for_loop(for_stmt, raw_iter, body, block);
        }
        let iter = self.walked_iterable(&for_stmt.iter, raw_iter, body);
        let iter_ty = Self::expr_ty(body, iter);
        let span_of_iter = self.span(for_stmt.iter.range());
        let item_ty = self
            .iter_item_type(iter_ty, span_of_iter)?
            .unwrap_or_else(|| self.intern_type(Type::UNDEFINED));
        // A loop variable a nested function or lambda reads is one variable
        // of the enclosing scope, assigned each iteration: the closure sees
        // its value when it is called (Python's late binding), not the
        // iteration it was created in. It is declared before the loop and
        // assigned from a per-iteration temporary, so it is a reassigned
        // captured local like any other.
        if let Expr::Name(target_name) = for_stmt.target.as_ref()
            && Self::closures_read_name(&for_stmt.body, target_name.id.as_str())
        {
            let span = self.span(for_stmt.range);
            let name_str = target_name.id.as_str();
            let variable = body.push_local(LocalDecl {
                name: Some(self.intern_name(name_str)),
                ty: item_ty,
                mutable: true,
                span: self.span(target_name.range),
            });
            let declared = body.push_pattern(HirPattern::Binding(variable));
            body.push_stmt_to_block(block, HirStmt::Let { pat: declared, ty: item_ty, value: None });
            self.scope.locals.insert(name_str.to_owned(), variable);
            let item = body.push_local(self.synthetic_local("__smelt_loop_item", item_ty, false, span));
            let pat = body.push_pattern(HirPattern::Binding(item));
            let loop_block = body.push_block(span);
            let target = body.push_expr(HirExpr { kind: ExprKind::Local(variable), ty: item_ty, span });
            let value = body.push_expr(HirExpr { kind: ExprKind::Local(item), ty: item_ty, span });
            body.push_stmt_to_block(loop_block, HirStmt::Assign { target, value });
            self.with_narrowings(&[], |this| {
                for stmt in &for_stmt.body {
                    this.statement_in_block(stmt, body, loop_block)?;
                }
                Ok::<(), SmeltError>(())
            })?;
            body.push_stmt_to_block(block, HirStmt::For { pat, iter, body: loop_block, walk: smelt_hir::ListWalk::Iterator });
            return Ok(());
        }
        let pat = self.binding_pattern_from_target(&for_stmt.target, body, Some(item_ty))?;
        let loop_block = self.block_from_stmts(&for_stmt.body, body)?;

        body.push_stmt_to_block(
            block,
            HirStmt::For {
                pat,
                iter,
                body: loop_block,
                walk: smelt_hir::ListWalk::Iterator,
            },
        );
        Ok(())
    }

    /// Whether a nested `def` or `lambda` among `stmts` reads `name`.
    fn closures_read_name(stmts: &[Stmt], name: &str) -> bool {
        /// Finds a read of the name inside a nested function.
        struct Finder<'a> {
            /// The name looked for.
            name: &'a str,
            /// How many nested functions enclose the visit.
            depth: usize,
            /// Whether a nested function reads it.
            found: bool,
        }
        impl<'b> ruff_python_ast::visitor::Visitor<'b> for Finder<'_> {
            fn visit_stmt(&mut self, stmt: &'b Stmt) {
                if let Stmt::FunctionDef(_) = stmt {
                    self.depth = self.depth.saturating_add(1);
                    ruff_python_ast::visitor::walk_stmt(self, stmt);
                    self.depth = self.depth.saturating_sub(1);
                } else {
                    ruff_python_ast::visitor::walk_stmt(self, stmt);
                }
            }
            fn visit_expr(&mut self, expr: &'b Expr) {
                match expr {
                    Expr::Lambda(_) => {
                        self.depth = self.depth.saturating_add(1);
                        ruff_python_ast::visitor::walk_expr(self, expr);
                        self.depth = self.depth.saturating_sub(1);
                    }
                    Expr::Name(read) if self.depth > 0 && read.id.as_str() == self.name => self.found = true,
                    _ => ruff_python_ast::visitor::walk_expr(self, expr),
                }
            }
        }
        let mut finder = Finder { name, depth: 0, found: false };
        for stmt in stmts {
            ruff_python_ast::visitor::Visitor::visit_stmt(&mut finder, stmt);
        }
        finder.found
    }

    /// Enter a loop: push its entry on `enclosing_loops` and, when it has an
    /// `else` clause, declare (in `block`, before the loop) the flag its
    /// `break`s set, starting `False`.
    fn enter_loop(
        &mut self,
        orelse: &[Stmt],
        span: Span,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Option<smelt_hir::LocalId> {
        let flag = (!orelse.is_empty()).then(|| {
            let bool_ty = self.intern_type(Type::Bool);
            let flag = body.push_local(self.synthetic_local("__smelt_broke", bool_ty, true, span));
            let pat = body.push_pattern(HirPattern::Binding(flag));
            let unbroken = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Bool(false)), ty: bool_ty, span });
            body.push_stmt_to_block(block, HirStmt::Let { pat, ty: bool_ty, value: Some(unbroken) });
            flag
        });
        self.enclosing_loops.push(EnclosingLoop { broke: flag, facts: None });
        flag
    }

    /// A loop's `else` clause, after the loop in `block`: it runs when the
    /// loop ended without a `break` (its flag still `False`), as `for`/`while`
    /// `else` does in Python. Nothing for a loop without one.
    #[expect(clippy::too_many_arguments, reason = "one operation, its operands and its lowering position")]
    fn loop_else(
        &mut self,
        broke_flag: Option<smelt_hir::LocalId>,
        orelse: &[Stmt],
        span: Span,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let Some(flag) = broke_flag else {
            return Ok(());
        };
        let else_block = self.block_from_stmts(orelse, body)?;
        let bool_ty = self.intern_type(Type::Bool);
        let broke = body.push_expr(HirExpr { kind: ExprKind::Local(flag), ty: bool_ty, span });
        let unbroken = body.push_expr(HirExpr {
            kind: ExprKind::UnaryOp { op: UnaryOp::Not, operand: broke },
            ty: bool_ty,
            span,
        });
        body.push_stmt_to_block(block, HirStmt::If { cond: unbroken, then_block: else_block, else_block: None });
        Ok(())
    }

    /// `for target in obj` where `obj`'s class defines `__iter__`: Python's
    /// iterator protocol, lowered as
    ///
    /// ```text
    /// iterator = obj.__iter__()
    /// while True:
    ///     try: item = iterator.__next__()
    ///     except e: if isinstance(e, StopIteration): stop = True else: raise e
    ///     if stop: break
    ///     target = item
    ///     body
    /// ```
    ///
    /// Only the `__next__` call is protected, so an exception from the body,
    /// or one other than `StopIteration` from `__next__`, propagates.
    fn protocol_for_statement(
        &mut self,
        for_stmt: &StmtFor,
        iterable: smelt_hir::ExprId,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let span = self.span(for_stmt.range);
        let iterator_value = self.protocol_method_expr(
            ProtocolMethodCall {
                receiver: iterable,
                method: "__iter__".to_owned(),
                args: Vec::new(),
            },
            body,
        )?;
        let iterator_ty = Self::expr_ty(body, iterator_value);
        if self.class_method_dispatch(iterator_ty, "__next__").is_none() {
            return Err(SmeltError::unsupported(
                self.span(for_stmt.iter.range()),
                "`__iter__` must return an object whose class defines `__next__`",
            ));
        }
        let iterator = body.push_local(self.synthetic_local("__smelt_iterator", iterator_ty, false, span));
        let iterator_pat = body.push_pattern(HirPattern::Binding(iterator));
        body.push_stmt_to_block(
            block,
            HirStmt::Let { pat: iterator_pat, ty: iterator_ty, value: Some(iterator_value) },
        );

        let bool_ty = self.intern_type(Type::Bool);
        let loop_block = body.push_block(span);
        let iterator_read = body.push_expr(HirExpr { kind: ExprKind::Local(iterator), ty: iterator_ty, span });
        let next_value = self.protocol_method_expr(
            ProtocolMethodCall { receiver: iterator_read, method: "__next__".to_owned(), args: Vec::new() },
            body,
        )?;
        let item_ty = Self::expr_ty(body, next_value);
        let item = body.push_local(self.synthetic_local("__smelt_item", item_ty, true, span));
        let item_pat = body.push_pattern(HirPattern::Binding(item));
        body.push_stmt_to_block(loop_block, HirStmt::Let { pat: item_pat, ty: item_ty, value: None });
        let stop = body.push_local(self.synthetic_local("__smelt_stop", bool_ty, true, span));
        let stop_pat = body.push_pattern(HirPattern::Binding(stop));
        let false_expr = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Bool(false)), ty: bool_ty, span });
        body.push_stmt_to_block(loop_block, HirStmt::Let { pat: stop_pat, ty: bool_ty, value: Some(false_expr) });

        // try: item = iterator.__next__()
        let try_block = body.push_block(span);
        let item_target = body.push_expr(HirExpr { kind: ExprKind::Local(item), ty: item_ty, span });
        body.push_stmt_to_block(try_block, HirStmt::Assign { target: item_target, value: next_value });
        // except e: if isinstance(e, StopIteration): stop = True else: raise e
        let exception_ty = self.py_exception_type();
        let caught = body.push_local(self.synthetic_local("__smelt_caught", exception_ty, false, span));
        let catch_block = body.push_block(span);
        let caught_read = body.push_expr(HirExpr { kind: ExprKind::Local(caught), ty: exception_ty, span });
        let stop_iteration = self.intern_name("StopIteration");
        let is_stop = body.push_expr(HirExpr {
            kind: ExprKind::PyExceptionCaughtBy {
                exception: caught_read,
                classes: vec![stop_iteration],
                catches_unclassified: false,
            },
            ty: bool_ty,
            span,
        });
        let stop_block = body.push_block(span);
        let stop_target = body.push_expr(HirExpr { kind: ExprKind::Local(stop), ty: bool_ty, span });
        let true_expr = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Bool(true)), ty: bool_ty, span });
        body.push_stmt_to_block(stop_block, HirStmt::Assign { target: stop_target, value: true_expr });
        let rethrow_block = body.push_block(span);
        let rethrown = body.push_expr(HirExpr { kind: ExprKind::Local(caught), ty: exception_ty, span });
        body.push_stmt_to_block(rethrow_block, HirStmt::Throw(rethrown));
        body.push_stmt_to_block(
            catch_block,
            HirStmt::If { cond: is_stop, then_block: stop_block, else_block: Some(rethrow_block) },
        );
        body.push_stmt_to_block(
            loop_block,
            HirStmt::TryCatch {
                body: try_block,
                catch_binding: Some(caught),
                catch_body: Some(catch_block),
                finally_body: None,
            },
        );
        // if stop: break
        let break_block = body.push_block(span);
        body.push_stmt_to_block(break_block, HirStmt::Break);
        let stop_read = body.push_expr(HirExpr { kind: ExprKind::Local(stop), ty: bool_ty, span });
        body.push_stmt_to_block(
            loop_block,
            HirStmt::If { cond: stop_read, then_block: break_block, else_block: None },
        );
        // target = item; body
        let item_read = body.push_expr(HirExpr { kind: ExprKind::Local(item), ty: item_ty, span });
        let pat = self.binding_pattern_from_target(&for_stmt.target, body, Some(item_ty))?;
        body.push_stmt_to_block(loop_block, HirStmt::Let { pat, ty: item_ty, value: Some(item_read) });
        self.with_narrowings(&[], |this| {
            for stmt in &for_stmt.body {
                this.statement_in_block(stmt, body, loop_block)?;
            }
            Ok::<(), SmeltError>(())
        })?;
        let true_cond = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Bool(true)), ty: bool_ty, span });
        body.push_stmt_to_block(block, HirStmt::While { cond: true_cond, body: loop_block });
        Ok(())
    }

    /// The declaration of a local the frontend synthesizes, named `name`.
    fn synthetic_local(&mut self, name: &str, ty: TypeId, mutable: bool, span: Span) -> LocalDecl {
        // Every caller passes a name this lowering mints (`__smelt_iterator`).
        LocalDecl { name: Some(self.intern_synthesized_name(name)), ty, mutable, span }
    }

    // Iterator protocol helpers continue in `match.rs`.
}
