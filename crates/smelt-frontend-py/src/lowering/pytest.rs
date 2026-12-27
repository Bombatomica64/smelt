// Pytest test, fixture and parametrize lowering helpers for `ModuleBuilder`.
// Included into lowering.rs via include!, so this file uses plain comments.
impl ModuleBuilder<'_> {
    /// Return the HIR type for a parametrization literal.
    fn pytest_literal_type(
        &mut self,
        value: &PytestLiteral,
        span: Span,
    ) -> Result<TypeId, SmeltError> {
        match value {
            PytestLiteral::Bool(_) => Ok(self.intern_type(Type::Bool)),
            PytestLiteral::Int(_) => Ok(self.intern_type(Type::PyInt)),
            PytestLiteral::Float(_) => Ok(self.intern_type(Type::Float)),
            PytestLiteral::String(_) => Ok(self.intern_type(Type::PyStr)),
            PytestLiteral::None => Ok(self.intern_type(Type::UNDEFINED)),
            PytestLiteral::Tuple(items) => {
                let types = items
                    .iter()
                    .map(|item| self.pytest_literal_type(item, span))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(self.intern_type(Type::Tuple(types)))
            }
            PytestLiteral::List(items) => {
                let Some(first) = items.first() else {
                    let none = self.intern_type(Type::UNDEFINED);
                    return Ok(self.intern_type(Type::List(none)));
                };
                let first_ty = self.pytest_literal_type(first, span)?;
                for item in &items[1..] {
                    let item_ty = self.pytest_literal_type(item, span)?;
                    if item_ty != first_ty {
                        return Err(SmeltError::unsupported(
                            span,
                            "pytest.mark.parametrize list literals must be homogeneous",
                        ));
                    }
                }
                Ok(self.intern_type(Type::List(first_ty)))
            }
        }
    }

    /// Push a HIR expression for a parametrization literal.
    fn pytest_literal_expr(
        &mut self,
        literal_value: &PytestLiteral,
        body: &mut Body,
        span: Span,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        match literal_value {
            PytestLiteral::Bool(inner) => {
                let ty = self.intern_type(Type::Bool);
                Ok(body.push_expr(HirExpr {
                    kind: ExprKind::Literal(Literal::Bool(*inner)),
                    ty,
                    span,
                }))
            }
            PytestLiteral::Int(inner) => {
                let ty = self.intern_type(Type::PyInt);
                Ok(body.push_expr(HirExpr {
                    kind: ExprKind::Literal(Literal::Int(*inner)),
                    ty,
                    span,
                }))
            }
            PytestLiteral::Float(inner) => {
                let ty = self.intern_type(Type::Float);
                Ok(body.push_expr(HirExpr {
                    kind: ExprKind::Literal(Literal::Float(*inner)),
                    ty,
                    span,
                }))
            }
            PytestLiteral::String(inner) => {
                let ty = self.intern_type(Type::PyStr);
                Ok(body.push_expr(HirExpr {
                    kind: ExprKind::Literal(Literal::String(inner.clone())),
                    ty,
                    span,
                }))
            }
            PytestLiteral::None => {
                let ty = self.intern_type(Type::UNDEFINED);
                Ok(body.push_expr(HirExpr {
                    kind: ExprKind::Literal(Literal::None),
                    ty,
                    span,
                }))
            }
            PytestLiteral::Tuple(items) => {
                let elts = items
                    .iter()
                    .map(|item| self.pytest_literal_expr(item, body, span))
                    .collect::<Result<Vec<_>, _>>()?;
                let elem_types = elts.iter().map(|&expr| Self::expr_ty(body, expr)).collect();
                let ty = self.intern_type(Type::Tuple(elem_types));
                Ok(body.push_expr(HirExpr {
                    kind: ExprKind::TupleLit(elts),
                    ty,
                    span,
                }))
            }
            PytestLiteral::List(items) => {
                let elts = items
                    .iter()
                    .map(|item| self.pytest_literal_expr(item, body, span))
                    .collect::<Result<Vec<_>, _>>()?;
                let ty = if let Some(first) = elts.first().copied() {
                    let elem_ty = Self::expr_ty(body, first);
                    self.intern_type(Type::List(elem_ty))
                } else {
                    let none = self.intern_type(Type::UNDEFINED);
                    self.intern_type(Type::List(none))
                };
                Ok(body.push_expr(HirExpr {
                    kind: ExprKind::ListLit(elts),
                    ty,
                    span,
                }))
            }
        }
    }

    /// Lower a Python function definition into an HIR function item.
    fn function_def(&mut self, func: &StmtFunctionDef) -> Result<ItemId, SmeltError> {
        // A generic function's own parameters (PEP 695 `def f[T]`, or the
        // module `TypeVar`s its annotations name) are type parameters while
        // its signature and body lower, and the item declares them.
        let type_param_names = self.function_type_param_names(func);
        let enclosing = std::mem::replace(&mut self.function_type_params, type_param_names.clone());
        let enclosing_bounds = self.enter_bounds(&type_param_names, func.type_params.as_deref(), ParamBounds::new());
        let lowered = self.function_def_inner(func, &type_param_names);
        self.param_bounds = enclosing_bounds;
        self.function_type_params = enclosing;
        lowered
    }

    /// The names a PEP 695 parameter list (`[T, U]`) declares, in order.
    fn declared_type_param_names(params: Option<&ruff_python_ast::TypeParams>) -> Vec<String> {
        params
            .map_or_default(|list| list.iter().map(|param| param.name().as_str().to_owned()).collect())
    }

    /// The declarations of the type parameters called `names`, at `span`.
    fn type_param_defs(&mut self, names: &[String], span: Span) -> Vec<TypeParamDef> {
        names
            .iter()
            .map(|name| TypeParamDef {
                name: self.intern_name(name),
                constraint: self.declared_constraint(name),
                default: None,
                span,
                implicit_param: None,
                callable_view: None,
            })
            .collect()
    }

    /// The type parameters of `func`: its PEP 695 list, then every module
    /// `TypeVar` one of its annotations names.
    fn function_type_param_names(&self, func: &StmtFunctionDef) -> Vec<String> {
        let mut names = Self::declared_type_param_names(func.type_params.as_deref());
        let annotations = func
            .parameters
            .iter()
            .filter_map(|param| param.annotation())
            .chain(func.returns.as_deref());
        for annotation in annotations {
            self.collect_alias_params(annotation, &mut names);
        }
        names
    }

    /// [`Self::function_def`] with its type parameters in scope.
    fn function_def_inner(&mut self, func: &StmtFunctionDef, type_param_names: &[String]) -> Result<ItemId, SmeltError> {
        let name_str = func.name.as_str();
        let name = self.intern_name(name_str);

        // Return type — required except for pytest test functions, where an
        // omitted annotation is treated as `-> None`. `resolve_return_ty`
        // reconciles any declared annotation with `ty`'s inferred *actual*
        // returned type, preferring the accurate type. Only a
        // genuinely unresolved, unannotated case falls through to the error.
        let generator = self.generator_signature(func)?;
        let annotated_return_ty = if let Some((generator_ty, _)) = generator {
            generator_ty
        } else if self.is_pytest_test_function(func) && func.returns.is_none() {
            self.intern_type(Type::UNDEFINED)
        } else {
            match self.resolve_return_ty(func, func.returns.as_deref(), ReturnOwner::Function) {
                Some(ty) => ty,
                None => {
                    return Err(SmeltError::type_constraint(
                        self.span(func.range),
                        format!(
                            "function '{name_str}' must have an explicit return type annotation"
                        ),
                    ));
                }
            }
        };
        let return_ty = if func.is_async {
            self.future_type(annotated_return_ty)
        } else {
            annotated_return_ty
        };

        let func_span = self.span(func.range);
        // The body is lowered in a fresh function scope, restored on every
        // exit -- including a failed parameter annotation -- so nothing of this
        // function leaks into the items and module statements lowered after it.
        let generator_scope = generator.map(|(_, scope)| scope);
        let (fn_body, params, variadics, deferred) = self.with_fn_scope(FnKind::of(func.is_async), |this| {
            let mut fn_body = Body::new(None, func_span);
            this.scope.generator = generator_scope;
            this.scope.returned = Some(annotated_return_ty);
            if generator_scope.is_some() {
                fn_body.set_generator(true);
            }
            let mut params: Vec<Param> = Vec::new();
            let is_pytest_test = this.is_pytest_test_function(func);

            if is_pytest_test {
                for fixture in this.pytest_fixtures.values().copied() {
                    if fixture.autouse {
                        let callee = fn_body.push_expr(HirExpr {
                            kind: ExprKind::Item(fixture.item, smelt_hir::TypeArguments::SYNTHESIZED_USE),
                            ty: fixture.ty,
                            span: func_span,
                        });
                        let value = fn_body.push_expr(HirExpr {
                            kind: ExprKind::Call {
                                callee,
                                args: Vec::new(),
                            },
                            ty: fixture.ty,
                            span: func_span,
                        });
                        fn_body.push_stmt(HirStmt::Expr(value));
                    }
                }
            }

            // Parameters, with Python variadics represented as list/dict parameters.
            let mut pending_defaults = Vec::new();
            for param_with_default in func.parameters.iter_non_variadic_params() {
                let p = &param_with_default.parameter;
                let param_name_str = p.name.as_str();
                if is_pytest_test
                    && let Some(fixture) = this.pytest_fixtures.get(param_name_str).copied()
                {
                    let param_name = this.intern_name(param_name_str);
                    let local = fn_body.push_local(LocalDecl {
                        name: Some(param_name),
                        ty: fixture.ty,
                        mutable: false,
                        span: this.span(p.range),
                    });
                    this.scope.locals.insert(param_name_str.to_owned(), local);
                    let callee = fn_body.push_expr(HirExpr {
                        kind: ExprKind::Item(fixture.item, smelt_hir::TypeArguments::SYNTHESIZED_USE),
                        ty: fixture.ty,
                        span: this.span(p.range),
                    });
                    let value = fn_body.push_expr(HirExpr {
                        kind: ExprKind::Call {
                            callee,
                            args: Vec::new(),
                        },
                        ty: fixture.ty,
                        span: this.span(p.range),
                    });
                    let pat = fn_body.push_pattern(HirPattern::Binding(local));
                    fn_body.push_stmt(HirStmt::Let {
                        pat,
                        ty: fixture.ty,
                        value: Some(value),
                    });
                    continue;
                }

                let param_ty = match p.annotation.as_deref() {
                    Some(ann) => this.annotation_to_hir(ann)?,
                    None => this.resolved_param_ty(p).ok_or_else(|| {
                        SmeltError::type_constraint(
                            this.span(p.range),
                            format!(
                                "parameter '{param_name_str}' must have an explicit type annotation"
                            ),
                        )
                    })?,
                };

                // A parameter with a default takes `None` when the caller
                // leaves it out, whatever language the caller is; the
                // prologue below puts the default in its place.
                let defaulted = match param_with_default.default.as_deref() {
                    Some(default) => this.defaulted_param(param_name_str, param_ty, default, func_span)?,
                    None => None,
                };
                let local_ty = defaulted.as_ref().map_or(param_ty, |found| found.optional_ty);
                let param_name = this.intern_name(param_name_str);
                let local = fn_body.push_local(LocalDecl {
                    name: Some(param_name),
                    ty: local_ty,
                    mutable: false,
                    span: this.span(p.range),
                });
                fn_body.params.push(local);
                this.scope.locals.insert(param_name_str.to_owned(), local);
                this.bind_described_callback(param_name_str, p.annotation.as_deref(), &mut fn_body);
                params.push(Param {
                    name: param_name,
                    local,
                    ty: local_ty,
                    span: this.span(p.range),
                });
                if let Some(found) = defaulted
                    && let Some(default_expr) = param_with_default.default.as_deref()
                {
                    pending_defaults.push((param_name_str, local, found, default_expr));
                }
            }
            for (pending_name, pending_local, pending_default, default_expr) in pending_defaults {
                this.default_prologue(pending_name, pending_local, &pending_default, default_expr, &mut fn_body)?;
            }

            let mut variadics = FunctionVariadics::default();
            if let Some(vararg) = &func.parameters.vararg {
                let param_name_str = vararg.name.as_str();
                let item_ty = vararg
                    .annotation
                    .as_deref()
                    .ok_or_else(|| {
                        SmeltError::type_constraint(
                            this.span(vararg.range),
                            format!("parameter '*{param_name_str}' must have an explicit type annotation"),
                        )
                    })
                    .and_then(|ann| this.annotation_to_hir(ann))?;
                let list_ty = this.intern_type(Type::List(item_ty));
                let param_name = this.intern_name(param_name_str);
                let local = fn_body.push_local(LocalDecl {
                    name: Some(param_name),
                    ty: list_ty,
                    mutable: false,
                    span: this.span(vararg.range),
                });
                fn_body.params.push(local);
                this.scope.locals.insert(param_name_str.to_owned(), local);
                let index = params.len();
                params.push(Param {
                    name: param_name,
                    local,
                    ty: list_ty,
                    span: this.span(vararg.range),
                });
                variadics.vararg = Some(VarArgParam { index, after: positional_parameters(&func.parameters), item_ty });
            }
            if let Some(kwarg) = &func.parameters.kwarg {
                let param_name_str = kwarg.name.as_str();
                let value_ty = kwarg
                    .annotation
                    .as_deref()
                    .ok_or_else(|| {
                        SmeltError::unsupported(
                            this.span(kwarg.range),
                            format!("parameter '**{param_name_str}' must have an explicit value type annotation"),
                        )
                    })
                    .and_then(|ann| this.annotation_to_hir(ann))?;
                let string_ty = this.intern_type(Type::PyStr);
                let dict_ty = this.intern_type(Type::Dict(string_ty, value_ty));
                let param_name = this.intern_name(param_name_str);
                let local = fn_body.push_local(LocalDecl {
                    name: Some(param_name),
                    ty: dict_ty,
                    mutable: false,
                    span: this.span(kwarg.range),
                });
                fn_body.params.push(local);
                this.scope.locals.insert(param_name_str.to_owned(), local);
                let index = params.len();
                params.push(Param {
                    name: param_name,
                    local,
                    ty: dict_ty,
                    span: this.span(kwarg.range),
                });
                variadics.kwarg = Some(KwArgParam { index, value_ty });
            }

            // Lower the body statements, or queue them while pass 1 declares
            // the module (`lowering/deferred_bodies.rs`).
            let param_names = func.parameters.iter().map(|param| param.name().as_str()).collect::<Vec<_>>();
            this.scope.single_binding = Self::single_binding_names(&param_names, &func.body);
            this.scope.own_names = Self::own_names(&param_names, &func.body);
            let deferred = this.lower_or_defer_statements(func, &mut fn_body)?;
            Ok((fn_body, params, variadics, deferred))
        })?;

        let body_id = self.ctx.krate.push_body(fn_body);
        if let Some(scope) = deferred {
            self.defer_body(func, body_id, scope, name_str);
        }
        // The parameters a caller may leave out are the ones with a default;
        // a declaration stub of this function marks them optional.
        let required_params = func
            .parameters
            .iter_non_variadic_params()
            .position(|param| param.default.is_some());
        let type_params = self.type_param_defs(type_param_names, func_span);
        let item = Item::Function(Function {
            name,
            span: func_span,
            type_params,
            params,
            rest: None,
            required_params,
            length: None,
return_ty,
            is_async: func.is_async,
            is_test: self.is_pytest_test_function(func),
            body: Some(body_id),
            owner: FunctionOwner::Module,
        });
        let item_id = self.ctx.krate.push_item(item);
        self.items.insert(name_str.to_owned(), item_id);
        self.exports.insert(name_str.to_owned(), item_id);
        if variadics.vararg.is_some() || variadics.kwarg.is_some() {
            self.function_variadics
                .insert(name_str.to_owned(), variadics);
        }
        Ok(item_id)
    }

    /// Return whether `func` is a top-level pytest test function in pytest mode.
    fn is_pytest_test_function(&self, func: &StmtFunctionDef) -> bool {
        self.pytest_mode && test_support::is_pytest_test_function(func.name.as_str())
    }
}
