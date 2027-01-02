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
    "__getitem__", "__setitem__", "__delitem__", "__next__", "add", "append", "appendleft", "capitalize", "casefold", "center", "clear", "copy", "count", "difference", "difference_update", "discard", "endswith", "expandtabs", "extend",
    "extendleft", "find", "get", "index", "insert", "intersection", "intersection_update", "isalnum", "isalpha", "isdecimal", "isdigit", "isdisjoint", "isspace", "issubset", "issuperset",
    "items", "join", "keys", "ljust", "lower", "lstrip", "move_to_end", "partition", "pop", "popitem", "popleft", "remove", "removeprefix", "removesuffix", "replace", "reverse", "rfind",
    "rindex", "rjust", "rotate", "rpartition", "rsplit", "rstrip", "setdefault", "sort", "split", "splitlines", "startswith", "strip", "swapcase", "symmetric_difference", "symmetric_difference_update", "title",
    "union", "update", "upper", "values", "zfill",
];

/// What the methods by which a class reads and stores an attribute are called, before
/// its name (`crate::protocol_accessors`).
const READS: &str = "__smelt_read_";
/// The same, of the method that stores one.
const STORES: &str = "__smelt_store_";

/// What a method of `str` answers, one that takes arguments.
enum TextAnswer {
    /// `bool`.
    Flag,
    /// `int`: an index or a number of times.
    Place,
    /// `str`.
    Text,
    /// `list[str]`.
    Texts,
    /// `tuple[str, str, str]`.
    Parts,
}

impl TextAnswer {
    /// What `method` answers, or `None` for any other method.
    fn of(method: &str) -> Option<Self> {
        Some(match method {
            "endswith" | "startswith" => Self::Flag,
            "count" | "find" | "index" | "rfind" | "rindex" => Self::Place,
            "center" | "expandtabs" | "ljust" | "lstrip" | "removeprefix" | "removesuffix" | "replace" | "rjust" | "rstrip" | "strip" | "zfill" => Self::Text,
            "rsplit" | "split" | "splitlines" => Self::Texts,
            "partition" | "rpartition" => Self::Parts,
            _ => return None,
        })
    }

    /// The type of the answer.
    fn ty(&self, types: &mut smelt_hir::TypeInterner) -> TypeId {
        let text = types.intern(Type::PyStr);
        types.intern(match self {
            Self::Flag => Type::Bool,
            Self::Place => Type::PyInt,
            Self::Text => return text,
            Self::Texts => Type::List(text),
            Self::Parts => Type::Tuple(vec![text, text, text]),
        })
    }
}

impl ModuleBuilder<'_> {
    /// Whether `expr` has no static type.
    fn is_dynamic(&mut self, expr: &Expr, body: &mut Body) -> bool {
        // A program that never writes such a type has no such value.
        let Some(dynamic) = self.ctx.krate.types.lookup(&Type::PyValue) else {
            return false;
        };
        self.type_before_lowering(expr, body) == Some(dynamic)
    }

    /// The type of `expr` where it can be told without lowering it.
    fn type_before_lowering(&mut self, expr: &Expr, body: &mut Body) -> Option<TypeId> {
        self.static_receiver_type(expr, body).or_else(|| {
            let read = GivenArgument { name: String::new(), annotation: expr.clone(), declared: None, value: expr.clone(), is_rest: false };
            self.argument_type(&read, body)
        })
    }

    /// What `call` answers where it is a method of a `str` that is given a value of no
    /// static type: the method asks the value what it is.
    fn text_asked_untyped(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body) -> Option<TypeId> {
        self.ctx.krate.types.lookup(&Type::PyValue)?;
        let Expr::Attribute(attribute) = call.func.as_ref() else { return None };
        let answer = TextAnswer::of(attribute.attr.as_str())?;
        let is_untyped = |given: &Expr| self.type_before_lowering(given, body).is_some_and(|ty| self.holds_python_value(ty));
        if !call.arguments.args.iter().chain(call.arguments.keywords.iter().map(|keyword| &keyword.value)).any(is_untyped) {
            return None;
        }
        let receiver = self.type_before_lowering(&attribute.value, body)?;
        matches!(self.ctx.krate.types.get(receiver), Some(Type::PyStr)).then(|| answer.ty(&mut self.ctx.krate.types))
    }

    /// Whether `called`, what a call names, has no static type. A name or an
    /// attribute is one only as a variable or a field: any other is a function, a
    /// class or a method.
    fn is_dynamic_function(&mut self, called: &Expr, body: &mut Body) -> bool {
        match called {
            Expr::Name(_) | Expr::Attribute(_) => self.static_receiver_type(called, body).is_some_and(|ty| self.is_python_value(ty)),
            _ => self.is_dynamic(called, body),
        }
    }

    /// `receiver.method(args)` of a receiver with no static type, or `value(args)`
    /// of such a value, which Python defines as `value.__call__(args)`, or a method of a
    /// `str` given one ([`Self::text_asked_untyped`]). `None` for any other call.
    fn dynamic_method_call(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let span = self.span(call.range());
        let of_text = self.text_asked_untyped(call, body);
        let (receiver, method) = match call.func.as_ref() {
            Expr::Attribute(attribute) if of_text.is_some() => (attribute.value.as_ref(), attribute.attr.as_str()),
            Expr::Attribute(attribute) if self.is_dynamic(&attribute.value, body) => (attribute.value.as_ref(), attribute.attr.as_str()),
            called if self.is_dynamic_function(called, body) => (called, "__call__"),
            _ => return Ok(None),
        };
        // An attribute that a class may keep a function in is no method.
        let is_method = method == "__call__" || method.starts_with(STORES) || self.program_classes.writes_method(method) || DYNAMIC_METHODS.contains(&method);
        if !is_method || self.class_fields.values().flatten().any(|field| self.ctx.krate.symbols.get(field.name) == Some(method) && self.may_be_called(field.ty)) {
            return Err(SmeltError::unsupported(span, format!("a value of type `Any` has no known method `{method}`: annotate it")));
        }
        let mut callee = Expr::clone(receiver);
        let block = body.push_block(span);
        let mut held = Vec::new();
        let arguments = call.arguments.args.iter().chain(call.arguments.keywords.iter().map(|keyword| &keyword.value));
        if arguments.clone().any(|argument| !self.may_swap(argument, receiver)) {
            self.hold_in_place(&mut callee, (&mut held, block), None, body)?;
        }
        let is_empty = held.is_empty();
        let any = self.intern_type(Type::PyValue);
        let asked = self.expression(&callee, body)?;
        let object = self.at_dynamic_slot(asked, any, body)?;
        if let Some((items, groups)) = self.unpacked_arguments(call, body)? {
            let ty = self.intern_type(Type::PyValue);
            let kind = ExprKind::PyCallBinding { step: smelt_hir::PyCallStep::Method { method: method.to_owned() }, args: vec![object, items, groups] };
            let made = body.push_expr(HirExpr { kind, ty, span });
            let answer = self.open_answer(call, of_text, made, body)?;
            return Self::block_result((!is_empty).then_some(block), answer, body).map(Some);
        }
        let mut names = Vec::new();
        let mut args = Vec::new();
        for argument in &call.arguments.args {
            args.extend(self.dynamic_arguments(argument, body)?);
        }
        for keyword in &call.arguments.keywords {
            names.extend(keyword.arg.as_ref().map(ToString::to_string));
            args.push(self.dynamic_argument(&keyword.value, body)?);
        }
        let ty = self.intern_type(Type::PyValue);
        let kind = ExprKind::PyValueMethod { receiver: object, method: method.to_owned(), names, args };
        let made = body.push_expr(HirExpr { kind, ty, span });
        let answer = self.open_answer(call, of_text, made, body)?;
        Self::block_result((!is_empty).then_some(block), answer, body).map(Some)
    }

    /// What `call` answers, `made` when it runs: where the function's type says what it
    /// answers and not what it takes (`Callable[..., int]`), a value of that type, as where
    /// a method of `str` answers `of_text`.
    fn open_answer(&mut self, call: &ruff_python_ast::ExprCall, of_text: Option<TypeId>, made: smelt_hir::ExprId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        if let Some(target) = of_text {
            let span = Self::expr_span(body, made);
            return Ok(body.push_expr(HirExpr { kind: ExprKind::PyValueRead { value: made, target, can_fail: false }, ty: target, span }));
        }
        let spelled = self.resolved_types.open_answer_at(call.range()).and_then(with_callables_written);
        let Some(answer) = spelled.and_then(|spelling| self.resolved_spelling_to_hir(&spelling)) else {
            return Ok(made);
        };
        self.at_dynamic_slot(made, answer, body)
    }

    /// Refuse the attribute `name` of a value of no static type where the classes have no
    /// methods for it: the checker had a type for the value, so none was asked for.
    fn require_asked_attribute(&self, name: &str, span: Span) -> Result<(), SmeltError> {
        if self.program_classes.is_asked_of_values(name) {
            return Ok(());
        }
        Err(SmeltError::unsupported(span, format!("the attribute `{name}` of a value whose type was lost is not supported: annotate the value")))
    }

    /// `value.name` of a value of no static type: the call of the method by which a
    /// class reads it.
    fn untyped_attribute(&mut self, receiver: smelt_hir::ExprId, attr: &ruff_python_ast::ExprAttribute, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let (span, name) = (self.span(attr.range), attr.attr.as_str());
        self.require_asked_attribute(name, span)?;
        let kind = ExprKind::PyValueMethod { receiver, method: format!("{READS}{name}"), names: Vec::new(), args: Vec::new() };
        let ty = self.intern_type(Type::PyValue);
        Ok(body.push_expr(HirExpr { kind, ty, span }))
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
        let shape = call_shape((self.module_name(), format!("{class_name}.{}", function.name)), parameters);
        let none_by_default = parameters.iter_non_variadic_params().map(|param| matches!(param.default.as_deref(), Some(Expr::NoneLiteral(_)))).collect();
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

    /// The type of `lambda` in a slot of any value: a function of such values.
    fn any_lambda_type(&mut self, lambda: &ruff_python_ast::ExprLambda) -> TypeId {
        let any = self.intern_type(Type::PyValue);
        let params = vec![any; lambda.parameters.as_deref().map_or(0, |parameters| parameters.iter().count())];
        self.intern_type(Type::Function(FunctionType::new(params, any)))
    }

    /// `argument` for a slot that takes any value. A lambda is a function of
    /// such values.
    fn dynamic_argument(&mut self, argument: &Expr, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let any = self.intern_type(Type::PyValue);
        let Expr::Lambda(lambda) = argument else {
            return self.expression_with_hint(argument, body, Some(any));
        };
        let ty = self.any_lambda_type(lambda);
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

    /// `value`, as the generator of its items where only one says what they are: it has
    /// no static type, it is one of several iterables, or its class writes an
    /// `__iter__` that is or answers one.
    fn stepped(&mut self, value: smelt_hir::ExprId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let yield_ty = Self::expr_ty(body, value);
        if let Some(steps) = self.library_special_method(value, "__iter__", body)? {
            return Ok(steps);
        }
        if self.iterator_method(yield_ty).is_some_and(|iterator| matches!(self.ctx.krate.types.get(iterator), Some(Type::Generator { .. }))) {
            return self.protocol_method_expr(ProtocolMethodCall { receiver: value, method: "__iter__".to_owned(), args: Vec::new() }, body);
        }
        if matches!(self.ctx.krate.types.get(yield_ty), Some(Type::Union(_))) {
            if let Some(listed) = self.live_list(value, body) {
                return Ok(listed);
            }
            let span = Self::expr_span(body, value);
            // The caller reports one that is no iterable.
            let steps = self.union_steps(value, TextRange::new(span.start.into(), span.end.into()), body);
            return Ok(steps.ok().flatten().unwrap_or(value));
        }
        if !self.is_python_value(yield_ty) {
            return Ok(value);
        }
        Ok(self.dynamic_steps(value, body))
    }

    /// The generator of the items of `value`, which has no static type.
    fn dynamic_steps(&mut self, value: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        if self.program_classes.writes_method("__iter__") {
            self.program_code_ran();
        }
        let yield_ty = Self::expr_ty(body, value);
        let none_ty = self.intern_type(Type::UNDEFINED);
        let ty = self.intern_type(Type::Generator { is_async: false, yield_ty, return_ty: none_ty, next_ty: none_ty });
        let span = Self::expr_span(body, value);
        body.push_expr(HirExpr { kind: ExprKind::PyValueIterate { value }, ty, span })
    }

    /// [`Self::stepped`], which also walks an object whose class answers another with a
    /// `__next__`.
    fn stepped_through(&mut self, value: smelt_hir::ExprId, range: TextRange, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let steps = self.stepped(value, body)?;
        let Some(item) = self.iterator_method(Self::expr_ty(body, steps)).and_then(|iterator| self.method_answer(iterator, "__next__")) else {
            return Ok(steps);
        };
        let params = [TemplateParam { name: "__smelt_items".to_owned(), value: steps }];
        self.generator_template("for __smelt_item in __smelt_items:\n    yield __smelt_item\n", &params, item, range, body, |_, _| Ok(()))
    }

    /// `next(iterator)` or `next(iterator, default)` of an object: what its `__next__`
    /// answers, or `default` where that raises `StopIteration`.
    fn next_of_object(&mut self, (iterator, default): (smelt_hir::ExprId, Option<smelt_hir::ExprId>), range: TextRange, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        const ANSWER: &str = "__smelt_next = __smelt_iterator.__next__()\n";
        const ANSWER_OR_DEFAULT: &str = "try:\n    __smelt_next = __smelt_iterator.__next__()\nexcept StopIteration:\n    __smelt_next = __smelt_default\n";
        let (span, ty) = (self.span(range), Self::expr_ty(body, iterator));
        let library = self.library_answer(ty, "__next__");
        let Some(answer) = library.or_else(|| self.method_answer(ty, "__next__")).or_else(|| self.is_python_value(ty).then_some(ty)) else {
            return Err(SmeltError::unsupported(span, "next() takes an iterator: a generator, or an object with a `__next__`"));
        };
        let block = body.push_block(span);
        let mut bound = vec![("__smelt_iterator", self.bind_temporary(iterator, span, body, block))];
        let mut result_ty = answer;
        if let Some(fallback) = default {
            result_ty = self.either_type((answer, Self::expr_ty(body, fallback)), span)?;
            bound.push(("__smelt_default", self.bind_temporary(fallback, span, body, block)));
        }
        let result = body.push_local(self.synthetic_local("__smelt_next", result_ty, true, span));
        let pat = body.push_pattern(HirPattern::Binding(result));
        body.push_stmt_to_block(block, HirStmt::Let { pat, ty: result_ty, value: None });
        bound.push(("__smelt_next", result));
        self.inline_template(if default.is_some() { ANSWER_OR_DEFAULT } else { ANSWER }, &bound, range, body, block)?;
        let read = body.push_expr(HirExpr { kind: ExprKind::Local(result), ty: result_ty, span });
        Self::block_result(Some(block), read, body)
    }

    /// `value` read from a local of `block`, which holds it from there on.
    fn held_value(&mut self, value: smelt_hir::ExprId, block: smelt_hir::BlockId, body: &mut Body) -> smelt_hir::ExprId {
        let (ty, span) = (Self::expr_ty(body, value), Self::expr_span(body, value));
        let local = self.bind_temporary(value, span, body, block);
        body.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span })
    }

    /// Whether a value of type `ty` is a generator, or has nothing but an `__iter__` to
    /// say what is in it.
    fn is_walked_once(&self, ty: TypeId) -> bool {
        matches!(self.ctx.krate.types.get(ty), Some(Type::Generator { is_async: false, .. })) || self.iterator_method(ty).is_some() || self.has_library_method(ty, "__iter__")
    }

    /// `asked in searched` of what is walked: the items up to the first one that equals
    /// it, as the loop of `any(asked == item for item in searched)`.
    fn generator_contains(&mut self, asked: smelt_hir::ExprId, searched: smelt_hir::ExprId, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        const TEST: &str = "any(__smelt_asked == __smelt_item for __smelt_item in __smelt_searched)";
        let range = TextRange::new(span.start.into(), span.end.into());
        let statements = Self::template_statements(TEST, range, span)?;
        let [Stmt::Expr(test)] = statements.as_slice() else {
            return Err(SmeltError::unsupported(span, "internal error: a containment test is one expression"));
        };
        let steps = self.stepped_through(searched, range, body)?;
        let block = body.push_block(span);
        let found = self.with_block_scope(|this| {
            for (name, value) in [("__smelt_asked", asked), ("__smelt_searched", steps)] {
                let local = this.bind_temporary(value, span, body, block);
                this.scope.locals.insert(name.to_owned(), local);
            }
            this.expression(&test.value, body)
        })?;
        Self::block_result(Some(block), found, body)
    }

    /// The type of what the `__iter__` of the class `ty` answers, where it has one.
    fn iterator_method(&self, ty: TypeId) -> Option<TypeId> {
        self.method_answer(ty, "__iter__")
    }

    /// The return type of the method `name` of the class `ty`.
    fn method_answer(&self, ty: TypeId, name: &str) -> Option<TypeId> {
        match self.item_ref(self.class_method_dispatch(ty, name)?.item) {
            Item::Function(method) => Some(method.return_ty),
            _ => None,
        }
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
        let begin = body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value: first }, ty, span });
        let total = body.push_local(self.synthetic_local("__smelt_total", ty, true, span));
        let total_pat = body.push_pattern(HirPattern::Binding(total));
        body.push_stmt_to_block(block, HirStmt::Let { pat: total_pat, ty, value: Some(begin) });
        let item = body.push_local(self.synthetic_local("__smelt_item", ty, false, span));
        let pat = body.push_pattern(HirPattern::Binding(item));
        let read = |local: smelt_hir::LocalId, inner: &mut Body| inner.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span });
        let (left, right) = (read(total, body), read(item, body));
        let value = body.push_expr(HirExpr { kind: ExprKind::PyValueCall { op: smelt_hir::PyValueOp::Arithmetic(smelt_hir::PyArithmeticOp::Add), left, right }, ty, span });
        let target = read(total, body);
        body.push_stmt_to_block(step, HirStmt::Assign { target, value });
        let list_ty = Self::local_ty(body, held);
        let iter = body.push_expr(HirExpr { kind: ExprKind::Local(held), ty: list_ty, span });
        body.push_stmt_to_block(block, HirStmt::For { pat, iter, body: step, walk: smelt_hir::ListWalk::Iterator });
        let answer = read(total, body);
        Self::block_result(Some(block), answer, body).map(Some)
    }
}
