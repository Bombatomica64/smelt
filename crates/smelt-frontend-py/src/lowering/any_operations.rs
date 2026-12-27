// What a program does with a value of no static type (`Type::PyValue`: `Any`,
// `object`, an unannotated parameter): `a[k]`, `a[k] = v`, `del a[k]`,
// `x in a`, `a.append(x)`, `for x in a`, `sum(a)`.
//
// Each is the call of a method by its Python name (`a[k]` is `__getitem__`),
// which the value answers when the program runs, or raises what `CPython`
// raises (`runtime/py_value_methods.rs`). Everything that takes an iterable
// takes the generator of [`ModuleBuilder::stepped`].

/// The methods of Python's own types that a dynamic value answers.
const DYNAMIC_METHODS: &[&str] = &[
    "__getitem__", "__setitem__", "__delitem__", "add", "append", "appendleft", "capitalize", "clear", "copy", "count", "difference", "difference_update", "discard", "endswith", "extend",
    "extendleft", "find", "get", "index", "insert", "intersection", "intersection_update", "isalnum", "isalpha", "isdecimal", "isdigit", "isdisjoint", "isspace", "issubset", "issuperset",
    "items", "join", "keys", "lower", "lstrip", "partition", "pop", "popitem", "popleft", "remove", "removeprefix", "removesuffix", "replace", "reverse", "rfind",
    "rindex", "rotate", "rpartition", "rsplit", "rstrip", "setdefault", "sort", "split", "splitlines", "startswith", "strip", "swapcase", "symmetric_difference", "symmetric_difference_update", "title",
    "union", "update", "upper", "values", "zfill",
];

impl ModuleBuilder<'_> {
    /// Whether `expr` has no static type.
    fn is_dynamic(&mut self, expr: &Expr, body: &mut Body) -> bool {
        // A program that never writes such a type has no such value.
        let Some(dynamic) = self.ctx.krate.types.lookup(&Type::PyValue) else {
            return false;
        };
        if let Some(known) = self.static_receiver_type(expr, body) {
            return known == dynamic;
        }
        let read = GivenArgument { name: String::new(), annotation: expr.clone(), declared: None, value: expr.clone(), is_rest: false };
        self.argument_type(&read, body) == Some(dynamic)
    }

    /// `receiver.method(args)` of a receiver with no static type. `None` for
    /// any other call.
    fn dynamic_method_call(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Attribute(attribute) = call.func.as_ref() else {
            return Ok(None);
        };
        if !self.is_dynamic(&attribute.value, body) {
            return Ok(None);
        }
        let (method, span) = (attribute.attr.as_str(), self.span(call.range()));
        // An attribute that a class may keep a function in is no method.
        let is_method = self.program_classes.writes_method(method) || DYNAMIC_METHODS.contains(&method);
        if !is_method || self.class_fields.values().flatten().any(|field| self.ctx.krate.symbols.get(field.name) == Some(method) && self.may_be_called(field.ty)) {
            return Err(SmeltError::unsupported(span, format!("a value of type `Any` has no known method `{method}`: annotate it")));
        }
        let mut callee = Expr::clone(&attribute.value);
        let block = body.push_block(span);
        let mut held = Vec::new();
        let arguments = call.arguments.args.iter().chain(call.arguments.keywords.iter().map(|keyword| &keyword.value));
        if arguments.clone().any(|argument| !self.may_swap(argument, &attribute.value)) {
            self.hold_in_place(&mut callee, (&mut held, block), None, body)?;
        }
        let is_empty = held.is_empty();
        let receiver = self.expression(&callee, body)?;
        let mut names = Vec::new();
        let mut args = Vec::new();
        for argument in &call.arguments.args {
            args.extend(self.dynamic_arguments(argument, body)?);
        }
        for keyword in &call.arguments.keywords {
            let Some(name) = &keyword.arg else {
                return Err(SmeltError::unsupported(self.span(keyword.range), "`**` in a call on a value of type `Any` is not supported"));
            };
            names.push(name.to_string());
            args.push(self.dynamic_argument(&keyword.value, body)?);
        }
        let ty = self.intern_type(Type::PyValue);
        let kind = ExprKind::PyValueMethod { receiver, method: method.to_owned(), names, args };
        let answer = body.push_expr(HirExpr { kind, ty, span });
        Self::block_result((!is_empty).then_some(block), answer, body).map(Some)
    }

    /// Whether Python may call a value of type `ty`.
    fn may_be_called(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Function(_) | Type::PyValue | Type::TypeParam { .. }) => true,
            Some(Type::Class { .. }) => self.program_classes.writes_method("__call__"),
            Some(Type::Optional(inner, _)) => self.may_be_called(*inner),
            Some(Type::Union(members)) => members.iter().any(|member| self.may_be_called(*member)),
            _ => false,
        }
    }

    /// Remember how a call of `method`, which `function` of the class
    /// `class_name` is, binds its arguments on a value of no static type.
    fn record_method_parameters(&mut self, method: ItemId, class_name: &str, function: &StmtFunctionDef) {
        let parameters = &function.parameters;
        let written = parameters.iter_non_variadic_params().collect::<Vec<_>>();
        let shape = smelt_hir::PyCallShape {
            module: self.module_name(),
            callee: format!("{class_name}.{}", function.name),
            parameters: written.iter().map(|param| (param.name().to_string(), param.default.is_some())).collect(),
            positional_only: parameters.posonlyargs.len(),
            positional: positional_parameters(parameters),
            takes_items: parameters.vararg.is_some(),
            takes_names: parameters.kwarg.is_some(),
            is_plain_class: false,
        };
        let none_by_default = written.iter().map(|param| matches!(param.default.as_deref(), Some(Expr::NoneLiteral(_)))).collect();
        self.ctx.krate.python_methods.push((method, smelt_hir::PyMethodParameters { shape, none_by_default }));
    }

    /// The same of `alias`, another name of `method`.
    fn share_method_parameters(&mut self, alias: ItemId, method: ItemId) {
        let methods = &mut self.ctx.krate.python_methods;
        if let Some((_, parameters)) = methods.iter().rev().find(|(item, _)| *item == method) {
            let shared = parameters.clone();
            methods.push((alias, shared));
        }
    }

    /// The arguments that `argument` is: a slice is its three bounds.
    fn dynamic_arguments(&mut self, argument: &Expr, body: &mut Body) -> Result<Vec<smelt_hir::ExprId>, SmeltError> {
        match argument {
            Expr::Slice(slice) => [&slice.lower, &slice.upper, &slice.step]
                .into_iter()
                .map(|bound| {
                    let left_out = Expr::NoneLiteral(ruff_python_ast::ExprNoneLiteral { range: slice.range, node_index: ruff_python_ast::AtomicNodeIndex::default() });
                    self.dynamic_argument(bound.as_deref().unwrap_or(&left_out), body)
                })
                .collect(),
            Expr::Starred(starred) => Err(SmeltError::unsupported(self.span(starred.range), "`*` in a call on a value of type `Any` is not supported")),
            _ => Ok(vec![self.dynamic_argument(argument, body)?]),
        }
    }

    /// `argument` for a slot that takes any value. A lambda is a function of
    /// such values.
    fn dynamic_argument(&mut self, argument: &Expr, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let any = self.intern_type(Type::PyValue);
        let Expr::Lambda(lambda) = argument else {
            return self.expression_with_hint(argument, body, Some(any));
        };
        let params = vec![any; lambda.parameters.as_deref().map_or(0, |parameters| parameters.iter().count())];
        let ty = self.intern_type(Type::Function(FunctionType { params, return_ty: any, is_async: false, may_throw: false, rest: None, required_params: None, mutable_params: Vec::new() }));
        self.expression_with_hint(argument, body, Some(ty))
    }

    /// `asked in searched` where what is searched has no static type.
    fn dynamic_contains(&mut self, asked: smelt_hir::ExprId, searched: smelt_hir::ExprId, span: Span, body: &mut Body) -> Option<smelt_hir::ExprId> {
        if !self.is_python_value(Self::expr_ty(body, searched)) {
            return None;
        }
        let ty = self.intern_type(Type::Bool);
        Some(body.push_expr(HirExpr { kind: ExprKind::PyValueContains { value: searched, item: asked }, ty, span }))
    }

    /// `value`, as the generator of its items when it has no static type.
    fn stepped(&mut self, value: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let yield_ty = Self::expr_ty(body, value);
        if !self.is_python_value(yield_ty) {
            return value;
        }
        if self.program_classes.writes_method("__iter__") {
            self.program_code_ran();
        }
        let none_ty = self.intern_type(Type::UNDEFINED);
        let ty = self.intern_type(Type::Generator { is_async: false, yield_ty, return_ty: none_ty, next_ty: none_ty });
        let span = Self::expr_span(body, value);
        body.push_expr(HirExpr { kind: ExprKind::PyValueIterate { value }, ty, span })
    }

    /// `sum(items, start)` of values with no static type: `start + item`, for
    /// one item after the other.
    fn dynamic_sum(&mut self, items: smelt_hir::ExprId, start: Option<&Expr>, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(&Type::List(ty)) = self.ctx.krate.types.get(Self::expr_ty(body, items)) else {
            return Ok(None);
        };
        if !self.is_python_value(ty) {
            return Ok(None);
        }
        if self.is_written(ARITHMETIC_METHODS) {
            self.program_code_ran();
        }
        let span = Self::expr_span(body, items);
        let (block, step) = (body.push_block(span), body.push_block(span));
        // The items are evaluated before the start, and added after it.
        let held = self.bind_temporary(items, span, body, block);
        let first = if let Some(given) = start {
            self.expression_with_hint(given, body, Some(ty))?
        } else {
            let int = self.intern_type(Type::PyInt);
            body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Int(0)), ty: int, span })
        };
        let first = body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value: first }, ty, span });
        let total = body.push_local(self.synthetic_local("__smelt_total", ty, true, span));
        let total_pat = body.push_pattern(HirPattern::Binding(total));
        body.push_stmt_to_block(block, HirStmt::Let { pat: total_pat, ty, value: Some(first) });
        let item = body.push_local(self.synthetic_local("__smelt_item", ty, false, span));
        let pat = body.push_pattern(HirPattern::Binding(item));
        let read = |local: smelt_hir::LocalId, inner: &mut Body| inner.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span });
        let (left, right) = (read(total, body), read(item, body));
        let value = body.push_expr(HirExpr { kind: ExprKind::PyValueCall { op: smelt_hir::PyValueOp::Add, left, right }, ty, span });
        let target = read(total, body);
        body.push_stmt_to_block(step, HirStmt::Assign { target, value });
        let list_ty = Self::local_ty(body, held);
        let iter = body.push_expr(HirExpr { kind: ExprKind::Local(held), ty: list_ty, span });
        body.push_stmt_to_block(block, HirStmt::For { pat, iter, body: step, walk: smelt_hir::ListWalk::Iterator });
        let answer = read(total, body);
        Self::block_result(Some(block), answer, body).map(Some)
    }
}
