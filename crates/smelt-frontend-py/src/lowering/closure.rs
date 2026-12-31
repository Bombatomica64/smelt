/// A Python lambda or single-`return` nested `def`, ready to become a closure.
struct PythonClosure<'a> {
    /// The closure's parameter types in order.
    params: &'a [TypeId],
    /// The source name each parameter is bound to, when the source names it.
    names: Vec<Option<&'a str>>,
    /// `*name` bound to the list of every parameter from `first` on.
    packed_rest: Option<PackedRest<'a>>,
    /// The expression the closure answers.
    body: &'a Expr,
    /// The declared return type, when one is known before the body is lowered.
    expected_return: Option<TypeId>,
    /// Source span of the whole closure.
    span: Span,
}

/// A `*name` parameter whose arguments arrive as separate closure parameters.
struct PackedRest<'a> {
    /// The source name of the packed list.
    name: &'a str,
    /// Index of the first closure parameter it collects.
    first: usize,
}

/// A lowered closure and the type it answers.
#[derive(Debug, Clone, Copy)]
struct LoweredClosure {
    /// HIR expression id of the closure value.
    expr: smelt_hir::ExprId,
    /// Return type of the closure.
    return_ty: TypeId,
}

/// Every name read inside an expression, in source order.
#[derive(Default)]
struct NamesRead<'a> {
    /// The names, first appearance first and each once.
    names: indexmap::IndexSet<&'a str>,
}

impl<'a> ruff_python_ast::visitor::Visitor<'a> for NamesRead<'a> {
    fn visit_expr(&mut self, expr: &'a Expr) {
        if let Expr::Name(name) = expr {
            self.names.insert(name.id.as_str());
        }
        ruff_python_ast::visitor::walk_expr(self, expr);
    }
}

impl ModuleBuilder<'_> {
    /// Lower a lambda against the parameter types its context supplies.
    ///
    /// A lambda carries no annotations, so `expected_param_tys` is the only
    /// source of its parameter types. `expected_return` is the context's declared
    /// return, the hint the body is lowered under when there is one.
    ///
    /// Positional parameters past the ones the context passes must all have
    /// defaults (`lambda x, i=i: x + i`, the idiom that freezes a loop
    /// variable): each default is evaluated once, when the lambda expression
    /// runs, into a fresh temporary the body captures under the parameter's
    /// name, which is what a call that never passes the argument sees.
    fn lambda_closure(
        &mut self,
        lambda: &ruff_python_ast::ExprLambda,
        expected_param_tys: &[TypeId],
        expected_return: Option<TypeId>,
        body: &mut Body,
    ) -> Result<LoweredClosure, SmeltError> {
        let span = self.span(lambda.range);
        let frozen: Vec<&ruff_python_ast::ParameterWithDefault> = lambda
            .parameters
            .as_ref()
            .map_or_default(|params| params.posonlyargs.iter().chain(&params.args).skip(expected_param_tys.len()).collect());
        if frozen.is_empty() || frozen.iter().any(|param| param.default.is_none()) {
            let closure = self.lambda_spec(lambda, expected_param_tys, expected_return)?;
            let lowered = self.python_closure(&closure, body)?;
            let expr = self.described_lambda(lambda, lowered.expr, &[], body)?;
            return Ok(LoweredClosure { expr, ..lowered });
        }
        let block = body.push_block(span);
        let mut shadowed = Vec::with_capacity(frozen.len());
        let mut held = Vec::with_capacity(frozen.len());
        for param in &frozen {
            let Some(default) = param.default.as_deref() else {
                continue;
            };
            let value = self.expression(default, body)?;
            let ty = Self::expr_ty(body, value);
            let name = param.parameter.name.as_str();
            // A temporary, not a Python variable: each evaluation of the
            // lambda freezes its own value (see `local_is_reassigned_around_capture`).
            let local = body.push_local(LocalDecl { name: None, ty, mutable: false, span });
            let pat = body.push_pattern(HirPattern::Binding(local));
            body.push_stmt_to_block(block, HirStmt::Let { pat, ty, value: Some(value) });
            held.push((name.to_owned(), local));
            shadowed.push((name.to_owned(), self.scope.locals.insert(name.to_owned(), local)));
        }
        let lowered = self
            .lambda_spec(lambda, expected_param_tys, expected_return)
            .and_then(|closure| self.python_closure(&closure, body))
            .and_then(|closure| Ok(LoweredClosure { expr: self.described_lambda(lambda, closure.expr, &held, body)?, ..closure }));
        // The temporaries are visible to the lambda body only.
        for (name, previous) in shadowed.into_iter().rev() {
            match previous {
                Some(local) => self.scope.locals.insert(name, local),
                None => self.scope.locals.remove(&name),
            };
        }
        let closure = lowered?;
        let block_index = usize::try_from(block.0).map_err(|error| SmeltError::unsupported(span, error.to_string()))?;
        body.blocks[block_index].tail = Some(closure.expr);
        let ty = Self::expr_ty(body, closure.expr);
        Ok(LoweredClosure { expr: body.push_expr(HirExpr { kind: ExprKind::Block(block), ty, span }), return_ty: closure.return_ty })
    }

    /// Record `name = lambda ...` as a lambda template when nothing else
    /// types its parameters: an unannotated binding of a lambda with plain
    /// positional parameters (no defaults, `*args` or `**kwargs`), to a name
    /// this scope binds exactly once and that is not a module global. Each
    /// call of the name lowers the lambda with the call's argument types
    /// (`lambda_template_call`), as `(lambda ...)(args)` does; the binding
    /// itself emits nothing, since creating a lambda has no effect. Answers
    /// whether the statement was recorded.
    fn record_lambda_template(&mut self, assign: &StmtAssign) -> bool {
        let [Expr::Name(target)] = assign.targets.as_slice() else {
            return false;
        };
        let Some(lambda) = assign.value.as_lambda_expr().cloned().or_else(|| self.operator_lambda(&assign.value)) else {
            return false;
        };
        let name = target.id.as_str();
        let single = if self.scope.is_module {
            self.module_single_binding.contains(name) && !self.items.contains_key(name)
        } else {
            self.scope.single_binding.contains(name)
        };
        if !Self::has_plain_parameters(&lambda) || !single || self.scope.locals.contains_key(name) || self.scope.globals.contains(name) {
            return false;
        }
        let free_names = Self::free_names_of(&lambda).into_iter().map(|read| {
            let local = self.scope.locals.get(&read).copied();
            (read, local)
        }).collect();
        self.scope.lambda_templates.insert(name.to_owned(), LambdaTemplate { lambda, free_names });
        true
    }

    /// Whether `lambda` takes positional parameters only, none with a default.
    fn has_plain_parameters(lambda: &ruff_python_ast::ExprLambda) -> bool {
        lambda.parameters.as_ref().is_none_or(|params| {
            params.vararg.is_none()
                && params.kwarg.is_none()
                && params.kwonlyargs.is_empty()
                && params.posonlyargs.iter().chain(&params.args).all(|param| param.default.is_none())
        })
    }

    /// The names the body of `lambda` reads that are not its parameters, each once.
    fn free_names_of(lambda: &ruff_python_ast::ExprLambda) -> Vec<String> {
        let params: HashSet<&str> = lambda
            .parameters
            .as_ref()
            .map_or_default(|params| params.posonlyargs.iter().chain(&params.args).map(|param| param.parameter.name.as_str()).collect());
        let mut reads = Vec::new();
        Self::collect_name_reads(&lambda.body, &mut reads);
        let mut free_names: Vec<String> = Vec::new();
        for read in reads {
            if !params.contains(read.as_str()) && !free_names.contains(&read) {
                free_names.push(read);
            }
        }
        free_names
    }

    /// The unannotated lambda that `name` is: one this scope binds, or one the
    /// module body does, read in a function.
    fn lambda_named(&self, name: &str) -> Option<LambdaTemplate> {
        if self.scope.locals.contains_key(name) {
            return None;
        }
        if let Some(template) = self.scope.lambda_templates.get(name) {
            return Some(template.clone());
        }
        if self.scope.is_module || self.items.contains_key(name) || !self.module_single_binding.contains(name) {
            return None;
        }
        let [value] = self.module_named_values.get(name)?.as_slice() else {
            return None;
        };
        let lambda = value.as_lambda_expr().cloned().or_else(|| self.operator_lambda(value)).filter(Self::has_plain_parameters)?;
        let free_names = Self::free_names_of(&lambda).into_iter().map(|read| (read, None)).collect();
        Some(LambdaTemplate { lambda, free_names })
    }

    /// Whether each name the body of `template` reads means here what it means
    /// where the lambda is written.
    fn reads_as_written(&self, template: &LambdaTemplate) -> bool {
        template.free_names.iter().all(|(name, local)| self.scope.locals.get(name).copied() == *local)
    }

    /// The names `expr` reads.
    fn collect_name_reads(expr: &Expr, reads: &mut Vec<String>) {
        /// Collects loaded names.
        struct Reads<'a>(&'a mut Vec<String>);
        impl<'b> ruff_python_ast::visitor::Visitor<'b> for Reads<'_> {
            fn visit_expr(&mut self, expr: &'b Expr) {
                if let Expr::Name(name) = expr {
                    self.0.push(name.id.as_str().to_owned());
                }
                ruff_python_ast::visitor::walk_expr(self, expr);
            }
        }
        ruff_python_ast::visitor::Visitor::visit_expr(&mut Reads(reads), expr);
    }

    /// `name(args)` where `name` is a lambda template of this scope: the
    /// lambda lowered with the arguments' types and called, as
    /// `(lambda ...)(args)` is (`immediate_lambda_call`). Its body reads
    /// enclosing variables at the call, which is when Python's closure reads
    /// them; a call where one of those names resolves to another variable
    /// than where the lambda was written is refused. `None` when the callee
    /// is not a template.
    fn lambda_template_call(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Name(callee) = call.func.as_ref() else {
            return Ok(None);
        };
        let Some(template) = self.lambda_named(callee.id.as_str()) else {
            return Ok(None);
        };
        let span = self.span(call.range());
        if !self.reads_as_written(&template) {
            return Err(SmeltError::unsupported(
                span,
                format!("`{}` is called where a name its body reads means another variable; annotate the lambda with `Callable[...]`", callee.id),
            ));
        }
        self.immediate_lambda_call(&template.lambda, call, body).map(Some)
    }

    /// Lower default expressions for a Python lambda parameter list.
    fn lambda_defaults(
        &mut self,
        lambda: &ruff_python_ast::ExprLambda,
        body: &mut Body,
    ) -> Result<Vec<Option<smelt_hir::ExprId>>, SmeltError> {
        let Some(params) = lambda.parameters.as_ref() else {
            return Ok(Vec::new());
        };
        params
            .posonlyargs
            .iter()
            .chain(&params.args)
            .map(|param| {
                param
                    .default
                    .as_ref()
                    .map(|default| self.expression(default, body))
                    .transpose()
            })
            .collect()
    }

    /// Bind a lambda's parameter list to the closure parameters it receives.
    fn lambda_spec<'a>(
        &self,
        lambda: &'a ruff_python_ast::ExprLambda,
        expected_param_tys: &'a [TypeId],
        expected_return: Option<TypeId>,
    ) -> Result<PythonClosure<'a>, SmeltError> {
        let span = self.span(lambda.range);
        let mut names = vec![None; expected_param_tys.len()];
        let mut packed_rest = None;
        if let Some(params) = lambda.parameters.as_ref() {
            if !params.kwonlyargs.is_empty() {
                return Err(SmeltError::unsupported(
                    span,
                    "keyword-only lambda parameters need callable keyword parameter modelling",
                ));
            }
            let positional = params.posonlyargs.iter().chain(&params.args);
            // Defaulted parameters past the passed ones are bound by
            // `lambda_closure`, not by the call.
            let positional_count = positional
                .clone()
                .enumerate()
                .take_while(|(index, param)| *index < expected_param_tys.len() || param.default.is_none())
                .count();
            if positional_count > expected_param_tys.len() {
                return Err(SmeltError::unsupported(
                    span,
                    "lambda parameter count does not match callback input",
                ));
            }
            for (slot, param) in names.iter_mut().zip(positional) {
                *slot = Some(param.parameter.name.as_str());
            }
            if let Some(kwarg) = &params.kwarg
                && let Some(slot) = names.last_mut()
            {
                *slot = Some(kwarg.name.as_str());
            }
            if let Some(vararg) = &params.vararg {
                let single_packed_list = Self::lambda_vararg_metadata(
                    lambda,
                    expected_param_tys,
                    &self.ctx.krate.types,
                )
                .is_some();
                if single_packed_list && positional_count == 0 {
                    names[0] = Some(vararg.name.as_str());
                } else {
                    packed_rest = Some(PackedRest {
                        name: vararg.name.as_str(),
                        first: positional_count,
                    });
                }
            }
        } else if !expected_param_tys.is_empty() {
            return Err(SmeltError::unsupported(
                span,
                "lambda parameter count does not match callback input",
            ));
        }
        Ok(PythonClosure {
            params: expected_param_tys,
            names,
            packed_rest,
            body: &lambda.body,
            expected_return,
            span,
        })
    }

    /// Lower a closure body through ordinary expression lowering.
    ///
    /// The closure gets its own [`Body`] and [`FnScope`]: parameters and the
    /// enclosing locals its body reads become closure locals, so every Python
    /// expression means inside a closure what it means anywhere else. A captured
    /// callable keeps its call-packing metadata, without defaults: those are
    /// expressions of the defining body.
    fn python_closure(
        &mut self,
        closure: &PythonClosure<'_>,
        body: &mut Body,
    ) -> Result<LoweredClosure, SmeltError> {
        let span = closure.span;
        let mut closure_body = Body::new(None, span);
        let mut locals = HashMap::new();
        let closure_params = self.closure_params(closure.params, &closure.names, &mut locals, &mut closure_body);
        if let Some(rest) = &closure.packed_rest {
            let local = self.packed_rest_local(rest, &closure_params, &mut closure_body, span);
            locals.insert(rest.name.to_owned(), local);
        }
        let mut captures = self.closure_captures(closure.body, &mut locals, &mut closure_body, body);
        let callbacks = self.captured_callbacks(&mut captures, &mut closure_body, body);
        let narrowed = self.captured_narrowings(&captures, body);
        let single_binding = self.closure_single_binding(closure.body, &closure.names);
        let value = self.with_fn_scope(FnKind::Sync, |this| {
            this.scope.locals = locals;
            this.scope.narrowed = narrowed;
            this.scope.single_binding = single_binding;
            this.scope.local_callbacks = callbacks;
            this.expression_with_hint(closure.body, &mut closure_body, closure.expected_return)
        })?;
        let is_read = closure.expected_return == Some(Self::expr_ty(&closure_body, value));
        let tail = if is_read { value } else { self.whole_tuple(value, &closure_body) };
        // A body of a narrower type than the callable's result returns it at
        // that result (`lambda: 1` for a `Callable[[], int | None]`).
        let answered = Self::expr_ty(&closure_body, tail);
        let (returned, return_ty) = match closure.expected_return {
            Some(expected) if expected != answered && self.is_value_of(answered, expected) => {
                let tail_span = Self::expr_span(&closure_body, tail);
                let numbers = self.at_dynamic_slot(tail, expected, &mut closure_body)?;
                let widened = HirExpr { kind: ExprKind::TypeAssert { value: numbers }, ty: expected, span: tail_span };
                (closure_body.push_expr(widened), expected)
            }
            _ => (tail, answered),
        };
        closure_body.blocks[0].tail = Some(returned);
        let body_id = self.ctx.krate.push_body(closure_body);
        let expr = self.closure_expression(closure_params, captures, (body_id, return_ty, false), body);
        self.name_closure(expr, "<lambda>", body);
        Ok(LoweredClosure { expr, return_ty })
    }

    /// Declare a closure's parameters in its body, each bound to its source
    /// name when it has one.
    fn closure_params(
        &mut self,
        types: &[TypeId],
        names: &[Option<&str>],
        locals: &mut HashMap<String, smelt_hir::LocalId>,
        closure_body: &mut Body,
    ) -> Vec<Param> {
        let span = closure_body.blocks[0].span;
        let mut params = Vec::with_capacity(types.len());
        for (index, (&ty, source_name)) in types.iter().zip(names).enumerate() {
            let name = self.intern_name(&source_name.map_or_else(|| format!("__callback_param_{index}"), str::to_owned));
            let local = closure_body.push_local(LocalDecl { name: Some(name), ty, mutable: false, span });
            closure_body.params.push(local);
            if let Some(source_name) = source_name {
                locals.insert((*source_name).to_owned(), local);
            }
            params.push(Param { name, local, ty, span });
        }
        params
    }

    /// The closure value of a lowered body, its result type and whether it is
    /// `async`.
    fn closure_expression(
        &mut self,
        params: Vec<Param>,
        captures: Vec<ClosureCapture>,
        (closure_body, return_ty, is_async): (smelt_hir::BodyId, TypeId, bool),
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let span = usize::try_from(closure_body.0).ok().and_then(|index| self.ctx.krate.bodies.get(index)).map_or(body.blocks[0].span, |lowered| lowered.blocks[0].span);
        let ty = self.intern_type(Type::Function(FunctionType {
is_async,
..FunctionType::new(params.iter().map(|param| param.ty).collect(), return_ty)
}));
        body.push_expr(HirExpr {
            kind: ExprKind::Closure(smelt_hir::ClosureExpr {
                params,
                rest: None,
                required_params: None,
                return_ty,
                captures,
                body: closure_body,
                name: None,
                length: None,
                function_item: None,
                this_binding: smelt_hir::ClosureThis::Own,
                span,
            }),
            ty,
            span,
        })
    }

    /// Give the closure `expr` its `__name__`.
    fn name_closure(&mut self, expr: smelt_hir::ExprId, name: &str, body: &mut Body) {
        let symbol = self.intern_name(name);
        let index = usize::try_from(expr.0).unwrap_or(usize::MAX);
        if let Some(ExprKind::Closure(closure)) = body.exprs.get_mut(index).map(|value| &mut value.kind) {
            closure.name = Some(symbol);
        }
    }

    /// How calls pack for the callables a closure captures. A default is a
    /// literal, or the local that holds the value it had at the `def`, which
    /// the closure captures too.
    fn captured_callbacks(&mut self, captures: &mut Vec<ClosureCapture>, closure_body: &mut Body, body: &Body) -> HashMap<String, LocalCallback> {
        let mut callbacks = self.scope.local_callbacks.clone();
        let kept = captures.iter().filter_map(|capture| self.ctx.krate.symbols.get(capture.symbol)).map(str::to_owned).collect::<HashSet<_>>();
        callbacks.retain(|name, _| kept.contains(name) || name == DESCRIBED_FUNCTION);
        for default in callbacks.values_mut().flat_map(|callback| &mut callback.defaults) {
            let Some(value) = default.and_then(|id| body.exprs.get(usize::try_from(id.0).ok()?)).cloned() else {
                continue;
            };
            *default = match value.kind {
                ExprKind::Literal(_) => Some(closure_body.push_expr(value)),
                ExprKind::Local(source) => {
                    let local = self.capture_local(source, captures, closure_body, body);
                    Some(closure_body.push_expr(HirExpr { kind: ExprKind::Local(local), ..value }))
                }
                _ => None,
            };
        }
        callbacks
    }

    /// The names a closure's expression can test: its parameters, and what the
    /// enclosing function binds once. An expression stores only through `:=`.
    fn closure_single_binding(&self, expr: &Expr, params: &[Option<&str>]) -> HashSet<String> {
        if ruff_python_ast::helpers::any_over_expr(expr, Expr::is_named_expr) {
            return HashSet::new();
        }
        let own = params.iter().flatten().map(|name| (*name).to_owned());
        self.scope.single_binding.iter().cloned().chain(own).collect()
    }

    /// Declare the list a `*name` binds and fill it from its closure parameters.
    fn packed_rest_local(
        &mut self,
        rest: &PackedRest<'_>,
        params: &[Param],
        closure_body: &mut Body,
        span: Span,
    ) -> smelt_hir::LocalId {
        let packed = params.get(rest.first..).unwrap_or_default();
        let item_ty = packed.first().map_or_else(
            || self.erase(smelt_hir::ErasureReason::MissingAnnotation, span, "*args"),
            |param| param.ty,
        );
        let list_ty = self.intern_type(Type::List(item_ty));
        let items = packed
            .iter()
            .map(|param| {
                closure_body.push_expr(HirExpr {
                    kind: ExprKind::Local(param.local),
                    ty: param.ty,
                    span,
                })
            })
            .collect();
        let list = closure_body.push_expr(HirExpr {
            kind: ExprKind::ListLit(items),
            ty: list_ty,
            span,
        });
        let value = self.tuple_of_items(list, closure_body);
        let tuple_ty = Self::expr_ty(closure_body, value);
        let name = self.intern_name(rest.name);
        let local = closure_body.push_local(LocalDecl {
            name: Some(name),
            ty: tuple_ty,
            mutable: false,
            span,
        });
        let pat = closure_body.push_pattern(HirPattern::Binding(local));
        let root = closure_body.root;
        closure_body.push_stmt_to_block(root, HirStmt::Let { pat, ty: tuple_ty, value: Some(value) });
        local
    }

    /// Capture each enclosing local the closure body reads, first read first.
    ///
    /// A name already in `locals` is a parameter and shadows the enclosing one.
    /// A capture is by reference: Python closures see later writes to the
    /// enclosing variable.
    fn closure_captures(
        &mut self,
        closure_expr: &Expr,
        locals: &mut HashMap<String, smelt_hir::LocalId>,
        closure_body: &mut Body,
        body: &Body,
    ) -> Vec<ClosureCapture> {
        use ruff_python_ast::visitor::Visitor as _;
        let mut read = NamesRead::default();
        read.visit_expr(closure_expr);
        self.captures_of_names(read.names, locals, closure_body, body)
    }

    /// Capture, by reference, each of `names` that is a local of the
    /// enclosing scope and not already in `locals` (a parameter or a name the
    /// closure binds itself, which shadows it), in the order given.
    fn captures_of_names<'n>(
        &mut self,
        names: impl IntoIterator<Item = &'n str>,
        locals: &mut HashMap<String, smelt_hir::LocalId>,
        closure_body: &mut Body,
        body: &Body,
    ) -> Vec<ClosureCapture> {
        let mut captures = Vec::new();
        for name in names {
            if locals.contains_key(name) {
                continue;
            }
            let Some(&source_local) = self.scope.locals.get(name) else {
                continue;
            };
            let body_local = self.capture_local(source_local, &mut captures, closure_body, body);
            locals.insert(name.to_owned(), body_local);
        }
        captures
    }

    /// Capture the enclosing local `source` by reference: the closure's own
    /// local for it, which is new unless the closure has it already.
    fn capture_local(&mut self, source: smelt_hir::LocalId, captures: &mut Vec<ClosureCapture>, closure_body: &mut Body, body: &Body) -> smelt_hir::LocalId {
        if let Some(known) = captures.iter().find(|capture| capture.source_local == source).and_then(|capture| capture.body_local) {
            return known;
        }
        let ty = Self::local_ty(body, source);
        let decl = usize::try_from(source.0).ok().and_then(|index| body.locals.get(index));
        let span = decl.map_or(closure_body.blocks[0].span, |found| found.span);
        let symbol = decl.and_then(|found| found.name).unwrap_or_else(|| self.intern_name("__smelt_captured"));
        let local = closure_body.push_local(LocalDecl { name: Some(symbol), ty, mutable: false, span });
        captures.push(ClosureCapture { source_local: source, body_local: Some(local), symbol, ty, mode: CaptureMode::ByRef });
        local
    }
}
