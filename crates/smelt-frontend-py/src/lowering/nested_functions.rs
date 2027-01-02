// Functions declared inside a function: `def`s that become local closures.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// The body is lowered as that of any function, in its own `Body`. Each local
// of the enclosing function it reads is captured by reference: Python's
// closures share the variable, so both sides see the other's later stores. A
// name the body stores to is its own local, unless it is declared `nonlocal`.
//
// The closure's local is declared before its body is lowered, so a body that
// names its own function captures it and calls itself.

/// What a nested `def` takes, as the enclosing body holds it.
struct NestedSignature<'a> {
    /// The type of each parameter, the packed ones as a list and a dict.
    params: Vec<TypeId>,
    /// The name of each.
    names: Vec<Option<&'a str>>,
    /// How its calls are packed.
    callback: LocalCallback,
}

/// What a nested `def` answers.
struct NestedResult {
    /// The type of the values its `return`s give.
    returned: TypeId,
    /// The type of a call: `returned`, or a future of it.
    answered: TypeId,
    /// The parts of its type when it is a generator function.
    generator: Option<GeneratorScope>,
    /// Whether it is an `async def`.
    is_async: bool,
}

/// The names a function's body reads from the scopes around it, or stores to
/// there as `nonlocal`.
#[derive(Default)]
struct FreeNames<'a> {
    /// The names read, first appearance first.
    read: indexmap::IndexSet<&'a str>,
}

impl<'a> FreeNames<'a> {
    /// The free names of a function with `parameters` and the body `stmts`.
    fn of(parameters: &'a ruff_python_ast::Parameters, stmts: &'a [Stmt]) -> indexmap::IndexSet<&'a str> {
        use ruff_python_ast::visitor::Visitor as _;
        let mut names = Self::default();
        names.visit_body(stmts);
        let (stored, declared) = ModuleBuilder::own_name_stores(stmts);
        names.read.extend(declared.iter().copied().filter(|name| stored.contains_key(name)));
        names.read.retain(|name| declared.contains(name) || !stored.contains_key(name) && !parameters.includes(name));
        names.read
    }

    /// Add the names that the comprehension `expr`, of `generators`, reads and does not bind.
    fn comprehension(&mut self, expr: &'a Expr, generators: &'a [ruff_python_ast::Comprehension]) {
        use ruff_python_ast::visitor::Visitor as _;
        let (mut inner, bound) = (Self::default(), comprehension_names(generators));
        ruff_python_ast::visitor::walk_expr(&mut inner, expr);
        self.read.extend(inner.read.into_iter().filter(|name| !bound.contains(name)));
        // The first iterable is read outside: `[row for row in row]`.
        generators.iter().take(1).for_each(|generator| self.visit_expr(&generator.iter));
    }
}

impl<'a> ruff_python_ast::visitor::Visitor<'a> for FreeNames<'a> {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        if let Stmt::FunctionDef(function) = stmt {
            let defaults = function.parameters.iter_non_variadic_params().filter_map(|param| param.default.as_deref());
            defaults.for_each(|default| self.visit_expr(default));
            function.decorator_list.iter().for_each(|decorator| self.visit_expr(&decorator.expression));
            self.read.extend(Self::of(&function.parameters, &function.body));
        } else {
            // `size += 1` reads it too.
            if let Stmt::AugAssign(update) = stmt {
                self.read.extend(expr_simple_name(&update.target));
            }
            ruff_python_ast::visitor::walk_stmt(self, stmt);
        }
    }

    fn visit_expr(&mut self, expr: &'a Expr) {
        match expr {
            Expr::Name(name) if name.ctx.is_store() => {}
            Expr::Name(name) => {
                self.read.insert(name.id.as_str());
            }
            Expr::Lambda(lambda) => {
                let (mut inner, parameters) = (Self::default(), lambda.parameters.as_deref());
                parameters.into_iter().flat_map(|all| all.iter_non_variadic_params()).filter_map(|param| param.default.as_deref()).for_each(|default| self.visit_expr(default));
                inner.visit_expr(&lambda.body);
                self.read.extend(inner.read.into_iter().filter(|name| !parameters.is_some_and(|all| all.includes(name))));
            }
            Expr::ListComp(listed) => self.comprehension(expr, &listed.generators),
            Expr::SetComp(made) => self.comprehension(expr, &made.generators),
            Expr::DictComp(made) => self.comprehension(expr, &made.generators),
            Expr::Generator(made) => self.comprehension(expr, &made.generators),
            _ => ruff_python_ast::visitor::walk_expr(self, expr),
        }
    }
}

/// The names that a comprehension of `generators` binds.
fn comprehension_names(generators: &[ruff_python_ast::Comprehension]) -> Vec<&str> {
    let mut names = Vec::new();
    for generator in generators {
        take_names(&generator.target, &mut names);
    }
    names
}

/// The functions that the statements of a body define, its blocks included, each with
/// whether anything before its `def` names it.
#[derive(Default)]
struct Definitions<'a> {
    /// The names read so far.
    before: FreeNames<'a>,
    /// The functions, in source order.
    functions: Vec<(&'a StmtFunctionDef, bool)>,
}

impl<'a> ruff_python_ast::visitor::Visitor<'a> for Definitions<'a> {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        match stmt {
            Stmt::FunctionDef(func) => {
                self.functions.push((func, self.before.read.contains(func.name.as_str())));
                self.before.visit_stmt(stmt);
            }
            Stmt::ClassDef(_) => self.before.visit_stmt(stmt),
            _ => ruff_python_ast::visitor::walk_stmt(self, stmt),
        }
    }

    fn visit_expr(&mut self, expr: &'a Expr) {
        self.before.visit_expr(expr);
    }
}

impl ModuleBuilder<'_> {
    /// Lower a nested `def` as a closure bound to a local of its name.
    ///
    /// The declared return type is the closure's. Without one it is `ty`'s, or
    /// that of the expression for a body that only returns one.
    fn nested_function_closure(&mut self, func: &StmtFunctionDef, body: &mut Body, block: smelt_hir::BlockId) -> Result<(), SmeltError> {
        let span = self.span(func.range);
        let mut signature = self.nested_signature(func)?;
        let mut sources = Vec::new();
        let mut declared = self.scope.forward_defaults.remove(func.name.as_str()).unwrap_or_default().into_iter();
        let defaults = func.parameters.iter_non_variadic_params().zip(&signature.params).zip(&mut signature.callback.defaults);
        for ((param, &ty), held) in defaults {
            let forward = declared.next().flatten();
            let source = param.default.as_deref().map(|default| self.default_held(default, (ty, forward), body, block)).transpose()?;
            *held = source.as_ref().map(|(value, _)| *value);
            sources.push(source.map(|(_, written)| written));
        }
        self.scope.default_sources.insert(func.name.to_string(), sources);
        if let ([Stmt::Return(returned)], None) = (func.body.as_slice(), &func.returns)
            && let Some(value) = returned.value.as_deref()
        {
            let closure = PythonClosure { params: &signature.params, names: signature.names, packed_rest: None, body: value, expected_return: None, span };
            let lowered = self.python_closure(&closure, body)?;
            let ty = Self::expr_ty(body, lowered.expr);
            let named = self.named_function_value(lowered.expr, func, body)?;
            self.bind_callable_local(func.name.as_str(), named, ty, signature.callback, (span, body, block));
            self.describe_nested(func.name.as_str(), body, block);
            return Ok(());
        }
        let result = self.nested_result(func)?;
        let ty = self.nested_type(&signature, &result);
        let name = func.name.as_str();
        let known = self.scope.locals.get(name).copied().filter(|local| Self::local_ty(body, *local) == ty);
        let local = known.unwrap_or_else(|| self.nested_local(name, ty, span, body));
        self.scope.local_callbacks.insert(name.to_owned(), signature.callback.clone());
        let closure = self.nested_statements_closure(func, &signature, &result, body)?;
        let value = self.named_function_value(closure, func, body)?;
        let pat = body.push_pattern(HirPattern::Binding(local));
        body.push_stmt_to_block(block, HirStmt::Let { pat, ty, value: Some(value) });
        self.describe_nested(name, body, block);
        Ok(())
    }

    /// Lower a nested `def`: with decorators of the program, the statements
    /// that `@d` over `def f` is, `f = d(f)`.
    fn nested_function(&mut self, func: &StmtFunctionDef, body: &mut Body, block: smelt_hir::BlockId) -> Result<(), SmeltError> {
        if let [only] = func.decorator_list.as_slice()
            && let Some(bound) = self.nested_memo_bound(&only.expression)?
        {
            let stmts = self.nested_memoized_function(func, bound)?;
            self.declare_forward_functions(&stmts, body)?;
            return stmts.iter().try_for_each(|stmt| self.statement_in_block(stmt, body, block));
        }
        let mut applied = func.clone();
        applied.decorator_list = func.decorator_list.iter().filter(|decorator| self.is_program_decorator(&decorator.expression)).cloned().collect();
        let changes = |decorator: &&ruff_python_ast::Decorator| !self.is_program_decorator(&decorator.expression) && self.wrapped_function(&decorator.expression).is_none() && !self.is_note(&decorator.expression);
        if let Some(unknown) = func.decorator_list.iter().find(changes) {
            let name = dotted_name(if let Expr::Call(call) = &unknown.expression { &call.func } else { &unknown.expression }).unwrap_or_default();
            return Err(SmeltError::unsupported(self.span(unknown.range), format!("the decorator `{name}` on a function inside a function")));
        }
        if applied.decorator_list.is_empty() {
            return self.nested_function_closure(func, body, block);
        }
        // `@wraps` names the undecorated function.
        let kept = func.decorator_list.iter().filter(|decorator| self.wrapped_function(&decorator.expression).is_some()).cloned().collect::<Vec<_>>();
        let mut stmts = if has_typed_decorators(&applied, &self.decorators.functions) {
            self.decorated_function(&applied)
        } else {
            decorated_assignment(&applied)
        };
        if let Some(Stmt::FunctionDef(undecorated)) = stmts.first_mut() {
            undecorated.decorator_list = kept.into_iter().collect();
        }
        self.declare_forward_functions(&stmts, body)?;
        stmts.iter().try_for_each(|stmt| self.statement_in_block(stmt, body, block))
    }

    /// Whether the decorator `expr` only tells a type checker something, and
    /// answers the function it is given (`typing.final`, `typing.override`).
    fn is_note(&self, expr: &Expr) -> bool {
        self.qualified_reference(expr).is_some_and(|name| name.starts_with("typing.") || name.starts_with("typing_extensions."))
    }

    /// Whether the decorator `expr` is a function, a class or an instance of
    /// the program, a method of one, or a call of either.
    fn is_program_decorator(&self, expr: &Expr) -> bool {
        match expr {
            Expr::Call(call) => self.is_program_decorator(&call.func),
            Expr::Attribute(attribute) => self.is_program_decorator(&attribute.value) || self.decorators.is_typed(expr),
            Expr::Name(name) => self.scope.locals.contains_key(name.id.as_str()) || self.items.contains_key(name.id.as_str()) || self.generic_functions.contains_key(name.id.as_str()),
            _ => false,
        }
    }

    /// `f` of the decorator `functools.wraps(f)`.
    fn wrapped_function<'e>(&self, decorator: &'e Expr) -> Option<&'e Expr> {
        match decorator {
            Expr::Call(call) if self.qualified_callee(call).as_deref() == Some("functools.wraps") => call.arguments.args.first(),
            _ => None,
        }
    }

    /// The closure of the nested `func` with its `__name__`: its own, or with
    /// `@functools.wraps(f)` that of `f`.
    fn named_function_value(&mut self, closure: smelt_hir::ExprId, func: &StmtFunctionDef, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let Some(wrapped) = func.decorator_list.iter().find_map(|decorator| self.wrapped_function(&decorator.expression)).cloned() else {
            self.name_closure(closure, written_function_name(func.name.as_str()), body);
            return Ok(closure);
        };
        let source = self.function_named(&wrapped, body)?;
        let (ty, span) = (Self::expr_ty(body, closure), Self::expr_span(body, closure));
        Ok(body.push_expr(HirExpr { kind: ExprKind::FunctionNamedAs { function: closure, source }, ty, span }))
    }

    /// The function value that `expr` is, for a read of its name.
    fn function_named(&mut self, expr: &Expr, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let value = self.expression(expr, body)?;
        self.function_value(value, None, body)
    }

    /// Declare the local `name` that a nested `def` binds.
    fn nested_local(&mut self, name: &str, ty: TypeId, span: Span, body: &mut Body) -> smelt_hir::LocalId {
        let symbol = self.intern_name(name);
        let local = body.push_local(LocalDecl { name: Some(symbol), ty, mutable: true, span });
        self.scope.locals.insert(name.to_owned(), local);
        local
    }

    /// Declare the functions among `stmts`, or in a block of one, that a statement
    /// before their `def` names, so that a function written earlier captures them.
    fn declare_forward_functions(&mut self, stmts: &[Stmt], body: &mut Body) -> Result<(), SmeltError> {
        use ruff_python_ast::visitor::Visitor as _;
        let mut found = Definitions::default();
        found.visit_body(stmts);
        for &(func, is_read) in &found.functions {
            // One variable holds them all, so a name of several functions needs one type.
            let is_only = found.functions.iter().filter(|(other, _)| other.name == func.name).count() == 1;
            if is_read
                && (is_only || stmts.iter().any(|stmt| stmt.range() == func.range))
                && !self.scope.locals.contains_key(func.name.as_str())
                && func.returns.is_some()
            {
                let mut signature = self.nested_signature(func)?;
                let result = self.nested_result(func)?;
                let ty = self.nested_type(&signature, &result);
                // An earlier function reads each default where the `def` will store it.
                let mut held = Vec::new();
                for ((param, &param_ty), default) in func.parameters.iter_non_variadic_params().zip(&signature.params).zip(&mut signature.callback.defaults) {
                    let span = self.span(param.range);
                    let local = param.default.is_some().then(|| body.push_local(LocalDecl { name: None, ty: param_ty, mutable: true, span }));
                    *default = local.map(|stored| body.push_expr(HirExpr { kind: ExprKind::Local(stored), ty: param_ty, span }));
                    held.push(local);
                }
                self.scope.forward_defaults.insert(func.name.to_string(), held);
                self.nested_local(func.name.as_str(), ty, self.span(func.range), body);
                self.scope.local_callbacks.insert(func.name.as_str().to_owned(), signature.callback);
            }
        }
        Ok(())
    }

    /// What a nested `def` answers: its declared return type, or `ty`'s.
    fn nested_result(&mut self, func: &StmtFunctionDef) -> Result<NestedResult, SmeltError> {
        let generator = self.generator_signature(func)?;
        let returned = match generator {
            Some((ty, _)) => ty,
            None => self.resolve_return_ty(func, func.returns.as_deref(), ReturnOwner::Method).ok_or_else(|| {
                SmeltError::type_constraint(self.span(func.range), format!("function '{}' must have an explicit return type annotation", func.name))
            })?,
        };
        Ok(NestedResult {
            returned,
            answered: if func.is_async { self.future_type(returned) } else { returned },
            generator: generator.map(|(_, scope)| scope),
            is_async: func.is_async,
        })
    }

    /// Refuse a text returned as a number, or a number as a text: the function
    /// is annotated wrongly, and neither has a value of the other's type.
    fn require_returned(&self, given: TypeId, declared: TypeId, span: Span) -> Result<(), SmeltError> {
        let is_text = |ty: TypeId| match self.ctx.krate.types.get(ty) {
            Some(Type::PyStr) => Some(true),
            Some(Type::PyInt | Type::Float | Type::Bool) => Some(false),
            _ => None,
        };
        match (is_text(given), is_text(declared)) {
            (Some(one), Some(other)) if one != other => Err(SmeltError::unsupported(span, "the return type does not match the function's annotation")),
            _ => Ok(()),
        }
    }

    /// The type of the closure a nested `def` becomes.
    fn nested_type(&mut self, signature: &NestedSignature<'_>, result: &NestedResult) -> TypeId {
        self.intern_type(Type::Function(FunctionType {
is_async: result.is_async,
..FunctionType::new(signature.params.clone(), result.answered)
}))
    }

    /// The parameters of a nested `def`, without the values of its defaults.
    fn nested_signature<'f>(&mut self, func: &'f StmtFunctionDef) -> Result<NestedSignature<'f>, SmeltError> {
        let mut signature = NestedSignature { params: Vec::new(), names: Vec::new(), callback: LocalCallback { names: Vec::new(), defaults: Vec::new(), vararg: None, kwarg: None, shape: None } };
        for param in func.parameters.iter_non_variadic_params() {
            let ty = self.nested_param_ty(&param.parameter)?;
            signature.params.push(ty);
            signature.names.push(Some(param.parameter.name.as_str()));
        }
        if let Some(vararg) = &func.parameters.vararg {
            let item_ty = self.nested_param_ty(vararg)?;
            signature.callback.vararg = Some(VarArgParam { index: signature.params.len(), after: positional_parameters(&func.parameters), item_ty });
            signature.params.push(self.any_length_tuple(item_ty));
            signature.names.push(Some(vararg.name.as_str()));
        }
        if let Some(kwarg) = &func.parameters.kwarg {
            let (value_ty, is_typed_dict) = match self.unpacked_typed_dict(kwarg)? {
                Some(class) => (class, true),
                None => (self.nested_param_ty(kwarg)?, false),
            };
            signature.callback.kwarg = Some(KwArgParam { index: signature.params.len(), value_ty, is_typed_dict });
            signature.params.push(self.keyword_dictionary(value_ty, is_typed_dict));
            signature.names.push(Some(kwarg.name.as_str()));
        }
        signature.callback.shape = Some(call_shape((self.module_name(), self.qualified_here(func.name.as_str())), &func.parameters));
        signature.callback.defaults.resize(signature.params.len(), None);
        signature.callback.names = signature.names.iter().map(|name| name.unwrap_or_default().to_owned()).collect();
        Ok(signature)
    }

    /// The type of one parameter of a nested `def`: its annotation, or what
    /// `ty` resolves for it.
    fn nested_param_ty(&mut self, param: &ruff_python_ast::Parameter) -> Result<TypeId, SmeltError> {
        match param.annotation.as_deref() {
            Some(annotation) => self.annotation_to_hir(annotation),
            None => Ok(self.unannotated_param_ty(param)),
        }
    }

    /// A second expression like `read`, a literal or a local.
    fn expression_again(read: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let same = usize::try_from(read.0).ok().and_then(|index| body.exprs.get(index)).cloned();
        same.map_or(read, |expr| body.push_expr(expr))
    }

    /// The value of a parameter's default as each call reads it: the literal
    /// itself, or the local it is stored in once, where the `def` runs. With
    /// it, the source that reads it. `forward` is that local where a function before
    /// the `def` reads it.
    fn default_held(&mut self, default: &Expr, (ty, forward): (TypeId, Option<smelt_hir::LocalId>), body: &mut Body, block: smelt_hir::BlockId) -> Result<(smelt_hir::ExprId, Expr), SmeltError> {
        let given = self.expression_with_hint(default, body, Some(ty))?;
        let value = if forward.is_some() { self.at_dynamic_slot(given, ty, body)? } else { given };
        if forward.is_none() && Self::is_literal(value, body) {
            return Ok((value, default.clone()));
        }
        let (held_ty, span) = (Self::expr_ty(body, value), Self::expr_span(body, value));
        // Unnamed, as a temporary is: a `def` in a loop holds a new value each
        // time it runs.
        let local = forward.unwrap_or_else(|| body.push_local(LocalDecl { name: None, ty: held_ty, mutable: false, span }));
        let pat = body.push_pattern(HirPattern::Binding(local));
        body.push_stmt_to_block(block, HirStmt::Let { pat, ty: held_ty, value: Some(value) });
        let name = format!("__smelt_default_of_{}", local.0);
        self.scope.locals.insert(name.clone(), local);
        let source = Expr::Name(ruff_python_ast::ExprName {
            node_index: ruff_python_ast::AtomicNodeIndex::NONE,
            range: default.range(),
            id: name.into(),
            ctx: ruff_python_ast::ExprContext::Load,
        });
        Ok((body.push_expr(HirExpr { kind: ExprKind::Local(local), ty: held_ty, span }), source))
    }

    /// Lower the statements of the nested `func` as a closure.
    fn nested_statements_closure(
        &mut self,
        func: &StmtFunctionDef,
        signature: &NestedSignature<'_>,
        result: &NestedResult,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let mut closure_body = Body::new(None, self.span(func.range));
        closure_body.set_generator(result.generator.is_some());
        let mut locals = HashMap::new();
        let params = self.closure_params(&signature.params, &signature.names, &mut locals, &mut closure_body);
        let free = FreeNames::of(&func.parameters, &func.body);
        let mut captures = self.captures_of_names(free, &mut locals, &mut closure_body, body);
        let callbacks = self.captured_callbacks(&mut captures, &mut closure_body, body);
        let narrowed = self.captured_narrowings(&captures, body);
        let param_names = signature.names.iter().copied().flatten().collect::<Vec<_>>();
        // Neither a loop nor a handler around the `def` is around its body.
        let loops = std::mem::take(&mut self.enclosing_loops);
        let handled = std::mem::take(&mut self.handled_exceptions);
        let qualname = self.qualified_here(func.name.as_str());
        let lowered = self.with_fn_scope(FnKind::of(func.is_async), |this| {
            this.scope.qualname = Some(qualname);
            this.scope.locals = locals;
            this.scope.narrowed = narrowed;
            this.scope.single_binding = Self::single_binding_names(&param_names, &func.body);
            this.scope.named_values = Self::named_values(&param_names, &func.body);
            this.scope.own_names = Self::own_names(&param_names, &func.body);
            this.scope.puts = puts_of(&func.body);
            this.scope.kept_loop_names = kept_loop_names(&func.body);
            this.scope.local_callbacks = callbacks;
            this.scope.returned = Some(result.returned);
            this.scope.generator = result.generator;
            this.lower_function_statements(func, &mut closure_body)
        });
        self.enclosing_loops = loops;
        self.handled_exceptions = handled;
        lowered?;
        let body_id = self.ctx.krate.push_body(closure_body);
        Ok(self.closure_expression(params, captures, (body_id, result.answered, result.is_async), body))
    }
}
