// Dictionaries made of others: `{**defaults, "port": 80}` and `left | right`.
//
// The result is a new dictionary. Its type is the slot's, or the union of what
// its parts hold (`dict[str, int]` and `dict[str, str]` make a
// `dict[str, int | str]`, as `ty` joins them); a part of another type is read
// at that one, entry by entry.

impl ModuleBuilder<'_> {
    /// `{**a, "x": 1, **b}`: its parts in order, each run of written entries
    /// one of them.
    fn unpacked_dict(&mut self, display: &ruff_python_ast::ExprDict, type_hint: Option<TypeId>, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let expected = self.container_hint(type_hint, |kind| matches!(kind, Type::Dict(..))).and_then(|slot| self.display_hint(Some(slot)));
        let hint = expected.map(|slot| smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, slot).0);
        let mut parts = Vec::new();
        let mut rest = display.items.as_slice();
        while let Some(first) = rest.first() {
            if first.key.is_none() {
                let part = self.expression_with_hint(&first.value, body, hint)?;
                parts.push(self.plain_dict(part, body)?);
                rest = rest.get(1..).unwrap_or_default();
                continue;
            }
            let written = rest.iter().take_while(|item| item.key.is_some()).count();
            let (run, after) = rest.split_at(written);
            let entries = Expr::Dict(ruff_python_ast::ExprDict { node_index: ruff_python_ast::AtomicNodeIndex::default(), range: display.range, items: run.to_vec() });
            // An empty container among the values has the type of its siblings.
            let slot = if hint.is_none() && Self::is_typed_by_its_slot(&entries) { self.joined_dict_type(&parts, self.span(display.range), body)? } else { hint };
            parts.push(self.expression_with_hint(&entries, body, slot)?);
            rest = after;
        }
        self.joined_dicts(parts, hint, self.span(display.range), body)
    }

    /// A new dictionary of the entries of `parts`, at `hint` where the context
    /// gives a type.
    fn joined_dicts(&mut self, mut parts: Vec<smelt_hir::ExprId>, hint: Option<TypeId>, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        if parts.iter().any(|&part| self.is_python_value(Self::expr_ty(body, part))) {
            return self.joined_dynamic_dicts(parts, span, body);
        }
        for part in &mut parts {
            if !matches!(self.ctx.krate.types.get(Self::expr_ty(body, *part)), Some(Type::Dict(..))) {
                *part = self.copied_entries(*part, None, body)?;
            }
        }
        let joined = match hint {
            Some(ty) => ty,
            None => self.joined_dict_type(&parts, span, body)?.ok_or_else(|| SmeltError::unsupported(span, "`**` in a dict display needs a mapping"))?,
        };
        for part in &mut parts {
            if Self::expr_ty(body, *part) == joined {
                continue;
            }
            // `{}` has no type of its own to read its entries at.
            let is_empty = matches!(Self::expr_kind(body, *part), Some(ExprKind::DictLit(entries)) if entries.is_empty());
            *part = if is_empty {
                body.push_expr(HirExpr { kind: ExprKind::DictLit(Vec::new()), ty: joined, span })
            } else {
                self.copied_entries(*part, Some(joined), body)?
            };
        }
        Ok(Self::merged_dicts(parts, joined, span, body))
    }

    /// The dictionary type that holds the entries of every one of `parts`.
    fn joined_dict_type(&mut self, parts: &[smelt_hir::ExprId], span: Span, body: &Body) -> Result<Option<TypeId>, SmeltError> {
        let (mut keys, mut values) = (Vec::new(), Vec::new());
        for &part in parts {
            if let Some(&Type::Dict(key, value)) = self.ctx.krate.types.get(Self::expr_ty(body, part)) {
                keys.push(key);
                values.push(value);
            }
        }
        if keys.is_empty() {
            return Ok(None);
        }
        let (key, value) = (self.union_from_types(keys, span)?, self.union_from_types(values, span)?);
        Ok(Some(self.intern_type(Type::Dict(key, value))))
    }

    /// `{key: value for key, value in source.items()}` at the type `slot`.
    fn copied_entries(&mut self, source: smelt_hir::ExprId, slot: Option<TypeId>, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let (ty, span) = (Self::expr_ty(body, source), Self::expr_span(body, source));
        let block = body.push_block(span);
        let local = body.push_local(LocalDecl { name: None, ty, mutable: false, span });
        let pat = body.push_pattern(HirPattern::Binding(local));
        body.push_stmt_to_block(block, HirStmt::Let { pat, ty, value: Some(source) });
        let name = format!("__smelt_held_{}", local.0);
        self.scope.locals.insert(name.clone(), local);
        let range = TextRange::new(span.start.into(), span.end.into());
        let copy = synthesized_expression(&format!("{{__smelt_key: __smelt_value for __smelt_key, __smelt_value in {name}.items()}}"), range)
            .ok_or_else(|| SmeltError::unsupported(span, "a dictionary could not be copied"))
            .and_then(|copy| self.expression_with_hint(&copy, body, slot));
        self.scope.locals.remove(&name);
        let mut entries = copy?;
        // Entries of one member of a union slot are typed as that member.
        if let Some(target) = slot.filter(|&target| target != Self::expr_ty(body, entries)) {
            entries = body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value: entries }, ty: target, span });
        }
        Self::block_result(Some(block), entries, body)
    }

    /// The parts put together with `|` when it runs, onto a new dictionary of
    /// any keys and values.
    fn joined_dynamic_dicts(&mut self, parts: Vec<smelt_hir::ExprId>, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let any = self.intern_type(Type::PyValue);
        let ty = self.intern_type(Type::Dict(any, any));
        let empty = body.push_expr(HirExpr { kind: ExprKind::DictLit(Vec::new()), ty, span });
        let mut joined = self.at_dynamic_slot(empty, any, body)?;
        for part in parts {
            let operand = self.at_dynamic_slot(part, any, body)?;
            let op = PythonArithmetic::Bitwise(BinOp::BitOr);
            joined = self.dynamic_arithmetic(op, false, joined, operand, span, body).ok_or_else(|| SmeltError::unsupported(span, "`**` in a dict display needs a mapping"))?;
        }
        Ok(joined)
    }

    /// `left | right` of two dictionaries; `None` for any other operands.
    fn dict_union(&mut self, op: PythonArithmetic, (one, other): (smelt_hir::ExprId, smelt_hir::ExprId), span: Span, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if op != PythonArithmetic::Bitwise(BinOp::BitOr) {
            return Ok(None);
        }
        let (left, right) = (self.plain_dict(one, body)?, self.plain_dict(other, body)?);
        let is_dict = |value| matches!(self.ctx.krate.types.get(Self::expr_ty(body, value)), Some(Type::Dict(..)));
        if !is_dict(left) || !is_dict(right) {
            return Ok(None);
        }
        self.joined_dicts(vec![left, right], None, span, body).map(Some)
    }

    /// `target |= other` of a dictionary, which takes the entries itself.
    fn dict_in_place_update(&mut self, op: Operator, (target, other): (smelt_hir::ExprId, smelt_hir::ExprId), span: Span, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let ty = Self::expr_ty(body, target);
        let is_dict = |held| matches!(self.ctx.krate.types.get(held), Some(Type::Dict(..)));
        if op != Operator::BitOr || !is_dict(ty) || self.is_python_value(Self::expr_ty(body, other)) {
            return Ok(None);
        }
        let Some(entries) = self.entries_at(other, ty, body)? else {
            return self.dynamic_update((target, other), &[], span, body).map(Some);
        };
        let none = self.intern_type(Type::UNDEFINED);
        Ok(Some(body.push_expr(HirExpr { kind: ExprKind::DictUpdate { dict: target, other: entries }, ty: none, span })))
    }

    /// What `update(arguments)` puts in a mapping with the entries of the
    /// dictionary type `slot`.
    fn update_entries(&mut self, arguments: &ruff_python_ast::Arguments, slot: TypeId, span: Span, body: &mut Body) -> Result<UpdateEntries, SmeltError> {
        if arguments.args.len() > 1 {
            return Err(SmeltError::unsupported(span, "update() takes at most one positional argument (TypeError in CPython)"));
        }
        let mut parts = Vec::new();
        if let Some(argument) = arguments.args.first() {
            let given = if argument.is_generator_expr() {
                self.drained_iterable(argument, body)?
            } else if self.is_dynamic(argument, body) {
                self.expression(argument, body)?
            } else {
                self.expression_with_hint(argument, body, Some(slot))?
            };
            match self.entries_at(given, slot, body)? {
                Some(entries) => parts.push(entries),
                None => return Ok(UpdateEntries::Dynamic(given)),
            }
        }
        if !arguments.keywords.is_empty()
            && let Some(&Type::Dict(_, value)) = self.ctx.krate.types.get(slot)
        {
            let named = self.kwargs_argument(&arguments.keywords.iter().collect::<Vec<_>>(), value, span, body)?;
            parts.push(if Self::expr_ty(body, named) == slot { named } else { self.copied_entries(named, Some(slot), body)? });
        }
        Ok(UpdateEntries::Typed(match *parts {
            [only] => only,
            _ => Self::merged_dicts(parts, slot, span, body),
        }))
    }

    /// The entries that `given` holds, a mapping or an iterable of pairs, as a
    /// dictionary of the type `slot`; `None` where its type does not say what
    /// they are.
    fn entries_at(&mut self, given: smelt_hir::ExprId, slot: TypeId, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let ty = Self::expr_ty(body, given);
        if ty == slot {
            return Ok(Some(given));
        }
        let mapping = match self.ctx.krate.types.get(ty) {
            Some(&Type::Dict(key, value)) => Some((key, value)),
            _ => self.py_collection_of(ty).filter(|held| held.class.is_mapping()).map(|held| (held.first, held.value)),
        };
        if let Some(entry) = mapping {
            return if self.entry_fits(entry, slot) { self.copied_entries(given, Some(slot), body).map(Some) } else { Ok(None) };
        }
        let source = self.generator_as_list(given, body).unwrap_or(given);
        let Some(&Type::List(item)) = self.ctx.krate.types.get(Self::expr_ty(body, source)) else {
            return Ok(None);
        };
        let Some(&[key, value]) = (match self.ctx.krate.types.get(item) {
            Some(Type::Tuple(items)) => Some(items.as_slice()),
            _ => None,
        }) else {
            return Ok(None);
        };
        if !self.entry_fits((key, value), slot) {
            return Ok(None);
        }
        let pairs = self.intern_type(Type::Dict(key, value));
        let entries = body.push_expr(HirExpr { kind: ExprKind::ListPairsToDict { list: source }, ty: pairs, span: Self::expr_span(body, given) });
        if pairs == slot { Ok(Some(entries)) } else { self.copied_entries(entries, Some(slot), body).map(Some) }
    }

    /// Whether a dictionary of the type `slot` takes entries of these types.
    fn entry_fits(&self, (key, value): (TypeId, TypeId), slot: TypeId) -> bool {
        let Some(&Type::Dict(keys, values)) = self.ctx.krate.types.get(slot) else {
            return false;
        };
        let is_number = |ty| matches!(self.ctx.krate.types.get(ty), Some(Type::PyInt | Type::Bool));
        let takes_number = |ty| matches!(self.ctx.krate.types.get(ty), Some(Type::PyInt | Type::Float));
        let is_below = |held, taken| match (self.ctx.krate.types.get(held), self.ctx.krate.types.get(taken)) {
            (Some(&Type::Class { name, .. }), Some(&Type::Class { name: base, .. })) => self.class_extends(name, base),
            _ => false,
        };
        let fits = |held, taken| self.type_assignable_to(held, taken) || (is_number(held) && takes_number(taken)) || is_below(held, taken);
        fits(key, keys) && fits(value, values)
    }

    /// `dict(given)` where only running tells what `given` holds.
    fn dict_of_dynamic(&mut self, given: smelt_hir::ExprId, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let any = self.intern_type(Type::PyValue);
        let ty = self.intern_type(Type::Dict(any, any));
        let block = body.push_block(span);
        let empty = body.push_expr(HirExpr { kind: ExprKind::DictLit(Vec::new()), ty, span });
        let made = self.bind_temporary(empty, span, body, block);
        let receiver = body.push_expr(HirExpr { kind: ExprKind::Local(made), ty, span });
        let updated = self.dynamic_update((receiver, given), &[], span, body)?;
        body.push_stmt_to_block(block, HirStmt::Expr(updated));
        let answer = body.push_expr(HirExpr { kind: ExprKind::Local(made), ty, span });
        Self::block_result(Some(block), answer, body)
    }

    /// `receiver.update(given, **keywords)` where only running tells what
    /// `given` holds: the receiver itself takes the entries, whatever they are.
    fn dynamic_update(&mut self, (receiver, given): (smelt_hir::ExprId, smelt_hir::ExprId), keywords: &[ruff_python_ast::Keyword], span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let any = self.intern_type(Type::PyValue);
        let held = self.at_dynamic_slot(receiver, any, body)?;
        let mut args = vec![self.at_dynamic_slot(given, any, body)?];
        let mut names = Vec::new();
        for keyword in keywords {
            let Some(name) = &keyword.arg else {
                return Err(SmeltError::unsupported(self.span(keyword.range), "`**` in a call on a value of type `Any` is not supported"));
            };
            names.push(name.to_string());
            args.push(self.dynamic_argument(&keyword.value, body)?);
        }
        let kind = ExprKind::PyValueMethod { receiver: held, method: "update".to_owned(), names, args };
        Ok(body.push_expr(HirExpr { kind, ty: any, span }))
    }
}

/// What an `update` puts in a mapping.
enum UpdateEntries {
    /// A dictionary of the mapping's own entry types.
    Typed(smelt_hir::ExprId),
    /// A value whose type does not say what entries it has.
    Dynamic(smelt_hir::ExprId),
}
