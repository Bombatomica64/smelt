// Starred assignment targets: `first, *rest = xs`, `*init, last = xs`,
// `a, *mid, z = xs`.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// Python binds the targets before the starred one to the first items, the
// ones after it to the last items, and the starred one to a list of what is
// left (possibly empty); fewer items than the unstarred targets raise
// `ValueError: not enough values to unpack (expected at least N, got M)`.
//
// The statement is desugared into the Python it means and each piece lowers
// through the ordinary statement rules:
//
//     __smelt_unpack = xs
//     if len(__smelt_unpack) < N:
//         raise ValueError(f"not enough values to unpack (expected at least N, got {len(__smelt_unpack)})")
//     first = __smelt_unpack[0]
//     rest = __smelt_unpack[1:-K]     # K targets after the star
//     last = __smelt_unpack[-K + j]
//
// so the starred target is a list of the value's item type, and every
// target, nested or not, is assigned as a plain assignment target would be.
// The value must be a list: a tuple's starred part would be a list of its
// remaining (possibly mixed) item types, which is not this shape.

impl ModuleBuilder<'_> {
    /// Whether `target` is a tuple or list target with a starred element.
    fn is_starred_unpacking(target: &Expr) -> bool {
        let elements = match target {
            Expr::Tuple(tuple) => &tuple.elts,
            Expr::List(list) => &list.elts,
            _ => return false,
        };
        elements.iter().any(|element| matches!(element, Expr::Starred(_)))
    }

    /// Lower `target = value` for a starred `target` (see the file header).
    #[expect(clippy::too_many_arguments, reason = "the target, the value, the statement and where it lowers")]
    fn starred_unpacking_assign(
        &mut self,
        target: &Expr,
        value: &Expr,
        range: TextRange,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let span = self.span(range);
        let elements = match target {
            Expr::Tuple(tuple) => &tuple.elts,
            Expr::List(list) => &list.elts,
            _ => return Err(SmeltError::unsupported(span, "a starred assignment needs a tuple or list target")),
        };
        let star_positions: Vec<usize> = elements
            .iter()
            .enumerate()
            .filter_map(|(index, element)| matches!(element, Expr::Starred(_)).then_some(index))
            .collect();
        let &[star] = star_positions.as_slice() else {
            return Err(SmeltError::unsupported(span, "multiple starred expressions in assignment"));
        };
        let before = star;
        let after = elements.len().saturating_sub(star).saturating_sub(1);
        let required = before.saturating_add(after);
        // A target nested in this one has a name of its own.
        let mut temp = format!("__smelt_unpack_{}", body.locals.len());

        let mut binding = self.synthesized_stmt(&format!("{temp} = 0"), range)?;
        if let Stmt::Assign(assign) = &mut binding {
            *assign.value = value.clone();
        }
        self.statement_shape_in_block(&binding, body, block)?;
        let bound_local = self.scope.locals.get(temp.as_str()).copied();
        // The length of a tuple is known, and each target takes its own items.
        let length = bound_local.and_then(|local| match self.ctx.krate.types.get(Self::local_ty(body, local)) {
            Some(Type::Tuple(items)) if items.len() >= required => Some(items.len()),
            _ => None,
        });
        if let Some(count) = length {
            let taken = count.saturating_sub(required);
            let first_after = before.saturating_add(taken);
            for (index, element) in elements.iter().enumerate() {
                let (receiver, part) = match element {
                    Expr::Starred(starred) => {
                        let items = (before..first_after).map(|at| format!("{temp}[{at}]")).collect::<Vec<_>>().join(", ");
                        (starred.value.as_ref(), format!("[{items}]"))
                    }
                    before_star if index < star => (before_star, format!("{temp}[{index}]")),
                    after_star => (after_star, format!("{temp}[{}]", index.saturating_add(taken).saturating_sub(1))),
                };
                self.assign_synthesized((receiver, &part, range), body, block)?;
            }
            return Ok(());
        }
        let is_list = bound_local.is_some_and(|local| matches!(self.ctx.krate.types.get(Self::local_ty(body, local)), Some(Type::List(_))));
        if !is_list {
            // The targets take the items of a tuple, a `str` or another
            // iterable from the list of them.
            let listed = self.synthesized_stmt(&format!("{temp}_items = list({temp})"), range)?;
            self.with_builtins(|this| this.statement_shape_in_block(&listed, body, block))?;
            temp.push_str("_items");
        }
        let value_local = self.scope.locals.get(temp.as_str()).copied();
        if !value_local.is_some_and(|local| matches!(self.ctx.krate.types.get(Self::local_ty(body, local)), Some(Type::List(_)))) {
            return Err(SmeltError::unsupported(
                self.span(value.range()),
                "a starred assignment needs a list value",
            ));
        }
        let check = self.synthesized_stmt(
            &format!(
                "if len({temp}) < {required}:\n    raise ValueError(f\"not enough values to unpack (expected at least {required}, got {{len({temp})}})\")"
            ),
            range,
        )?;
        self.with_builtins(|this| this.statement_shape_in_block(&check, body, block))?;
        for (index, element) in elements.iter().enumerate() {
            let (element_target, subscript) = match index.cmp(&star) {
                std::cmp::Ordering::Less => (element, format!("{index}")),
                std::cmp::Ordering::Equal => {
                    let Expr::Starred(starred) = element else {
                        continue;
                    };
                    let end = if after == 0 { String::new() } else { format!("-{after}") };
                    (starred.value.as_ref(), format!("{before}:{end}"))
                }
                std::cmp::Ordering::Greater => (element, format!("-{}", elements.len().saturating_sub(index))),
            };
            self.assign_synthesized((element_target, &format!("{temp}[{subscript}]"), range), body, block)?;
        }
        Ok(())
    }

    /// Run `lower`, which lowers source text of the compiler's own, with every
    /// builtin that text spells standing for itself, whatever the program binds
    /// to its name (`def len(..)`, a local `len`).
    fn with_builtins<T>(&mut self, lower: impl FnOnce(&mut Self) -> T) -> T {
        /// Take the bindings of the builtins out of `bindings`.
        fn hide<V>(bindings: &mut HashMap<String, V>) -> Vec<(String, V)> {
            ["len", "list", "next", "zip", "ValueError", "IndexError", "AttributeError"].iter().filter_map(|name| bindings.remove_entry(*name)).collect()
        }
        let locals = hide(&mut self.scope.locals);
        let callbacks = hide(&mut self.scope.local_callbacks);
        let items = hide(&mut self.items);
        let imports = hide(&mut self.import_aliases);
        let exceptions = hide(&mut self.exception_classes);
        let lowered = lower(self);
        self.scope.locals.extend(locals);
        self.scope.local_callbacks.extend(callbacks);
        self.items.extend(items);
        self.import_aliases.extend(imports);
        self.exception_classes.extend(exceptions);
        lowered
    }

    /// Assign the synthesized expression `source` to `target`.
    fn assign_synthesized(&mut self, (target, source, range): (&Expr, &str, TextRange), body: &mut Body, block: smelt_hir::BlockId) -> Result<(), SmeltError> {
        let mut assign = self.synthesized_stmt(&format!("__smelt_target = {source}"), range)?;
        if let Stmt::Assign(statement) = &mut assign
            && let Some(slot) = statement.targets.first_mut()
        {
            *slot = target.clone();
        }
        self.statement_shape_in_block(&assign, body, block)
    }

    /// Parse one synthesized Python statement, relocated to `range` so its
    /// diagnostics point at the source statement it stands for.
    fn synthesized_stmt(&self, source: &str, range: TextRange) -> Result<Stmt, SmeltError> {
        let span = self.span(range);
        let parsed = ruff_python_parser::parse_module(source).map_err(|error| {
            SmeltError::unsupported(span, format!("internal: synthesized statement does not parse: {error}"))
        })?;
        let mut stmt = parsed
            .into_syntax()
            .body
            .into_iter()
            .next()
            .ok_or_else(|| SmeltError::unsupported(span, "internal: empty synthesized statement"))?;
        Self::relocate_synthesized(&mut stmt, range);
        Ok(stmt)
    }

    /// Move a synthesized statement (an assignment, an `if`, a `raise`) and
    /// everything in it to `range`.
    fn relocate_synthesized(stmt: &mut Stmt, range: TextRange) {
        /// Relocates every expression a statement holds.
        struct Exprs(TextRange);
        impl ruff_python_ast::visitor::transformer::Transformer for Exprs {
            fn visit_expr(&self, expr: &mut Expr) {
                ruff_python_ast::relocate::relocate_expr(expr, self.0);
            }
        }
        ruff_python_ast::visitor::transformer::Transformer::visit_stmt(&Exprs(range), stmt);
        match stmt {
            Stmt::Assign(assign) => assign.range = range,
            Stmt::Raise(raise) => raise.range = range,
            Stmt::If(if_stmt) => {
                if_stmt.range = range;
                for nested in &mut if_stmt.body {
                    Self::relocate_synthesized(nested, range);
                }
            }
            _ => {}
        }
    }
}

impl ModuleBuilder<'_> {
    /// Whether the tuple or list target `target` stores to anything that
    /// already exists: a bound local, a module variable past its first
    /// assignment, an attribute or a subscript. Such an assignment writes
    /// those places (`a, b = b, a + b` in a loop updates `a` and `b`); one
    /// made only of fresh names declares them.
    fn destructuring_stores(&self, target: &Expr) -> bool {
        match target {
            Expr::Name(name) => {
                self.scope.locals.contains_key(name.id.as_str())
                    || (self.written_module_variable(name.id.as_str()).is_some()
                        && !(self.scope.kind == FnKind::Module
                            && self.module_variables.get(name.id.as_str()).is_some_and(|variable| !variable.reached && !variable.bound_in_a_block)))
            }
            // A starred name takes a new list, which no pattern makes.
            Expr::Attribute(_) | Expr::Subscript(_) | Expr::Starred(_) => true,
            Expr::Tuple(tuple) => tuple.elts.iter().any(|element| self.destructuring_stores(element)),
            Expr::List(list) => list.elts.iter().any(|element| self.destructuring_stores(element)),
            _ => false,
        }
    }

    /// `a, b = value` where a target already exists (`destructuring_stores`):
    /// the value is evaluated once into a temporary, then each element is
    /// stored left to right, as Python assigns: into the existing local, the
    /// module variable, the attribute or the subscript it names, or a fresh
    /// local for a name not bound yet. A nested target unpacks its element
    /// the same way. The items of anything but a tuple are counted when the
    /// program runs ([`Self::unpacked_items`]).
    fn destructuring_assign(
        &mut self,
        target: &Expr,
        value: smelt_hir::ExprId,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let span = self.span(target.range());
        let value_ty = Self::expr_ty(body, value);
        if Self::is_starred_unpacking(target) {
            let held = self.bind_temporary(value, span, body, block);
            let name = format!("__smelt_starred_{}", held.0);
            self.scope.locals.insert(name.clone(), held);
            let stored = self.starred_unpacking_assign(target, &name_expr(&name, target.range()), target.range(), body, block);
            self.scope.locals.remove(&name);
            return stored;
        }
        let elements: Vec<&Expr> = match target {
            Expr::Tuple(tuple) => tuple.elts.iter().collect(),
            Expr::List(list) => list.elts.iter().collect(),
            _ => return Err(SmeltError::unsupported(span, "internal error: expected a tuple or list target")),
        };
        let Some(Type::Tuple(items)) = self.ctx.krate.types.get(value_ty).cloned() else {
            let taken = self.unpacked_items(value, elements.len(), body)?;
            return self.destructuring_assign(target, taken, body, block);
        };
        if items.len() != elements.len() {
            return Err(SmeltError::unsupported(
                span,
                format!("cannot unpack {} values into {} targets", items.len(), elements.len()),
            ));
        }
        let temp = body.push_local(self.synthetic_local("__smelt_unpacked", value_ty, false, span));
        let pat = body.push_pattern(HirPattern::Binding(temp));
        body.push_stmt_to_block(block, HirStmt::Let { pat, ty: value_ty, value: Some(value) });
        for (index, (element, item_ty)) in elements.into_iter().zip(items).enumerate() {
            let element_span = self.span(element.range());
            let tuple = body.push_expr(HirExpr { kind: ExprKind::Local(temp), ty: value_ty, span: element_span });
            let item = body.push_expr(HirExpr { kind: ExprKind::TupleIndex { tuple, index }, ty: item_ty, span: element_span });
            self.store_unpacked(element, item, body, block)?;
        }
        Ok(())
    }

    /// The `count` items of the iterable `value`, as a tuple. Any other number
    /// of them is a `ValueError`.
    fn unpacked_items(&mut self, given: smelt_hir::ExprId, count: usize, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let value = self.items_view(given, None, body);
        let span = Self::expr_span(body, value);
        let value_ty = Self::expr_ty(body, value);
        if self.is_python_value(value_ty) {
            let ty = self.intern_type(Type::Tuple(vec![value_ty; count]));
            return Ok(body.push_expr(HirExpr { kind: ExprKind::PyValueUnpack { value, count }, ty, span }));
        }
        if let Some(joined) = self.one_tuple_type(value_ty, count, span)? {
            return self.union_member_dispatch(value, span, body, |this, member, inner| this.tuple_at_type(member, joined, inner));
        }
        let steps = self.stepped_through(value, TextRange::new(span.start.into(), span.end.into()), body)?;
        let steps_ty = Self::expr_ty(body, steps);
        // Python says how many items a `list` or a `dict` has too many.
        let counted = matches!(self.ctx.krate.types.get(steps_ty), Some(Type::List(_) | Type::Dict(..)));
        let is_generator = matches!(self.ctx.krate.types.get(steps_ty), Some(Type::Generator { is_async: false, .. }));
        let items = if is_generator { steps } else { self.iterable_as_list(steps, body) };
        let Some(&(Type::List(item) | Type::Generator { yield_ty: item, .. })) = self.ctx.krate.types.get(Self::expr_ty(body, items)) else {
            return Err(SmeltError::unsupported(span, "only an iterable can be unpacked"));
        };
        let ty = self.intern_type(Type::Tuple(vec![item; count]));
        Ok(body.push_expr(HirExpr { kind: ExprKind::PythonUnpack { items, count, counted }, ty, span }))
    }

    /// The tuple type that holds each member of the union `ty` when every one is a
    /// tuple of `count` items: `tuple[int, str] | tuple[None, str]` is
    /// `tuple[int | None, str]`.
    fn one_tuple_type(&mut self, ty: TypeId, count: usize, span: Span) -> Result<Option<TypeId>, SmeltError> {
        let types = &self.ctx.krate.types;
        let Some(Type::Union(members)) = types.get(ty) else {
            return Ok(None);
        };
        let found = members.iter().map(|member| match types.get(*member) {
            Some(Type::Tuple(items)) if items.len() == count => Some(items.clone()),
            _ => None,
        });
        let Some(tuples) = found.collect::<Option<Vec<_>>>() else {
            return Ok(None);
        };
        let items = (0..count).map(|index| {
            let mut column = Vec::new();
            for item in tuples.iter().filter_map(|tuple| tuple.get(index)) {
                if !column.contains(item) {
                    column.push(*item);
                }
            }
            if let [only] = column.as_slice() { Ok(*only) } else { self.union_from_types(column, span) }
        });
        let joined = items.collect::<Result<Vec<_>, _>>()?;
        Ok(Some(self.intern_type(Type::Tuple(joined))))
    }

    /// The tuple `value` with each item held at the type it has in `target`.
    fn tuple_at_type(&mut self, value: smelt_hir::ExprId, target: TypeId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let (ty, span) = (Self::expr_ty(body, value), Self::expr_span(body, value));
        let (Some(Type::Tuple(held)), Some(Type::Tuple(wanted))) = (self.ctx.krate.types.get(ty).cloned(), self.ctx.krate.types.get(target).cloned()) else {
            return Err(SmeltError::unsupported(span, "internal error: expected two tuple types"));
        };
        let at = |item: smelt_hir::ExprId, slot: TypeId, owner: &mut Body| if Self::expr_ty(owner, item) == slot { item } else { owner.push_expr(HirExpr { kind: ExprKind::TypeAssert { value: item }, ty: slot, span }) };
        if let Some(ExprKind::TupleLit(items)) = Self::expr_kind(body, value).cloned() {
            let parts = items.into_iter().zip(wanted).map(|(item, slot)| at(item, slot, body)).collect();
            return Ok(body.push_expr(HirExpr { kind: ExprKind::TupleLit(parts), ty: target, span }));
        }
        let block = body.push_block(span);
        let tuple = self.bind_temporary(value, span, body, block);
        let items = held.into_iter().zip(wanted).enumerate().map(|(index, (item, slot))| {
            let whole = body.push_expr(HirExpr { kind: ExprKind::Local(tuple), ty, span });
            let read = body.push_expr(HirExpr { kind: ExprKind::TupleIndex { tuple: whole, index }, ty: item, span });
            at(read, slot, body)
        });
        let parts = items.collect::<Vec<_>>();
        let whole = body.push_expr(HirExpr { kind: ExprKind::TupleLit(parts), ty: target, span });
        Self::block_result(Some(block), whole, body)
    }

    /// Whether a pattern takes a value of type `ty` apart into `target`: a
    /// tuple at every level. The items of other iterables are counted first.
    fn unpacks_by_pattern(&self, target: &Expr, ty: TypeId) -> bool {
        let (Expr::Tuple(ruff_python_ast::ExprTuple { elts, .. }) | Expr::List(ruff_python_ast::ExprList { elts, .. })) = target else {
            return true;
        };
        !Self::is_starred_unpacking(target) && matches!(self.ctx.krate.types.get(ty), Some(Type::Tuple(items))
            if items.len() != elts.len() || elts.iter().zip(items).all(|(element, item)| self.unpacks_by_pattern(element, *item)))
    }

    /// `value` as the tuple, nested as `target` is, that a pattern takes apart.
    fn unpacked_as(&mut self, target: &Expr, value: smelt_hir::ExprId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let (Expr::Tuple(ruff_python_ast::ExprTuple { elts, .. }) | Expr::List(ruff_python_ast::ExprList { elts, .. })) = target else {
            return Ok(value);
        };
        if self.unpacks_by_pattern(target, Self::expr_ty(body, value)) {
            return Ok(value);
        }
        let span = Self::expr_span(body, value);
        let is_tuple = matches!(self.ctx.krate.types.get(Self::expr_ty(body, value)), Some(Type::Tuple(_)));
        let taken = if is_tuple { value } else { self.unpacked_items(value, elts.len(), body)? };
        let ty = Self::expr_ty(body, taken);
        let Some(Type::Tuple(items)) = self.ctx.krate.types.get(ty).cloned() else {
            return Ok(taken);
        };
        let block = body.push_block(span);
        let held = self.bind_temporary(taken, span, body, block);
        let mut parts = Vec::with_capacity(items.len());
        for (index, (element, item_ty)) in elts.iter().zip(items).enumerate() {
            let tuple = body.push_expr(HirExpr { kind: ExprKind::Local(held), ty, span });
            let item = body.push_expr(HirExpr { kind: ExprKind::TupleIndex { tuple, index }, ty: item_ty, span });
            parts.push(self.unpacked_as(element, item, body)?);
        }
        let part_types = parts.iter().map(|part| Self::expr_ty(body, *part)).collect();
        let made = self.intern_type(Type::Tuple(part_types));
        let tuple = body.push_expr(HirExpr { kind: ExprKind::TupleLit(parts), ty: made, span });
        Self::block_result(Some(block), tuple, body)
    }

    /// The pattern for the items of a loop, each of type `item`, and what
    /// `target` takes of one where a pattern does not take it apart.
    fn taken_target(&mut self, target: &Expr, item: TypeId, body: &mut Body) -> Result<(smelt_hir::PatternId, Option<(smelt_hir::PatternId, smelt_hir::ExprId)>), SmeltError> {
        if self.unpacks_by_pattern(target, item) {
            return Ok((self.binding_pattern_from_target(target, body, Some(item))?, None));
        }
        let span = self.span(target.range());
        let held = body.push_local(self.synthetic_local("__smelt_item", item, false, span));
        let whole = body.push_pattern(HirPattern::Binding(held));
        if Self::has_starred_target(target) {
            let (names, stored) = self.names_stored(target, held, body)?;
            let taken = self.binding_pattern_from_target(&names, body, Some(Self::expr_ty(body, stored)))?;
            return Ok((whole, Some((taken, stored))));
        }
        let read = body.push_expr(HirExpr { kind: ExprKind::Local(held), ty: item, span });
        let items = self.unpacked_as(target, read, body)?;
        let taken = self.binding_pattern_from_target(target, body, Some(Self::expr_ty(body, items)))?;
        Ok((whole, Some((taken, items))))
    }

    /// Whether `target` has a starred name at any level.
    fn has_starred_target(target: &Expr) -> bool {
        match target {
            Expr::Tuple(tuple) => tuple.elts.iter().any(Self::has_starred_target),
            Expr::List(list) => list.elts.iter().any(Self::has_starred_target),
            _ => target.is_starred_expr(),
        }
    }

    /// The names of `target`, and the tuple of what assigning `held` to `target`
    /// gives each.
    fn names_stored(&mut self, target: &Expr, held: smelt_hir::LocalId, body: &mut Body) -> Result<(Expr, smelt_hir::ExprId), SmeltError> {
        use ruff_python_ast::visitor::Visitor as _;
        let range = target.range();
        let mut bound = NamesRead::default();
        bound.visit_expr(target);
        let written = bound.names.iter().map(|name| format!("{name},")).collect::<Vec<_>>().concat();
        let names = synthesized_expression(&format!("({written})"), range).ok_or_else(|| SmeltError::unsupported(self.span(range), "internal error: the names of a target do not parse"))?;
        let block = body.push_block(self.span(range));
        let stored = self.with_block_scope(|this| {
            for name in &bound.names {
                this.scope.locals.remove(*name);
            }
            this.scope.locals.insert("__smelt_item".to_owned(), held);
            this.assign_synthesized((target, "__smelt_item", range), body, block)?;
            this.expression(&names, body)
        })?;
        Ok((names, Self::block_result(Some(block), stored, body)?))
    }

    /// `for_stmt` with a plain name as its target, assigned to the written one
    /// at the start of the body. `None` when the loop itself stores items of
    /// type `item` in the target.
    fn with_assigned_target(&mut self, for_stmt: &StmtFor, item: TypeId, body: &Body) -> Result<Option<StmtFor>, SmeltError> {
        if Self::binds_names(&for_stmt.target) && self.unpacks_by_pattern(&for_stmt.target, item) && !self.is_rebound(&for_stmt.target, item, body) {
            return Ok(None);
        }
        let range = for_stmt.target.range();
        let name = format!("__smelt_item_{}", range.start().to_u32());
        let mut assign = self.synthesized_stmt(&format!("__smelt_target = {name}"), range)?;
        if let Stmt::Assign(statement) = &mut assign {
            statement.targets = vec![Expr::clone(&for_stmt.target)];
        }
        self.forget_narrower(&for_stmt.target, item, body);
        let mut plain = for_stmt.clone();
        *plain.target = name_expr(&name, range);
        plain.body.insert(0, assign);
        Ok(Some(plain))
    }

    /// Whether a name in `target`, which takes a value of type `item`, keeps the value it
    /// has where the loop has no item: a variable of the module, which functions read, and
    /// one that is read after the loop ([`kept_loop_names`]). The loop makes another
    /// variable of any other name, and of one of a type that cannot hold the item. The
    /// first loop of a name that another one may keep does not bind it either.
    fn is_rebound(&mut self, target: &Expr, item: TypeId, body: &Body) -> bool {
        let targets = match target {
            Expr::Name(name) if self.written_module_variable(name.id.as_str()).is_some() => return true,
            Expr::Name(name) if !self.scope.kept_loop_names.contains(&name.start()) => return false,
            Expr::Name(name) => {
                return match self.scope.locals.get(name.id.as_str()).copied() {
                    Some(local) => self.is_stored_as(item, Self::local_ty(body, local)),
                    // A later loop may leave it, so it has room for what that one stores.
                    None => self.rebound_items(target, (None, item)) != item,
                };
            }
            Expr::Tuple(tuple) => &tuple.elts,
            Expr::List(list) => &list.elts,
            _ => return false,
        };
        let Some(Type::Tuple(items)) = self.ctx.krate.types.get(item).cloned() else {
            return false;
        };
        targets.iter().zip(items).any(|(each, part)| self.is_rebound(each, part, body))
    }

    /// Leave the locals that names of the loop target `target` have, where an item of type
    /// `item` does not fit in: the loop makes another variable of that name, as it does
    /// where it binds them all.
    fn forget_narrower(&mut self, target: &Expr, item: TypeId, body: &Body) {
        if let Expr::Name(name) = target {
            let held = self.scope.locals.get(name.id.as_str()).copied();
            if held.is_some_and(|local| !self.is_stored_as(item, Self::local_ty(body, local))) {
                self.scope.locals.remove(name.id.as_str());
            }
        } else if let (Some(parts), Some(Type::Tuple(items))) = (display_parts(target), self.ctx.krate.types.get(item).cloned()) {
            parts.iter().zip(items).for_each(|(each, part)| self.forget_narrower(each, part, body));
        }
    }

    /// Whether `target` is a name or, at every level, a tuple of names.
    fn binds_names(target: &Expr) -> bool {
        match target {
            Expr::Tuple(tuple) => tuple.elts.iter().all(Self::binds_names),
            Expr::List(list) => list.elts.iter().all(Self::binds_names),
            _ => target.is_name_expr(),
        }
    }

    /// Store the unpacked `item` into one element target of
    /// [`Self::destructuring_assign`].
    fn store_unpacked(
        &mut self,
        element: &Expr,
        item: smelt_hir::ExprId,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let span = self.span(element.range());
        let item_ty = Self::expr_ty(body, item);
        // A slice, an item of a `deque`, and an attribute or item of another type
        // are assigned as in a statement of their own.
        let is_own_statement = match element {
            Expr::Subscript(sub) if sub.slice.is_slice_expr() => true,
            Expr::Subscript(sub) if self.static_receiver_type(&sub.value, body).is_some_and(|held| self.py_collection_of(held).is_some()) => true,
            Expr::Attribute(_) | Expr::Subscript(_) => self.static_receiver_type(element, body).is_some_and(|slot| slot != item_ty),
            _ => false,
        };
        if is_own_statement {
            let held = self.bind_temporary(item, span, body, block);
            let name = format!("__smelt_part_{}", held.0);
            self.scope.locals.insert(name.clone(), held);
            let stored = self.assign_synthesized((element, &name, element.range()), body, block);
            self.scope.locals.remove(&name);
            return stored;
        }
        match element {
            Expr::Tuple(_) | Expr::List(_) => self.destructuring_assign(element, item, body, block),
            Expr::Name(name) if self.scope.locals.contains_key(name.id.as_str()) => {
                let target = self.store_place(element, body)?;
                let value = self.at_dynamic_slot(item, Self::expr_ty(body, target), body)?;
                body.push_stmt_to_block(block, HirStmt::Assign { target, value });
                Ok(())
            }
            Expr::Name(name) if let Some(global) = self.written_module_variable(name.id.as_str()) => {
                let Item::MutableGlobal(declared) = self.item_ref(global) else {
                    return Err(SmeltError::unsupported(span, "internal error: a module variable is not a global"));
                };
                let ty = declared.ty;
                if self.scope.kind == FnKind::Module
                    && let Some(variable) = self.module_variables.get_mut(name.id.as_str())
                {
                    variable.reached = true;
                }
                let value = self.at_dynamic_slot(item, ty, body)?;
                let set = body.push_expr(HirExpr { kind: ExprKind::GlobalSet { item: global, value }, ty, span });
                body.push_stmt_to_block(block, HirStmt::Expr(set));
                Ok(())
            }
            Expr::Name(_) => {
                let ty = self.rebound_items(element, (None, item_ty));
                let pat = self.binding_pattern_from_target(element, body, Some(ty))?;
                body.push_stmt_to_block(block, HirStmt::Let { pat, ty, value: Some(item) });
                Ok(())
            }
            Expr::Subscript(sub) if !self.typed_dicts_of(&sub.value, body).is_empty() || self.answers_item_method(&sub.value, "__setitem__", body) => {
                self.item_method_store_of(element, item, body, block).map(|_| ())
            }
            Expr::Attribute(attribute) if self.is_dynamic(&attribute.value, body) => self.item_method_store_of(element, item, body, block).map(|_| ()),
            Expr::Attribute(_) | Expr::Subscript(_) => {
                let read = self.store_place(element, body)?;
                let target = self.subscript_store_target(read, body)?;
                let value = self.stored_in(item, target, body);
                body.push_stmt_to_block(block, HirStmt::Assign { target, value });
                Ok(())
            }
            _ => Err(SmeltError::unsupported(span, "an unpacking target must be a name, an attribute, an item, or a tuple of them")),
        }
    }
}
