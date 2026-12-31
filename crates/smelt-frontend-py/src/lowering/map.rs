impl ModuleBuilder<'_> {
    /// Lower supported Python dictionary projection calls into HIR map operations.
    fn dict_projection_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Attribute(attr) = call.func.as_ref() else {
            return Ok(None);
        };
        let (op, view) = match attr.attr.as_str() {
            "keys" => (DictProjectionOp::Keys, View::Keys),
            "values" => (DictProjectionOp::Values, View::Values),
            "items" => (DictProjectionOp::Entries, View::Items),
            _ => return Ok(None),
        };
        let span = self.span(call.range());
        if !call.arguments.args.is_empty() {
            return Err(SmeltError::unsupported(
                span,
                "dict keys/values/items methods require no arguments",
            ));
        }
        let dict = self.expression(&attr.value, body)?;
        let dict_ty = Self::expr_ty(body, dict);
        let Some(Type::Dict(key_type, value_type)) = self.ctx.krate.types.get(dict_ty) else {
            return Err(SmeltError::unsupported(
                span,
                "dict keys/values/items methods require a dict receiver",
            ));
        };
        let key_ty = *key_type;
        let value_ty = *value_type;
        let ty = match op {
            // Neither is reachable from a Python mapping method: the own-key
            // projection exists only for the JavaScript `Reflect.ownKeys` static.
            DictProjectionOp::FromEntries
            | DictProjectionOp::OwnKeys
            | DictProjectionOp::OwnNames => return Ok(None),
            DictProjectionOp::Keys | DictProjectionOp::ForInKeys => self.intern_type(Type::List(key_ty)),
            // A symbol-keyed property list holds symbol VALUES, not their
            // descriptions: the property key an erased record stores is
            // `__smelt_symbol:<description>`, so handing back the bare
            // description made `source[sym]` miss and `target[sym] = v` write a
            // plain string key. `Type::Unknown` is the representation a symbol
            // already has everywhere else (`Literal::Symbol` ->
            // `SmeltUnknown::Symbol`), and the dynamic index paths map that tag
            // back to the prefixed key. Interned only on this arm — interning
            // `Unknown`/`List<Unknown>` for every projection would change which
            // record backing the other arms pick.
            DictProjectionOp::Symbols => {
                let symbol_key_ty =
                    self.erase(smelt_hir::ErasureReason::UnmodeledType, span, "symbol key");
                self.intern_type(Type::List(symbol_key_ty))
            }
            DictProjectionOp::Values => self.intern_type(Type::List(value_ty)),
            DictProjectionOp::Entries => {
                let entry_ty = self.intern_type(Type::Tuple(vec![key_ty, value_ty]));
                self.intern_type(Type::List(entry_ty))
            }
        };
        if let Some(&Type::List(item)) = self.ctx.krate.types.get(ty) {
            self.push_view((view, item), dict, span, body);
        }
        Ok(Some(body.push_expr(HirExpr {
            kind: ExprKind::DictProjection { op, dict },
            ty,
            span,
        })))
    }

    /// Lower direct Python `requests.get(url)` calls to response text.
    fn requests_get_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if self.stdlib_call_rule(call) != Some(RuleId::PyRequestsGet) {
            return Ok(None);
        }
        let span = self.span(call.range());
        let [url_expr] = call.arguments.args.as_ref() else {
            return Err(SmeltError::unsupported(
                span,
                "requests.get() supports exactly one string URL argument",
            ));
        };
        let url = self.expression(url_expr, body)?;
        if self.ctx.krate.types.get(Self::expr_ty(body, url)) != Some(&Type::PyStr) {
            return Err(SmeltError::unsupported(
                span,
                "requests.get() requires a str URL argument",
            ));
        }
        let ty = self.intern_type(Type::PyStr);
        Ok(Some(body.push_expr(HirExpr {
            kind: ExprKind::HttpGetText { url },
            ty,
            span,
        })))
    }

    /// Returns true when Python `len(...)` can lower directly to Rust `.len()`.
    fn supports_stdlib_len(&self, ty: TypeId) -> bool {
        matches!(
            self.ctx.krate.types.get(ty),
            Some(Type::List(_) | Type::Dict(_, _) | Type::Set(_) | Type::Tuple(_) | Type::PyStr)
        )
    }

    /// `len(operand)`, of the member it holds where that is a union.
    fn len_of(&mut self, measured: smelt_hir::ExprId, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let bound = self.at_value_bound(measured, body);
        let has_own = self.class_method_dispatch(Self::expr_ty(body, bound), "__len__").is_some();
        let operand = if has_own { bound } else { self.member_text(bound, body) };
        if let Some(count) = self.measured_by_argument(smelt_hir::PyValueMeasure::Len, operand, span, body) {
            return Ok(count);
        }
        if let Some(count) = self.named_tuple_len(operand, span, body) {
            return Ok(count);
        }
        if let Some(value) = self.py_collection_len(operand, span, body) {
            let ty = self.intern_type(Type::PyInt);
            return Ok(body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value }, ty, span }));
        }
        let operand_ty = Self::expr_ty(body, operand);
        if matches!(self.ctx.krate.types.get(operand_ty), Some(Type::Union(_))) {
            return self.union_member_dispatch(operand, span, body, |this, member, inner| {
                let items = this.items_view(member, None, inner);
                this.len_of(items, span, inner)
            });
        }
        if self.is_python_value(operand_ty) {
            // What it holds when it runs answers, by a method the program may
            // write, or raises Python's `TypeError`.
            self.program_code_ran();
            let ty = self.intern_type(Type::PyInt);
            return Ok(body.push_expr(HirExpr { kind: ExprKind::PyValueMeasured { measure: smelt_hir::PyValueMeasure::Len, value: operand }, ty, span }));
        }
        if let Some(count) = self.library_special_method(operand, "__len__", body)? {
            return Ok(count);
        }
        if self.class_method_dispatch(operand_ty, "__len__").is_some() {
            return self.protocol_method_expr(ProtocolMethodCall { receiver: operand, method: "__len__".to_owned(), args: Vec::new() }, body);
        }
        if self.is_protocol_value(operand_ty) {
            let object = self.whole_object(operand, body);
            return self.len_of(object, span, body);
        }
        if !self.supports_stdlib_len(operand_ty) {
            return Err(SmeltError::unsupported(
                span,
                "len() is only supported for list, dict, set, tuple, and str values",
            ));
        }
        Ok(self.machine_int_as_py_int(ExprKind::Len { operand }, span, body))
    }

    /// Lower supported `asyncio.*` calls into shared async runtime operations.
    fn asyncio_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Attribute(attr) = call.func.as_ref() else {
            return Ok(None);
        };
        let Expr::Name(module) = attr.value.as_ref() else {
            return Ok(None);
        };
        // The name must denote the `asyncio` module (`import asyncio`, or
        // `import asyncio as aio`), not whatever a program binds under it.
        if !self.name_denotes_module(module.id.as_str(), "asyncio") {
            return Ok(None);
        }

        let span = self.span(call.range());
        match classify_asyncio_attr(attr.attr.as_str()) {
            AsyncioApi::Gather => self.asyncio_gather_expression(call, span, body).map(Some),
            AsyncioApi::Sleep => {
                let ([duration_expr], []) = (call.arguments.args.as_ref(), call.arguments.keywords.as_ref()) else {
                    return Err(SmeltError::unsupported(
                        span,
                        "asyncio.sleep requires exactly one duration argument",
                    ));
                };
                let given = self.expression(duration_expr, body)?;
                // The runtime's clock counts in `float`s; an `int` duration
                // converts as `float(n)` does.
                let duration = self.promote_int_to_float(given, body);
                let none_ty = self.intern_type(Type::UNDEFINED);
                let ty = self.intern_type(Type::Future(none_ty));
                Ok(Some(body.push_expr(HirExpr { kind: ExprKind::AsyncOp { op: AsyncOp::PySleep, args: vec![duration] }, ty, span })))
            }
            AsyncioApi::CreateTask => {
                let ([future_expr], []) = (call.arguments.args.as_ref(), call.arguments.keywords.as_ref()) else {
                    return Err(SmeltError::unsupported(
                        span,
                        "asyncio.create_task requires exactly one awaitable argument",
                    ));
                };
                let future = self.expression(future_expr, body)?;
                let ty = Self::expr_ty(body, future);
                self.future_inner_type(ty)
                    .ok_or_else(|| SmeltError::unsupported(span, "asyncio.create_task argument must be awaitable"))?;
                Ok(Some(body.push_expr(HirExpr { kind: ExprKind::AsyncOp { op: AsyncOp::CreateTask, args: vec![future] }, ty, span })))
            }
            AsyncioApi::WaitFor => self.asyncio_wait_for_expression(call, span, body).map(Some),
            AsyncioApi::Run => self.asyncio_run_expression(call, span, body).map(Some),
            AsyncioApi::Queue | AsyncioApi::Lock => {
                Err(SmeltError::unsupported(
                    span,
                    format!(
                        "asyncio.{} needs runtime object support and is not lowered in this slice",
                        attr.attr
                    ),
                ))
            }
            AsyncioApi::LowerLevelLoop => Err(SmeltError::unsupported(
                span,
                format!(
                    "asyncio.{} is a lower-level event-loop API and is not supported",
                    attr.attr
                ),
            )),
            AsyncioApi::Unknown => Err(SmeltError::unsupported(
                span,
                format!("asyncio.{} is not lowered yet", attr.attr),
            )),
        }
    }

    /// Resolve a name to a local variable or module-level item.
    fn identifier_expression(
        &mut self,
        name: &str,
        range: TextRange,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(range);

        if self.scope.lambda_templates.contains_key(name) && !self.scope.locals.contains_key(name) {
            return Err(SmeltError::unsupported(
                span,
                format!("`{name}` is an unannotated lambda, typed only where it is called; annotate it with `Callable[...]` to use it as a value"),
            ));
        }
        if self.scope.partials.contains_key(name) && !self.scope.locals.contains_key(name) {
            return Err(SmeltError::unsupported(
                span,
                format!("`{name}` is a partial whose remaining parameters can only be passed by keyword (or whose function is generic); it can be called but not used as a value"),
            ));
        }
        if let Some(&local) = self.scope.locals.get(name) {
            let read = match self.readable_narrowing(local, body) {
                Some(narrowed) => self.narrowed_local_read(local, narrowed, span, body),
                None => body.push_expr(HirExpr {
                    kind: ExprKind::Local(local),
                    ty: Self::local_ty(body, local),
                    span,
                }),
            };
            return Ok(if self.operand_names.contains(&range) { self.tested_read(read, body) } else { read });
        }

        if let Some(class) = self.exception_class_value(name, span, body) {
            return Ok(class);
        }

        if let Some(&item_id) = self.items.get(name) {
            if let Some(expr) = self.narrowed_global_read(name, span, body) {
                return Ok(expr);
            }
            if let Some(expr) = self.const_item_expression(item_id, body, span)? {
                return Ok(expr);
            }
            let ty = self.item_expr_type(item_id);
            return Ok(body.push_expr(HirExpr {
                kind: ExprKind::Item(item_id, smelt_hir::TypeArguments::NOT_ASKED),
                ty,
                span,
            }));
        }

        if name == "__doc__" && self.module_doc.is_none() {
            let ty = self.intern_type(Type::UNDEFINED);
            return Ok(body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty, span }));
        }
        if let Some(value) = self.module_dunder_value(name) {
            let ty = self.intern_type(Type::PyStr);
            return Ok(body.push_expr(HirExpr {
                kind: ExprKind::Literal(Literal::String(value)),
                ty,
                span,
            }));
        }

        if name == "NotImplemented" {
            return Ok(self.not_implemented(span, body));
        }
        if self.is_failed_name(name) {
            return Err(SmeltError::cascade(span, name));
        }
        Err(SmeltError::unsupported(
            span,
            format!("unresolved name '{name}'"),
        ))
    }

    /// The `__name__` of this module.
    fn module_name(&self) -> String {
        if self.is_entry {
            return "__main__".to_owned();
        }
        self.program_module_name().unwrap_or_else(|| module_name_from_path(&self.path))
    }

    /// The name by which the program imports this module; `None` for a file
    /// lowered by itself.
    fn program_module_name(&self) -> Option<String> {
        self.ctx.program_classes.module_names.get(&self.path).cloned()
    }

    /// Return the source-level value for supported module dunder variables.
    fn module_dunder_value(&self, name: &str) -> Option<String> {
        match name {
            "__file__" => Some(self.path.clone()),
            "__doc__" => self.module_doc.clone(),
            "__name__" => Some(self.module_name()),
            _ => None,
        }
    }

    /// Lower `asyncio.gather(*futures)`. Its answer is a list; futures that
    /// answer different types give a tuple, since no list type holds them. With
    /// `return_exceptions=True` each answer may be an exception.
    fn asyncio_gather_expression(&mut self, call: &ruff_python_ast::ExprCall, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let op = match call.arguments.keywords.as_ref() {
            [] => AsyncOp::PyGather,
            [ruff_python_ast::Keyword { arg: Some(name), value: Expr::BooleanLiteral(given), .. }] if name.as_str() == "return_exceptions" => {
                if given.value { AsyncOp::PyGatherSettled } else { AsyncOp::PyGather }
            }
            _ => return Err(SmeltError::unsupported(span, "asyncio.gather takes no keyword argument but return_exceptions=True or False")),
        };
        let awaitable = || SmeltError::unsupported(span, "asyncio.gather arguments must be awaitable");
        let answer = |this: &mut Self, future: TypeId| {
            let inner = this.future_inner_type(future).ok_or_else(awaitable)?;
            if op == AsyncOp::PyGatherSettled {
                let exception = this.py_exception_type();
                return this.union_from_types(vec![inner, exception], span);
            }
            Ok(inner)
        };
        let (args, output) = if let [Expr::Starred(packed)] = call.arguments.args.as_ref() {
            let futures = self.expression(&packed.value, body)?;
            let Some(&Type::List(future)) = self.ctx.krate.types.get(Self::expr_ty(body, futures)) else {
                return Err(SmeltError::unsupported(span, "asyncio.gather(*futures) needs a list of awaitables"));
            };
            let item = answer(self, future)?;
            (vec![futures], Type::List(item))
        } else {
            let args = call.arguments.args.iter().map(|arg| self.expression(arg, body)).collect::<Result<Vec<_>, _>>()?;
            let items = args.iter().map(|arg| answer(self, Self::expr_ty(body, *arg))).collect::<Result<Vec<_>, _>>()?;
            let output = match items.as_slice() {
                [first, rest @ ..] if rest.iter().all(|item| item == first) => Type::List(*first),
                _ => Type::Tuple(items),
            };
            (args, output)
        };
        let output_ty = self.intern_type(output);
        let ty = self.intern_type(Type::Future(output_ty));
        Ok(body.push_expr(HirExpr { kind: ExprKind::AsyncOp { op, args }, ty, span }))
    }

    /// Lower `asyncio.wait_for(future, timeout)`, `timeout` a number of seconds
    /// or `None`.
    fn asyncio_wait_for_expression(&mut self, call: &ruff_python_ast::ExprCall, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let (future_expr, timeout_expr) = match (call.arguments.args.as_ref(), call.arguments.keywords.as_ref()) {
            ([future, timeout], []) => (future, timeout),
            ([future], [ruff_python_ast::Keyword { arg: Some(name), value, .. }]) if name.as_str() == "timeout" => (future, value),
            _ => return Err(SmeltError::unsupported(span, "asyncio.wait_for requires an awaitable and timeout")),
        };
        let future = self.expression(future_expr, body)?;
        let ty = Self::expr_ty(body, future);
        self.future_inner_type(ty)
            .ok_or_else(|| SmeltError::unsupported(span, "asyncio.wait_for first argument must be awaitable"))?;
        let float_ty = self.intern_type(Type::Float);
        let slot = self.intern_type(Type::Optional(float_ty, smelt_hir::Absence::Undefined));
        let given = self.expression_with_hint(timeout_expr, body, Some(slot))?;
        if !self.is_value_of(Self::expr_ty(body, given), slot) {
            return Err(SmeltError::unsupported(self.span(timeout_expr.range()), "the timeout of asyncio.wait_for must be a number of seconds or None"));
        }
        let timeout = self.float_at_slot(given, slot, body)?;
        Ok(body.push_expr(HirExpr { kind: ExprKind::AsyncOp { op: AsyncOp::WaitFor, args: vec![future, timeout] }, ty, span }))
    }

    /// Lower `asyncio.run(coroutine)` at module level, which makes the module
    /// body the program's async entry point.
    ///
    /// Inside a function the call would start a second event loop, which a
    /// program run from `asyncio.run` cannot do either, so it is rejected
    /// there.
    fn asyncio_run_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if self.scope.kind != FnKind::Module {
            return Err(SmeltError::unsupported(
                span,
                "asyncio.run is only supported at module level",
            ));
        }
        let [coroutine_expr] = call.arguments.args.as_ref() else {
            return Err(SmeltError::unsupported(
                span,
                "asyncio.run requires exactly one coroutine argument",
            ));
        };
        if !call.arguments.keywords.is_empty() {
            return Err(SmeltError::unsupported(span, "asyncio.run keyword arguments are not supported"));
        }
        let coroutine = self.expression(coroutine_expr, body)?;
        let ty = self
            .future_inner_type(Self::expr_ty(body, coroutine))
            .ok_or_else(|| SmeltError::unsupported(span, "asyncio.run requires a coroutine argument"))?;
        self.module_awaits = true;
        let ended = self.intern_type(Type::Future(ty));
        let run = body.push_expr(HirExpr { kind: ExprKind::AsyncOp { op: AsyncOp::PyRun, args: vec![coroutine] }, ty: ended, span });
        Ok(body.push_expr(HirExpr { kind: ExprKind::Await(run), ty, span }))
    }

    // Member lowering continues in `member.rs`.
}

/// Classification for an `asyncio.<name>` call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AsyncioApi {
    /// `asyncio.create_task`.
    CreateTask,
    /// `asyncio.gather`.
    Gather,
    /// `asyncio.run`.
    Run,
    /// `asyncio.sleep`.
    Sleep,
    /// `asyncio.wait_for`.
    WaitFor,
    /// `asyncio.Queue`.
    Queue,
    /// `asyncio.Lock`.
    Lock,
    /// Lower-level event-loop API rejected in the first async slice.
    LowerLevelLoop,
    /// Unknown `asyncio` API.
    Unknown,
}

/// Classify an attribute name from `asyncio.<name>`.
fn classify_asyncio_attr(name: &str) -> AsyncioApi {
    match name {
        "create_task" => AsyncioApi::CreateTask,
        "gather" => AsyncioApi::Gather,
        "run" => AsyncioApi::Run,
        "sleep" => AsyncioApi::Sleep,
        "wait_for" => AsyncioApi::WaitFor,
        "Queue" => AsyncioApi::Queue,
        "Lock" => AsyncioApi::Lock,
        "get_event_loop" | "get_running_loop" | "call_soon" => AsyncioApi::LowerLevelLoop,
        _ => AsyncioApi::Unknown,
    }
}
