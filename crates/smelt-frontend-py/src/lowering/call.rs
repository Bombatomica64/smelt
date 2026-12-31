impl ModuleBuilder<'_> {
    /// Lower a Python call expression while applying an optional expected type.
    fn call_expression_with_hint(
        &mut self,
        written: &ruff_python_ast::ExprCall,
        body: &mut Body,
        type_hint: Option<TypeId>,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let direct = self.call_of_alias(written);
        let call = direct.as_ref().unwrap_or(written);
        let span = self.span(call.range());

        // `super().__init__(..)` never reaches here as a derived constructor's
        // base initialization — that is intercepted as a statement, where the
        // enclosing block is known (`super_init_statement`). Ordinary methods
        // target reserved immediate-base aliases on the flattened class.
        if let Some(method) = Self::super_receiver_method(call) {
            if method != "__init__" || self.enclosing_class_has_method_init(body) {
                return self.super_method_call_expression(call, method, body);
            }
            return Err(SmeltError::unsupported(
                span,
                "super().__init__() cannot be used as a value expression",
            ));
        }

        if let Expr::Lambda(lambda) = call.func.as_ref() {
            return self.immediate_lambda_call(lambda, call, body);
        }
        if let Some(value) = self.selected_lambda_call(call, body, type_hint)? {
            return Ok(value);
        }
        if let Some(lambda) = self.operator_lambda(&call.func) {
            return self.immediate_lambda_call(&lambda, call, body);
        }
        if let Some(expr) = self.typed_dict_call(call, body, type_hint)? {
            return Ok(expr);
        }
        if let Some(expr) = self.call_letting_go(call, body, type_hint)? {
            return Ok(expr);
        }
        if let Some(expr) = self.dynamic_method_call(call, body)? {
            return Ok(expr);
        }
        if let Some(expr) = self.member_value_method(call, body, type_hint)? {
            return Ok(expr);
        }
        if let Some(expr) = self.value_of_call(call, body)? {
            return Ok(expr);
        }
        if let Some(valued) = self.library_call_of_values(call, body) {
            return self.call_expression_with_hint(&valued, body, type_hint);
        }
        if let Some(expr) = self.enum_call_expression(call, body)? {
            return Ok(expr);
        }
        if let Some(expr) = self.lambda_template_call(call, body)? {
            return Ok(expr);
        }
        if let Some(expr) = self.instance_function_call(call, body, type_hint)? {
            return Ok(expr);
        }
        if let Some(expr) = self.memo_store_call(call, body)? {
            return Ok(expr);
        }
        if let Some(expr) = self.partial_binding_call(call, body, type_hint)? {
            return Ok(expr);
        }
        if let Some(expr) = self.instance_call(call, body, type_hint)? {
            return Ok(expr);
        }
        if let Some(expr) = self.called_partial(call, body, type_hint)? {
            return Ok(expr);
        }
        if let Some(expr) = self.functools_partial_call(call, body)? {
            return Ok(expr);
        }
        if let Some(expr) = self.functools_reduce_call(call, body)? {
            return Ok(expr);
        }
        if let Some(expr) = self.generator_send_call_expression(call, body)? {
            return Ok(expr);
        }
        if let Some(expr) = self.exception_call_expression(call, body)? {
            return Ok(expr);
        }
        // `Outer.Deep.Leaf(..)` makes a nested class; it calls no method of
        // `Outer.Deep`, which the handlers below would lower as a value.
        if self.nested_class_path(&call.func).is_some()
            && let Some(expr) = self.named_item_call_expression(call, body, type_hint)?
        {
            return Ok(expr);
        }
        // A method of a user class is the class's, whatever builtin method it
        // is spelled like (`registry.find(name)`, `store.items()`): the
        // string and collection handlers below dispatch on the method name.
        if let Expr::Attribute(attr) = call.func.as_ref()
            && let Some(receiver_ty) = self.static_receiver_type(&attr.value, body)
            && self.class_method_dispatch(receiver_ty, attr.attr.as_str()).is_some()
            && let Some(expr) = self.protocol_call_expression(call, body)?
        {
            return Ok(expr);
        }
        if let Some(expr) = self.any_length_method(call, body)? {
            return Ok(expr);
        }
        if let Some(expr) = self.library_call_expression(call, body)? {
            return Ok(expr);
        }
        if let Some(expr) = self.py_collection_call_expression(call, body, type_hint)? {
            return Ok(expr);
        }
        if let Some(expr) = self.named_tuple_call_expression(call, body)? {
            return Ok(expr);
        }
        if let Some(expr) = self.stdlib_module_call_expression(call, body, type_hint)? {
            return Ok(expr);
        }
        if let Some(expr) = self.string_call_expression(call, body)? {
            return Ok(expr);
        }
        if let Some(expr) = self.collection_call_expression(call, body)? {
            return Ok(expr);
        }
        if let Some(expr) = self.numeric_module_call_expression(call, body, type_hint)? {
            return Ok(expr);
        }
        if let Some(error) = self.unsupported_deferred_stdlib_call(call) {
            return Err(error);
        }
        if let Some(expr) = self.cls_receiver_call_expression(call, body)? {
            return Ok(expr);
        }
        if let Some(expr) = self.protocol_call_expression(call, body)? {
            return Ok(expr);
        }
        if let Some(expr) = self.builtin_name_call_expression(call, body, type_hint, span)? {
            return Ok(expr);
        }
        if let Some(expr) = self.named_item_call_expression(call, body, type_hint)? {
            return Ok(expr);
        }
        if let Some(expr) = self.lazy_map_filter(call, body)? {
            return Ok(expr);
        }
        if let Some(error) = self.unmapped_import_use(call.func.as_ref(), span) {
            return Err(error);
        }
        if let Expr::Name(name) = call.func.as_ref()
            && self.is_failed_name(name.id.as_str())
        {
            return Err(SmeltError::cascade(span, name.id.as_str()));
        }
        if let Some(expr) = self.callable_expression_call(call, body)? {
            return Ok(expr);
        }

        Err(SmeltError::unsupported(
            span,
            "only calls to top-level functions, class constructors, and print() are supported",
        ))
    }

    /// `print(*values, sep=..., end=..., file=..., flush=...)`: the values'
    /// `str`s joined by `sep` (default `" "`) and followed by `end` (default
    /// `"\n"`), written as one text with nothing added (`ExprKind::PyWrite`);
    /// `None` for `sep` or `end` is the default. `file=` is `sys.stdout`,
    /// `sys.stderr` or an object with a `write` method; `flush=` must be a literal, and `True` writes the text at
    /// once.
    fn print_with_keywords(&mut self, call: &ruff_python_ast::ExprCall, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let str_ty = self.intern_type(Type::PyStr);
        let none_ty = self.intern_type(Type::UNDEFINED);
        let mut values = call.arguments.args.iter().map(|arg| self.expression(arg, body)).collect::<Result<Vec<_>, _>>()?;
        for value in &mut values {
            *value = self.held(*value, body);
        }
        let changes = |this: &Self, ty| this.prints_through_text(ty) || this.contains_mutable_container(ty);
        let block = self.held_before_text(&call.arguments.args, &mut values, changes, body);
        let mut sep = None;
        let mut end = None;
        let mut stderr = false;
        let mut flush = false;
        let mut file = None;
        for keyword in &call.arguments.keywords {
            let keyword_span = self.span(keyword.range);
            match keyword.arg.as_ref().map(ruff_python_ast::Identifier::as_str) {
                Some(slot @ ("sep" | "end")) => {
                    if matches!(keyword.value, Expr::NoneLiteral(_)) {
                        continue;
                    }
                    let value = self.expression(&keyword.value, body)?;
                    if Self::expr_ty(body, value) != str_ty {
                        return Err(SmeltError::unsupported(keyword_span, format!("print()'s `{slot}=` must be a str")));
                    }
                    if slot == "sep" { sep = Some(value) } else { end = Some(value) }
                }
                Some("file") => {
                    let stream = match &keyword.value {
                        Expr::Attribute(attr) if matches!(attr.value.as_ref(), Expr::Name(module) if self.import_aliases.get(module.id.as_str()).is_some_and(|target| target == "sys")) => attr.attr.as_str(),
                        _ => "",
                    };
                    match stream {
                        "stdout" => stderr = false,
                        "stderr" => stderr = true,
                        _ if keyword.value.is_none_literal_expr() => {}
                        _ => file = Some(self.expression(&keyword.value, body)?),
                    }
                }
                Some("flush") if matches!(keyword.value, Expr::BooleanLiteral(_) | Expr::NoneLiteral(_)) => {
                    flush = matches!(&keyword.value, Expr::BooleanLiteral(literal) if literal.value);
                }
                _ => return Err(SmeltError::unsupported(keyword_span, "print() takes `sep=`, `end=`, `file=` and a literal `flush=`")),
            }
        }
        let str_literal = |this: &mut Self, text: &str, inner: &mut Body| {
            let ty = this.intern_type(Type::PyStr);
            inner.push_expr(HirExpr { kind: ExprKind::Literal(Literal::String(text.to_owned())), ty, span })
        };
        let concat = |lhs: smelt_hir::ExprId, rhs: smelt_hir::ExprId, inner: &mut Body| {
            inner.push_expr(HirExpr { kind: ExprKind::BinOp { op: BinOp::Add, lhs, rhs }, ty: str_ty, span })
        };
        let mut text: Option<smelt_hir::ExprId> = None;
        for value in values {
            let value_span = Self::expr_span(body, value);
            let shown = self.python_text_expr(value, false, value_span, body)?;
            text = Some(text.map_or(shown, |previous| {
                let separator = sep.unwrap_or_else(|| str_literal(self, " ", body));
                let joined = concat(previous, separator, body);
                concat(joined, shown, body)
            }));
        }
        let ending = end.unwrap_or_else(|| str_literal(self, "\n", body));
        let written = text.map_or(ending, |joined| concat(joined, ending, body));
        if let Some(target) = file {
            let printed = self.print_to_object(target, written, flush, span, body)?;
            return Self::block_result(block, printed, body);
        }
        let printed = body.push_expr(HirExpr { kind: ExprKind::PyWrite { text: written, stderr, flush }, ty: none_ty, span });
        Self::block_result(block, printed, body)
    }

    /// `print(..., file=target)`: `target.write(text)`, then `target.flush()`
    /// where `flush=True` asks for it.
    #[expect(clippy::too_many_arguments, reason = "the parts of a `print` and its lowering position")]
    fn print_to_object(&mut self, target: smelt_hir::ExprId, text: smelt_hir::ExprId, flush: bool, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let block = body.push_block(span);
        let ty = Self::expr_ty(body, target);
        let held = self.bind_temporary(target, span, body, block);
        for (method, argument) in std::iter::once(("write", Some(text))).chain(flush.then_some(("flush", None))) {
            let receiver = body.push_expr(HirExpr { kind: ExprKind::Local(held), ty, span });
            let library = match argument {
                Some(value) => self.library_method_of(receiver, method, value, span, body)?,
                None => self.library_special_method(receiver, method, body)?,
            };
            let called = match library {
                Some(answer) => answer,
                None if self.class_method_dispatch(ty, method).is_some() => self.protocol_method_expr(ProtocolMethodCall { receiver, method: method.to_owned(), args: argument.into_iter().collect() }, body)?,
                None => return Err(SmeltError::unsupported(span, format!("print()'s `file=` must be sys.stdout, sys.stderr or an object with a `{method}` method"))),
            };
            body.push_stmt_to_block(block, HirStmt::Expr(called));
        }
        let none_ty = self.intern_type(Type::UNDEFINED);
        let none = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty: none_ty, span });
        Self::block_result(Some(block), none, body)
    }

    /// The static type of `receiver`, read without lowering it, when its
    /// shape names it directly: a local (as narrowed here), a module
    /// variable, a constructor call, a field, or a homogeneous container item.
    /// `None` for any other expression, whose type only lowering it tells.
    /// The items of a tuple of any length are a list ([`Self::items_view`]).
    fn static_receiver_type(&mut self, receiver: &Expr, body: &Body) -> Option<TypeId> {
        let held = self.static_held_type(receiver, body)?;
        Some(self.viewed_type(held))
    }

    /// [`Self::static_receiver_type`], a tuple of any length as itself.
    fn static_held_type(&mut self, written: &Expr, body: &Body) -> Option<TypeId> {
        if let Some(item) = self.typed_dict_item_type(written, body) {
            return Some(item);
        }
        let key = self.typed_dict_place(written, body);
        let receiver = key.as_ref().unwrap_or(written);
        // A test may have proved more of a module variable or an attribute.
        if let Some(tested @ (NarrowKey::Global(_) | NarrowKey::Field(..) | NarrowKey::GlobalField(..))) = self.narrowing_key(receiver)
            && let Some(proved) = self.scope.narrowed.get(tested)
        {
            return Some(proved);
        }
        if !receiver.is_name_expr()
            && let Some(answer) = self.library_static_type(receiver, body)
        {
            return Some(answer);
        }
        match receiver {
            Expr::Name(name) => {
                if let Some(&local) = self.scope.locals.get(name.id.as_str()) {
                    let tested = self.found_type(local, body);
                    return Some(tested.or_else(|| self.readable_narrowing(local, body)).unwrap_or_else(|| Self::local_ty(body, local)));
                }
                let item = match self.module_variables.get(name.id.as_str()) {
                    Some(variable) => variable.item,
                    None => *self.items.get(name.id.as_str())?,
                };
                match self.item_ref(item) {
                    Item::MutableGlobal(global) => Some(global.ty),
                    Item::Const(constant) => Some(constant.ty),
                    _ => None,
                }
            }
            Expr::Call(call) => {
                let Expr::Name(name) = call.func.as_ref() else {
                    return None;
                };
                if self.scope.locals.contains_key(name.id.as_str()) {
                    return None;
                }
                let item = self.items.get(name.id.as_str())?;
                match self.item_ref(*item) {
                    // Only lowering the arguments tells a generic class's.
                    Item::Class(class) if class.type_params.is_empty() => self.ctx.krate.types.lookup(&Type::Class { name: class.name, args: Vec::new() }),
                    // A container of `collections`, whose methods are not those of a class.
                    Item::Function(function) if !function.is_async => {
                        let returned = function.return_ty;
                        (self.py_collection_of(returned).is_some() || self.library_class_of(returned).is_some()).then_some(returned)
                    }
                    _ => None,
                }
            }
            // Indexing a homogeneous container determines the receiver
            // without evaluating the index or running a default factory.
            Expr::Subscript(sub) if !sub.slice.is_slice_expr() => {
                let owner = self.static_receiver_type(&sub.value, body)?;
                match self.ctx.krate.types.get(owner) {
                    Some(Type::Dict(_, value) | Type::List(value)) => Some(*value),
                    _ => self.py_collection_of(owner).map(|container| container.value),
                }
            }
            // `lib.app`, a variable of another module.
            Expr::Attribute(attr) if let Some(item) = self.module_member_item(attr) => match self.item_ref(item) {
                Item::MutableGlobal(global) => Some(global.ty),
                Item::Const(constant) => Some(constant.ty),
                _ => None,
            },
            Expr::Attribute(attr) => {
                let owner = self.static_receiver_type(&attr.value, body)?;
                let field = self.intern_name(attr.attr.as_str());
                self.field_type(owner, field).ok()
            }
            _ => None,
        }
    }

    /// Lower an ordinary zero-argument-`super()` method call.
    ///
    /// Generated subclasses flatten their base fields and carry each immediate
    /// base implementation under a collision-free synthetic alias. Calling it on
    /// `self` preserves concrete types while bypassing an override.
    fn super_method_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        method: &str,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(call.range());
        let (target, return_ty, receiver) = self.super_target(method, span, body)?;
        let own_class = Self::expr_ty(body, receiver);
        let callee = MemberCallee { item: target, label: &format!("super().{method}()"), is_bound: true, receiver: Some(own_class) };
        let (args, solution) = self.bound_member_args(call, callee, body)?;
        // What the arguments say of the method's own type parameters.
        let answered = self.instantiate(return_ty, &solution);
        let answer = self.super_alias_call((receiver, span), (method, args), answered, body)?;
        Ok(self.super_at_own_class(answer, own_class, method, body))
    }

    /// Lower `super().name` read as a value where the class after the
    /// enclosing one defines `name` as a property: a call of that property's
    /// getter on `self`, through the same alias a method call takes.
    fn super_property_read(
        &mut self,
        attr: &ruff_python_ast::ExprAttribute,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(attr.range());
        let getter = Self::super_getter_name(attr.attr.as_str());
        let (_, return_ty, receiver) = self.super_target(&getter, span, body)?;
        let own_class = Self::expr_ty(body, receiver);
        let answer = self.super_alias_call((receiver, span), (&getter, Vec::new()), return_ty, body)?;
        Ok(self.super_at_own_class(answer, own_class, attr.attr.as_str(), body))
    }

    /// The method a property `name` read through `super()` calls.
    fn super_getter_name(name: &str) -> String {
        format!("__smelt_get_{name}")
    }

    /// What `super().method` reaches from the class whose body is being
    /// lowered: the definition, its return type at the arguments this class gives
    /// the one that wrote it, and `self` as the receiver.
    fn super_target(
        &mut self,
        method: &str,
        span: Span,
        body: &mut Body,
    ) -> Result<(Option<ItemId>, TypeId, smelt_hir::ExprId), SmeltError> {
        let Some(&self_local) = self.scope.locals.get("self") else {
            return Err(SmeltError::unsupported(
                span,
                "super() method calls require a `self` receiver",
            ));
        };
        let class_ty = Self::local_ty(body, self_local);
        let Some(Type::Class { name: class_sym, .. }) =
            self.ctx.krate.types.get(class_ty).cloned()
        else {
            return Err(SmeltError::unsupported(
                span,
                "super() method calls require a class receiver",
            ));
        };
        // The call's type is its target's: the definition after this class in
        // its own MRO, else in the MRO of a class deriving from it (a mixin's
        // `super()` reaches a sibling base only in a subclass). `__init__`
        // answers `None` (`object.__init__` when nothing follows).
        let class_name = self.ctx.krate.symbols.get(class_sym).unwrap_or_default().to_owned();
        let target = self.method_after_in_mro(class_sym, class_sym, method).or_else(|| {
            self.ctx.krate.items.iter().find_map(|item| match item {
                Item::Class(candidate) if candidate.name != class_sym => {
                    self.method_after_in_mro(candidate.name, class_sym, method)
                }
                _ => None,
            })
        });
        let return_ty = match target.map(|found| self.item_ref(found)) {
            Some(Item::Function(function)) => {
                let written = function.return_ty;
                match function.owner {
                    FunctionOwner::ClassMethod { class, .. } => self.member_type(class_ty, class, written),
                    _ => written,
                }
            }
            _ if method == "__init__" => self.intern_type(Type::UNDEFINED),
            _ => {
                let (kind, member) = method
                    .strip_prefix("__smelt_get_")
                    .map_or(("method", method), |property| ("property", property));
                return Err(SmeltError::unsupported(
                    span,
                    format!("no class after `{class_name}` in its method resolution order has a {kind} `{member}`"),
                ));
            }
        };
        let receiver = body.push_expr(HirExpr {
            kind: ExprKind::Local(self_local),
            ty: class_ty,
            span,
        });
        Ok((target, return_ty, receiver))
    }

    /// The call of `method` on `receiver` (`self`) through the enclosing
    /// class's definer alias (`reserve_super_call_aliases`), resolved on
    /// whichever class runs this body.
    fn super_alias_call(
        &mut self,
        (receiver, span): (smelt_hir::ExprId, Span),
        (method, args): (&str, Vec<smelt_hir::ExprId>),
        return_ty: TypeId,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let class_sym = match self.ctx.krate.types.get(Self::expr_ty(body, receiver)) {
            Some(Type::Class { name, .. }) => *name,
            _ => return Err(SmeltError::unsupported(span, "super() class is not resolvable")),
        };
        let Some(definer) = self.ctx.krate.symbols.source(class_sym).map(ToOwned::to_owned) else {
            return Err(SmeltError::unsupported(span, "super() class is not resolvable"));
        };
        let alias = self.intern_synthesized_name(&Self::super_call_alias_name(&definer, method));
        Ok(body.push_expr(HirExpr {
            kind: ExprKind::Method {
                receiver,
                method: alias,
                args, type_args: smelt_hir::TypeArguments::NOT_ASKED },
            ty: return_ty,
            span,
        }))
    }

    /// Whether the method being lowered belongs to a class whose `__init__`
    /// is a method (`multiple_inheritance.rs`).
    fn enclosing_class_has_method_init(&self, body: &Body) -> bool {
        let Some(&self_local) = self.scope.locals.get("self") else {
            return false;
        };
        match self.ctx.krate.types.get(Self::local_ty(body, self_local)) {
            Some(Type::Class { name, .. }) => self
                .ctx
                .krate
                .symbols
                .get(*name)
                .is_some_and(|class| self.has_method_init(class)),
            _ => false,
        }
    }

    /// Try stdlib module / interop call handlers (datetime,
    /// `int()` construction, class-method and module-member dispatch, asyncio).
    fn stdlib_module_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
        type_hint: Option<TypeId>,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if let Some(expr) = self.datetime_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.class_static_method_call_expression(call, body, type_hint)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.class_method_call_expression(call, body, type_hint)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.module_member_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.asyncio_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.itertools_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        Ok(None)
    }

    /// Try string-method and regex-expansion call handlers in source order.
    fn string_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if let Some(expr) = self.str_format_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.py_str_method_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.string_case_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.string_trim_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.string_affix_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.string_search_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.string_replace_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.string_remove_affix_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.string_predicate_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.string_split_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.string_join_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        Ok(None)
    }

    /// Try dict/list/set collection-method call handlers, and the `requests.get`
    /// handler, in source order.
    fn collection_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if let Some(expr) = self.dict_projection_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.list_append_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.list_extend_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.list_insert_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.list_reverse_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.list_pop_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.collection_clear_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.set_method_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.list_copy_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.list_count_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.list_index_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.list_remove_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.list_sort_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.dict_popitem_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.dict_pop_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.requests_get_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.dict_get_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.dict_setdefault_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.dict_update_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.dict_copy_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        Ok(None)
    }

    /// Try math/random/json/re module-function call handlers in source order.
    fn numeric_module_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
        type_hint: Option<TypeId>,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if let Some(expr) = self.math_module_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.random_module_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.json_dumps_call_expression(call, body)? {
            return Ok(Some(expr));
        }
        if let Some(expr) = self.json_loads_call_expression(call, body, type_hint)? {
            return Ok(Some(expr));
        }
        Ok(None)
    }

    /// Whether `name` is bound by the program itself at this point: a local or
    /// local callback of the function being lowered, or a module item (a
    /// `def`, class, global or imported name). Such a name shadows the builtin
    /// of the same spelling.
    fn program_binds_name(&self, name: &str) -> bool {
        self.scope.locals.contains_key(name)
            || self.scope.local_callbacks.contains_key(name)
            || self.items.contains_key(name)
            || self.import_aliases.contains_key(name)
    }

    /// Whether `name` denotes the module `module` here: it is an import of
    /// that module (under any local name) and no local rebinds it.
    fn name_denotes_module(&self, name: &str, module: &str) -> bool {
        !self.scope.locals.contains_key(name)
            && self.import_aliases.get(name).is_some_and(|imported| imported == module)
    }

    /// Lower calls whose callee is a builtin name (`print`, `len`, container and
    /// primitive constructors, and the numeric/iterator builtins).
    fn builtin_name_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
        type_hint: Option<TypeId>,
        span: Span,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        // `print(...)` → CONSOLE_LOG_SYMBOL item (same as TS's `console.log`).
        if let Expr::Name(name) = call.func.as_ref() {
            // A builtin name the program binds itself (a `def`, class, global,
            // import or local spelled `abs`, `len`, `print`, …) is that binding.
            if self.program_binds_name(name.id.as_str()) {
                return Ok(None);
            }
            if name.id.as_str() == "getattr"
                && call.arguments.keywords.is_empty()
                && let [owner, key, rest @ ..] = call.arguments.args.as_ref()
                && rest.len() <= 1
                && let Some(field) = literal_key(key)
                && let Expr::Attribute(attr) = attribute_expr(owner, field, call.range())
            {
                return self.getattr_expression(&attr, rest.first(), body).map(Some);
            }
            if name.id.as_str() == "next"
                && let Some(expr) = self.next_call_expression(call, body, span)?
            {
                return Ok(Some(expr));
            }
            if name.id.as_str() == "iter"
                && let [iterable] = call.arguments.args.as_ref()
                && call.arguments.keywords.is_empty()
            {
                return self.iter_of(iterable, call.range(), body).map(Some);
            }
            if name.id.as_str() == "isinstance" {
                return self.isinstance_expression(call, body, span).map(Some);
            }
            if name.id.as_str() == "issubclass"
                && let Some(answer) = self.issubclass_expression(call, body, span)?
            {
                return Ok(Some(answer));
            }
            if name.id.as_str() == "type"
                && let Some(class) = self.exception_type_call(call, body, span)?
            {
                return Ok(Some(class));
            }
            if matches!(name.id.as_str(), "list" | "set" | "frozenset" | "dict" | "tuple")
                && let Some(expr) =
                    self.container_constructor_call_expression(call, body, type_hint)?
            {
                return Ok(Some(expr));
            }
            if matches!(name.id.as_str(), "bool" | "int" | "float" | "str")
                && let Some(expr) = self.primitive_cast_call_expression(call, body)?
            {
                return Ok(Some(expr));
            }
            if name.id.as_str() == "repr" {
                let [value_expr] = call.arguments.args.as_ref() else {
                    return Err(SmeltError::unsupported(span, "repr() requires exactly one argument"));
                };
                let value = self.expression(value_expr, body)?;
                return self.python_text_expr(value, true, span, body).map(Some);
            }
            if name.id.as_str() == "ascii" {
                let [value_expr] = call.arguments.args.as_ref() else {
                    return Err(SmeltError::unsupported(span, "ascii() requires exactly one argument"));
                };
                let value = self.expression(value_expr, body)?;
                return self.python_ascii_expr(value, span, body).map(Some);
            }
            if name.id.as_str() == "abs" {
                return self.numeric_abs_call_expression(call, body).map(Some);
            }
            if let Some(expr) = self.numeric_builtin_call_expression(name.id.as_str(), call, body, span)? {
                return Ok(Some(expr));
            }
            if matches!(name.id.as_str(), "max" | "min") {
                return self.numeric_extrema_call_expression(call, body).map(Some);
            }
            if name.id.as_str() == "sum"
                && let Some(expr) = self.numeric_sum_call_expression(call, body)?
            {
                return Ok(Some(expr));
            }
            if matches!(name.id.as_str(), "all" | "any")
                && let Some(expr) = self.bool_fold_call_expression(call, body)?
            {
                return Ok(Some(expr));
            }
            if name.id.as_str() == "sorted"
                && let Some(expr) = self.sorted_call_expression(call, body)?
            {
                return Ok(Some(expr));
            }
            if name.id.as_str() == "reversed"
                && let Some(expr) = self.reversed_call_expression(call, body)?
            {
                return Ok(Some(expr));
            }
            if name.id.as_str() == "enumerate"
                && let Some(expr) = self.enumerate_call_expression(call, body)?
            {
                return Ok(Some(expr));
            }
            if name.id.as_str() == "zip"
                && let Some(expr) = self.zip_call_expression(call, body)?
            {
                return Ok(Some(expr));
            }
            if name.id.as_str() == "range"
                && let Some(expr) = self.range_call_expression(call, body)?
            {
                return Ok(Some(expr));
            }
            if name.id.as_str() == "print"
                && let Some((held, block)) = self.held_print(call, body)?
            {
                let printed = self.expression(&Expr::Call(held), body)?;
                return Self::block_result(Some(block), printed, body).map(Some);
            }
            if name.id.as_str() == "print"
                && let Some(spread) = self.spread_print(call, body)
            {
                return self.expression(&Expr::Call(spread), body).map(Some);
            }
            if name.id.as_str() == "print" && !call.arguments.keywords.is_empty() {
                return self.print_with_keywords(call, span, body).map(Some);
            }
            if name.id.as_str() == "print" {
                let print_item = self.ensure_print_item(span);
                let none_ty = self.intern_type(Type::UNDEFINED);
                let callee = body.push_expr(HirExpr {
                    kind: ExprKind::Item(print_item, smelt_hir::TypeArguments::SYNTHESIZED_USE),
                    ty: none_ty,
                    span,
                });
                let mut args: Vec<_> = call
                    .arguments
                    .args
                    .iter()
                    .map(|a| self.expression(a, body))
                    .collect::<Result<_, _>>()?;
                // `print(x)` writes `str(x)`: a class instance's own text, or the
                // one the type argument of a type parameter's value answers.
                for arg in &mut args {
                    *arg = self.held(*arg, body);
                }
                let block = self.held_before_text(&call.arguments.args, &mut args, Self::prints_through_text, body);
                for arg in &mut args {
                    self.special_methods_ran(&[*arg], TEXT_METHODS, body);
                    if self.prints_through_text(Self::expr_ty(body, *arg)) {
                        let arg_span = Self::expr_span(body, *arg);
                        *arg = self.python_text_expr(*arg, false, arg_span, body)?;
                    }
                }
                let printed = body.push_expr(HirExpr {
                    kind: ExprKind::Call { callee, args },
                    ty: none_ty,
                    span,
                });
                return Self::block_result(block, printed, body).map(Some);
            }
            if name.id.as_str() == "len" {
                if call.arguments.args.len() != 1 {
                    return Err(SmeltError::unsupported(
                        span,
                        "len() requires exactly one argument",
                    ));
                }
                let [operand_expr] = call.arguments.args.as_ref() else {
                    return Err(SmeltError::unsupported(
                        span,
                        "len() requires exactly one argument",
                    ));
                };
                let operand = self.expression(operand_expr, body)?;
                return self.len_of(operand, span, body).map(Some);
            }
        }
        Ok(None)
    }

    /// The arguments of a call of the method or constructor `callee`, by
    /// parameter. Keywords bind its parameters by name, and a parameter left to
    /// its default gets the `None` its prologue replaces.
    pub(crate) fn member_call_args(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        callee: MemberCallee<'_>,
        body: &mut Body,
    ) -> Result<Vec<smelt_hir::ExprId>, SmeltError> {
        self.bound_member_args(call, callee, body).map(|(args, _)| args)
    }

    /// [`Self::member_call_args`], with what the call binds the type parameters
    /// to that the receiver leaves open: the method's own, and a constructor's
    /// class's.
    fn bound_member_args(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        callee: MemberCallee<'_>,
        body: &mut Body,
    ) -> Result<(Vec<smelt_hir::ExprId>, Instantiation), SmeltError> {
        let resolved = callee.item.and_then(|item| match self.item_ref(item) {
            Item::Function(function) => Some(function.clone()),
            _ => None,
        });
        // Asked of the callee's own parameters: a generic function that builds
        // `Box(x)` may name its parameter `T` as the class does.
        let is_generic = resolved.as_ref().is_some_and(|found| {
            let open = Instantiation::new(self.member_type_params(found));
            found.params.iter().any(|param| self.mentions_unbound(param.ty, &open))
        });
        let shape = callee.item.and_then(|item| self.call_shape_of(item));
        let packs = shape.as_ref().is_some_and(|known| known.parameters.takes_items || known.parameters.takes_names);
        let is_counted = call.arguments.keywords.is_empty() && !call.arguments.args.iter().any(Expr::is_starred_expr);
        if is_counted && !is_generic && !packs {
            let declared = self.parameter_types(callee);
            let mut args = Vec::with_capacity(call.arguments.args.len());
            for (index, arg) in call.arguments.args.iter().enumerate() {
                let hint = declared.get(index).copied().filter(|slot| !self.takes_other_containers(arg, *slot));
                args.push(self.expression_with_hint(arg, body, hint)?);
            }
            for (arg, param) in args.iter_mut().zip(declared) {
                let tuple = self.tuple_at_slot(*arg, param, body)?;
                let held = self.at_class_bound(tuple, param, body);
                *arg = self.float_at_slot(held, param, body)?;
            }
            return Ok((args, Instantiation::default()));
        }
        let label = callee.label;
        let span = self.span(call.range());
        let Some(function) = resolved else {
            return Err(SmeltError::unsupported(span, format!("{label} takes no keyword arguments")));
        };
        let receiver = self.unwritten_parameters(&function, callee.is_bound);
        let declared = function.params.get(receiver..).unwrap_or_default();
        // What the receiver leaves open stands for the types this call passes.
        let known = self.receiver_instantiation(&callee, &function);
        let mut type_params = self.member_type_params(&function);
        type_params.retain(|param| known.binding(*param).is_none());
        let params = declared.iter().map(|param| self.instantiate(param.ty, &known)).collect::<Vec<_>>();
        let param_names = declared
            .iter()
            .map(|param| self.ctx.krate.symbols.get(param.name).unwrap_or("").to_owned())
            .collect::<Vec<_>>();
        let mut variadics = shape.as_ref().map_or_else(Default::default, |passing| passing.variadics);
        if let Some(rest) = &mut variadics.vararg {
            rest.index = rest.index.saturating_sub(receiver);
            rest.after = rest.after.saturating_sub(receiver);
            rest.item_ty = self.instantiate(rest.item_ty, &known);
        }
        if let Some(rest) = &mut variadics.kwarg {
            rest.index = rest.index.saturating_sub(receiver);
            rest.value_ty = self.instantiate(rest.value_ty, &known);
        }
        let packed = self.packed_member_call(call, &param_names, &params, body)?;
        let given = packed.as_ref().map_or(call, |made| &made.call);
        let named = param_names.iter().cloned().zip(declared.iter().map(|param| param.ty)).collect::<Vec<_>>();
        let unpacking = self.unpacking_call(given, &named, &params, body);
        let direct = unpacking.as_ref().unwrap_or(given);
        let required = function.required_params.map_or(params.len(), |count| count.saturating_sub(receiver));
        let defaults = params
            .iter()
            .enumerate()
            .map(|(index, param)| {
                // A defaulted dataclass field is an `Optional` parameter whose
                // `None` the constructor's prologue replaces with the default.
                let defaulted = index >= required
                    || matches!(self.ctx.krate.types.get(*param), Some(Type::Optional(_, smelt_hir::Absence::Undefined)));
                defaulted.then(|| body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty: *param, span }))
            })
            .collect::<Vec<_>>();
        let (mut args, instantiation) = self.instantiated_call_args(
            direct,
            body,
            &CallableCallSignature {
                params: &params,
                param_names: Some(&param_names),
                vararg: variadics.vararg,
                kwarg: variadics.kwarg,
                defaults: &defaults,
                shape: shape.as_ref().map(|passing| &passing.parameters),
                label,
                type_params: &type_params,
                destination: None,
            },
        )?;
        if let Some(block) = packed.as_ref().and_then(|made| made.held)
            && let Some(first) = args.first_mut()
        {
            *first = Self::block_result(Some(block), *first, body)?;
        }
        Ok((args, instantiation))
    }

    /// How many leading parameters of `function` no source argument binds: the
    /// receiver of a bound method, and the packed `args` of an exception's
    /// constructor.
    fn unwritten_parameters(&self, function: &Function, is_bound: bool) -> usize {
        let first = function.params.first().and_then(|param| self.ctx.krate.symbols.get(param.name));
        let has_receiver = is_bound && matches!(function.owner, FunctionOwner::ClassMethod { .. }) && matches!(first, Some("self" | "this"));
        usize::from(has_receiver || first == Some("__smelt_args"))
    }

    /// The declared type of each parameter the arguments of a call bind.
    pub(crate) fn parameter_types(&self, callee: MemberCallee<'_>) -> Vec<TypeId> {
        let Some(Item::Function(function)) = callee.item.map(|item| self.item_ref(item)) else {
            return Vec::new();
        };
        let unwritten = self.unwritten_parameters(function, callee.is_bound);
        function.params.iter().skip(unwritten).map(|param| param.ty).collect()
    }

    /// Keep the arguments of a call running in the order the source writes
    /// them (`written`, by parameter): `f(b=second(), a=first())` runs
    /// `second` before `first`, and the call takes them by parameter.
    ///
    /// The argument the call evaluates first binds every one of them, so the
    /// receiver still comes before them all. A name, a literal and a function
    /// do nothing when evaluated and stay where they are, unless the name is one
    /// a nested function stores to: `show(b=n, a=bump())` passes the `n` from
    /// before `bump`.
    ///
    /// This says the order only. What has to be held because a later operand
    /// changes it is the MIR lowering's to decide, as for every other operation
    /// (`smelt-mir`, `lower/operand_order.rs`).
    fn evaluate_as_written(
        &mut self,
        args: &mut [Option<smelt_hir::ExprId>],
        written: &[usize],
        body: &mut Body,
    ) -> Result<(), SmeltError> {
        let shared = self.scope.locals.iter().filter(|(name, _)| !self.scope.own_names.contains(*name)).map(|(_, local)| *local).collect::<HashSet<_>>();
        let runs = |value: smelt_hir::ExprId, kinds: &Body| {
            kinds.exprs.get(usize::try_from(value.0).unwrap_or(usize::MAX)).is_some_and(|expr| match expr.kind {
                ExprKind::Local(local) => shared.contains(&local),
                ExprKind::Literal(_) | ExprKind::Item(..) | ExprKind::Closure(..) => false,
                _ => true,
            })
        };
        let effects = written
            .iter()
            .filter_map(|index| args.get(*index).copied().flatten().filter(|value| runs(*value, body)).map(|value| (*index, value)))
            .collect::<Vec<_>>();
        if effects.is_sorted_by_key(|(index, _)| *index) {
            return Ok(());
        }
        let span = effects.first().map_or_else(|| Span::new(self.file_id, 0, 0), |(_, value)| Self::expr_span(body, *value));
        let block = body.push_block(span);
        for (index, value) in &effects {
            let (ty, value_span) = (Self::expr_ty(body, *value), Self::expr_span(body, *value));
            let local = self.hold_operand(*value, ("__smelt_argument", value_span), body, block);
            let read = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span: value_span });
            if let Some(arg) = args.get_mut(*index) {
                *arg = Some(read);
            }
        }
        let first = effects.iter().map(|(index, _)| *index).min().and_then(|index| args.get_mut(index));
        if let Some(Some(arg)) = first {
            *arg = Self::block_result(Some(block), *arg, body)?;
        }
        Ok(())
    }

    /// The constructor of the class named `class`, when it has one.
    pub(super) fn constructor_of(&self, class: Symbol) -> Option<ItemId> {
        self.ctx.krate.items.iter().find_map(|item| match item {
            Item::Class(candidate) if candidate.name == class => candidate.constructor,
            _ => None,
        })
    }

    /// Whether one argument list does not do for `method` of every class of the
    /// union `receiver_ty`: a class packs its arguments (`*args`), or leaves some
    /// to a default of its own.
    fn binds_by_member(&self, call: &ruff_python_ast::ExprCall, receiver_ty: TypeId, method: &str) -> bool {
        let Some(Type::Union(members)) = self.ctx.krate.types.get(receiver_ty) else {
            return false;
        };
        members.iter().any(|member| {
            let Some(dispatch) = self.class_method_dispatch(*member, method) else {
                return false;
            };
            let packs = self.call_shape_of(dispatch.item).is_some_and(|shape| shape.parameters.takes_items || shape.parameters.takes_names);
            let taken = self.parameter_types(MemberCallee { item: Some(dispatch.item), label: method, is_bound: true, receiver: None }).len();
            packs || taken != call.arguments.len()
        })
    }

    /// The call `receiver.method(..)` on a union, with the arguments bound to
    /// the parameters of the class the receiver is of.
    fn call_of_each_member(&mut self, call: &ruff_python_ast::ExprCall, receiver: smelt_hir::ExprId, method: &str, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(call.range());
        self.union_member_dispatch(receiver, span, body, |this, member, arena| {
            let member_ty = Self::expr_ty(arena, member);
            let item = this.class_method_dispatch(member_ty, method).map(|dispatch| dispatch.item);
            let callee = MemberCallee { item, label: &format!("method '{method}'"), is_bound: true, receiver: Some(member_ty) };
            let args = this.member_call_args(call, callee, arena)?;
            this.protocol_method_expr(ProtocolMethodCall { receiver: member, method: method.to_owned(), args }, arena)
        })
    }

    /// The method whose parameters the arguments of a call on a union bind.
    ///
    /// One call passes one argument list to whichever arm it reaches, so every
    /// arm must name its parameters alike for a keyword. Without one there is
    /// no such method when the arms declare other types: the code generator
    /// converts the arguments in each arm.
    fn union_callee(
        &self,
        call: &ruff_python_ast::ExprCall,
        receiver_ty: TypeId,
        method: &str,
    ) -> Result<Option<ItemId>, SmeltError> {
        let Some(Type::Union(arms)) = self.ctx.krate.types.get(receiver_ty) else {
            return Ok(None);
        };
        let by_name = !call.arguments.keywords.is_empty();
        let mut shared = None;
        for arm in arms {
            let Some(dispatch) = self.class_method_dispatch(*arm, method) else {
                return Ok(None);
            };
            let Item::Function(function) = self.item_ref(dispatch.item) else {
                return Ok(None);
            };
            let names = function.params.iter().map(|param| param.name).collect::<Vec<_>>();
            let types = self.parameter_types(MemberCallee { item: Some(dispatch.item), label: method, is_bound: true, receiver: None });
            let Some((_, first_names, first_types)) = &shared else {
                shared = Some((dispatch.item, names, types));
                continue;
            };
            if by_name && *first_names != names {
                return Err(SmeltError::unsupported(
                    self.span(call.range()),
                    format!("keyword arguments of '{method}' need every class of the union to name its parameters alike"),
                ));
            }
            if !by_name && *first_types != types {
                return Ok(None);
            }
        }
        Ok(shared.map(|(item, ..)| item))
    }

    /// The type parameters a member's signature may name: its own and its
    /// class's.
    fn member_type_params(&self, function: &Function) -> Vec<Symbol> {
        let own = function.type_params.iter().map(|param| param.name);
        let (FunctionOwner::ClassMethod { class, .. } | FunctionOwner::ClassStaticMethod { class, .. } | FunctionOwner::Constructor { class }) = function.owner else {
            return own.collect();
        };
        let of_class = self.ctx.krate.items.iter().find_map(|item| match item {
            Item::Class(candidate) if candidate.name == class => Some(&candidate.type_params),
            _ => None,
        });
        own.chain(of_class.into_iter().flatten().map(|param| param.name)).collect()
    }

    /// What the receiver of a call says about the type parameters of the class
    /// declaring `function`.
    fn receiver_instantiation(&mut self, callee: &MemberCallee<'_>, function: &Function) -> Instantiation {
        match (callee.receiver, &function.owner) {
            (Some(receiver), FunctionOwner::ClassMethod { class, .. } | FunctionOwner::ClassStaticMethod { class, .. } | FunctionOwner::Constructor { class }) => {
                self.seen_from(receiver, *class)
            }
            _ => Instantiation::default(),
        }
    }

    /// The construction `Class(..)`: the value is the class at the type
    /// arguments `given` (`Stack[str]()`, or the slot it goes in), else at those
    /// its arguments bind.
    pub(crate) fn construction(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        class: Symbol,
        given: Option<TypeId>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(call.range());
        let label = format!("class '{}'", self.ctx.krate.symbols.source(class).unwrap_or_default());
        let receiver = given.and_then(|slot| self.slot_of_class(slot, class));
        let callee = MemberCallee { item: self.constructor_of(class), label: &label, is_bound: true, receiver };
        let (args, solved) = self.bound_member_args(call, callee, body)?;
        let ty = receiver.unwrap_or_else(|| self.solved_class_type(class, solved, span));
        Ok(body.push_expr(HirExpr { kind: ExprKind::New { class, args, type_args: smelt_hir::TypeArguments::NOT_ASKED }, ty, span }))
    }

    /// Lower a named function call or class constructor call resolved by item table.
    fn named_item_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
        type_hint: Option<TypeId>,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let span = self.span(call.range());
        let mut given = None;
        let is_class = |name: &String| self.items.get(name).is_some_and(|item| matches!(self.item_ref(*item), Item::Class(_)));
        // Named function call OR class constructor call. A hoisted nested
        // class is constructed through its qualified path (`Outer.Inner(..)`).
        let callee_name = match call.func.as_ref() {
            Expr::Name(name) => Some(name.id.to_string()),
            func @ Expr::Attribute(_) => self.nested_class_path(func),
            // `Stack[str]()`: the class at the type arguments given.
            Expr::Subscript(subscript) => {
                let class = self.nested_class_path(&subscript.value).or_else(|| {
                    let name = expr_type_name(&subscript.value).filter(|name| !self.scope.locals.contains_key(*name));
                    name.map(str::to_owned).filter(is_class)
                });
                if class.is_some() {
                    given = Some(self.annotation_to_hir(&call.func)?);
                }
                class
            }
            _ => None,
        };
        if let Some(name_str) = callee_name.as_deref() {
            if let Some(expr) = self.local_callable_call(call, name_str, body)? {
                return Ok(Some(expr));
            }
            if let Some(expr) = self.global_callable_call(call, name_str, body)? {
                return Ok(Some(expr));
            }
            if let Some(&item_id) = self.items.get(name_str) {
                let item = self.item_ref(item_id);
                match item {
                    Item::Class(c) => {
                        // Constructor call: `MyClass(args...)`
                        if matches!(c.kind, ClassKind::Abstract) {
                            return Err(SmeltError::unsupported(
                                span,
                                format!("abstract class '{name_str}' cannot be constructed"),
                            ));
                        }
                        let class = c.name;
                        return self.construction(call, class, given.or(type_hint), body).map(Some);
                    }
                    Item::Function(f) => {
                        let function = f.clone();
                        let return_ty = function.return_ty;
                        let callee = body.push_expr(HirExpr {
                            kind: ExprKind::Item(item_id, smelt_hir::TypeArguments::NOT_ASKED),
                            ty: self.function_item_type(&function),
                            span,
                        });
                        let shape = self.call_shape_of(item_id);
                        let params = function
                            .params
                            .iter()
                            .map(|param| param.ty)
                            .collect::<Vec<_>>();
                        let param_names = function
                            .params
                            .iter()
                            .map(|param| {
                                self.ctx
                                    .krate
                                    .symbols
                                    .get(param.name)
                                    .unwrap_or("")
                                    .to_owned()
                            })
                            .collect::<Vec<_>>();
                        // A parameter past `required_params` has a default the
                        // callee applies: a call that leaves it out passes `None`.
                        let required = function.required_params.unwrap_or(params.len());
                        let defaults = params
                            .iter()
                            .enumerate()
                            .map(|(index, param)| {
                                (index >= required).then(|| {
                                    body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty: *param, span })
                                })
                            })
                            .collect::<Vec<_>>();
                        let type_params = function.type_params.iter().map(|param| param.name).collect::<Vec<_>>();
                        let (args, instantiation) = self.instantiated_call_args(
                            call,
                            body,
                            &CallableCallSignature {
                                params: &params,
                                param_names: Some(&param_names),
                                vararg: shape.as_ref().and_then(|known| known.variadics.vararg),
                                kwarg: shape.as_ref().and_then(|known| known.variadics.kwarg),
                                shape: shape.as_ref().map(|known| &known.parameters),
                                defaults: &defaults,
                                label: "function",
                                type_params: &type_params,
                                destination: type_hint.map(|slot| (return_ty, slot)),
                            },
                        )?;
                        let call_ty = self.call_result(return_ty, instantiation, type_hint, span);
                        return Ok(Some(body.push_expr(HirExpr {
                            kind: ExprKind::Call { callee, args },
                            ty: call_ty,
                            span,
                        })));
                    }
                    Item::Interface(_)
                    | Item::TypeAlias(_)
                    | Item::Const(_)
                    | Item::MutableGlobal(_) => {}
                }
            }
        }
        Ok(None)
    }

    /// Lower a call whose callee is a local closure or function-typed local.
    ///
    /// The local hides a module function or class of the same name, as Python
    /// resolves the name. An optional callback (`Callable[[T], bool] | None`)
    /// is called where a test proved it present, at its narrowed type.
    fn local_callable_call(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        name: &str,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(local) = self.scope.locals.get(name).copied() else {
            return Ok(None);
        };
        let local_ty = self
            .readable_narrowing(local, body)
            .unwrap_or_else(|| Self::local_ty(body, local));
        let Some(Type::Function(function)) = self.ctx.krate.types.get(local_ty).cloned() else {
            return Ok(None);
        };
        let callback_meta = self.scope.local_callbacks.get(name).cloned().or_else(|| self.described_callback(local_ty, call, body));
        let defaults = callback_meta
            .as_ref()
            .map_or_else(|| self.omitted_values(&function.params, self.span(call.range()), body), |callback| callback.defaults.clone());
        let names = callback_meta.as_ref().map(|callback| callback.names.as_slice()).filter(|names| names.len() == function.params.len());
        let callee = self.identifier_expression(name, call.func.range(), body)?;
        if callback_meta.as_ref().is_none_or(|callback| callback.shape.is_none())
            && let Some(held) = self.held_call(callee, call, body)?
        {
            return Ok(Some(held));
        }
        let args = self.callable_call_args(
            call,
            body,
            &CallableCallSignature {
                params: &function.params,
                param_names: names,
                vararg: callback_meta.as_ref().and_then(|callback| callback.vararg),
                kwarg: callback_meta.as_ref().and_then(|callback| callback.kwarg),
                shape: callback_meta.as_ref().and_then(|callback| callback.shape.as_ref()),
                defaults: &defaults,
                label: "closure",
                type_params: &[],
                destination: None,
            },
        )?;
        Ok(Some(body.push_expr(HirExpr {
            kind: ExprKind::ClosureCall { callee, args },
            ty: function.return_ty,
            span: self.span(call.range()),
        })))
    }

    /// Lower a call of a module global holding a function value
    /// (`handler = lambda x: x + 1`, then `handler(2)` anywhere in the
    /// module): read the global, then call the closure it holds.
    ///
    /// Such a global's lambda has neither defaults nor `*args`/`**kwargs`
    /// (see `lambda_with_call_metadata`), so the call binds its arguments to
    /// the function type's parameters alone.
    fn global_callable_call(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        name: &str,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if self.scope.locals.contains_key(name) {
            return Ok(None);
        }
        let Some(&item_id) = self.items.get(name) else {
            return Ok(None);
        };
        let Item::MutableGlobal(global) = self.item_ref(item_id) else {
            return Ok(None);
        };
        let global_ty = global.ty;
        let Some(Type::Function(function)) = self.ctx.krate.types.get(global_ty).cloned() else {
            return Ok(None);
        };
        let callee = self.identifier_expression(name, call.func.range(), body)?;
        let described = self.described_callback(global_ty, call, body);
        if described.as_ref().is_none_or(|callback| callback.shape.is_none())
            && let Some(held) = self.held_call(callee, call, body)?
        {
            return Ok(Some(held));
        }
        let defaults = self.omitted_values(&function.params, self.span(call.range()), body);
        let args = self.callable_call_args(
            call,
            body,
            &CallableCallSignature {
                params: &function.params,
                param_names: described.as_ref().map(|callback| callback.names.as_slice()),
                vararg: described.as_ref().and_then(|callback| callback.vararg),
                kwarg: described.as_ref().and_then(|callback| callback.kwarg),
                defaults: &defaults,
                shape: described.as_ref().and_then(|callback| callback.shape.as_ref()),
                label: "closure",
                type_params: &[],
                destination: None,
            },
        )?;
        Ok(Some(body.push_expr(HirExpr {
            kind: ExprKind::ClosureCall { callee, args },
            ty: function.return_ty,
            span: self.span(call.range()),
        })))
    }

    /// What a call of a callable value passes for each parameter it leaves out:
    /// nothing, where the callable's type says that the parameter may be left
    /// to its default.
    fn omitted_values(&self, params: &[TypeId], span: Span, body: &mut Body) -> Vec<Option<smelt_hir::ExprId>> {
        let may_omit = |ty: TypeId| matches!(self.ctx.krate.types.get(ty), Some(Type::Optional(_, smelt_hir::Absence::Undefined)));
        params.iter().map(|ty| may_omit(*ty).then(|| body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty: *ty, span }))).collect()
    }

    /// Lower a call whose callee expression has a statically known function type.
    fn callable_expression_call(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if matches!(call.func.as_ref(), Expr::Name(_)) {
            return Ok(None);
        }
        let callee = match call.func.as_ref() {
            Expr::Attribute(method) if smelt_stdlib::PY_LIBRARY_CLASSES.iter().any(|class| Self::library_members(class, method.attr.as_str()).next().is_some()) => {
                let receiver = self.expression(&method.value, body)?;
                if let Some(answer) = self.library_method_call(receiver, method, call, body)? {
                    return Ok(Some(answer));
                }
                self.attribute_expression(receiver, method, body)?
            }
            written => self.callable_operand(written, body, None)?,
        };
        let callee_ty = Self::expr_ty(body, callee);
        let Some(Type::Function(function)) = self.ctx.krate.types.get(callee_ty).cloned() else {
            return Ok(None);
        };
        let described = self.described_callback(callee_ty, call, body);
        if described.as_ref().is_none_or(|callback| callback.shape.is_none())
            && let Some(held) = self.held_call(callee, call, body)?
        {
            return Ok(Some(held));
        }
        let defaults = self.omitted_values(&function.params, self.span(call.range()), body);
        let args = self.callable_call_args(
            call,
            body,
            &CallableCallSignature {
                params: &function.params,
                param_names: described.as_ref().map(|callback| callback.names.as_slice()),
                vararg: described.as_ref().and_then(|callback| callback.vararg),
                kwarg: described.as_ref().and_then(|callback| callback.kwarg),
                defaults: &defaults,
                shape: described.as_ref().and_then(|callback| callback.shape.as_ref()),
                label: "callable expression",
                type_params: &[],
                destination: None,
            },
        )?;
        Ok(Some(body.push_expr(HirExpr {
            kind: ExprKind::ClosureCall { callee, args },
            ty: function.return_ty,
            span: self.span(call.range()),
        })))
    }

    /// `next(g)` / `next(g, default)` on a generator: one resumption
    /// (`generator_resume_expression`), or on an object with a `__next__`.
    fn next_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
        span: Span,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let (generator_ast, default_ast) = match (call.arguments.args.as_ref(), call.arguments.keywords.is_empty()) {
            ([generator], true) => (generator, None),
            ([generator, default], true) => (generator, Some(default)),
            _ => return Ok(None),
        };
        let generator = self.expression(generator_ast, body)?;
        let item = match self.ctx.krate.types.get(Self::expr_ty(body, generator)) {
            Some(&Type::Generator { is_async: false, yield_ty, .. }) => Some(yield_ty),
            _ => None,
        };
        // An `int` beside a generator of `float`s is answered as the `int` it is.
        let hint = item.filter(|ty| !matches!(self.ctx.krate.types.get(*ty), Some(Type::Float)));
        let default = default_ast.map(|written| self.expression_with_hint(written, body, hint)).transpose()?;
        if item.is_none() {
            return self.next_of_object((generator, default), call.range(), body).map(Some);
        }
        // Both arguments are evaluated before the generator is resumed.
        let evaluated_in = default_ast.filter(|written| !written.is_literal_expr()).map(|_| body.push_block(span));
        let [resumed, fallback] = [Some(generator), default].map(|argument| argument.map(|value| evaluated_in.map_or(value, |held| self.held_value(value, held, body))));
        let result = self.generator_resume_expression(resumed.unwrap_or(generator), None, smelt_hir::GeneratorResumeKind::Next, fallback, span, body)?;
        Self::block_result(evaluated_in, result, body).map(Some)
    }

    /// `g.send(value)` on a generator: resume it with `value` as the result of
    /// the `yield` it is suspended at (`generator_resume_expression`). `None`
    /// when the receiver is not a generator.
    fn generator_send_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Attribute(attr) = call.func.as_ref() else {
            return Ok(None);
        };
        let method = attr.attr.as_str();
        if !matches!(method, "send" | "throw" | "close") {
            return Ok(None);
        }
        let generator = self.expression(&attr.value, body)?;
        let Some(Type::Generator { is_async: false, next_ty, .. }) = self.ctx.krate.types.get(Self::expr_ty(body, generator)).cloned() else {
            return Ok(None);
        };
        let span = self.span(call.range());
        match (method, call.arguments.args.as_ref(), call.arguments.keywords.as_ref()) {
            ("send", [sent_ast], []) => {
                // A value assignable to the send type is converted to it where
                // it is sent (`int` into an `Optional[int]` channel).
                let sent = self.expression_with_hint(sent_ast, body, Some(next_ty))?;
                if !self.type_assignable_to(Self::expr_ty(body, sent), next_ty) {
                    return Err(SmeltError::unsupported(span, "generator.send() needs a value of the generator's send type"));
                }
                self.generator_send_expression(generator, sent, span, body).map(Some)
            }
            ("throw", [thrown_ast], []) => {
                let thrown = self.thrown_into_generator(thrown_ast, body)?;
                self.generator_resume_expression(generator, Some(thrown), smelt_hir::GeneratorResumeKind::Throw, None, span, body)
                    .map(Some)
            }
            ("close", [], []) => self.generator_close_expression(generator, span, body).map(Some),
            ("send", ..) => Err(SmeltError::unsupported(span, "generator.send() takes one value")),
            ("throw", ..) => Err(SmeltError::unsupported(
                span,
                "generator.throw() takes one exception (the three-argument form is deprecated)",
            )),
            _ => Err(SmeltError::unsupported(span, "generator.close() takes no arguments")),
        }
    }

    /// Distribute a call over a choice of callees so each immediate lambda
    /// learns its parameter types from the arguments. Only the chosen branch
    /// evaluates those arguments. In `(f or (lambda ...))(x)`, hold `f` once
    /// before testing it, including when obtaining it runs user code.
    fn selected_lambda_call(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
        type_hint: Option<TypeId>,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let branch = |callee: &Expr| Box::new(Expr::Call(ruff_python_ast::ExprCall {
            func: Box::new(callee.clone()),
            ..call.clone()
        }));
        let mut block = None;
        let (test, yes, no) = match call.func.as_ref() {
            Expr::If(choice) if choice.body.is_lambda_expr() || choice.orelse.is_lambda_expr() => {
                (choice.test.clone(), branch(&choice.body), branch(&choice.orelse))
            }
            Expr::BoolOp(choice) if choice.op == BoolOp::Or => {
                let [first, fallback @ Expr::Lambda(_)] = choice.values.as_slice() else {
                    return Ok(None);
                };
                let mut held = first.clone();
                let before = body.push_block(self.span(call.range()));
                self.hold_value(&mut held, before, body)?;
                block = Some(before);
                (Box::new(held.clone()), branch(&held), branch(fallback))
            }
            _ => return Ok(None),
        };
        let choice = ruff_python_ast::ExprIf {
            node_index: ruff_python_ast::AtomicNodeIndex::NONE,
            range: call.range(),
            test,
            body: yes,
            orelse: no,
        };
        let answer = self.if_expression(&choice, body, type_hint)?;
        Self::block_result(block, answer, body).map(Some)
    }

    /// Lower `(lambda x, y: body)(a, b)`, a lambda called where it is written.
    ///
    /// The call is the lambda's only use, so its arguments are the context
    /// that types its parameters: each parameter takes its argument's static
    /// type, the body lowers under those, and the lambda's return type is its
    /// body's. Python evaluates the lambda expression (its defaults) before
    /// the arguments; `ClosureCall` keeps that order, callee first. Only
    /// positional arguments are typed this way: a keyword or starred argument
    /// names no parameter position.
    fn immediate_lambda_call(
        &mut self,
        lambda: &ruff_python_ast::ExprLambda,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(call.range());
        if !call.arguments.keywords.is_empty() || call.arguments.args.iter().any(|arg| matches!(arg, Expr::Starred(_))) {
            return Err(SmeltError::unsupported(
                span,
                "an immediately called lambda takes positional arguments only",
            ));
        }
        let args = call
            .arguments
            .args
            .iter()
            .map(|arg| self.expression(arg, body).map(|value| self.whole_tuple(value, body)))
            .collect::<Result<Vec<_>, _>>()?;
        let params = args.iter().map(|arg| Self::expr_ty(body, *arg)).collect::<Vec<_>>();
        let closure = self.lambda_closure(lambda, &params, None, body)?;
        Ok(body.push_expr(HirExpr {
            kind: ExprKind::ClosureCall { callee: closure.expr, args },
            ty: closure.return_ty,
            span,
        }))
    }

    /// Lower and validate Python call arguments for a callable that declares
    /// no type parameters of its own.
    fn callable_call_args(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
        signature: &CallableCallSignature<'_>,
    ) -> Result<Vec<smelt_hir::ExprId>, SmeltError> {
        self.instantiated_call_args(call, body, signature).map(|(args, _)| args)
    }

    /// Lower and validate Python call arguments for a statically typed
    /// callable, with what this call binds the callee's type parameters to.
    fn instantiated_call_args(
        &mut self,
        written: &ruff_python_ast::ExprCall,
        body: &mut Body,
        signature: &CallableCallSignature<'_>,
    ) -> Result<(Vec<smelt_hir::ExprId>, Instantiation), SmeltError> {
        let spread = self.spread_tuples(written, body);
        let displayed = Self::spread_displays(spread.as_ref().unwrap_or(written));
        let call = displayed.as_ref().or(spread.as_ref()).unwrap_or(written);
        let mut instantiation = Instantiation::new(signature.type_params.to_vec());
        if let Some((returned, slot)) = signature.destination {
            self.collect_destination(returned, slot, &mut instantiation);
        }
        let span = self.span(call.range());
        let supplied_positional_count = call.arguments.args.len();
        if signature.param_names.is_none()
            && signature.kwarg.is_none()
            && !call.arguments.keywords.is_empty()
        {
            return Err(SmeltError::unsupported(
                span,
                format!(
                    "{} keyword arguments require a **kwargs parameter",
                    signature.label
                ),
            ));
        }
        let packed_param_start = signature
            .vararg
            .map(|meta| meta.index)
            .or_else(|| signature.kwarg.map(|meta| meta.index))
            .unwrap_or(signature.params.len());
        let mut at_run_time = self.run_time_arguments(call, signature, &instantiation, body)?;
        if at_run_time.is_none() && signature.vararg.is_none() && supplied_positional_count > packed_param_start
        {
            return Err(SmeltError::unsupported(
                span,
                format!(
                    "{} call argument count does not match parameters",
                    signature.label
                ),
            ));
        }
        // Positional arguments are lowered with the corresponding parameter
        // type as an expected-type hint. This is what lets a `lambda` argument
        // recover its parameter/return types from a `Callable[...]` parameter
        // (a bare lambda has no annotations of its own); it is otherwise inert
        // because the argument type is re-checked against the parameter below.
        let positional_params = signature.vararg.map_or(packed_param_start, |meta| meta.after);
        let positional = call
            .arguments
            .args
            .iter()
            .take(if at_run_time.is_some() { 0 } else { positional_params })
            .enumerate()
            .map(|(index, arg)| self.call_argument(arg, signature.params.get(index).copied(), &instantiation, body))
            .collect::<Result<Vec<_>, _>>()?;
        let mut fixed_args = at_run_time.as_mut().map_or_else(|| (0..packed_param_start).map(|_| None).collect(), |bound| std::mem::take(&mut bound.fixed));
        for (index, arg) in positional.into_iter().enumerate() {
            fixed_args[index] = Some(arg);
        }
        let mut extra_keywords = Vec::new();
        let mut order = (0..supplied_positional_count.min(positional_params)).chain(signature.vararg.map(|meta| meta.index)).collect::<Vec<_>>();
        if let Some(bound) = &at_run_time {
            extra_keywords.extend(&bound.keywords);
        }
        // The receiver of a bound method is no parameter of this call.
        let positional_only = signature.shape.map_or(0, |shape| shape.positional_only.saturating_sub(shape.parameters.len().saturating_sub(packed_param_start)));
        for keyword in call.arguments.keywords.iter().filter(|_| at_run_time.is_none()) {
            let Some(name) = keyword.arg.as_ref().map(|name| name.as_str()) else {
                extra_keywords.push(keyword);
                continue;
            };
            let named_index = signature.param_names.and_then(|names| {
                names
                    .iter()
                    .take(packed_param_start)
                    .enumerate()
                    .position(|(index, candidate)| index >= positional_only && candidate == name)
            });
            let Some(index) = named_index else {
                extra_keywords.push(keyword);
                continue;
            };
            if fixed_args[index].is_some() {
                return Err(SmeltError::unsupported(
                    self.span(keyword.range),
                    format!(
                        "{} call supplies parameter '{name}' more than once",
                        signature.label
                    ),
                ));
            }
            fixed_args[index] = Some(self.call_argument(&keyword.value, signature.params.get(index).copied(), &instantiation, body)?);
            order.push(index);
        }
        if signature.kwarg.is_none() && !extra_keywords.is_empty() {
            return Err(SmeltError::unsupported(
                span,
                format!("{} call has an unknown keyword argument", signature.label),
            ));
        }
        let mut supplied_args = Vec::with_capacity(signature.params.len());
        let passed: Vec<bool> = fixed_args.iter().map(Option::is_some).collect();
        for (index, supplied) in fixed_args.into_iter().enumerate() {
            if let Some(arg) = supplied {
                supplied_args.push(arg);
                continue;
            }
            let Some(default) = signature.defaults.get(index).and_then(|default| *default) else {
                return Err(SmeltError::unsupported(
                    span,
                    format!(
                        "{} call argument count does not match parameters",
                        signature.label
                    ),
                ));
            };
            supplied_args.push(CallArgument::Lowered(default));
        }
        let packed_args = signature
            .vararg
            .map(|meta| {
                let given = at_run_time.as_ref().map_or_else(|| call.arguments.args.get(meta.after..).unwrap_or_default(), |bound| bound.items.as_slice());
                let callable = (self.callable_type(meta.item_ty).is_some() && !self.mentions_unbound(meta.item_ty, &instantiation)).then_some(meta.item_ty);
                self.packed_arguments(given, callable, body).map(|packed| (meta.item_ty, packed))
            })
            .transpose()?;
        // What the call says about the callee's type parameters: the type of
        // each value it passes. A parameter left to its default says nothing.
        for (index, param) in signature.params.iter().enumerate().take(supplied_args.len()) {
            if let CallArgument::Lowered(arg) = supplied_args[index]
                && passed[index]
                && self.module_function_argument(arg, body).is_none()
            {
                let supplied = Self::expr_ty(body, arg);
                self.collect_type_evidence(*param, supplied, EvidencePosition::Lower, &mut instantiation);
            }
        }
        if let Some((item_ty, packed)) = &packed_args {
            for supplied in self.packed_item_types(packed, body) {
                self.collect_type_evidence(*item_ty, supplied, EvidencePosition::Lower, &mut instantiation);
            }
        }
        if let Some(meta) = signature.kwarg
            && !meta.is_typed_dict
            && self.mentions_unbound(meta.value_ty, &instantiation)
        {
            for supplied in self.keyword_value_types(&extra_keywords, body)? {
                self.collect_type_evidence(meta.value_ty, supplied, EvidencePosition::Lower, &mut instantiation);
            }
        }
        self.solve_type_evidence(&mut instantiation);
        let mut lowered = self.callback_arguments(&supplied_args, signature, &mut instantiation, body)?.into_iter().map(Some).collect::<Vec<_>>();
        if let Some((item_ty, packed)) = packed_args {
            let item = self.instantiate(item_ty, &instantiation);
            lowered.push(Some(self.packed_tuple(packed, item, span, body)?));
        }
        if at_run_time.is_none() {
            self.evaluate_as_written(&mut lowered, &order, body)?;
        }
        let mut args = lowered.into_iter().flatten().collect::<Vec<_>>();
        if let Some(meta) = signature.kwarg {
            let value_ty = self.instantiate(meta.value_ty, &instantiation);
            args.push(if meta.is_typed_dict {
                let items = extra_keywords.iter().map(|keyword| keyword_item(keyword)).collect();
                let display = ruff_python_ast::ExprDict { node_index: ruff_python_ast::AtomicNodeIndex::default(), range: call.range(), items };
                self.typed_dict_made(&display, value_ty, body)?
            } else {
                self.kwargs_argument(&extra_keywords, value_ty, span, body)?
            });
        }
        if let Some(bound) = &at_run_time {
            match args.first_mut() {
                Some(first) => *first = Self::block_result(Some(bound.block), *first, body)?,
                None => self.scope.check_before_call = Some(bound.block),
            }
        }
        // Each argument is checked against its parameter as this call
        // instantiates it.
        let expected_types = signature
            .params
            .iter()
            .map(|param| self.instantiate(*param, &instantiation))
            .collect::<Vec<_>>();
        for ((arg, expected), declared) in args.iter_mut().zip(&expected_types).zip(signature.params) {
            *arg = self.plain_dict_at(*arg, *expected, body)?;
            *arg = self.tuple_at_slot(*arg, *expected, body)?;
            *arg = self.held_for(*arg, *expected, body);
            *arg = self.tested_read_for(*arg, *expected, body);
            *arg = self.at_exception_slot(*arg, *expected, body);
            let supplied = Self::expr_ty(body, *arg);
            // An argument to a TypeScript function crosses into TypeScript's
            // view of its text (`smelt_hir::language_view`).
            if supplied != *expected
                && smelt_hir::language_view::view_in(
                    &mut self.ctx.krate.types,
                    *expected,
                    smelt_hir::language_view::SourceLanguage::Python,
                ) == supplied
            {
                let arg_span = body.exprs.get(usize::try_from(arg.0).unwrap_or(usize::MAX)).map_or(span, |expr| expr.span);
                *arg = body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value: *arg }, ty: *expected, span: arg_span });
                continue;
            }
            // A literal `None` is the absent value of a parameter that admits
            // `None` (`x: int | None`, or a defaulted one): it takes the
            // parameter's type, as the `None` an omitted argument passes does.
            if supplied != *expected
                && self.admits_none_member(*expected)
                && matches!(
                    body.exprs.get(usize::try_from(arg.0).unwrap_or(usize::MAX)),
                    Some(HirExpr { kind: ExprKind::Literal(Literal::None), .. })
                )
            {
                let arg_span = body.exprs.get(usize::try_from(arg.0).unwrap_or(usize::MAX)).map_or(span, |expr| expr.span);
                *arg = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty: *expected, span: arg_span });
                // Where the parameter's type comes from this call, the `None`
                // enters as a value of it: a bare constant would say `T` is
                // `None`, against the other arguments.
                if expected != declared {
                    *arg = body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value: *arg }, ty: *expected, span: arg_span });
                }
                continue;
            }
            if let Some(shared) = self.shared_container(*arg, *expected, body) {
                *arg = shared;
                continue;
            }
            // A value is an `Optional` of its own type (a defaulted
            // parameter), of the union declaring its type as an arm, and an
            // instance of each of its class's bases.
            if !self.is_value_of(supplied, *expected)
                && !self.structurally_conforms(*expected, supplied)
            {
                return Err(SmeltError::unsupported(
                    span,
                    format!(
                        "{} call argument type does not match parameter",
                        signature.label
                    ),
                ));
            }
            let is_dynamic = self.holds_python_value(*expected) || self.holds_python_value(supplied) || self.bound_of(supplied).is_some();
            if is_dynamic || smelt_hir::bools_at_ints(&self.ctx.krate.types, supplied, *expected) || self.has_int_at_float(supplied, *expected) || self.is_member_at_value(supplied, *expected) {
                *arg = self.at_dynamic_slot(*arg, *expected, body)?;
                continue;
            }
            // An argument for a parameter that mentions `T` enters the call at
            // the type this call gives it (a `Dog` for `T = Animal` is an
            // `Animal`), so that every argument agrees on what `T` is.
            if supplied != *expected && expected != declared {
                let arg_span = Self::expr_span(body, *arg);
                *arg = body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value: *arg }, ty: *expected, span: arg_span });
            }
        }
        Ok((args, instantiation))
    }

    /// The module function `arg` names, when the argument is one.
    fn module_function_argument(&self, arg: smelt_hir::ExprId, body: &Body) -> Option<ItemId> {
        let index = usize::try_from(arg.0).unwrap_or(usize::MAX);
        match body.exprs.get(index)?.kind {
            ExprKind::Item(item, _) if matches!(self.item_ref(item), Item::Function(_)) => Some(item),
            _ => None,
        }
    }

    /// The callable a parameter of type `ty` takes: `Callable[..]`, or the one
    /// of a `Callable[..] | None`.
    fn callable_type(&self, ty: TypeId) -> Option<&FunctionType> {
        match self.ctx.krate.types.get(ty)? {
            Type::Function(function) => Some(function),
            Type::Optional(inner, _) => self.callable_type(*inner),
            // The one callable of a union.
            Type::Union(members) => {
                let mut callables = members.iter().filter_map(|member| self.callable_type(*member));
                callables.next().filter(|_| callables.next().is_none())
            }
            _ => None,
        }
    }

    /// Lower one argument of a call against the parameter it is passed for, or
    /// keep a lambda until the call binds what it receives.
    ///
    /// The parameter's type is the argument's expected-type hint once it
    /// mentions no type parameter this call has yet to bind. A lambda has no
    /// types of its own, so for such a parameter it waits for the other
    /// arguments (`callback_arguments`).
    fn call_argument<'call>(
        &mut self,
        arg: &'call Expr,
        param: Option<TypeId>,
        instantiation: &Instantiation,
        body: &mut Body,
    ) -> Result<CallArgument<'call>, SmeltError> {
        let hint = param.filter(|ty| !self.mentions_unbound(*ty, instantiation));
        if let Expr::Lambda(lambda) = arg
            && hint.is_none()
            && lambda.parameters.is_some()
            && param.is_some_and(|ty| self.callable_type(ty).is_some())
        {
            return Ok(CallArgument::Lambda(lambda));
        }
        if hint.is_none() && param.is_some() && Self::is_typed_by_its_slot(arg) {
            return Ok(CallArgument::Waiting(arg));
        }
        if let Some(reference) = param.and_then(|ty| {
            let expected = self.instantiate(ty, instantiation);
            self.unpacking_reference(arg, ty, expected, body)
        }) {
            return Ok(CallArgument::Reference(Box::new(reference)));
        }
        if let Expr::Lambda(lambda) = arg
            && hint.is_none()
            && param.is_some_and(|ty| self.callable_type(ty).is_some())
        {
            return Ok(CallArgument::Lambda(lambda));
        }
        if hint.is_none()
            && let Some(arity) = param.and_then(|ty| self.callable_type(ty)).map(|callable| callable.params.len())
            && let Some(reference) = self.callable_reference(arg, arity, body)
        {
            return Ok(CallArgument::Reference(Box::new(reference)));
        }
        let mut lowered = self.callable_operand(arg, body, hint)?;
        if let Some(slot) = hint {
            lowered = self.made_container_at(arg, lowered, slot, body)?;
        }
        // A bare type parameter is bound to the tuple.
        let takes_tuple = param.is_some_and(|ty| self.slot_holds_tuple(ty));
        Ok(CallArgument::Lowered(if takes_tuple { self.whole_tuple(lowered, body) } else { lowered }))
    }

    /// Whether the callback `arg`, passed for `param`, can say its own types: a
    /// function that is not generic, or one the call already binds what it
    /// receives.
    fn callback_is_typed(&self, arg: &CallArgument<'_>, param: TypeId, instantiation: &Instantiation, body: &Body) -> bool {
        let waits = match arg {
            CallArgument::Lambda(_) => true,
            CallArgument::Waiting(_) => return !self.mentions_unbound(param, instantiation),
            CallArgument::Reference(reference) => reference.takes.is_none(),
            CallArgument::Lowered(expr) => self
                .module_function_argument(*expr, body)
                .is_some_and(|item| matches!(self.item_ref(item), Item::Function(function) if !function.type_params.is_empty())),
        };
        !waits
            || self.callable_type(param).is_none_or(|function| {
                !function.params.iter().any(|received| self.mentions_unbound(*received, instantiation))
            })
    }

    /// Turn each callback passed where the callee takes a callable into a
    /// value there: a module function (`apply(add, 5)`) into the forwarding
    /// closure every other value position of a `def` gets
    /// (`function_item_closure`), a lambda into its closure, both at the
    /// parameter types they are called with.
    ///
    /// A generic function has no types of its own to offer (`identity` is
    /// `T -> T` for a `T` nobody but it knows), and neither has a lambda, so
    /// each waits until the other arguments bind what it receives, and then
    /// says what it returns: `apply(identity, 2)` and `apply(lambda x: x, 2)`
    /// bind `U` to `int` through it. A generic function whose parameters
    /// nothing binds is passed at its declared types.
    fn callback_arguments(
        &mut self,
        supplied: &[CallArgument<'_>],
        signature: &CallableCallSignature<'_>,
        instantiation: &mut Instantiation,
        body: &mut Body,
    ) -> Result<Vec<smelt_hir::ExprId>, SmeltError> {
        let mut args: Vec<Option<smelt_hir::ExprId>> = supplied.iter().map(CallArgument::lowered).collect();
        let mut callbacks: Vec<usize> = (0..supplied.len())
            .filter(|&index| supplied[index].lowered().is_none_or(|arg| self.module_function_argument(arg, body).is_some()))
            .collect();
        while !callbacks.is_empty() {
            let ready = callbacks
                .iter()
                .position(|&index| self.callback_is_typed(&supplied[index], signature.params[index], instantiation, body));
            let index = callbacks.remove(ready.unwrap_or(0));
            let param = signature.params[index];
            match &supplied[index] {
                waiting @ (CallArgument::Lambda(_) | CallArgument::Reference(_)) => {
                    let Some(lambda) = waiting.lambda() else {
                        continue;
                    };
                    // `Box` says what it takes when nothing else does.
                    if let (Some(takes), Some(callable)) = (waiting.takes(), self.callable_type(param).cloned()) {
                        for (declared, taken) in callable.params.iter().zip(takes) {
                            if self.mentions_unbound(*declared, instantiation) {
                                self.collect_type_evidence(*declared, *taken, EvidencePosition::Upper, instantiation);
                            }
                        }
                        self.solve_type_evidence(instantiation);
                    }
                    let unpacking = if let CallArgument::Lambda(own) = waiting { self.unpacking_lambda(own, param, instantiation, body) } else { None };
                    let closure = self.lambda_argument(unpacking.as_ref().map_or(lambda, |reference| &reference.lambda), param, instantiation, body)?;
                    args[index] = Some(closure.expr);
                    // Only what the lambda returns is news: it receives what
                    // this call told it to.
                    if let Some(function) = self.callable_type(param) {
                        self.collect_type_evidence(function.return_ty, closure.return_ty, EvidencePosition::Lower, instantiation);
                    }
                }
                CallArgument::Waiting(display) => {
                    let expected = self.instantiate(param, instantiation);
                    let value = self.expression_with_hint(display, body, ready.map(|_| expected))?;
                    args[index] = Some(value);
                    if ready.is_none() {
                        self.collect_type_evidence(param, Self::expr_ty(body, value), EvidencePosition::Lower, instantiation);
                    }
                }
                CallArgument::Lowered(given) => {
                    let arg = *given;
                    let Some(item) = self.module_function_argument(arg, body) else {
                        continue;
                    };
                    let expected = self.instantiate(param, instantiation);
                    let received = ready.and_then(|_| self.callable_type(expected)).map(|function| function.params.clone());
                    let closure = self.function_item_closure(item, arg, received.as_deref(), body)?;
                    args[index] = Some(closure);
                    if ready.is_none() {
                        continue;
                    }
                    self.collect_type_evidence(param, Self::expr_ty(body, closure), EvidencePosition::Lower, instantiation);
                }
            }
            self.solve_type_evidence(instantiation);
        }
        // A lambda's result can widen what the lambda itself receives
        // (`twice(2, lambda x: x / 2)` makes `T` an `int | float`), or what
        // another one does: one lowered at a narrower type is lowered again at
        // the types the whole call settled on.
        for (index, arg) in supplied.iter().enumerate() {
            if let (Some(lambda), Some(lowered)) = (arg.lambda(), args[index])
                && let expected = self.instantiate(signature.params[index], instantiation)
                && !self.is_value_of(Self::expr_ty(body, lowered), expected)
            {
                args[index] = Some(self.lambda_argument(lambda, signature.params[index], instantiation, body)?.expr);
            }
        }
        Ok(args.into_iter().flatten().collect())
    }

    /// Lower a lambda passed for `param` at the types `instantiation` gives it.
    fn lambda_argument(
        &mut self,
        lambda: &ruff_python_ast::ExprLambda,
        declared_param: TypeId,
        instantiation: &Instantiation,
        body: &mut Body,
    ) -> Result<LoweredClosure, SmeltError> {
        let param = if self.is_python_value(declared_param) { self.any_lambda_type(lambda) } else { declared_param };
        let Some(declared) = self.callable_type(param).cloned() else {
            return Err(SmeltError::unsupported(
                self.span(lambda.range),
                "lambda expressions require a `Callable[...]`/function-typed context",
            ));
        };
        // Asked of the types as declared: a binding may itself be a type
        // parameter of the caller.
        if declared.params.iter().any(|received| self.mentions_unbound(*received, instantiation)) {
            return Err(SmeltError::unsupported(
                self.span(lambda.range),
                "nothing in this call says what type the lambda's parameters have",
            ));
        }
        let received: Vec<TypeId> = declared.params.iter().map(|ty| self.instantiate(*ty, instantiation)).collect();
        let returned = (!self.mentions_unbound(declared.return_ty, instantiation))
            .then(|| self.instantiate(declared.return_ty, instantiation));
        self.lambda_closure(lambda, &received, returned, body)
    }

    /// Packs Python keyword arguments into the lowered `**kwargs` dictionary argument.
    fn kwargs_argument(
        &mut self,
        keywords: &[&ruff_python_ast::Keyword],
        value_ty: TypeId,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let string_ty = self.intern_type(Type::PyStr);
        let dict_ty = self.intern_type(Type::Dict(string_ty, value_ty));
        let mut chunks = Vec::new();
        let mut entries = Vec::new();
        for keyword in keywords {
            if let Some(arg) = &keyword.arg {
                let key = self.string_literal_expr(arg.as_str(), keyword.range, body);
                let passed = self.expression(&keyword.value, body)?;
                let whole = self.tuple_at_slot(passed, value_ty, body)?;
                let value = self.numbers_at_slot(whole, value_ty, body)?;
                entries.push((key, value));
            } else {
                Self::flush_kwargs_entries(&mut chunks, &mut entries, dict_ty, span, body);
                let given = self.expression_with_hint(&keyword.value, body, Some(dict_ty))?;
                let unpacked = self
                    .read_at_type(given, dict_ty, body)?
                    .ok_or_else(|| SmeltError::unsupported(self.span(keyword.value.range()), "unpacked kwargs must match the **kwargs dictionary type"))?;
                chunks.push(unpacked);
            }
        }
        Self::flush_kwargs_entries(&mut chunks, &mut entries, dict_ty, span, body);
        // The callee gets a dictionary of its own, never one the call unpacks.
        Ok(Self::merged_dicts(chunks, dict_ty, span, body))
    }

    /// A new dictionary with the entries of `sources`, a later one replacing
    /// an earlier one's. A display (`{"a": 1}`) that comes first is new already
    /// and takes the others.
    fn merged_dicts(mut sources: Vec<smelt_hir::ExprId>, dict_ty: TypeId, span: Span, body: &mut Body) -> smelt_hir::ExprId {
        let starts_new = sources.first().is_some_and(|first| {
            body.exprs.get(usize::try_from(first.0).unwrap_or(usize::MAX)).is_some_and(|expr| matches!(expr.kind, ExprKind::DictLit(_)))
        });
        let target = if starts_new {
            sources.remove(0)
        } else {
            body.push_expr(HirExpr { kind: ExprKind::DictLit(Vec::new()), ty: dict_ty, span })
        };
        if sources.is_empty() {
            return target;
        }
        body.push_expr(HirExpr { kind: ExprKind::DictAssign { target, sources, merge: smelt_hir::RecordMerge::Assign }, ty: dict_ty, span })
    }

    /// Flushes pending named kwargs into one dictionary chunk for ordered merging.
    fn flush_kwargs_entries(
        chunks: &mut Vec<smelt_hir::ExprId>,
        entries: &mut Vec<(smelt_hir::ExprId, smelt_hir::ExprId)>,
        dict_ty: TypeId,
        span: Span,
        body: &mut Body,
    ) {
        if entries.is_empty() {
            return;
        }
        chunks.push(body.push_expr(HirExpr {
            kind: ExprKind::DictLit(std::mem::take(entries)),
            ty: dict_ty,
            span,
        }));
    }

    /// Lower calls to statically-known Python protocol/class methods.
    ///
    /// The receiver's HIR type must be a known class and the method must be
    /// declared on that class. Dispatch stays static and mirrors Python method
    /// binding:
    ///
    /// * instance methods lower to [`ExprKind::Method`] (`receiver.method(..)`);
    /// * `@classmethod` / `@staticmethod` members lower to a receiver-free
    ///   associated call [`ExprKind::Call`] (`Class::method(..)`), because the
    ///   implicit `cls` (or no receiver) is erased in the lowered signature.
    ///
    /// Because Python's `cls`/`self`/instance bindings all carry the same
    /// `Type::Class` HIR type, whether the method dispatches receiver-free is
    /// decided by the *method kind* (looked up in the classmethod/staticmethod
    /// registries), not by the receiver expression. `str(x)` is mapped to
    /// `x.__str__()` for class values that provide `__str__`.
    fn protocol_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if let Expr::Name(name) = call.func.as_ref()
            && name.id.as_str() == "str"
            && call.arguments.args.len() == 1
            && call.arguments.keywords.is_empty()
        {
            let receiver = self.expression(&call.arguments.args[0], body)?;
            if let Some(method) = self.class_text_method(Self::expr_ty(body, receiver), false) {
                return self
                    .protocol_method_expr(
                        ProtocolMethodCall {
                            receiver,
                            method: method.to_owned(),
                            args: Vec::new(),
                        },
                        body,
                    )
                    .map(Some);
            }
            return Ok(None);
        }

        let Expr::Attribute(attr) = call.func.as_ref() else {
            return Ok(None);
        };
        if let Expr::Name(name) = attr.value.as_ref()
            && !self.scope.locals.contains_key(name.id.as_str())
            && !self.items.contains_key(name.id.as_str())
        {
            return Ok(None);
        }
        // `type(x).method()` calls the method of the class of `x` that `x` does.
        let method = attr.attr.as_str();
        let subject = self.class_subject(&attr.value);
        let receiver = self.expression(subject.unwrap_or(&attr.value), body)?;
        let receiver_ty = Self::expr_ty(body, receiver);
        if subject.is_some() && !self.class_method_dispatch(receiver_ty, method).is_some_and(|dispatch| dispatch.receiver_free) {
            return Ok(None);
        }
        // A union receiver dispatches statically when every arm declares the
        // method; see `union_method_return_ty`.
        if let Some((return_ty, method_sym)) = self.union_method_return_ty(receiver_ty, method) {
            if self.binds_by_member(call, receiver_ty, method) {
                return self.call_of_each_member(call, receiver, method, body).map(Some);
            }
            let callee = self.union_callee(call, receiver_ty, method)?;
            let args = self.member_call_args(call, MemberCallee { item: callee, label: &format!("method '{method}'"), is_bound: true, receiver: None }, body)?;
            return Ok(Some(body.push_expr(HirExpr {
                kind: ExprKind::Method {
                    receiver,
                    method: method_sym,
                    args, type_args: smelt_hir::TypeArguments::NOT_ASKED },
                ty: return_ty,
                span: self.span(call.range()),
            })));
        }
        if let Some(sig) = self.protocol_method_sig(receiver_ty, method) {
            return self.protocol_receiver_call(call, receiver, &sig, body).map(Some);
        }
        let Some(dispatch) = self.class_method_dispatch(receiver_ty, method) else {
            return Ok(None);
        };
        let callee = MemberCallee { item: Some(dispatch.item), label: &format!("method '{method}'"), is_bound: true, receiver: Some(receiver_ty) };
        let (args, solution) = self.bound_member_args(call, callee, body)?;
        let asked = ProtocolMethodCall { receiver, method: method.to_owned(), args };
        // `cls` is the class itself.
        let is_instance = !matches!(attr.value.as_ref(), Expr::Name(name) if name.id.as_str() == "cls");
        let answer = if is_instance { self.call_through_instance(asked, body)? } else { self.protocol_method_expr(asked, body)? };
        // What the arguments say of the method's own type parameters.
        let result = self.instantiate(Self::expr_ty(body, answer), &solution);
        if let Some(expr) = usize::try_from(answer.0).ok().and_then(|index| body.exprs.get_mut(index)) {
            expr.ty = result;
        }
        Ok(Some(self.at_own_class(answer, receiver_ty, method, body)))
    }

    /// The signature of `method` on a protocol-typed receiver, when the
    /// receiver's type is a protocol interface that declares it (directly or
    /// through a protocol it extends).
    fn protocol_method_sig(&mut self, held_ty: TypeId, method: &str) -> Option<MethodSig> {
        let receiver_ty = self.held_as(held_ty);
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(receiver_ty) else {
            return None;
        };
        let (methods, _) = self.protocol_members(*name)?;
        let (owner, mut sig) = methods.into_iter().find(|(_, sig)| self.ctx.krate.symbols.get(sig.name) == Some(method))?;
        for param in &mut sig.params {
            param.ty = self.member_type(receiver_ty, owner, param.ty);
        }
        sig.return_ty = self.member_type(receiver_ty, owner, sig.return_ty);
        Some(sig)
    }

    /// The positional arguments of a call of the protocol method `sig`, each
    /// checked against its parameter.
    fn protocol_positional_args(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        sig: &MethodSig,
        body: &mut Body,
    ) -> Result<Vec<smelt_hir::ExprId>, SmeltError> {
        let span = self.span(call.range());
        let required = sig.required_params.unwrap_or(sig.params.len());
        let supplied = call.arguments.args.len();
        if supplied < required || supplied > sig.params.len()
        {
            return Err(SmeltError::unsupported(
                span,
                "protocol method call arguments must match the protocol's positional parameters",
            ));
        }
        let mut args = Vec::with_capacity(supplied);
        for (arg, param) in call.arguments.args.iter().zip(&sig.params) {
            let lowered = self.expression_with_hint(arg, body, Some(param.ty))?;
            let arg_ty = Self::expr_ty(body, lowered);
            if arg_ty != param.ty
                && !self.type_assignable_to(arg_ty, param.ty)
                && !self.structurally_conforms(param.ty, arg_ty)
            {
                return Err(SmeltError::unsupported(
                    span,
                    "protocol method call argument type does not match parameter",
                ));
            }
            args.push(lowered);
        }
        Ok(args)
    }

    /// Lower a method call on a protocol-typed receiver.
    ///
    /// The receiver is a structural interface value whose methods are
    /// function-typed slots, so the call lowers exactly as a TypeScript
    /// interface method call does: a [`ExprKind::Field`] read of the slot and
    /// a [`ExprKind::ClosureCall`] of it. Arguments
    /// are checked against the protocol's declared parameters (trailing
    /// parameters with defaults may be omitted only when the protocol says so).
    fn protocol_receiver_call(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        receiver: smelt_hir::ExprId,
        sig: &MethodSig,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(call.range());
        let args = if call.arguments.keywords.is_empty() {
            self.protocol_positional_args(call, sig, body)?
        } else {
            let params = sig.params.iter().map(|param| param.ty).collect::<Vec<_>>();
            let param_names = sig
                .params
                .iter()
                .map(|param| self.ctx.krate.symbols.get(param.name).unwrap_or("").to_owned())
                .collect::<Vec<_>>();
            let required = sig.required_params.unwrap_or(params.len());
            let defaults = params
                .iter()
                .enumerate()
                .map(|(index, param)| {
                    (index >= required).then(|| body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty: *param, span }))
                })
                .collect::<Vec<_>>();
            self.callable_call_args(
                call,
                body,
                &CallableCallSignature {
                    params: &params,
                    param_names: Some(&param_names),
                    vararg: None,
                    kwarg: None,
                    defaults: &defaults,
                    shape: None,
                    label: "protocol method",
                    type_params: &[],
                    destination: None,
                },
            )?
        };
        // One held at a type parameter calls the method of its own type.
        if self.bound_of(Self::expr_ty(body, receiver)).is_some() {
            let kind = ExprKind::Method { receiver, method: sig.name, args, type_args: smelt_hir::TypeArguments::NOT_ASKED };
            return Ok(body.push_expr(HirExpr { kind, ty: sig.return_ty, span }));
        }
        // The slot's type, interned exactly as `protocol_def` declared it.
        let method_ty = self.intern_type(Type::Function(sig.function_type()));
        let callee = body.push_expr(HirExpr {
            kind: ExprKind::Field {
                receiver,
                field: sig.name,
            },
            ty: method_ty,
            span,
        });
        Ok(body.push_expr(HirExpr {
            kind: ExprKind::ClosureCall { callee, args },
            ty: sig.return_ty,
            span,
        }))
    }

    /// Lower a `cls(...)` construction inside a `@classmethod` body.
    ///
    /// Inside a `@classmethod` the implicit `cls` receiver is a local bound to
    /// the owning class's `Type::Class`, so `cls(args)` constructs that class
    /// ([`ExprKind::New`]) — the alternate-constructor idiom common in
    /// `result`/`returns`. `cls.helper(args)` is handled by the general method
    /// dispatch in [`Self::protocol_call_expression`] (the `cls` local is a class
    /// value with the method resolved via [`Self::class_method_dispatch`]).
    ///
    /// Returns `None` when the callee is not a `cls` name, so the ordinary call
    /// handlers still run.
    fn cls_receiver_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let span = self.span(call.range());
        // `cls(args)` — construct the owning class. `cls` is the class-method
        // receiver local bound to `Type::Class`; keying on the `cls` binding
        // name distinguishes the class object from an instance value (both carry
        // the same `Type::Class` and only the classmethod receiver is callable).
        if let Expr::Name(name) = call.func.as_ref()
            && name.id.as_str() == "cls"
            && let Some(&local) = self.scope.locals.get("cls")
            && let Some(Type::Class { name: class_sym, .. }) =
                self.ctx.krate.types.get(Self::local_ty(body, local)).cloned()
        {
            let class_name = self.ctx.krate.symbols.get(class_sym).unwrap_or_default().to_owned();
            if self.exception_classes.contains_key(&class_name) {
                return self.user_exception_new(&class_name, Some(call), span, body).map(Some);
            }
            let class_ty = Self::local_ty(body, local);
            if let Some(message) = self.construction_mismatch(call, class_sym) {
                return self.raise_after_arguments(call, &message, class_ty, body).map(Some);
            }
            return self.construction(call, class_sym, Some(class_ty), body).map(Some);
        }
        Ok(None)
    }

    /// Create a HIR call/method expression for a statically-known class method.
    ///
    /// The [`ClassMethodDispatch`] resolved from the receiver type and method
    /// name decides the shape: an associated call for classmethods/staticmethods
    /// (the receiver is dropped) or a receiver method call for instance methods.
    fn protocol_method_expr(
        &mut self,
        call: ProtocolMethodCall,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        // The method is one the program writes.
        self.program_code_ran();
        let receiver = call.receiver;
        let method = call.method;
        let receiver_ty = Self::expr_ty(body, receiver);
        let span = Self::expr_span(body, receiver);
        let dispatch = self.class_method_dispatch(receiver_ty, &method).ok_or_else(|| {
            SmeltError::unsupported(
                span,
                format!("class method '{method}' is not statically known"),
            )
        })?;
        let Item::Function(function) = self.item_ref(dispatch.item) else {
            return Err(SmeltError::unsupported(
                span,
                format!("class method '{method}' is not a function item"),
            ));
        };
        let (written_ty, owner) = (function.return_ty, function.owner);
        // The method's own symbol: a TypeScript class's `scaledBy` is
        // interned with its `scaled_by` rendering, which `intern_name` of the
        // source text would not reproduce.
        let declared_method = match owner {
            FunctionOwner::ClassMethod { method: declared, .. } => Some(declared),
            _ => None,
        };
        let return_ty = match owner {
            FunctionOwner::ClassMethod { class, .. } | FunctionOwner::ClassStaticMethod { class, .. } => {
                self.member_type(self.held_as(receiver_ty), class, written_ty)
            }
            _ => written_ty,
        };
        if dispatch.receiver_free {
            // Classmethod/staticmethod: drop the receiver and call the
            // associated function directly (`Class::method(args)`).
            let callee = body.push_expr(HirExpr {
                kind: ExprKind::Item(dispatch.item, smelt_hir::TypeArguments::NOT_ASKED),
                ty: self.item_expr_type(dispatch.item),
                span,
            });
            return Ok(body.push_expr(HirExpr {
                kind: ExprKind::Call {
                    callee,
                    args: call.args,
                },
                ty: return_ty,
                span,
            }));
        }
        let method_sym = declared_method.unwrap_or_else(|| self.intern_name(&method));
        Ok(body.push_expr(HirExpr {
            kind: ExprKind::Method {
                receiver,
                method: method_sym,
                args: call.args, type_args: smelt_hir::TypeArguments::NOT_ASKED },
            ty: return_ty,
            span,
        }))
    }

    /// The result type of calling `method` on a *union* receiver, when every
    /// arm supports it.
    ///
    /// A union of classes is a real tagged enum in the generated Rust, and the
    /// emitter already dispatches such a call by matching the tag and invoking
    /// each arm's concrete method (`union_method_expr`). What it needs from the
    /// frontend is an ordinary [`ExprKind::Method`] whose receiver happens to be
    /// union-typed; MIR turns that into `Rvalue::UnionMethod`.
    ///
    /// Dispatch is allowed only when *every* member is a class that declares the
    /// method as an instance method — the same rule Python and TypeScript apply
    /// to a union member access. A receiver-free member (`@classmethod` /
    /// `@staticmethod`) is excluded because it has no receiver to dispatch
    /// through.
    ///
    /// The result type is the union of the arms' return types, collapsed to a
    /// single type when they agree. Deliberately *not* erased to a dynamic
    /// value: the arms are concrete, so the static shape survives the call.
    ///
    /// Also returns the method symbol every arm declares: one `Method`
    /// expression dispatches all arms, so arms whose declarations interned
    /// `method` differently (a TypeScript and a Python class) do not qualify.
    fn union_method_return_ty(&mut self, receiver_ty: TypeId, method: &str) -> Option<(TypeId, Symbol)> {
        let Some(Type::Union(members)) = self.ctx.krate.types.get(receiver_ty).cloned() else {
            return None;
        };
        if members.is_empty() {
            return None;
        }
        let mut return_tys: Vec<TypeId> = Vec::new();
        let mut method_symbol = None;
        for member in members {
            let dispatch = self.class_method_dispatch(member, method)?;
            if dispatch.receiver_free {
                return None;
            }
            let Item::Function(function) = self.item_ref(dispatch.item) else {
                return None;
            };
            let FunctionOwner::ClassMethod { class, method: declared } = function.owner else {
                return None;
            };
            let written = function.return_ty;
            if method_symbol.is_some_and(|symbol| symbol != declared) {
                return None;
            }
            method_symbol = Some(declared);
            let return_ty = self.member_type(member, class, written);
            if !return_tys.contains(&return_ty) {
                return_tys.push(return_ty);
            }
        }
        let shared_symbol = method_symbol?;
        let return_ty = match return_tys.as_slice() {
            [single] => *single,
            [] => return None,
            _ => self.intern_type(Type::Union(return_tys)),
        };
        Some((return_ty, shared_symbol))
    }

    /// Resolve a class method by receiver type and name, classifying its
    /// dispatch shape (instance vs receiver-free associated call).
    ///
    /// `@staticmethod` and `@classmethod` members live in
    /// [`Self::class_static_methods`] and dispatch receiver-free; instance
    /// methods live in [`Self::class_methods`] and dispatch through the receiver.
    /// Returns `None` when the receiver type is not a known class or the class
    /// declares no such method.
    fn class_method_dispatch(&self, receiver_ty: TypeId, method: &str) -> Option<ClassMethodDispatch> {
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(self.held_as(receiver_ty)) else {
            return None;
        };
        // Registries are keyed by SOURCE spelling, whichever frontend
        // declared the class (see `member_symbol`).
        let class_name = self.ctx.krate.symbols.source(*name)?;
        // Static methods and classmethods dispatch receiver-free.
        if let Some(item) = self
            .class_static_methods
            .get(class_name)
            .and_then(|methods| methods.get(method))
            .copied()
        {
            return Some(ClassMethodDispatch {
                item,
                receiver_free: true,
            });
        }
        if let Some(item) = self.inherited_class_function(*name, method) {
            return Some(ClassMethodDispatch { item, receiver_free: true });
        }
        // Instance methods dispatch through the receiver.
        let item = self
            .class_methods
            .get(class_name)
            .and_then(|methods| methods.get(method))
            .copied()
            .or_else(|| self.class_method_item_by_name(class_name, method))?;
        Some(ClassMethodDispatch {
            item,
            receiver_free: false,
        })
    }
}

/// The method or constructor a call binds its arguments to.
#[derive(Clone, Copy)]
pub(crate) struct MemberCallee<'a> {
    /// Its function; `None` for a class without a constructor.
    item: Option<ItemId>,
    /// Its name in a diagnostic.
    label: &'a str,
    /// Whether an instance method already has its receiver (`p.m(..)`, and not
    /// `P.m(p, ..)`).
    is_bound: bool,
    /// The type of the instance it is called on.
    receiver: Option<TypeId>,
}

/// A resolved class-method call target plus its dispatch shape.
struct ClassMethodDispatch {
    /// The resolved method function item.
    item: ItemId,
    /// Whether the method dispatches receiver-free (`@classmethod`/`@staticmethod`),
    /// i.e. lowers to `Class::method(args)` rather than `receiver.method(args)`.
    receiver_free: bool,
}
