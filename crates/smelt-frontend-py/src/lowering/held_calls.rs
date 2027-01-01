// Calls of a function value whose argument count only the run tells: `f(*xs)`
// where `f` is a parameter, a field, an item of a list.
// Included into lowering.rs via include!, so this file uses plain comments.
//
//     def call(f: Callable[[int, int], int], xs: list[int]) -> int:
//         return f(*xs)
//     call(add, [1])
//
// The type of `f` says what the calls it describes pass. What `add` does with
// one argument is `add`'s to say: it has a default for the other, or CPython's
// error names it. So each function value of a program that makes such a call is
// described where it is made, by a second function that takes the arguments
// packed:
//
//     lambda function, items, names: function(*items, **names)
//
// Its body is a call of a function whose parameters are known, bound as any
// other (`run_time_calls.rs`). It takes the function it describes rather than
// hold it, which would keep the two alive for ever. The runtime finds the
// description by the function's identity (`smelt_py_describe_function`).
//
// A value nothing describes (a builtin, a function of a TypeScript module)
// takes what its type says and no other count.

/// The names a program's calls and bindings use, to tell whether it makes a
/// call that needs its function values described.
#[derive(Debug, Default)]
struct HeldCallNames {
    /// The variables, parameters and attributes the program stores to.
    stored: HashSet<String>,
    /// The names the program calls with unpacked arguments.
    called: HashSet<String>,
    /// Whether it calls another expression so (`handlers[0](*xs)`).
    calls_expression: bool,
    /// The `*args` and `**kwargs` of the functions being read, innermost last,
    /// that stand for the parameters of another one (`P.args`, `*Ts`).
    forwarded: Vec<Vec<String>>,
}

impl HeldCallNames {
    /// Add what `module` says.
    fn read(&mut self, module: &ModModule) {
        ruff_python_ast::visitor::Visitor::visit_body(self, &module.body);
    }

    /// Whether the program calls a value it stores with unpacked arguments.
    fn makes_held_calls(&self) -> bool {
        self.calls_expression || self.called.iter().any(|name| self.stored.contains(name))
    }

    /// Whether `annotation`, of a `*args` or a `**kwargs`, says that it takes
    /// the parameters of another function, whose number its types say.
    fn forwards(annotation: &Expr) -> bool {
        match annotation {
            Expr::Attribute(attribute) => matches!(attribute.attr.as_str(), "args" | "kwargs"),
            Expr::Starred(_) => true,
            Expr::Subscript(subscript) => expr_type_name(&subscript.value) == Some("Unpack"),
            _ => false,
        }
    }

    /// Whether `value`, unpacked in a call, is the packed parameter of an
    /// enclosing function that stands for another one's parameters.
    fn is_forwarded(&self, value: &Expr) -> bool {
        value.as_name_expr().is_some_and(|name| self.forwarded.iter().flatten().any(|packed| packed == name.id.as_str()))
    }
}

impl<'a> ruff_python_ast::visitor::Visitor<'a> for HeldCallNames {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        let Stmt::FunctionDef(function) = stmt else {
            ruff_python_ast::visitor::walk_stmt(self, stmt);
            return;
        };
        // `**kwargs: Unpack[Row]` is a dictionary of its own.
        let keywords = function.parameters.kwarg.iter().filter(|kwarg| kwarg.annotation.as_deref().is_none_or(|annotation| unpacked(annotation).is_none()));
        let packed = function.parameters.vararg.iter().chain(keywords);
        let forwarded = packed.filter(|param| param.annotation.as_deref().is_some_and(Self::forwards)).map(|param| param.name.to_string());
        self.forwarded.push(forwarded.collect());
        ruff_python_ast::visitor::walk_stmt(self, stmt);
        self.forwarded.pop();
    }

    fn visit_parameter(&mut self, parameter: &'a ruff_python_ast::Parameter) {
        self.stored.insert(parameter.name.to_string());
        ruff_python_ast::visitor::walk_parameter(self, parameter);
    }

    fn visit_expr(&mut self, expr: &'a Expr) {
        match expr {
            Expr::Name(name) if name.ctx.is_store() => {
                self.stored.insert(name.id.to_string());
            }
            Expr::Attribute(attribute) if attribute.ctx.is_store() => {
                self.stored.insert(attribute.attr.to_string());
            }
            Expr::Call(call) => {
                let unpacked = call.arguments.args.iter().filter_map(Expr::as_starred_expr).map(|starred| starred.value.as_ref());
                let named = call.arguments.keywords.iter().filter(|keyword| keyword.arg.is_none()).map(|keyword| &keyword.value);
                if unpacked.chain(named).any(|value| !self.is_forwarded(value)) {
                    match call.func.as_ref() {
                        Expr::Name(name) => {
                            self.called.insert(name.id.to_string());
                        }
                        Expr::Attribute(attribute) => {
                            self.called.insert(attribute.attr.to_string());
                        }
                        _ => self.calls_expression = true,
                    }
                }
            }
            _ => {}
        }
        ruff_python_ast::visitor::walk_expr(self, expr);
    }
}

/// What the function that describes another one calls.
enum Described {
    /// The function it is given, whose calls bind as said.
    Itself(LocalCallback),
    /// What this expression names.
    Named(Expr),
}

/// The parameter by which a describing function takes the described one.
const DESCRIBED_FUNCTION: &str = "__smelt_function";

/// How a lambda the compiler writes around a callable names each argument it is
/// given and passes on.
const GIVEN_ARGUMENT: &str = "__smelt_builtin_arg_";

impl ModuleBuilder<'_> {
    /// Whether the program calls a function value with unpacked arguments,
    /// or a value of no static type with arguments that only the function can bind.
    fn describes_functions(&self) -> bool {
        self.program_classes.held_calls.makes_held_calls() || self.program_classes.is_asked_of_values("()")
    }

    /// `f(*items, **names)` for the `called` f, with what a partial of it
    /// already passes.
    fn passing_all(called: &str, (first, named): (&[Expr], &[ruff_python_ast::Keyword]), range: TextRange) -> Option<Expr> {
        let mut call = synthesized_expression(&format!("{called}(*__smelt_items, **__smelt_names)"), range)?;
        let arguments = &mut call.as_call_expr_mut()?.arguments;
        arguments.args = first.iter().chain(&arguments.args).cloned().collect();
        arguments.keywords = named.iter().chain(&arguments.keywords).cloned().collect();
        Some(call)
    }

    /// What a function that answers an `answer` answers through its
    /// description: a value of no static type. A future has no such form, and
    /// is the item of a tuple: a function that answers one itself raises where
    /// the future is awaited, and a call that does not fit raises at once.
    fn described_answer(&mut self, answer: TypeId) -> TypeId {
        self.intern_type(if self.answers_future(answer) { Type::Tuple(vec![answer]) } else { Type::PyValue })
    }

    /// Whether `ty` holds a future, which only its own type reads.
    fn answers_future(&self, ty: TypeId) -> bool {
        self.ctx.krate.types.get(ty).is_some_and(|kind| match kind {
            Type::Future(_) => true,
            Type::Function(_) => false,
            _ => kind.children().any(|child| self.answers_future(child)),
        })
    }

    /// The function that calls a function of type `ty` with its arguments
    /// packed (see the file header). `None` when `described` does not take
    /// them: a builtin that is not called with unpacked arguments.
    fn describing_closure(&mut self, ty: TypeId, described: Described, body: &mut Body) -> Option<smelt_hir::ExprId> {
        let answer = self.callable_type(ty)?.return_ty;
        let expected = self.described_answer(answer);
        let any = self.intern_type(Type::PyValue);
        let string = self.intern_type(Type::PyStr);
        let params = [ty, self.intern_type(Type::List(any)), self.intern_type(Type::Dict(string, any))];
        let range = TextRange::default();
        let (call, callback) = match described {
            Described::Itself(callback) => (Self::passing_all(DESCRIBED_FUNCTION, (&[], &[]), range)?, Some(callback)),
            Described::Named(call) => (call, None),
        };
        let answered = if self.answers_future(answer) {
            Expr::Tuple(ruff_python_ast::ExprTuple { node_index: ruff_python_ast::AtomicNodeIndex::default(), range, elts: vec![call], ctx: ruff_python_ast::ExprContext::Load, parenthesized: true })
        } else {
            call
        };
        let hidden = callback.map(|own| self.scope.local_callbacks.insert(DESCRIBED_FUNCTION.to_owned(), own));
        let closure = PythonClosure {
            params: &params,
            names: vec![Some(DESCRIBED_FUNCTION), Some("__smelt_items"), Some("__smelt_names")],
            packed_rest: None,
            body: &answered,
            expected_return: Some(expected),
            span: body.blocks[0].span,
        };
        let lowered = self.python_closure(&closure, body);
        if let Some(outer) = hidden {
            self.scope.local_callbacks.remove(DESCRIBED_FUNCTION);
            self.scope.local_callbacks.extend(outer.map(|own| (DESCRIBED_FUNCTION.to_owned(), own)));
        }
        lowered.ok().filter(|made| made.return_ty == expected).map(|made| made.expr)
    }

    /// Describe the function `function`, a read of a local, in `block`, as the
    /// one an error calls `callee`.
    fn describe_function(&mut self, function: smelt_hir::ExprId, (callee, described): (String, Described), body: &mut Body, block: smelt_hir::BlockId) {
        let (ty, span) = (Self::expr_ty(body, function), Self::expr_span(body, function));
        let Some(whole) = self.describing_closure(ty, described, body) else {
            return;
        };
        let none = self.intern_type(Type::UNDEFINED);
        let step = smelt_hir::PyCallStep::Describe { callee };
        let noted = body.push_expr(HirExpr { kind: ExprKind::PyCallBinding { step, args: vec![function, whole] }, ty: none, span });
        body.push_stmt_to_block(block, HirStmt::Expr(noted));
    }

    /// The function `value`, described where it is made.
    fn described_value(&mut self, value: smelt_hir::ExprId, described: (String, Described), body: &mut Body) -> smelt_hir::ExprId {
        let (ty, span) = (Self::expr_ty(body, value), Self::expr_span(body, value));
        let block = body.push_block(span);
        let local = self.bind_temporary(value, span, body, block);
        let function = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span });
        self.describe_function(function, described, body, block);
        let tail = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span });
        let index = usize::try_from(block.0).unwrap_or(usize::MAX);
        body.blocks[index].tail = Some(tail);
        body.push_expr(HirExpr { kind: ExprKind::Block(block), ty, span })
    }

    /// The value `closure` of the function `item` of the program, described. `receiver` is
    /// what it takes first, for a method.
    fn described_item(&mut self, closure: smelt_hir::ExprId, (item, receiver): (ItemId, Option<&Expr>), body: &mut Body) -> smelt_hir::ExprId {
        const TARGET: &str = "__smelt_described";
        let Some(shape) = self.call_shape_of(item).filter(|_| self.describes_functions()) else {
            return closure;
        };
        let Some(call) = Self::passing_all(TARGET, (receiver.map_or(&[], std::slice::from_ref), &[]), TextRange::default()) else {
            return closure;
        };
        self.items.insert(TARGET.to_owned(), item);
        let value = self.described_value(closure, (shape.parameters.named(), Described::Named(call)), body);
        self.items.remove(TARGET);
        value
    }

    /// The nested function `name`, just bound, described in `block`.
    fn describe_nested(&mut self, name: &str, body: &mut Body, block: smelt_hir::BlockId) {
        if !self.describes_functions() {
            return;
        }
        let bound = self.scope.local_callbacks.get(name).cloned();
        let (Some(local), Some((callback, shape))) = (self.scope.locals.get(name).copied(), bound.and_then(|own| own.shape.clone().map(|shape| (own, shape)))) else {
            return;
        };
        let ty = Self::local_ty(body, local);
        let span = body.blocks[0].span;
        let function = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span });
        self.describe_function(function, (shape.named(), Described::Itself(callback)), body, block);
    }

    /// The call of the callable that `lambda`, one the compiler wrote around it
    /// (`lambda a: Box(a)`), stands for, with what it passes itself and all it
    /// is given.
    fn stands_for(lambda: &ruff_python_ast::ExprLambda) -> Option<Expr> {
        let empty = ruff_python_ast::Parameters::default();
        let params = &lambda.parameters.as_deref().unwrap_or(&empty).args;
        let given = params.iter().filter(|param| param.parameter.name.starts_with(GIVEN_ARGUMENT)).count();
        let call = lambda.body.as_call_expr()?;
        // A nested function knows its own defaults.
        let nested = params.iter().find(|param| param.parameter.name.as_str() == DESCRIBED_FUNCTION);
        if let Some(name) = nested.and_then(|param| param.default.as_deref()?.as_name_expr()) {
            return Self::passing_all(name.id.as_str(), (&[], &[]), lambda.range);
        }
        let first = call.arguments.args.iter().take_while(|arg| !arg.as_name_expr().is_some_and(|name| name.id.starts_with(GIVEN_ARGUMENT))).cloned().collect::<Vec<_>>();
        // A method of a builtin type is called on the first argument it gets.
        if first.len().saturating_add(given) != call.arguments.args.len() {
            return None;
        }
        let mut whole = Self::passing_all("f", (&first, &call.arguments.keywords), lambda.range)?;
        *whole.as_call_expr_mut()?.func = call.func.as_ref().clone();
        Some(whole)
    }

    /// The callable that `lambda` stands for as an error names it: a class or a
    /// method of the program with its module, a builtin by its name.
    fn name_of_callable(&mut self, lambda: &ruff_python_ast::ExprLambda, body: &Body) -> String {
        let Some(call) = lambda.body.as_call_expr() else {
            return String::new();
        };
        let name = dotted_name(&call.func).unwrap_or_default();
        if name == DESCRIBED_FUNCTION {
            let nested = lambda.parameters.iter().flat_map(|params| &params.args).find(|param| param.parameter.name.as_str() == name);
            let own = nested.and_then(|param| self.scope.local_callbacks.get(param.default.as_deref()?.as_name_expr()?.id.as_str())?.shape.as_ref());
            return own.map(smelt_hir::PyCallShape::named).unwrap_or(name);
        }
        let held = |owner: &Expr| {
            let owner_name = owner.as_name_expr()?.id.as_str();
            let params = &lambda.parameters.as_ref()?.args;
            params.iter().find(|param| param.parameter.name.as_str() == owner_name)?.default.as_deref().cloned()
        };
        let method = call.func.as_attribute_expr().and_then(|attr| {
            let owner = held(&attr.value).unwrap_or_else(|| attr.value.as_ref().clone());
            let receiver = self.instance_type(&owner, body)?;
            let item = self.class_method_dispatch(receiver, attr.attr.as_str())?.item;
            self.call_shape_of(item).map(|shape| shape.parameters.named())
        });
        method.unwrap_or_else(|| if self.items.contains_key(&name) { format!("{}.{name}", self.module_name()) } else { name })
    }

    /// The copy, for the types it is given, that the closure `value` calls
    /// (`argument_instances.rs`), and whether it is one of a method. `None` when it
    /// calls no copy.
    fn copy_called(&self, value: smelt_hir::ExprId, body: &Body) -> Option<(ItemId, bool)> {
        let ExprKind::Closure(closure) = Self::expr_kind(body, value)? else {
            return None;
        };
        let own = &self.ctx.krate.bodies[usize::try_from(closure.body.0).ok()?];
        let ExprKind::Call { callee, .. } = Self::expr_kind(own, own.blocks.first()?.tail?)? else {
            return None;
        };
        let ExprKind::Item(item, _) = *Self::expr_kind(own, *callee)? else {
            return None;
        };
        let Item::Function(function) = self.item_ref(item) else {
            return None;
        };
        let name = self.ctx.krate.symbols.get(function.name)?;
        self.written_function_of(name).map(|written| (item, written.contains(METHOD_OF)))
    }

    /// The closure `value` of `lambda`, described. `frozen` is the parameters
    /// it takes past those its context passes, each with the local that holds
    /// its default.
    fn described_lambda(
        &mut self,
        lambda: &ruff_python_ast::ExprLambda,
        value: smelt_hir::ExprId,
        frozen: &[(String, smelt_hir::LocalId)],
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if !self.describes_functions() {
            return Ok(value);
        }
        // One the compiler wrote has the place of the callable it stands for, and
        // so has its body.
        let is_written = lambda.range != lambda.body.range();
        if let Some(call) = Self::stands_for(lambda).filter(|_| !is_written) {
            if let Some((copy, is_method)) = self.copy_called(value, body) {
                let receiver = call.as_call_expr().and_then(|whole| whole.func.as_attribute_expr()).filter(|_| is_method);
                return Ok(self.described_item(value, (copy, receiver.map(|method| method.value.as_ref())), body));
            }
            let callee = self.name_of_callable(lambda, body);
            return Ok(self.described_value(value, (callee, Described::Named(call)), body));
        }
        let ty = Self::expr_ty(body, value);
        let Some(function) = self.callable_type(ty).cloned() else {
            return Ok(value);
        };
        let empty = ruff_python_ast::Parameters::default();
        let parameters = lambda.parameters.as_deref().unwrap_or(&empty);
        if !is_written || parameters.kwarg.is_some() {
            return Ok(value);
        }
        let shape = call_shape((self.module_name(), self.qualified_here("<lambda>")), parameters);
        let callee = shape.named();
        let positional = parameters.args.iter().chain(&parameters.posonlyargs).count();
        let passed = positional.min(function.params.len());
        let span = Self::expr_span(body, value);
        let block = body.push_block(span);
        let mut defaults = Vec::with_capacity(positional);
        for (index, param) in parameters.posonlyargs.iter().chain(&parameters.args).take(passed).enumerate() {
            let held = param.default.as_deref().map(|default| self.expression_with_hint(default, body, Some(function.params[index]))).transpose()?;
            defaults.push(held.map(|default| {
                let local = self.bind_temporary(default, span, body, block);
                body.push_expr(HirExpr { kind: ExprKind::Local(local), ty: function.params[index], span })
            }));
        }
        let mut names = parameters.iter().map(|param| param.name().to_string()).collect::<Vec<_>>();
        let mut callback = LocalCallback { names: Vec::new(), defaults, vararg: None, kwarg: None, shape: Some(shape) };
        let described = if frozen.is_empty() && parameters.vararg.is_none() {
            names.truncate(passed);
            callback.names = names;
            Described::Itself(callback)
        } else {
            // Its value takes only what its context passes: the lambda once
            // more, with every parameter it declares.
            let mut types = function.params.iter().take(passed).copied().collect::<Vec<_>>();
            for (_, local) in frozen {
                let own = Self::local_ty(body, *local);
                types.push(own);
                callback.defaults.push(Some(body.push_expr(HirExpr { kind: ExprKind::Local(*local), ty: own, span })));
            }
            if parameters.vararg.is_some() {
                let item = function.params.get(passed).copied().unwrap_or_else(|| self.intern_type(Type::PyValue));
                types.push(self.any_length_tuple(item));
                callback.defaults.push(None);
                callback.vararg = Some(VarArgParam { index: positional, after: positional, item_ty: item });
            }
            let own = PythonClosure {
                params: &types,
                names: names.iter().map(|name| Some(name.as_str())).collect(),
                packed_rest: None,
                body: &lambda.body,
                expected_return: Some(function.return_ty),
                span,
            };
            let whole = self.python_closure(&own, body)?;
            let held = format!("__smelt_whole_{}", block.0);
            callback.names.clone_from(&names);
            let own_ty = Self::expr_ty(body, whole.expr);
            self.bind_callable_local(&held, whole.expr, own_ty, callback, (span, body, block));
            match Self::passing_all(&held, (&[], &[]), TextRange::default()) {
                Some(call) => Described::Named(call),
                None => return Ok(value),
            }
        };
        let tail = self.described_value(value, (callee, described), body);
        Self::block_result(Some(block), tail, body)
    }

    /// What `call` passes by position, a list, and by name, a list of dictionaries, where
    /// only the run tells how many. `None` when the call shows what it passes.
    fn unpacked_arguments(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body) -> Result<Option<(smelt_hir::ExprId, smelt_hir::ExprId)>, SmeltError> {
        let spread = self.spread_tuples(call, body);
        let displayed = Self::spread_displays(spread.as_ref().unwrap_or(call));
        let shown = displayed.as_ref().or(spread.as_ref()).unwrap_or(call);
        let arguments = &shown.arguments;
        if !arguments.args.iter().any(Expr::is_starred_expr) && arguments.keywords.iter().all(|keyword| keyword.arg.is_some()) {
            return Ok(None);
        }
        let (span, range) = (self.span(call.range()), call.range());
        let any = self.intern_type(Type::PyValue);
        let string = self.intern_type(Type::PyStr);
        let (list_ty, dict_ty) = (self.intern_type(Type::List(any)), self.intern_type(Type::Dict(string, any)));
        let items = self.expression_with_hint(&Self::list_display(arguments.args.to_vec(), range), body, Some(list_ty))?;
        let mut groups = Vec::with_capacity(arguments.keywords.len());
        for keyword in &arguments.keywords {
            let key = keyword.arg.as_ref().and_then(|name| synthesized_expression(&format!("{:?}", name.as_str()), keyword.range));
            let group = ruff_python_ast::ExprDict {
                node_index: ruff_python_ast::AtomicNodeIndex::default(),
                range: keyword.range,
                items: vec![ruff_python_ast::DictItem { key, value: keyword.value.clone() }],
            };
            groups.push(self.expression_with_hint(&Expr::Dict(group), body, Some(dict_ty))?);
        }
        if Self::expr_ty(body, items) != list_ty || groups.iter().any(|group| Self::expr_ty(body, *group) != dict_ty) {
            return Err(SmeltError::unsupported(span, "the arguments a call unpacks must be values and names"));
        }
        let groups_ty = self.intern_type(Type::List(dict_ty));
        let names = body.push_expr(HirExpr { kind: ExprKind::ListLit(groups), ty: groups_ty, span });
        Ok(Some((items, names)))
    }

    /// `f(*xs, **extra)` for the function value `callee`: the call packs its
    /// arguments, and the function binds them. `None` when the call shows what
    /// it passes.
    fn held_call(&mut self, callee: smelt_hir::ExprId, call: &ruff_python_ast::ExprCall, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let ty = Self::expr_ty(body, callee);
        let Some(function) = self.callable_type(ty).cloned() else {
            return Ok(None);
        };
        let Some((items, names)) = self.unpacked_arguments(call, body)? else {
            return Ok(None);
        };
        let (span, range) = (self.span(call.range()), call.range());
        let block = body.push_block(span);
        // What its type says it takes, for a value nothing describes.
        let count = function.params.len();
        let callback = LocalCallback {
            names: (0..count).map(|index| format!("__smelt_parameter_{index}")).collect(),
            defaults: self.omitted_values(&function.params, span, body),
            vararg: None,
            kwarg: None,
            shape: Some(smelt_hir::PyCallShape {
                callee: "function".to_owned(),
                parameters: (0..count).map(|index| (format!("argument {}", index.saturating_add(1)), false)).collect(),
                positional_only: count,
                positional: count,
                ..Default::default()
            }),
        };
        let otherwise = self
            .describing_closure(ty, Described::Itself(callback), body)
            .ok_or_else(|| SmeltError::unsupported(span, "a call of this callable with arguments only the run tells"))?;
        let answer = self.described_answer(function.return_ty);
        let kind = ExprKind::PyCallBinding { step: smelt_hir::PyCallStep::Held, args: vec![callee, items, names, otherwise] };
        let made = body.push_expr(HirExpr { kind, ty: answer, span });
        let result = if self.answers_future(function.return_ty) {
            let held = self.held_argument(made, body, block);
            self.argument_expression(&format!("{held}[0]"), range, body)?
        } else {
            self.at_dynamic_slot(made, function.return_ty, body)?
        };
        Self::block_result(Some(block), result, body).map(Some)
    }
}
