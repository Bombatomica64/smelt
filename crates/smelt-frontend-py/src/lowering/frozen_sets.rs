// Python's `frozenset`.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// It is the class `smelt_stdlib::PY_FROZEN_SET_CLASS_NAME` over the `set` that
// holds its members, which the backend renders as the runtime's
// `SmeltPyFrozenSet<S>`. As a tuple of any length is read as the list of its items
// (`any_length_tuples.rs`), a frozen set is read as that set
// ([`ModuleBuilder::items_view`], which copies nothing): a loop, `len`, `in`, `==`
// and the orders are those of a `set`, and `CPython` compares the two by their
// members. The rest is here: what a call, an operator or a method that gives a
// frozen set builds, and the methods it does not have.

impl ModuleBuilder<'_> {
    /// The frozen set of the members of the set type `members`.
    fn frozen_set(&mut self, members: TypeId) -> TypeId {
        let name = self.intern_synthesized_name(smelt_stdlib::PY_FROZEN_SET_CLASS_NAME);
        self.intern_type(Type::Class { name, args: vec![members] })
    }

    /// The `set` that holds the members of `ty`, when it is a frozen set.
    fn frozen_members(&self, ty: TypeId) -> Option<TypeId> {
        let Some(Type::Class { name, args }) = self.ctx.krate.types.get(ty) else {
            return None;
        };
        let is_frozen = self.ctx.krate.symbols.get(*name) == Some(smelt_stdlib::PY_FROZEN_SET_CLASS_NAME);
        args.first().copied().filter(|_| is_frozen)
    }

    /// Whether `ty` is a container that nothing writes to and whose length only
    /// the run tells: a tuple of any length or a frozen set.
    fn is_immutable_container(&self, ty: TypeId) -> bool {
        self.any_length_item(ty).or_else(|| self.frozen_members(ty)).is_some()
    }

    /// The frozen set of the members of `set`, a set nothing else holds.
    fn frozen(&mut self, set: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let (members, span) = (Self::expr_ty(body, set), Self::expr_span(body, set));
        let ty = self.frozen_set(members);
        let kind = ExprKind::PyCollectionNew { ctor: smelt_hir::PyCollectionCtor::FrozenSet, args: vec![set] };
        body.push_expr(HirExpr { kind, ty, span })
    }

    /// Whether the set `value` is the members of a frozen set.
    fn is_frozen_view(&self, value: smelt_hir::ExprId, body: &Body) -> bool {
        self.frozen_members(Self::expr_ty(body, self.whole_tuple(value, body))).is_some()
    }

    /// `frozenset()` and `frozenset(items)`, for a slot of type `slot`.
    fn frozen_set_constructor(&mut self, call: &ruff_python_ast::ExprCall, slot: Option<TypeId>, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let members = slot.and_then(|ty| self.declared_frozen_set(ty)).and_then(|ty| self.frozen_members(ty));
        let set = match call.arguments.args.as_ref() {
            [] => {
                // Nothing is ever put in it: without a slot its members are of no type.
                let none = self.intern_type(Type::UNDEFINED);
                let ty = members.unwrap_or_else(|| self.intern_type(Type::Set(none)));
                body.push_expr(HirExpr { kind: ExprKind::SetLit(Vec::new()), ty, span })
            }
            // A set written here is one nothing else holds.
            [made @ (Expr::Set(_) | Expr::SetComp(_))] => self.expression_with_hint(made, body, members)?,
            [arg] => {
                let list = members.and_then(|ty| self.list_element_type(ty)).map(|item| self.intern_type(Type::List(item)));
                let given = if matches!(arg, Expr::List(_)) { self.expression_with_hint(arg, body, list)? } else { self.drained_iterable(arg, body)? };
                // The frozen set of one is that one.
                let whole = self.whole_tuple(given, body);
                if self.frozen_members(Self::expr_ty(body, whole)).is_some() {
                    return Ok(whole);
                }
                let copied = self.set_of_items(given, arg, body, span)?;
                copied.ok_or_else(|| SmeltError::unsupported(span, "frozenset(value) requires an iterable value"))?
            }
            _ => return Err(SmeltError::unsupported(span, "frozenset() takes at most one argument")),
        };
        Ok(self.frozen(set, body))
    }

    /// The frozen set a slot of type `slot` declares, alone or beside other
    /// types.
    fn declared_frozen_set(&self, slot: TypeId) -> Option<TypeId> {
        match self.ctx.krate.types.get(slot) {
            Some(Type::Optional(inner, _)) => self.declared_frozen_set(*inner),
            Some(Type::Union(arms)) => arms.iter().find_map(|arm| self.declared_frozen_set(*arm)),
            _ => self.frozen_members(slot).map(|_| slot),
        }
    }

    /// The frozen set `given` for a slot that declares the frozen set `declared`:
    /// one whose members are of a wider type is built anew.
    fn frozen_set_at_slot(&mut self, given: smelt_hir::ExprId, declared: TypeId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let members = (self.frozen_members(Self::expr_ty(body, given)), self.frozen_members(declared));
        let (Some(held), Some(wanted)) = members else {
            return Ok(given);
        };
        if held == wanted {
            return Ok(given);
        }
        let span = Self::expr_span(body, given);
        let (Some(item), Some(place)) = (self.list_element_type(held), self.list_element_type(wanted)) else {
            return Ok(given);
        };
        if !self.is_value_of(item, place) {
            return Ok(given);
        }
        let (from, to) = (self.intern_type(Type::List(item)), self.intern_type(Type::List(place)));
        let members = self.items_view(given, None, body);
        let listed = body.push_expr(HirExpr { kind: ExprKind::SetProjection { op: SetProjectionOp::Values, set: members }, ty: from, span });
        let stored = self.numbers_at_slot(listed, to, body)?;
        if Self::expr_ty(body, stored) != to {
            return Ok(given);
        }
        let set = body.push_expr(HirExpr { kind: ExprKind::ListToSet { list: stored }, ty: wanted, span });
        Ok(self.frozen(set, body))
    }

    /// `left op= right` of a frozen set, a new one the name is then bound to.
    /// `None` when `left` is no frozen set.
    #[expect(clippy::too_many_arguments, reason = "one operation, its operands and its lowering position")]
    fn frozen_set_update(&mut self, op: Operator, left: smelt_hir::ExprId, right: smelt_hir::ExprId, span: Span, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if self.frozen_members(Self::expr_ty(body, left)).is_none() {
            return Ok(None);
        }
        let members = self.items_view(left, None, body);
        self.set_operator_expression(op, members, right, span, body)
    }

    /// Refuses the method `method` of a frozen set, where only a `set` has it.
    fn require_frozen_set_method(method: &str, span: Span) -> Result<(), SmeltError> {
        if matches!(method, "add" | "discard" | "remove" | "pop" | "clear" | "update") || method.ends_with("_update") {
            return Err(SmeltError::unsupported(span, format!("'frozenset' object has no attribute '{method}' (AttributeError in CPython)")));
        }
        Ok(())
    }
}
