// The arguments of a call that are not one written value for one parameter:
// `f(*pair)`, `many(*xs, 3)`, `named(**extra)`; and the values that have no
// type until the call says it (`Tree(1, [])`).
// Included into lowering.rs via include!, so this file uses plain comments.

/// What a call passes to a `*args` parameter.
enum PackedArguments {
    /// One value for each item.
    Items(Vec<smelt_hir::ExprId>),
    /// A list with every item, where one of the arguments is a `*xs`.
    Spread(smelt_hir::ExprId, Expr),
}

/// How many of `parameters` a positional argument may be for, `*args` apart.
fn positional_parameters(parameters: &ruff_python_ast::Parameters) -> usize {
    parameters.posonlyargs.len().saturating_add(parameters.args.len())
}

impl ModuleBuilder<'_> {
    /// `call` with each `*pair` of a tuple replaced by the tuple's items, when
    /// it has one: the types say how many there are.
    fn spread_tuples(&mut self, call: &ruff_python_ast::ExprCall, body: &Body) -> Option<ruff_python_ast::ExprCall> {
        if !call.arguments.args.iter().any(Expr::is_starred_expr) {
            return None;
        }
        let mut args = Vec::with_capacity(call.arguments.args.len());
        for arg in &call.arguments.args {
            match arg {
                Expr::Starred(starred) => match self.tuple_items(&starred.value, body) {
                    Some(items) => args.extend(items),
                    None => args.push(arg.clone()),
                },
                _ => args.push(arg.clone()),
            }
        }
        let mut spread = call.clone();
        spread.arguments.args = args.into();
        Some(spread)
    }

    /// `call`, a `print`, with its arguments held in the block that comes with
    /// it, when it computes its `sep` or `end`: one runs once, after the
    /// arguments, however many places of the text it takes. So it does when it has a
    /// `*xs` and an argument that may change an earlier one.
    fn held_print(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body) -> Result<Option<(ruff_python_ast::ExprCall, smelt_hir::BlockId)>, SmeltError> {
        let is_computed = |keyword: &ruff_python_ast::Keyword| {
            let is_text = keyword.arg.as_ref().is_some_and(|name| matches!(name.as_str(), "sep" | "end"));
            is_text && !keyword.value.is_literal_expr() && !keyword.value.is_name_expr()
        };
        // The text of `print(*xs, q, q.pop())` is asked for one argument at a time.
        let args = &call.arguments.args;
        let is_spread = args.iter().any(Expr::is_starred_expr) && args.iter().skip(1).any(|arg| self.may_change_others(arg));
        if !is_spread && !call.arguments.keywords.iter().any(is_computed) {
            return Ok(None);
        }
        let mut held = call.clone();
        let block = body.push_block(self.span(call.range()));
        let mut names = Vec::new();
        for arg in &mut held.arguments.args {
            self.hold_in_place(arg, (&mut names, block), None, body)?;
        }
        for keyword in held.arguments.keywords.iter_mut().filter(|keyword| is_computed(keyword)) {
            self.hold_in_place(&mut keyword.value, (&mut names, block), None, body)?;
        }
        Ok(Some((held, block)))
    }

    /// `print(a, *xs, sep=s)` as `print(s.join([str(a), *[str(x) for x in xs]]))`,
    /// when the call has a `*xs`.
    fn spread_print(&mut self, call: &ruff_python_ast::ExprCall, body: &Body) -> Option<ruff_python_ast::ExprCall> {
        const PART: &str = "__smelt_part";
        let mut spread = self.spread_tuples(call, body)?;
        let range = call.range();
        if !spread.arguments.args.iter().any(Expr::is_starred_expr) {
            return Some(spread);
        }
        let mut separator = synthesized_expression("' '", range)?;
        let mut others = Vec::new();
        for keyword in &spread.arguments.keywords {
            match (keyword.arg.as_ref().map(ruff_python_ast::Identifier::as_str), &keyword.value) {
                (Some("sep"), Expr::NoneLiteral(_)) => {}
                (Some("sep"), _) => separator = keyword.value.clone(),
                _ => others.push(keyword.clone()),
            }
        }
        let mut texts = Vec::with_capacity(spread.arguments.args.len());
        for arg in &spread.arguments.args {
            let at = arg.range();
            texts.push(if let Expr::Starred(starred) = arg {
                let mut each = synthesized_expression(&format!("[*[str({PART}) for {PART} in {PART}]]"), at)?;
                let Expr::List(outer) = &mut each else { return None };
                let mut part = outer.elts.pop()?;
                let Expr::Starred(inner) = &mut part else { return None };
                let Expr::ListComp(copy) = inner.value.as_mut() else { return None };
                copy.generators.first_mut()?.iter = starred.value.as_ref().clone();
                part
            } else {
                let mut text = synthesized_expression(&format!("str({PART})"), at)?;
                let Expr::Call(shown) = &mut text else { return None };
                *shown.arguments.args.first_mut()? = arg.clone();
                text
            });
        }
        let mut joined = synthesized_expression(&format!("{PART}.join({PART})"), range)?;
        let Expr::Call(join) = &mut joined else { return None };
        let Expr::Attribute(method) = join.func.as_mut() else { return None };
        *method.value = separator;
        *join.arguments.args.first_mut()? = Self::list_display(texts, range);
        spread.arguments.args = vec![joined].into();
        spread.arguments.keywords = others.into();
        Some(spread)
    }

    /// The items of a tuple display, or of a name holding a tuple, as
    /// expressions.
    fn tuple_items(&mut self, value: &Expr, body: &Body) -> Option<Vec<Expr>> {
        match value {
            Expr::Tuple(tuple) if !tuple.elts.iter().any(Expr::is_starred_expr) => Some(tuple.elts.clone()),
            Expr::Name(name) => {
                let held = self.static_receiver_type(value, body)?;
                let Some(Type::Tuple(items)) = self.ctx.krate.types.get(held) else {
                    return None;
                };
                (0..items.len()).map(|index| synthesized_expression(&format!("{}[{index}]", name.id), name.range)).collect()
            }
            _ => None,
        }
    }

    /// The type of each value that `packed`, a `*args` or a `**kwargs`,
    /// receives: `Any` where it has no annotation.
    fn packed_annotation(&mut self, packed: &ruff_python_ast::Parameter) -> Result<TypeId, SmeltError> {
        match packed.annotation.as_deref() {
            Some(annotation) => self.annotation_to_hir(annotation),
            None => Ok(self.intern_type(Type::PyValue)),
        }
    }

    /// Declare the `*args` and the `**kwargs` of `parameters` as the last
    /// parameters of `fn_body`. `unlisted` of the parameters before them are a
    /// receiver that `params` does not list.
    fn declare_packed(&mut self, parameters: &ruff_python_ast::Parameters, unlisted: usize, params: &mut Vec<Param>, fn_body: &mut Body) -> Result<FunctionVariadics, SmeltError> {
        let mut variadics = FunctionVariadics::default();
        if let Some(vararg) = &parameters.vararg {
            let text = vararg.name.as_str();
            let item_ty = self.packed_annotation(vararg)?;
            let tuple_ty = self.any_length_tuple(item_ty);
            let param_name = self.intern_name(text);
            let local = fn_body.push_local(LocalDecl {
                name: Some(param_name),
                ty: tuple_ty,
                mutable: false,
                span: self.span(vararg.range),
            });
            fn_body.params.push(local);
            self.scope.locals.insert(text.to_owned(), local);
            let index = params.len();
            params.push(Param {
                name: param_name,
                local,
                ty: tuple_ty,
                span: self.span(vararg.range),
            });
            variadics.vararg = Some(VarArgParam { index, after: positional_parameters(parameters).saturating_sub(unlisted), item_ty });
        }
        if let Some(kwarg) = &parameters.kwarg {
            let text = kwarg.name.as_str();
            let (value_ty, is_typed_dict) = match self.unpacked_typed_dict(kwarg)? {
                Some(class) => (class, true),
                None => (self.packed_annotation(kwarg)?, false),
            };
            let dict_ty = self.keyword_dictionary(value_ty, is_typed_dict);
            let param_name = self.intern_name(text);
            let local = fn_body.push_local(LocalDecl {
                name: Some(param_name),
                ty: dict_ty,
                mutable: false,
                span: self.span(kwarg.range),
            });
            fn_body.params.push(local);
            self.scope.locals.insert(text.to_owned(), local);
            let index = params.len();
            params.push(Param {
                name: param_name,
                local,
                ty: dict_ty,
                span: self.span(kwarg.range),
            });
            variadics.kwarg = Some(KwArgParam { index, value_ty, is_typed_dict });
        }
        Ok(variadics)
    }

    /// The type of the `TypedDict` that `kwarg`, a `**kwargs`, is (`**kwargs: Unpack[Row]`).
    fn unpacked_typed_dict(&mut self, kwarg: &ruff_python_ast::Parameter) -> Result<Option<TypeId>, SmeltError> {
        let Some(row) = kwarg.annotation.as_deref().and_then(unpacked) else {
            return Ok(None);
        };
        let ty = self.annotation_to_hir(row)?;
        Ok(self.typed_dict_at(ty).is_some().then_some(ty))
    }

    /// The type of the dictionary of a `**kwargs` whose annotation gives `value_ty`.
    fn keyword_dictionary(&mut self, value_ty: TypeId, is_typed_dict: bool) -> TypeId {
        if is_typed_dict {
            return value_ty;
        }
        let string_ty = self.intern_type(Type::PyStr);
        self.intern_type(Type::Dict(string_ty, value_ty))
    }

    /// Lower the arguments `given` to a `*args` parameter. `callable` is the type of
    /// each where it is one that a `lambda` takes its own types from.
    fn packed_arguments(&mut self, given: &[Expr], callable: Option<TypeId>, body: &mut Body) -> Result<PackedArguments, SmeltError> {
        if !given.iter().any(Expr::is_starred_expr) {
            return given.iter().map(|arg| self.expression_with_hint(arg, body, callable)).collect::<Result<_, _>>().map(PackedArguments::Items);
        }
        let display = Expr::List(ruff_python_ast::ExprList {
            node_index: ruff_python_ast::AtomicNodeIndex::default(),
            range: given.first().map_or_else(TextRange::default, Ranged::range),
            elts: given.to_vec(),
            ctx: ruff_python_ast::ExprContext::Load,
        });
        let list = callable.map(|item| self.intern_type(Type::List(item)));
        Ok(PackedArguments::Spread(self.expression_with_hint(&display, body, list)?, display))
    }

    /// The type of each item `packed` passes.
    fn packed_item_types(&self, packed: &PackedArguments, body: &Body) -> Vec<TypeId> {
        match packed {
            PackedArguments::Items(items) => items.iter().map(|item| Self::expr_ty(body, *item)).collect(),
            PackedArguments::Spread(list, _) => match self.ctx.krate.types.get(Self::expr_ty(body, *list)) {
                Some(Type::List(item)) => vec![*item],
                _ => Vec::new(),
            },
        }
    }

    /// The tuple a `*args` parameter of items of type `item` receives.
    fn packed_tuple(&mut self, packed: PackedArguments, item: TypeId, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let ty = self.intern_type(Type::List(item));
        match packed {
            PackedArguments::Items(items) => {
                let held = items
                    .into_iter()
                    .map(|arg| {
                        let whole = self.tuple_at_slot(arg, item, body)?;
                        let given = self.at_class_bound(whole, item, body);
                        self.numbers_at_slot(given, item, body)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let list = body.push_expr(HirExpr { kind: ExprKind::ListLit(held), ty, span });
                Ok(self.tuple_of_items(list, body))
            }
            PackedArguments::Spread(list, _) if Self::expr_ty(body, list) == ty => Ok(self.tuple_of_items(list, body)),
            PackedArguments::Spread(_, display) => {
                let list = self.expression_with_hint(&display, body, Some(ty))?;
                Ok(self.tuple_of_items(list, body))
            }
        }
    }

    /// The type of each value the keywords pass to a `**kwargs` parameter.
    fn keyword_value_types(&mut self, keywords: &[&ruff_python_ast::Keyword], body: &mut Body) -> Result<Vec<TypeId>, SmeltError> {
        let mut types = Vec::with_capacity(keywords.len());
        for keyword in keywords {
            let value = self.expression(&keyword.value, body)?;
            let ty = Self::expr_ty(body, value);
            match (&keyword.arg, self.ctx.krate.types.get(ty)) {
                (None, Some(Type::Dict(_, item))) => types.push(*item),
                _ => types.push(ty),
            }
        }
        Ok(types)
    }

    /// `[*xs, 3]`: the items of each part in a list, one after the other.
    fn starred_list(&mut self, list: &ruff_python_ast::ExprList, type_hint: Option<TypeId>, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        const PART: &str = "__smelt_part";
        if self.unpacks_known_items(&list.elts, body) {
            return self.unpacked_display(&list.elts, |elts| Self::list_display(elts, list.range), type_hint, body);
        }
        let mut parts: Vec<Expr> = Vec::new();
        let mut plain: Vec<Expr> = Vec::new();
        for element in &list.elts {
            let Expr::Starred(starred) = element else {
                plain.push(element.clone());
                continue;
            };
            if !plain.is_empty() {
                parts.push(Self::list_display(std::mem::take(&mut plain), list.range));
            }
            if self.is_list_at(&starred.value, type_hint, body) {
                parts.push(Self::whole_slice(&starred.value));
                continue;
            }
            let Some(Expr::ListComp(mut copy)) = synthesized_expression(&format!("[{PART} for {PART} in {PART}]"), starred.range) else {
                continue;
            };
            if let Some(generator) = copy.generators.first_mut() {
                generator.iter = starred.value.as_ref().clone();
            }
            parts.push(Expr::ListComp(copy));
        }
        if !plain.is_empty() {
            parts.push(Self::list_display(plain, list.range));
        }
        let joined = parts.into_iter().reduce(|left, right| {
            Expr::BinOp(ruff_python_ast::ExprBinOp {
                node_index: ruff_python_ast::AtomicNodeIndex::default(),
                range: list.range,
                left: Box::new(left),
                op: Operator::Add,
                right: Box::new(right),
            })
        });
        let whole = joined.unwrap_or_else(|| Self::list_display(Vec::new(), list.range));
        self.expression_with_hint(&whole, body, type_hint)
    }

    /// `{*a, b}`, the set of the items of `[*a, b]`.
    fn starred_set(&mut self, set: &ruff_python_ast::ExprSet, type_hint: Option<TypeId>, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let Some(Expr::SetComp(mut whole)) = synthesized_expression("{__smelt_item for __smelt_item in ()}", set.range) else {
            return Err(SmeltError::unsupported(self.span(set.range), "a set display"));
        };
        if let Some(generator) = whole.generators.first_mut() {
            generator.iter = Self::list_display(set.elts.clone(), set.range);
        }
        self.expression_with_hint(&Expr::SetComp(whole), body, type_hint)
    }

    /// Whether `value` is a list whose items a display at `type_hint` can hold
    /// as they are.
    fn is_list_at(&mut self, value: &Expr, type_hint: Option<TypeId>, body: &Body) -> bool {
        self.static_held_type(value, body).is_some_and(|held| type_hint.is_none_or(|hint| hint == held) && matches!(self.ctx.krate.types.get(held), Some(Type::List(_))))
    }

    /// `value[:]`, the copy of a list.
    fn whole_slice(value: &Expr) -> Expr {
        let node_index = ruff_python_ast::AtomicNodeIndex::default;
        let slice = Expr::Slice(ruff_python_ast::ExprSlice { node_index: node_index(), range: value.range(), lower: None, upper: None, step: None });
        Expr::Subscript(ruff_python_ast::ExprSubscript {
            node_index: node_index(),
            range: value.range(),
            value: Box::new(value.clone()),
            slice: Box::new(slice),
            ctx: ruff_python_ast::ExprContext::Load,
        })
    }

    /// The display `[elts]` at `range`.
    fn list_display(elts: Vec<Expr>, range: TextRange) -> Expr {
        Expr::List(ruff_python_ast::ExprList { node_index: ruff_python_ast::AtomicNodeIndex::default(), range, elts, ctx: ruff_python_ast::ExprContext::Load })
    }

    /// Whether `value` has a part only the slot it goes in can type: an empty
    /// container, in a display or passed on to a call.
    fn is_typed_by_its_slot(value: &Expr) -> bool {
        match value {
            Expr::List(list) => list.elts.is_empty() || list.elts.iter().any(Self::is_typed_by_its_slot),
            Expr::Dict(dict) => dict.items.is_empty() || dict.items.iter().any(|item| Self::is_typed_by_its_slot(&item.value)),
            Expr::Set(set) => set.elts.iter().any(Self::is_typed_by_its_slot),
            Expr::Tuple(tuple) => tuple.elts.iter().any(Self::is_typed_by_its_slot),
            Expr::If(choice) => Self::is_typed_by_its_slot(&choice.body) || Self::is_typed_by_its_slot(&choice.orelse),
            Expr::Call(call) => {
                let empty = call.arguments.args.is_empty()
                    && call.arguments.keywords.is_empty()
                    && matches!(call.func.as_ref(), Expr::Name(name) if matches!(name.id.as_str(), "list" | "dict" | "set"));
                empty || call.arguments.args.iter().any(Self::is_typed_by_its_slot) || call.arguments.keywords.iter().any(|keyword| Self::is_typed_by_its_slot(&keyword.value))
            }
            _ => false,
        }
    }
}
