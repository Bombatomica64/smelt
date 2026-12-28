// The end of a value that acts when the last name of it goes.
//
// `open(path, "w").write(text)` leaves no name for the file, so CPython closes it,
// and writes what waits in it, as soon as the call is done. A Rust local lives to
// the end of its function, which is too late for the `open(path)` that follows. A
// value of a class with a `__del__` in the library table that is made only to be
// called on or passed on is therefore let go after that call; `__del__` does
// nothing where the call has kept the value.

impl ModuleBuilder<'_> {
    /// `call`, with the values made for it alone let go once it is done; `None`
    /// when it makes none of a class that acts then.
    fn call_letting_go(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body, type_hint: Option<TypeId>) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let mut named = call.clone();
        let mut places: Vec<&mut Expr> = Vec::new();
        if let Expr::Attribute(method) = named.func.as_mut() {
            places.push(&mut method.value);
        }
        places.extend(named.arguments.args.iter_mut());
        places.extend(named.arguments.keywords.iter_mut().map(|keyword| &mut keyword.value));
        places.sort_by_key(|place| place.range().start());
        let made: Vec<_> = places.iter().map(|place| self.function_run_at_the_end(place, body)).collect();
        let Some(last) = made.iter().rposition(Option::is_some) else {
            return Ok(None);
        };
        // What is written before the value still runs before it.
        let mut first = Vec::new();
        for (at, (place, ends)) in places.into_iter().zip(made).take(last.saturating_add(1)).enumerate() {
            if ends.is_some() || makes_a_call(place) {
                let name = format!("__smelt_made_{at}");
                let read = Expr::Name(ruff_python_ast::ExprName {
                    node_index: ruff_python_ast::AtomicNodeIndex::default(),
                    range: place.range(),
                    id: name.as_str().into(),
                    ctx: ruff_python_ast::ExprContext::Load,
                });
                first.push((name, std::mem::replace(place, read), ends));
            }
        }
        let span = self.span(call.range());
        let block = body.push_block(span);
        self.with_block_scope(|this| {
            let mut held = Vec::new();
            for (name, written, ends) in first {
                let value = this.expression(&written, body)?;
                let local = this.bind_temporary(value, span, body, block);
                let ty = Self::expr_ty(body, value);
                this.scope.locals.insert(name, local);
                held.extend(ends.map(|function| (function, local, ty)));
            }
            let answer = this.call_expression_with_hint(&named, body, type_hint)?;
            let ty = Self::expr_ty(body, answer);
            let answered = this.bind_temporary(answer, span, body, block);
            for (function, local, held_ty) in held {
                let value = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty: held_ty, span });
                let ended = this.library_method_op(function, vec![value], span, body)?;
                body.push_stmt_to_block(block, HirStmt::Expr(ended));
            }
            let value = body.push_expr(HirExpr { kind: ExprKind::Local(answered), ty, span });
            Self::block_result(Some(block), value, body).map(Some)
        })
    }

    /// The `__del__` of the value that `expr` makes, a call's answer that no name
    /// holds. A file that is only read does nothing the program sees at its end.
    fn function_run_at_the_end(&mut self, expr: &Expr, body: &Body) -> Option<smelt_hir::PyLibraryFunction> {
        let Expr::Call(made) = expr else {
            return None;
        };
        let ty = self.static_receiver_type(expr, body)?;
        let class = self.library_class_of(ty)?;
        let ends = Self::library_members(class, "__del__").next()?;
        (!self.opens_to_read(made)).then_some(ends)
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

/// Whether evaluating `expr` calls something.
fn makes_a_call(expr: &Expr) -> bool {
    ruff_python_ast::helpers::any_over_expr(expr, |part| matches!(part, Expr::Call(_)))
}
