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

    /// Lower the arguments `given` to a `*args` parameter.
    fn packed_arguments(&mut self, given: &[Expr], body: &mut Body) -> Result<PackedArguments, SmeltError> {
        if !given.iter().any(Expr::is_starred_expr) {
            return given.iter().map(|arg| self.expression(arg, body)).collect::<Result<_, _>>().map(PackedArguments::Items);
        }
        let display = Expr::List(ruff_python_ast::ExprList {
            node_index: ruff_python_ast::AtomicNodeIndex::default(),
            range: given.first().map_or_else(TextRange::default, Ranged::range),
            elts: given.to_vec(),
            ctx: ruff_python_ast::ExprContext::Load,
        });
        Ok(PackedArguments::Spread(self.expression(&display, body)?, display))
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

    /// The list a `*args` parameter of items of type `item` receives.
    fn packed_list(&mut self, packed: PackedArguments, item: TypeId, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let ty = self.intern_type(Type::List(item));
        match packed {
            PackedArguments::Items(items) => {
                let held = items
                    .into_iter()
                    .map(|arg| {
                        let given = self.at_class_bound(arg, item, body);
                        self.numbers_at_slot(given, item, body)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(body.push_expr(HirExpr { kind: ExprKind::ListLit(held), ty, span }))
            }
            PackedArguments::Spread(list, _) if Self::expr_ty(body, list) == ty => Ok(list),
            PackedArguments::Spread(_, display) => self.expression_with_hint(&display, body, Some(ty)),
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

    /// Whether `value` is a list whose items a display at `type_hint` can hold
    /// as they are.
    fn is_list_at(&mut self, value: &Expr, type_hint: Option<TypeId>, body: &Body) -> bool {
        self.static_receiver_type(value, body).is_some_and(|held| type_hint.is_none_or(|hint| hint == held) && matches!(self.ctx.krate.types.get(held), Some(Type::List(_))))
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
