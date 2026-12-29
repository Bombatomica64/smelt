// `with` and `async with`.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// `with manager as target: body` calls `manager.__enter__()`, stores what it
// answers in `target`, runs the body, and calls `manager.__exit__` once however
// the body ends:
//
// * it raises: `__exit__(type(e), e, traceback)`, and the exception goes on
//   unless the answer is true. One declared to answer `None` never ends it;
// * its last statement, a `return`, a `break` or a `continue`:
//   `__exit__(None, None, None)`, whose answer nothing reads.
//
// The two calls are the `catch_body` and the `leave_body` of one
// `HirStmt::Managed`. What `target` raises is raised in the body, what
// `__enter__` raises is not. Several managers are one `with` in another, and
// `async with` awaits `__aenter__` and `__aexit__`.
//
// The calls are lowered from the calls a program would write, so that an
// argument reaches its parameter, or a `*args`, as it does in any other call.

/// The names the arguments of `__exit__` are bound to while its call is
/// lowered. A program cannot write them.
const EXIT_NAMES: [&str; 4] = ["__smelt_manager", "__smelt_exit_type", "__smelt_exit_value", "__smelt_exit_traceback"];

/// The name of what `__enter__` answers, while it is stored in the target.
const ENTERED_NAME: &str = "__smelt_entered";

/// The statement `target = name`.
fn stored_in(target: Expr, name: &str, range: TextRange) -> Stmt {
    Stmt::Assign(StmtAssign {
        node_index: ruff_python_ast::AtomicNodeIndex::default(),
        range,
        targets: vec![target],
        value: Box::new(name_expr(name, range)),
    })
}

/// A `with` being lowered.
#[derive(Clone, Copy)]
struct ManagedBlock<'a> {
    /// The statement.
    stmt: &'a StmtWith,
    /// The managers not entered yet, in source order.
    items: &'a [ruff_python_ast::WithItem],
}

/// A manager that has been entered.
struct EnteredManager {
    /// The local that holds it.
    local: smelt_hir::LocalId,
    /// Where it is written.
    range: TextRange,
    /// Whether `__exit__` is awaited.
    is_async: bool,
}

impl ModuleBuilder<'_> {
    /// Lower a `with` over managers whose class the program writes.
    fn context_manager_with_statement(&mut self, stmt: &StmtWith, body: &mut Body, block: smelt_hir::BlockId) -> Result<(), SmeltError> {
        if stmt.is_async && self.scope.kind != FnKind::Async {
            return Err(SmeltError::unsupported(self.span(stmt.range), "`async with` is only supported inside async functions"));
        }
        if let Some(end) = self.managed_block(ManagedBlock { stmt, items: &stmt.items }, body, block)? {
            self.scope.narrowed = end;
        }
        Ok(())
    }

    /// Lower what is left of a `with` into `block`. Gives the facts that hold
    /// after it, or none when control never gets there.
    fn managed_block(&mut self, rest: ManagedBlock<'_>, body: &mut Body, block: smelt_hir::BlockId) -> Result<Option<Facts>, SmeltError> {
        let Some((item, items)) = rest.items.split_first() else {
            for stmt in &rest.stmt.body {
                self.statement_in_block(stmt, body, block)?;
            }
            return Ok((!Self::always_leaves(&rest.stmt.body)).then(|| self.scope.narrowed.clone()));
        };
        let range = item.context_expr.range();
        let span = self.span(range);
        let is_async = rest.stmt.is_async;
        let manager = EnteredManager { local: self.manager_local(item, rest.stmt, body, block)?, range, is_async };
        let entered = self.manager_call(&manager, if is_async { "__aenter__" } else { "__enter__" }, &[], body)?;
        let entered_ty = Self::expr_ty(body, entered);
        let guarded = body.push_block(span);
        let entry = self.scope.narrowed.clone();
        if let Some(target) = &item.optional_vars {
            let answer = body.push_local(self.synthetic_local(ENTERED_NAME, entered_ty, false, span));
            let pat = body.push_pattern(HirPattern::Binding(answer));
            body.push_stmt_to_block(block, HirStmt::Let { pat, ty: entered_ty, value: Some(entered) });
            let shadowed = self.scope.locals.insert(ENTERED_NAME.to_owned(), answer);
            let stored = self.statement_in_block(&stored_in((**target).clone(), ENTERED_NAME, range), body, guarded);
            self.restore_name(ENTERED_NAME, shadowed);
            stored?;
        } else {
            body.push_stmt_to_block(block, HirStmt::Expr(entered));
        }
        let end = self.managed_block(ManagedBlock { items, ..rest }, body, guarded)?;
        // The body may have raised after any of its stores and calls.
        self.scope.narrowed = entry;
        self.forget_stored(std::slice::from_ref(&Stmt::With(rest.stmt.clone())));
        self.scope.narrowed.doubt();
        let (caught, catch_body, may_go_on) = self.raised_exit(&manager, body)?;
        let swallowed = may_go_on.then(|| self.scope.narrowed.clone());
        let leave_body = body.push_block(span);
        let left = self.manager_call(&manager, manager.exit_method(), &["None"; 3], body)?;
        body.push_stmt_to_block(leave_body, HirStmt::Expr(left));
        body.push_stmt_to_block(block, HirStmt::Managed { body: guarded, caught, catch_body, leave_body });
        Ok(Self::join_branches(end, swallowed))
    }

    /// The local that holds the manager of `item`, evaluated into `block`: the
    /// variable it is written as, when that has the type it is read at and the
    /// body stores nothing else in it.
    fn manager_local(&mut self, item: &ruff_python_ast::WithItem, stmt: &StmtWith, body: &mut Body, block: smelt_hir::BlockId) -> Result<smelt_hir::LocalId, SmeltError> {
        let value = self.expression(&item.context_expr, body)?;
        if let Expr::Name(name) = &item.context_expr
            && let Some(&ExprKind::Local(local)) = Self::expr_kind(body, value)
            && Self::local_ty(body, local) == Self::expr_ty(body, value)
        {
            let written = Stmt::With(stmt.clone());
            if !Self::name_stores(std::slice::from_ref(&written)).0.contains_key(name.id.as_str()) {
                return Ok(local);
            }
        }
        let span = self.span(item.context_expr.range());
        let ty = Self::expr_ty(body, value);
        let local = body.push_local(self.synthetic_local("__smelt_manager", ty, true, span));
        let pat = body.push_pattern(HirPattern::Binding(local));
        body.push_stmt_to_block(block, HirStmt::Let { pat, ty, value: Some(value) });
        Ok(local)
    }

    /// The call `manager.method(*args)`, awaited for an asynchronous manager.
    /// `args` are names of [`EXIT_NAMES`] in scope, or `None`.
    fn manager_call(&mut self, manager: &EnteredManager, method: &str, args: &[&str], body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let ty = Self::local_ty(body, manager.local);
        if !manager.is_async && ty == self.text_file_type() {
            let span = self.span(manager.range);
            let handle = body.push_expr(HirExpr { kind: ExprKind::Local(manager.local), ty, span });
            return Ok(if method == "__enter__" { handle } else {
                self.path_operation(PyPathOp::Close, vec![handle], span, body)
            });
        }
        let is_union = matches!(self.ctx.krate.types.get(ty), Some(Type::Union(_)));
        if !is_union && self.class_method_dispatch(ty, method).is_none() && self.protocol_method_sig(ty, method).is_none() {
            return Err(SmeltError::unsupported(self.span(manager.range), format!("class method '{method}' is not statically known")));
        }
        let [name, ..] = EXIT_NAMES;
        let call = format!("{name}.{method}({})", args.join(", "));
        let written = if manager.is_async { format!("await {call}") } else { call };
        let Some(expr) = synthesized_expression(&written, manager.range) else {
            return Err(SmeltError::unsupported(self.span(manager.range), "internal error: a call of a context manager does not parse"));
        };
        let shadowed = self.scope.locals.insert(name.to_owned(), manager.local);
        let lowered = self.expression(&expr, body);
        self.restore_name(name, shadowed);
        // The method is one the program writes.
        self.program_code_ran();
        lowered
    }

    /// Give `name` back what it was bound to.
    fn restore_name(&mut self, name: &str, shadowed: Option<smelt_hir::LocalId>) {
        match shadowed {
            Some(local) => self.scope.locals.insert(name.to_owned(), local),
            None => self.scope.locals.remove(name),
        };
    }

    /// What runs when the body raises: the local that takes the exception, the
    /// block, and whether control may go on after the `with`.
    fn raised_exit(&mut self, manager: &EnteredManager, body: &mut Body) -> Result<(smelt_hir::LocalId, smelt_hir::BlockId, bool), SmeltError> {
        let span = self.span(manager.range);
        let exception_ty = self.py_exception_type();
        let caught = body.push_local(self.synthetic_local("__smelt_exception", exception_ty, false, span));
        let handler = body.push_block(span);
        self.note_exception(caught, body, handler);
        let catch_body = self.handler_block(caught, body, handler);
        let [_, class_name, value_name, traceback_name] = EXIT_NAMES;
        let read = |arena: &mut Body| arena.push_expr(HirExpr { kind: ExprKind::Local(caught), ty: exception_ty, span });
        let class = {
            let exception = read(body);
            let ty = self.py_exception_class_type();
            body.push_expr(HirExpr { kind: ExprKind::PyExceptionClassOf { exception }, ty, span })
        };
        let traceback = {
            let exception = read(body);
            let ty = self.py_traceback_type();
            body.push_expr(HirExpr { kind: ExprKind::PyExceptionTraceback { exception }, ty, span })
        };
        let mut shadowed = vec![(value_name, self.scope.locals.insert(value_name.to_owned(), caught))];
        for (name, value) in [(class_name, class), (traceback_name, traceback)] {
            let ty = Self::expr_ty(body, value);
            let local = body.push_local(self.synthetic_local(name, ty, false, span));
            let pat = body.push_pattern(HirPattern::Binding(local));
            body.push_stmt_to_block(catch_body, HirStmt::Let { pat, ty, value: Some(value) });
            shadowed.push((name, self.scope.locals.insert(name.to_owned(), local)));
        }
        let called = self.manager_call(manager, manager.exit_method(), &[class_name, value_name, traceback_name], body);
        for (name, outer) in shadowed {
            self.restore_name(name, outer);
        }
        let answer = called?;
        let rethrown = read(body);
        let never_ends_it = self.ctx.krate.types.get(Self::expr_ty(body, answer)).is_some_and(|ty| matches!(ty, Type::Never) || ty.is_bare_absent());
        if never_ends_it {
            body.push_stmt_to_block(catch_body, HirStmt::Expr(answer));
            body.push_stmt_to_block(catch_body, HirStmt::Throw(rethrown));
            return Ok((caught, handler, false));
        }
        let ends_it = self.python_truth(answer, span, body)?;
        let ty = self.intern_type(Type::Bool);
        let cond = body.push_expr(HirExpr { kind: ExprKind::UnaryOp { op: UnaryOp::Not, operand: ends_it }, ty, span });
        let goes_on = body.push_block(span);
        body.push_stmt_to_block(goes_on, HirStmt::Throw(rethrown));
        body.push_stmt_to_block(catch_body, HirStmt::If { cond, then_block: goes_on, else_block: None });
        Ok((caught, handler, true))
    }
}

impl EnteredManager {
    /// The method its block ends with.
    fn exit_method(&self) -> &'static str {
        if self.is_async { "__aexit__" } else { "__exit__" }
    }
}
