// The end of a value that acts when the last name of it goes.
//
// `open(path, "w").write(text)` leaves no name for the file, so CPython closes it,
// and writes what waits in it, as soon as the call is done. A Rust local lives to
// the end of its function, which is too late for the `open(path)` that follows. A
// value of a class with a `__del__` in the library table that is made only to be
// called on or passed on is therefore let go after that call; `__del__` does
// nothing where the call has kept the value.

/// The calls of a body whose arguments are let go, while they are lowered.
#[derive(Debug, Clone, Default)]
struct LettingGo {
    /// Where each of them is.
    calls: Vec<TextRange>,
    /// The values they make, by where the program makes each.
    made: HashMap<TextRange, MadeForCall>,
}

/// A value that is made for one call.
#[derive(Debug, Clone, Copy)]
struct MadeForCall {
    /// The variable that holds it until the call is done.
    local: smelt_hir::LocalId,
    /// Its type.
    ty: TypeId,
    /// What lets it go.
    ends: smelt_hir::PyLibraryFunction,
    /// Whether the call was lowered with it.
    is_held: bool,
}

impl ModuleBuilder<'_> {
    /// `call`, with the values made for it alone let go once it is done; `None`
    /// when it makes none of a class that acts then.
    ///
    /// Each stays where the program writes it, so the call is lowered as any other:
    /// its operands run in their order and take the types it expects of them.
    fn call_letting_go(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body, type_hint: Option<TypeId>) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if let Some(made) = self.scope.letting_go.made.remove(&call.range()) {
            return self.held_for_call(call, made, body, type_hint).map(Some);
        }
        if self.scope.letting_go.calls.contains(&call.range()) {
            return Ok(None);
        }
        let receiver = if let Expr::Attribute(method) = call.func.as_ref() { Some(method.value.as_ref()) } else { None };
        let given = call.arguments.args.iter().chain(call.arguments.keywords.iter().map(|keyword| &keyword.value));
        let found: Vec<_> = receiver.into_iter().chain(given).filter_map(|place| Some((place.range(), self.function_run_at_the_end(place, body)?))).collect();
        if found.is_empty() {
            return Ok(None);
        }
        let span = self.span(call.range());
        let block = body.push_block(span);
        for &(place, (ends, ty)) in &found {
            let local = body.push_local(self.synthetic_local("__smelt_made", ty, true, span));
            let pat = body.push_pattern(HirPattern::Binding(local));
            body.push_stmt_to_block(block, HirStmt::Let { pat, ty, value: None });
            self.scope.letting_go.made.insert(place, MadeForCall { local, ty, ends, is_held: false });
        }
        self.scope.letting_go.calls.push(call.range());
        let lowered = self.call_expression_with_hint(call, body, type_hint);
        self.scope.letting_go.calls.pop();
        let held: Vec<_> = found.iter().filter_map(|(place, _)| self.scope.letting_go.made.remove(place)).filter(|made| made.is_held).collect();
        let answer = lowered?;
        let ty = Self::expr_ty(body, answer);
        let answered = self.bind_temporary(answer, span, body, block);
        for made in held {
            let value = body.push_expr(HirExpr { kind: ExprKind::Local(made.local), ty: made.ty, span });
            let ended = self.library_method_op(made.ends, vec![value], span, body)?;
            body.push_stmt_to_block(block, HirStmt::Expr(ended));
        }
        let value = body.push_expr(HirExpr { kind: ExprKind::Local(answered), ty, span });
        Self::block_result(Some(block), value, body).map(Some)
    }

    /// The value `call` makes for the call around it, kept in the variable `made`
    /// names as well.
    fn held_for_call(&mut self, call: &ruff_python_ast::ExprCall, made: MadeForCall, body: &mut Body, type_hint: Option<TypeId>) -> Result<smelt_hir::ExprId, SmeltError> {
        let lowered = self.call_expression_with_hint(call, body, type_hint);
        // A call may lower an operand more than once, to know its type.
        self.scope.letting_go.made.insert(call.range(), MadeForCall { is_held: lowered.is_ok(), ..made });
        let value = lowered?;
        let span = self.span(call.range());
        let block = body.push_block(span);
        let target = body.push_expr(HirExpr { kind: ExprKind::Local(made.local), ty: made.ty, span });
        body.push_stmt_to_block(block, HirStmt::Assign { target, value });
        let read = body.push_expr(HirExpr { kind: ExprKind::Local(made.local), ty: made.ty, span });
        Self::block_result(Some(block), read, body)
    }

    /// The variable that holds `value` when it was made for a call, with what makes
    /// it moved to `block`: a second variable would keep it after the call.
    fn already_held(&self, value: smelt_hir::ExprId, body: &mut Body, block: smelt_hir::BlockId) -> Option<smelt_hir::LocalId> {
        let at = |index: u32| usize::try_from(index).ok();
        let ExprKind::Block(making) = body.exprs.get(at(value.0)?)?.kind else {
            return None;
        };
        let made = body.blocks.get(at(making.0)?)?;
        let ExprKind::Local(local) = body.exprs.get(at(made.tail?.0)?)?.kind else {
            return None;
        };
        if !self.scope.letting_go.made.values().any(|held| held.local == local) {
            return None;
        }
        let steps = made.stmts.clone();
        body.blocks.get_mut(at(block.0)?)?.stmts.extend(steps);
        Some(local)
    }

    /// The `__del__` of the value that `expr` makes, a call's answer that no name
    /// holds, and its type. A file that is only read does nothing the program sees at
    /// its end.
    fn function_run_at_the_end(&mut self, expr: &Expr, body: &Body) -> Option<(smelt_hir::PyLibraryFunction, TypeId)> {
        let Expr::Call(made) = expr else {
            return None;
        };
        let ty = self.static_receiver_type(expr, body)?;
        let class = self.library_class_of(ty)?;
        let ends = Self::library_members(class, "__del__").next()?;
        (!self.opens_to_read(made)).then_some((ends, ty))
    }

    /// Whether `call` is one of `open` whose mode is written, or left out, and
    /// lets the file only be read.
    fn opens_to_read(&self, call: &ruff_python_ast::ExprCall) -> bool {
        let is_function = self.library_function_name(&call.func).is_some_and(|name| name == "builtins.open");
        if !is_function && !matches!(call.func.as_ref(), Expr::Attribute(method) if method.attr.as_str() == "open") {
            return false;
        }
        let mode = call.arguments.find_argument_value("mode", usize::from(is_function));
        mode.is_none_or(|written| matches!(written, Expr::StringLiteral(text) if !text.value.to_str().contains(['w', 'a', 'x', '+'])))
    }
}
