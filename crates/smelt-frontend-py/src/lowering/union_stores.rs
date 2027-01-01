// Storing an attribute or an item of a value that is one of several types:
// `v.limit = v.limit + 10` with `v: C | D`, `m[k] = 1` with
// `m: dict[str, int] | Counter[str]`.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// Each class keeps the attribute its own way (a field, one that may be absent,
// a property), so the member the value holds is found first and the statement is
// the ordinary store of that member's attribute.

/// The name a statement written for one member calls it.
const UNION_MEMBER: &str = "__smelt$member";

/// The name it calls the value to store, when that is the same for every member.
const UNION_VALUE: &str = "__smelt$value";

/// `name`, read at `range`.
fn name_at(name: &str, range: TextRange) -> Expr {
    Expr::Name(ruff_python_ast::ExprName { node_index: ruff_python_ast::AtomicNodeIndex::default(), range, id: name.into(), ctx: ruff_python_ast::ExprContext::Load })
}

impl ModuleBuilder<'_> {
    /// Lower the assignment `stmt` when its `target` is an attribute or an item of
    /// a union, or `None`.
    fn union_store(&mut self, stmt: &Stmt, target: &Expr, body: &mut Body, block: smelt_hir::BlockId) -> Option<Result<(), SmeltError>> {
        let written = match target {
            Expr::Attribute(attribute) => &attribute.value,
            Expr::Subscript(sub) if self.static_receiver_type(&sub.value, body).is_some_and(|ty| self.is_one_of_containers(ty)) => &sub.value,
            _ => return None,
        };
        // A receiver that does not lower is reported by the ordinary store.
        let receiver = self.expression(written, body).ok()?;
        match self.ctx.krate.types.get(Self::expr_ty(body, receiver)) {
            Some(Type::Union(members)) => {
                let every = members.clone();
                let held = self.held_members(receiver, every, body);
                Some(self.store_on_union_member((stmt, target), (receiver, &held), body, block))
            }
            _ => None,
        }
    }

    /// The type a test before it proved `value` to be of, a local or a module variable
    /// that no code may have stored to since.
    fn proved_type(&self, value: smelt_hir::ExprId, body: &Body) -> Option<TypeId> {
        let read = usize::try_from(value.0).ok().and_then(|index| body.exprs.get(index))?;
        let key = match read.kind {
            ExprKind::Local(local) => NarrowKey::Local(local),
            ExprKind::GlobalGet { item } => NarrowKey::Global(item),
            _ => return None,
        };
        self.scope.narrowed.sure(key)
    }

    /// Those of `members`, a union's, that `value` may hold after the tests before it.
    fn held_members(&self, value: smelt_hir::ExprId, members: Vec<TypeId>, body: &Body) -> Vec<TypeId> {
        match self.proved_type(value, body).and_then(|proved| self.ctx.krate.types.get(proved)) {
            Some(Type::Union(left)) if left.iter().all(|member| members.contains(member)) => left.clone(),
            _ => members,
        }
    }

    /// The type every one of `members` keeps what `target` names at.
    fn common_stored_type(&mut self, members: &[TypeId], target: &Expr) -> Option<TypeId> {
        let field = target.as_attribute_expr().map(|attribute| self.intern_name(attribute.attr.as_str()));
        let mut types = members.iter().map(|&member| match field {
            Some(name) => self.field_type(member, name).ok(),
            None => self.stored_item_type(member),
        });
        let first = types.next()??;
        types.all(|found| found == Some(first)).then_some(first)
    }

    /// Lower the assignment `stmt` to `target`, a place in `receiver`, which holds one
    /// of `members`, as a store on the member it holds.
    fn store_on_union_member(
        &mut self,
        (stmt, target): (&Stmt, &Expr),
        (receiver, members): (smelt_hir::ExprId, &[TypeId]),
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let span = self.span(target.range());
        let mut written = stmt.clone();
        let common = self.common_stored_type(members, target);
        let is_path = matches!(target, Expr::Attribute(ruff_python_ast::ExprAttribute { value, .. }) | Expr::Subscript(ruff_python_ast::ExprSubscript { value, .. }) if matches!(value.as_ref(), Expr::Name(_) | Expr::Attribute(_)));
        // The value comes before the receiver. One the members keep at
        // different types is lowered for each, which reads a plain receiver no
        // earlier than it would.
        let mut names = Vec::new();
        if let Stmt::Assign(assign) = &mut written
            && (common.is_some() || !is_path)
        {
            let value = self.expression_with_hint(&assign.value, body, common)?;
            let local = self.bind_temporary(value, span, body, block);
            names.push((UNION_VALUE, self.scope.locals.insert(UNION_VALUE.to_owned(), local)));
            *assign.value = name_at(UNION_VALUE, assign.value.range());
        }
        let place = match &mut written {
            Stmt::Assign(assign) => assign.targets.first_mut(),
            Stmt::AugAssign(update) => Some(update.target.as_mut()),
            _ => None,
        };
        if let Some(Expr::Attribute(ruff_python_ast::ExprAttribute { value, .. }) | Expr::Subscript(ruff_python_ast::ExprSubscript { value, .. })) = place {
            **value = name_at(UNION_MEMBER, value.range());
        }
        names.push((UNION_MEMBER, self.scope.locals.remove(UNION_MEMBER)));
        let result = self.on_each_member((receiver, members), body, block, |this, inner, branch| this.statement_in_block(&written, inner, branch));
        for (name, outer) in names {
            self.restore_local(name, outer);
        }
        result
    }

    /// Lower `target op= value` when `target` is one of several containers. Whether it
    /// is. A list, a set and a mapping change in place; `target` is bound to what
    /// the operator makes of any other member.
    fn union_update(&mut self, aug: &StmtAugAssign, body: &mut Body, block: smelt_hir::BlockId) -> Result<bool, SmeltError> {
        let is_named = |written: &Expr| matches!(written, Expr::Name(_) | Expr::Attribute(_));
        // The place is read and then stored to.
        let is_read_again = match aug.target.as_ref() {
            Expr::Subscript(sub) => is_named(&sub.value) && (is_named(&sub.slice) || sub.slice.is_literal_expr()),
            target => is_named(target),
        };
        if !is_read_again || !self.static_held_type(&aug.target, body).is_some_and(|ty| self.is_one_of_containers(ty)) {
            return Ok(false);
        }
        let read = self.expression(&aug.target, body)?;
        let value = self.whole_tuple(read, body);
        let Some(Type::Union(every)) = self.ctx.krate.types.get(Self::expr_ty(body, value)).cloned() else {
            return Ok(false);
        };
        let members = self.held_members(value, every, body);
        let node_index = ruff_python_ast::AtomicNodeIndex::default;
        let (range, member) = (aug.range, Box::new(name_at(UNION_MEMBER, aug.target.range())));
        let in_place = Stmt::AugAssign(StmtAugAssign { target: member.clone(), ..aug.clone() });
        let made = Expr::BinOp(ruff_python_ast::ExprBinOp { node_index: node_index(), range, left: member, op: aug.op, right: aug.value.clone() });
        let rebound = Stmt::Assign(StmtAssign { node_index: node_index(), range, targets: vec![(*aug.target).clone()], value: Box::new(made) });
        let known = self.scope.narrowed.clone();
        let outer = self.scope.locals.remove(UNION_MEMBER);
        let mut members_left = members.iter();
        let result = self.on_each_member((value, &members), body, block, |this, inner, branch| {
            let is_mutable = members_left.next().is_some_and(|&held| {
                matches!(this.ctx.krate.types.get(held), Some(Type::List(_) | Type::Set(_) | Type::Dict(..))) || !this.is_read_as_items(held) && this.py_collection_of(held).is_some()
            });
            this.scope.narrowed = known.clone();
            this.statement_in_block(if is_mutable { &in_place } else { &rebound }, inner, branch)
        });
        self.restore_local(UNION_MEMBER, outer);
        self.scope.narrowed = known;
        self.forget_stored(std::slice::from_ref(&rebound));
        result.map(|()| true)
    }

    /// Bind `name` to the local it named before, or to none.
    fn restore_local(&mut self, name: &str, outer: Option<smelt_hir::LocalId>) {
        match outer {
            Some(local) => self.scope.locals.insert(name.to_owned(), local),
            None => self.scope.locals.remove(name),
        };
    }

    /// Find which of `members` the union `value` holds, and run what `lower`
    /// makes for it with the member bound to [`UNION_MEMBER`].
    fn on_each_member(
        &mut self,
        (value, members): (smelt_hir::ExprId, &[TypeId]),
        body: &mut Body,
        block: smelt_hir::BlockId,
        mut lower: impl FnMut(&mut Self, &mut Body, smelt_hir::BlockId) -> Result<(), SmeltError>,
    ) -> Result<(), SmeltError> {
        let span = Self::expr_span(body, value);
        let union_ty = Self::expr_ty(body, value);
        let bool_ty = self.intern_type(Type::Bool);
        let split = self.bind_temporary(value, span, body, block);
        let mut current = block;
        for (index, &member) in members.iter().enumerate() {
            let is_last = index.saturating_add(1) == members.len();
            let branch = if is_last { current } else { body.push_block(span) };
            if !is_last {
                let tested = body.push_expr(HirExpr { kind: ExprKind::Local(split), ty: union_ty, span });
                let cond = body.push_expr(HirExpr { kind: ExprKind::UnionArmTest { value: tested, arms: vec![member] }, ty: bool_ty, span });
                let otherwise = body.push_block(span);
                body.push_stmt_to_block(current, HirStmt::If { cond, then_block: branch, else_block: Some(otherwise) });
                current = otherwise;
            }
            let read = body.push_expr(HirExpr { kind: ExprKind::Local(split), ty: union_ty, span });
            let held = body.push_expr(HirExpr { kind: ExprKind::UnknownCast { value: read, target: member }, ty: member, span });
            let local = self.bind_temporary(held, span, body, branch);
            self.scope.locals.insert(UNION_MEMBER.to_owned(), local);
            lower(self, body, branch)?;
        }
        Ok(())
    }
}
