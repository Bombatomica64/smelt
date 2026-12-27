// Calls whose argument count only the run tells: `f(*xs)`, `f(**extra)`.
// Included into lowering.rs via include!, so this file uses plain comments.
//
//     def f(a: int, b: int = 2, *rest: int, key: str = "") -> str: ...
//     f(*xs, **extra)
//
// The call evaluates its arguments once, in the order the source writes them,
// into temporaries: the values given by position from the first `*xs` on as one
// list, and each `**extra` as its dictionary. The runtime then raises what
// CPython raises when they do not fit the parameters
// (`smelt_hir::PyCallStep`), so that each parameter is one of them or its
// default:
//
//     a = given[0]
//     b = given[1] if len(given) > 1 else <the default>
//     rest = given[2:]
//     key = extra["key"] if "key" in extra else <the default>
//
// A call that shows how many values it passes is bound where it is lowered
// (`ModuleBuilder::instantiated_call_args`).

/// How a call of one of the program's functions binds its arguments.
#[derive(Debug, Clone, Default)]
pub(crate) struct CallShape {
    /// Its parameters.
    pub(crate) parameters: smelt_hir::PyCallShape,
    /// How its `*args` and its `**kwargs` are passed.
    variadics: FunctionVariadics,
}

/// The arguments of a call bound at run time, for its lowering to go on with.
struct RunTimeArguments<'call> {
    /// The statements that evaluate and check them.
    block: smelt_hir::BlockId,
    /// The argument for each parameter but the packed ones; none takes its
    /// default.
    fixed: Vec<Option<CallArgument<'call>>>,
    /// The values for `*args`.
    items: Vec<Expr>,
    /// The keywords for `**kwargs`.
    keywords: Vec<ruff_python_ast::Keyword>,
}

/// Where a call bound at run time may find the argument for one parameter.
struct ArgumentSource {
    /// Whether it is there.
    test: String,
    /// Its value.
    value: String,
}

/// The parameters of the function `callee` as a call binds them.
fn call_shape((module, callee): (String, String), parameters: &ruff_python_ast::Parameters) -> smelt_hir::PyCallShape {
    smelt_hir::PyCallShape {
        module,
        callee,
        parameters: parameters.iter_non_variadic_params().map(|param| (param.name().to_string(), param.default.is_some())).collect(),
        positional_only: parameters.posonlyargs.len(),
        positional: positional_parameters(parameters),
        takes_items: parameters.vararg.is_some(),
        takes_names: parameters.kwarg.is_some(),
        is_plain_class: false,
    }
}

impl FunctionVariadics {
    /// Count the packed parameters without the first `listed` of the others.
    const fn skip(&mut self, listed: usize) {
        if let Some(rest) = &mut self.vararg {
            rest.index = rest.index.saturating_sub(listed);
            rest.after = rest.after.saturating_sub(listed);
        }
        if let Some(rest) = &mut self.kwarg {
            rest.index = rest.index.saturating_sub(listed);
        }
    }
}

/// The names the keywords of a call pass so far, where it may pass one twice.
#[derive(Default)]
struct PassedNames {
    /// The list that holds them, once there is one.
    list: Option<smelt_hir::ExprId>,
}

impl ModuleBuilder<'_> {
    /// Remember how a call of `item` binds its arguments.
    fn record_call_shape(&self, item: ItemId, shape: CallShape) {
        self.program_classes.call_shapes.borrow_mut().insert(item, shape);
    }

    /// Let a call of `item`, which takes what `source` takes, bind its arguments
    /// as one of `source` does. `source` lists `unlisted` parameters more, its
    /// receiver.
    fn inherit_call_shape(&self, item: ItemId, source: ItemId, unlisted: usize) {
        let Some(mut shape) = self.call_shape_of(source) else {
            return;
        };
        shape.variadics.skip(unlisted);
        self.record_call_shape(item, shape);
    }

    /// How a call of `item` binds its arguments, when it is a function the
    /// program writes.
    fn call_shape_of(&self, item: ItemId) -> Option<CallShape> {
        self.program_classes.call_shapes.borrow().get(&item).cloned()
    }

    /// How the function `item` packs its arguments, when it does.
    fn variadics_of(&self, item: ItemId) -> Option<FunctionVariadics> {
        self.program_classes.call_shapes.borrow().get(&item).map(|shape| shape.variadics).filter(|packed| packed.vararg.is_some() || packed.kwarg.is_some())
    }

    /// The `__qualname__` of `name`, defined in the function being lowered.
    fn qualified_here(&self, name: &str) -> String {
        self.scope.qualname.as_deref().map_or_else(|| name.to_owned(), |outer| format!("{outer}.<locals>.{name}"))
    }

    /// `call` with the entries of each `**{"a": 1}` as the keywords they are.
    fn spread_displays(call: &ruff_python_ast::ExprCall) -> Option<ruff_python_ast::ExprCall> {
        let mut keywords: Vec<ruff_python_ast::Keyword> = Vec::with_capacity(call.arguments.keywords.len());
        let mut found = false;
        for keyword in &call.arguments.keywords {
            let entries = match (&keyword.arg, &keyword.value) {
                (None, Expr::Dict(dict)) => dict.items.iter().map(|item| Some((item.key.as_ref()?.as_string_literal_expr()?.value.to_str().to_owned(), item))).collect::<Option<Vec<_>>>(),
                _ => None,
            };
            // A name given twice raises, which is for the run to do.
            let mut named = call.arguments.keywords.iter().chain(&keywords).filter_map(|other| other.arg.as_ref()).map(ToString::to_string).collect::<HashSet<_>>();
            let Some(own) = entries.filter(|own| own.iter().all(|(name, _)| ruff_python_stdlib::identifiers::is_identifier(name) && named.insert(name.clone()))) else {
                keywords.push(keyword.clone());
                continue;
            };
            found = true;
            keywords.extend(own.into_iter().map(|(name, item)| ruff_python_ast::Keyword {
                node_index: ruff_python_ast::AtomicNodeIndex::default(),
                range: item.value.range(),
                arg: Some(ruff_python_ast::Identifier::new(name, item.value.range())),
                value: item.value.clone(),
            }));
        }
        found.then(|| {
            let mut spread = call.clone();
            spread.arguments.keywords = keywords.into();
            spread
        })
    }

    /// Hold `value` in a local of its own, evaluated in `block`, and give the
    /// name that reads it.
    fn held_argument(&mut self, value: smelt_hir::ExprId, body: &mut Body, block: smelt_hir::BlockId) -> String {
        let whole = self.whole_tuple(value, body);
        let local = self.bind_temporary(whole, Self::expr_span(body, whole), body, block);
        let name = format!("__smelt_argument_{}", local.0);
        self.scope.locals.insert(name.clone(), local);
        name
    }

    /// Lower the source `text`, which reads held arguments.
    fn argument_expression(&mut self, text: &str, range: TextRange, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let read = synthesized_expression(text, range).ok_or_else(|| SmeltError::unsupported(self.span(range), format!("internal: `{text}` is no expression")))?;
        self.with_builtins(|this| this.expression(&read, body))
    }

    /// Bind the arguments of `call` where it runs, when only the run tells how
    /// many it passes (see the file header).
    fn run_time_arguments<'call>(
        &mut self,
        call: &'call ruff_python_ast::ExprCall,
        signature: &CallableCallSignature<'_>,
        instantiation: &Instantiation,
        body: &mut Body,
    ) -> Result<Option<RunTimeArguments<'call>>, SmeltError> {
        let (Some(shape), Some(names)) = (signature.shape, signature.param_names) else {
            return Ok(None);
        };
        let (args, keywords) = (&call.arguments.args, &call.arguments.keywords);
        let fixed = [signature.vararg.map(|meta| meta.index), signature.kwarg.map(|meta| meta.index)].into_iter().flatten().min().unwrap_or(signature.params.len());
        // A bound method passes its receiver itself.
        let receivers = shape.parameters.len().saturating_sub(fixed);
        let positional = shape.positional.saturating_sub(receivers);
        let first_named = shape.positional_only.saturating_sub(receivers);
        let spreads = args.iter().position(Expr::is_starred_expr).is_some_and(|star| signature.vararg.is_none() || star < positional);
        let unpacks = keywords.iter().any(|keyword| keyword.arg.is_none()) && (first_named < fixed || keywords.len() > 1 || signature.kwarg.is_none());
        if !spreads && !unpacks || fixed > names.len() {
            return Ok(None);
        }
        let (span, range) = (self.span(call.range()), call.range());
        let block = body.push_block(span);
        let mut bound: Vec<Option<CallArgument<'call>>> = (0..fixed).map(|_| None).collect();
        let start = args.iter().position(Expr::is_starred_expr).unwrap_or(args.len()).min(positional);
        for (index, arg) in args.iter().take(start).enumerate() {
            let lowered = self.call_argument(arg, signature.params.get(index).copied(), instantiation, body)?;
            bound[index] = Some(self.evaluated_argument(lowered, body, block)?);
        }
        let rest = args.get(start..).unwrap_or_default();
        let given = if rest.is_empty() {
            None
        } else {
            let list = self.expression(&Self::list_display(rest.to_vec(), range), body)?;
            Some(self.held_argument(list, body, block))
        };
        // `**kwargs` gets what no parameter of its name takes.
        let taken = names.iter().take(fixed).skip(first_named).map(|name| format!("{name:?}")).collect::<Vec<_>>().join(", ");
        let mut extra = Vec::new();
        let mut unpacked = Vec::new();
        let string = self.intern_type(Type::PyStr);
        let strings = self.intern_type(Type::List(string));
        let none = self.intern_type(Type::UNDEFINED);
        let callee = shape.named();
        let mut passed = PassedNames::default();
        let mut groups = keywords.iter().peekable();
        while let Some(keyword) = groups.next() {
            let added = if let Some(name) = &keyword.arg {
                let mut group = vec![self.string_literal_expr(name.as_str(), keyword.range, body)];
                self.held_keyword(keyword, name, (names, first_named..fixed), signature, instantiation, (&mut bound, &mut extra), body, block)?;
                while let Some((following, next)) = groups.peek().and_then(|next| next.arg.as_ref().map(|written| (written, *next))) {
                    group.push(self.string_literal_expr(following.as_str(), next.range, body));
                    self.held_keyword(next, following, (names, first_named..fixed), signature, instantiation, (&mut bound, &mut extra), body, block)?;
                    groups.next();
                }
                body.push_expr(HirExpr { kind: ExprKind::ListLit(group), ty: strings, span })
            } else {
                let given_names = self.expression(&keyword.value, body)?;
                if !matches!(self.ctx.krate.types.get(Self::expr_ty(body, given_names)), Some(Type::Dict(key, _)) if *key == string) {
                    return Err(SmeltError::unsupported(self.span(keyword.range), "the argument after `**` must be a dictionary with string keys"));
                }
                let held = self.held_argument(given_names, body, block);
                let keys = self.argument_expression(&format!("list({held})"), range, body)?;
                if signature.kwarg.is_some() {
                    let kept = (!taken.is_empty()).then(|| format!("{{__smelt_name: __smelt_value for __smelt_name, __smelt_value in {held}.items() if __smelt_name not in ({taken},)}}"));
                    extra.extend(synthesized_expression(kept.as_deref().unwrap_or(&held), range).map(|value| ruff_python_ast::Keyword { node_index: ruff_python_ast::AtomicNodeIndex::default(), range, arg: None, value }));
                }
                unpacked.push(held);
                keys
            };
            self.pass_names(&mut passed, added, &callee, body, block);
        }
        let names_passed = passed.list.unwrap_or_else(|| body.push_expr(HirExpr { kind: ExprKind::ListLit(Vec::new()), ty: strings, span }));
        let count = match &given {
            Some(list) => self.argument_expression(&format!("len({list}) + {}", start.saturating_add(receivers)), range, body)?,
            None => self.argument_expression(&start.saturating_add(receivers).to_string(), range, body)?,
        };
        let step = smelt_hir::PyCallStep::Arguments(shape.clone());
        let check = body.push_expr(HirExpr { kind: ExprKind::PyCallBinding { step, args: vec![count, names_passed] }, ty: none, span });
        body.push_stmt_to_block(block, HirStmt::Expr(check));
        for index in 0..fixed {
            if bound[index].is_some() {
                continue;
            }
            let by_position = given.as_ref().filter(|_| index < positional).map(|list| {
                let at = index.saturating_sub(start);
                ArgumentSource { test: format!("len({list}) > {at}"), value: format!("{list}[{at}]") }
            });
            let name = &names[index];
            let by_name = unpacked.iter().filter(|_| index >= first_named).map(|dict| ArgumentSource { test: format!("{name:?} in {dict}"), value: format!("{dict}[{name:?}]") });
            let sources = by_position.into_iter().chain(by_name).collect::<Vec<_>>();
            let default = signature.defaults.get(index).copied().flatten();
            bound[index] = self.found_argument(&sources, default, (signature.params[index], range), signature.label, instantiation, body)?.map(CallArgument::Lowered);
        }
        let items = given.filter(|_| signature.vararg.is_some()).and_then(|list| synthesized_expression(&format!("[*{list}[{}:]]", positional.saturating_sub(start)), range)).map_or_else(Vec::new, |display| match display {
            Expr::List(list) => list.elts,
            _ => Vec::new(),
        });
        Ok(Some(RunTimeArguments { block, fixed: bound, items, keywords: extra }))
    }

    /// Run the block `check` in the expression `called`, a call, after its callee
    /// and its receiver are evaluated and before it is made.
    fn check_before(&mut self, called: smelt_hir::ExprId, check: smelt_hir::BlockId, body: &mut Body) {
        // The call itself, below what is done with its answer.
        let mut made = called;
        loop {
            made = match Self::expr_kind(body, made) {
                Some(ExprKind::UnknownCast { value, .. }) => *value,
                Some(ExprKind::Block(within)) => match body.blocks.get(usize::try_from(within.0).unwrap_or(usize::MAX)).and_then(|block| block.tail) {
                    Some(tail) => tail,
                    None => break,
                },
                _ => break,
            };
        }
        let index = usize::try_from(made.0).unwrap_or(usize::MAX);
        let (ty, span) = (Self::expr_ty(body, made), Self::expr_span(body, made));
        let mut kind = body.exprs[index].kind.clone();
        let evaluated_first = match &mut kind {
            ExprKind::Call { args, .. } => args.last_mut(),
            ExprKind::ClosureCall { callee, .. } => Some(callee),
            ExprKind::Method { receiver, .. } => Some(receiver),
            _ => None,
        };
        let none = self.intern_type(Type::UNDEFINED);
        let checked = body.push_expr(HirExpr { kind: ExprKind::Block(check), ty: none, span });
        let block = body.push_block(span);
        let tail = if let Some(first) = evaluated_first {
            let (first_ty, first_span) = (Self::expr_ty(body, *first), Self::expr_span(body, *first));
            let local = self.bind_temporary(*first, first_span, body, block);
            let read = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty: first_ty, span: first_span });
            *first = body.push_expr(HirExpr { kind: ExprKind::Block(block), ty: first_ty, span: first_span });
            body.exprs[index].kind = kind;
            read
        } else {
            let call = body.push_expr(HirExpr { kind, ty, span });
            body.exprs[index].kind = ExprKind::Block(block);
            call
        };
        body.push_stmt_to_block(block, HirStmt::Expr(checked));
        let block_index = usize::try_from(block.0).unwrap_or(usize::MAX);
        body.blocks[block_index].tail = Some(tail);
    }

    /// Add the names `added`, a list, to those `passed` so far by a call of
    /// `callee`. One that is there already raises.
    #[expect(clippy::too_many_arguments, reason = "the names, the call they are for, and the lowering position")]
    fn pass_names(&mut self, passed: &mut PassedNames, added: smelt_hir::ExprId, callee: &str, body: &mut Body, block: smelt_hir::BlockId) {
        let (ty, span) = (Self::expr_ty(body, added), Self::expr_span(body, added));
        let Some(known) = passed.list else {
            let local = self.bind_temporary(added, span, body, block);
            passed.list = Some(body.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span }));
            return;
        };
        let step = smelt_hir::PyCallStep::Keywords { callee: callee.to_owned() };
        let none = self.intern_type(Type::UNDEFINED);
        let check = body.push_expr(HirExpr { kind: ExprKind::PyCallBinding { step, args: vec![known, added] }, ty: none, span });
        body.push_stmt_to_block(block, HirStmt::Expr(check));
    }

    /// `dict(first, x=1, **rest)`: the entries of each, in order. A keyword
    /// given twice raises, where a display takes the last.
    fn dict_of_keywords(&mut self, call: &ruff_python_ast::ExprCall, type_hint: Option<TypeId>, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let (range, span) = (call.range(), self.span(call.range()));
        let displayed = Self::spread_displays(call);
        let keywords = &displayed.as_ref().unwrap_or(call).arguments.keywords;
        let may_repeat = keywords.len() > 1 && keywords.iter().any(|keyword| keyword.arg.is_none());
        let block = may_repeat.then(|| body.push_block(span));
        let mut passed = PassedNames::default();
        let mut items = call.arguments.args.iter().map(|value| ruff_python_ast::DictItem { key: None, value: value.clone() }).collect::<Vec<_>>();
        let string = self.intern_type(Type::PyStr);
        let strings = self.intern_type(Type::List(string));
        for keyword in keywords {
            let mut value = keyword.value.clone();
            if let Some(within) = block {
                let lowered = self.expression(&value, body)?;
                let held = self.held_argument(lowered, body, within);
                let added = if let Some(name) = &keyword.arg {
                    let text = self.string_literal_expr(name.as_str(), keyword.range, body);
                    body.push_expr(HirExpr { kind: ExprKind::ListLit(vec![text]), ty: strings, span })
                } else {
                    self.argument_expression(&format!("list({held})"), range, body)?
                };
                self.pass_names(&mut passed, added, "dict", body, within);
                value = name_expr(&held, value.range());
            }
            let key = keyword.arg.as_ref().map(|name| synthesized_expression(&format!("{:?}", name.as_str()), keyword.range).ok_or_else(|| SmeltError::unsupported(span, "internal: a keyword is no string"))).transpose()?;
            items.push(ruff_python_ast::DictItem { key, value });
        }
        let display = ruff_python_ast::ExprDict { node_index: ruff_python_ast::AtomicNodeIndex::default(), range, items };
        let dict = self.merged_display(&display, type_hint, body)?;
        Self::block_result(block, dict, body)
    }

    /// `{**first, "x": 1}`: a new dictionary with the entries of each part, a
    /// later one replacing an earlier one's.
    fn merged_display(&mut self, dict: &ruff_python_ast::ExprDict, type_hint: Option<TypeId>, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let mut parts: Vec<Expr> = Vec::new();
        for item in &dict.items {
            if item.key.is_none() {
                parts.push(item.value.clone());
            } else if let Some(Expr::Dict(last)) = parts.last_mut().filter(|part| matches!(part, Expr::Dict(display) if display.items.iter().all(|entry| entry.key.is_some()))) {
                last.items.push(item.clone());
            } else {
                parts.push(Expr::Dict(ruff_python_ast::ExprDict { node_index: ruff_python_ast::AtomicNodeIndex::default(), range: dict.range, items: vec![item.clone()] }));
            }
        }
        let slot = type_hint.map(|hint| smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, hint).0).filter(|hint| matches!(self.ctx.krate.types.get(*hint), Some(Type::Dict(..))));
        let mut lowered = parts.iter().map(|part| self.expression_with_hint(part, body, slot)).collect::<Result<Vec<_>, _>>()?;
        let mut types = Vec::with_capacity(lowered.len());
        for (part, value) in parts.iter().zip(&lowered) {
            let Some(&Type::Dict(key, item)) = self.ctx.krate.types.get(Self::expr_ty(body, *value)) else {
                return Err(SmeltError::unsupported(self.span(part.range()), "the value after `**` must be a dictionary"));
            };
            types.push((key, item));
        }
        let ty = if let Some(expected) = slot {
            expected
        } else {
            let (keys, values): (Vec<_>, Vec<_>) = types.into_iter().unzip();
            let span = self.span(dict.range);
            let mut join = |members: Vec<TypeId>| {
                let distinct = members.into_iter().collect::<indexmap::IndexSet<_>>().into_iter().collect::<Vec<_>>();
                match distinct.as_slice() {
                    [only] => Ok(*only),
                    _ => self.union_from_types(distinct, span),
                }
            };
            let (key, item) = (join(keys)?, join(values)?);
            self.intern_type(Type::Dict(key, item))
        };
        for (part, value) in parts.iter().zip(&mut lowered) {
            if Self::expr_ty(body, *value) == ty {
                continue;
            }
            // Entries of another type enter at the type of the whole.
            let Some(Expr::DictComp(mut copy)) = synthesized_expression("{__smelt_key: __smelt_value for __smelt_key, __smelt_value in __smelt_part.items()}", part.range()) else {
                continue;
            };
            if let Some(Expr::Call(items)) = copy.generators.first_mut().map(|generator| &mut generator.iter)
                && let Expr::Attribute(read) = items.func.as_mut()
            {
                *read.value = part.clone();
            }
            *value = self.expression_with_hint(&Expr::DictComp(copy), body, Some(ty))?;
            if Self::expr_ty(body, *value) != ty {
                return Err(SmeltError::unsupported(self.span(part.range()), "the entries of an unpacked dictionary must fit the type of the display"));
            }
        }
        Ok(Self::merged_dicts(lowered, ty, self.span(dict.range), body))
    }

    /// Remember that `name`, bound here to `value`, is another name of the
    /// function `value` names, when neither is ever bound again.
    fn note_alias(&mut self, name: &str, value: &Expr) {
        let Some(function) = value.as_name_expr().map(|read| read.id.as_str()) else {
            return;
        };
        let bound_once = if self.scope.is_module { &self.module_single_binding } else { &self.scope.single_binding };
        let is_function = if self.scope.locals.contains_key(function) {
            bound_once.contains(function) && self.scope.local_callbacks.get(function).is_some_and(|callback| callback.shape.is_some())
        } else {
            self.items.get(function).is_some_and(|item| self.call_shape_of(*item).is_some()) && self.module_single_binding.contains(function)
        };
        if bound_once.contains(name) && is_function {
            self.scope.aliases.insert(name.to_owned(), function.to_owned());
        }
    }

    /// `call`, which unpacks arguments, with the function its callee is another
    /// name of as its callee.
    fn call_of_alias(&self, call: &ruff_python_ast::ExprCall) -> Option<ruff_python_ast::ExprCall> {
        let named = call.func.as_name_expr()?;
        let unpacks = call.arguments.args.iter().any(Expr::is_starred_expr) || call.arguments.keywords.iter().any(|keyword| keyword.arg.is_none());
        let function = self.scope.aliases.get(named.id.as_str()).filter(|_| unpacks)?;
        let mut direct = call.clone();
        *direct.func = name_expr(function, named.range);
        Some(direct)
    }

    /// How a call of `value`, a method of an instance (`f = box.put`), binds its
    /// arguments; `None` for another value.
    fn bound_method_callback(&mut self, value: &Expr, ty: TypeId, range: TextRange, body: &mut Body) -> Option<LocalCallback> {
        let (Expr::Attribute(attr), Some(function)) = (value, self.callable_type(ty).cloned()) else {
            return None;
        };
        let receiver = self.instance_type(&attr.value, body)?;
        let item = self.class_method_dispatch(receiver, attr.attr.as_str())?.item;
        let mut shape = self.call_shape_of(item)?;
        let Item::Function(method) = self.item_ref(item) else {
            return None;
        };
        let unwritten = self.unwritten_parameters(method, true);
        let names = method.params.iter().skip(unwritten).map(|param| self.ctx.krate.symbols.get(param.name).unwrap_or_default().to_owned()).collect::<Vec<_>>();
        shape.variadics.skip(unwritten);
        (names.len() == function.params.len()).then(|| LocalCallback {
            names,
            defaults: self.omitted_values(&function.params, self.span(range), body),
            vararg: shape.variadics.vararg,
            kwarg: shape.variadics.kwarg,
            shape: Some(shape.parameters),
        })
    }

    /// `arg` evaluated in `block`, unless its value is a function the call has
    /// yet to type.
    fn evaluated_argument<'call>(&mut self, arg: CallArgument<'call>, body: &mut Body, block: smelt_hir::BlockId) -> Result<CallArgument<'call>, SmeltError> {
        let CallArgument::Lowered(value) = arg else {
            return Ok(arg);
        };
        if matches!(Self::expr_kind(body, value), Some(ExprKind::Literal(_) | ExprKind::Item(..) | ExprKind::Closure(..))) {
            return Ok(arg);
        }
        let ty = Self::expr_ty(body, value);
        let local = self.bind_temporary(value, Self::expr_span(body, value), body, block);
        let read = HirExpr { kind: ExprKind::Local(local), ty, span: Self::expr_span(body, value) };
        Ok(CallArgument::Lowered(body.push_expr(read)))
    }

    /// Evaluate the written `keyword` in `block`, for the parameter of its name
    /// among those at `takes_keywords`, or for `**kwargs`.
    #[expect(clippy::too_many_arguments, reason = "one keyword, what it binds, and the lowering position")]
    fn held_keyword<'call>(
        &mut self,
        keyword: &'call ruff_python_ast::Keyword,
        name: &ruff_python_ast::Identifier,
        (names, takes_keywords): (&[String], std::ops::Range<usize>),
        signature: &CallableCallSignature<'_>,
        instantiation: &Instantiation,
        (bound, extra): (&mut [Option<CallArgument<'call>>], &mut Vec<ruff_python_ast::Keyword>),
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        if let Some(index) = takes_keywords.into_iter().find(|index| names[*index] == name.as_str()) {
            let lowered = self.call_argument(&keyword.value, signature.params.get(index).copied(), instantiation, body)?;
            bound[index] = Some(self.evaluated_argument(lowered, body, block)?);
            return Ok(());
        }
        let hint = signature.kwarg.map(|meta| meta.value_ty).filter(|ty| !self.mentions_unbound(*ty, instantiation));
        let value = self.expression_with_hint(&keyword.value, body, hint)?;
        let held = self.held_argument(value, body, block);
        let mut read = keyword.clone();
        read.value = name_expr(&held, keyword.value.range());
        extra.push(read);
        Ok(())
    }

    /// The argument for a parameter of type `param` from the first of `sources`
    /// that has it, or `default`. `None` when there is neither, and so the call
    /// always raises.
    #[expect(clippy::too_many_arguments, reason = "one parameter, where its argument is, and the lowering position")]
    fn found_argument(
        &mut self,
        sources: &[ArgumentSource],
        default: Option<smelt_hir::ExprId>,
        (param, range): (TypeId, TextRange),
        label: &str,
        instantiation: &Instantiation,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let open = self.mentions_unbound(param, instantiation);
        let span = self.span(range);
        let mut otherwise = default;
        for source in sources.iter().rev() {
            let read = self.argument_expression(&source.value, range, body)?;
            let given = Self::expr_ty(body, read);
            let slot = match otherwise.filter(|_| open) {
                Some(_) => self.intern_type(Type::Optional(given, smelt_hir::Absence::Undefined)),
                None if open => given,
                None => param,
            };
            if !open && !self.is_value_of(given, slot) {
                return Err(SmeltError::unsupported(span, format!("{label} call argument type does not match parameter")));
            }
            let value = if open { read } else { self.at_dynamic_slot(read, slot, body)? };
            // The last place a required argument can be holds it.
            let Some(absent) = otherwise else {
                otherwise = Some(value);
                continue;
            };
            let cond = self.argument_expression(&source.test, range, body)?;
            otherwise = Some(body.push_expr(HirExpr { kind: ExprKind::Conditional { cond, then_expr: value, else_expr: absent }, ty: slot, span }));
        }
        Ok(otherwise)
    }
}
