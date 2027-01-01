// Operations on a value that is one of several containers:
// `m: dict[str, int] | Counter[str]`, `xs: list[int] | range`.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// The containers share no Rust type, so the member the value holds is found
// first and the operation is that member's own, written again with the member in
// the place of the value: `m.get(k)` is the `get` of a dict or that of a
// `Counter`. Only the branch of that member runs, which evaluates each argument
// once and in the order it is written.

/// What a loop over an iterable does.
const EACH_ITEM: &str = "for __smelt_item in __smelt_items:\n    yield __smelt_item\n";

impl ModuleBuilder<'_> {
    /// Whether a value of type `ty` is one of several types, some of them containers.
    fn is_one_of_containers(&mut self, ty: TypeId) -> bool {
        let Some(Type::Union(members)) = self.ctx.krate.types.get(ty).cloned() else {
            return false;
        };
        let is_open = |this: &Self, member: TypeId| matches!(this.ctx.krate.types.get(member), Some(Type::None(_) | Type::Union(_) | Type::PyValue));
        !members.iter().any(|member| is_open(self, *member))
            && members.iter().any(|&member| {
                matches!(self.ctx.krate.types.get(member), Some(Type::List(_) | Type::Set(_) | Type::Dict(..) | Type::Tuple(_)))
                    || self.is_read_as_items(member)
                    || self.py_collection_of(member).is_some()
            })
    }

    /// The value of `written`, which calls the member that `value` holds
    /// [`UNION_MEMBER`].
    fn of_held_member(&mut self, value: smelt_hir::ExprId, written: &Expr, hint: Option<TypeId>, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(written.range());
        self.union_member_dispatch(value, span, body, |this, member, inner| {
            let block = inner.push_block(span);
            let result = this.with_block_scope(|scoped| {
                let local = scoped.bind_temporary(member, span, inner, block);
                scoped.scope.locals.insert(UNION_MEMBER.to_owned(), local);
                scoped.expression_with_hint(written, inner, hint)
            })?;
            Self::block_result(Some(block), result, inner)
        })
    }

    /// `value.method(..)` of a value that is one of several containers. `None`
    /// for any other call.
    fn union_container_call(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body, hint: Option<TypeId>) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Attribute(attribute) = call.func.as_ref() else {
            return Ok(None);
        };
        let Some(ty) = self.static_receiver_type(&attribute.value, body) else {
            return Ok(None);
        };
        if !self.is_one_of_containers(ty) {
            return Ok(None);
        }
        let receiver = self.expression(&attribute.value, body)?;
        if !self.is_one_of_containers(Self::expr_ty(body, receiver)) {
            return Ok(None);
        }
        let mut written = call.clone();
        if let Expr::Attribute(of_member) = written.func.as_mut() {
            *of_member.value = name_at(UNION_MEMBER, attribute.value.range());
        }
        self.of_held_member(receiver, &Expr::Call(written), hint, body).map(Some)
    }

    /// `value[index]` of a value that is one of several containers. `None` for
    /// any other.
    fn union_container_item(&mut self, value: smelt_hir::ExprId, sub: &ruff_python_ast::ExprSubscript, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if !self.is_one_of_containers(Self::expr_ty(body, value)) {
            return Ok(None);
        }
        let mut written = sub.clone();
        *written.value = name_at(UNION_MEMBER, sub.value.range());
        self.of_held_member(value, &Expr::Subscript(written), None, body).map(Some)
    }

    /// `del value[index]` of a value that is one of several containers. Whether
    /// it is one.
    fn union_container_delete(&mut self, sub: &ruff_python_ast::ExprSubscript, body: &mut Body, block: smelt_hir::BlockId) -> Result<bool, SmeltError> {
        if !self.static_receiver_type(&sub.value, body).is_some_and(|ty| self.is_one_of_containers(ty)) {
            return Ok(false);
        }
        let value = self.expression(&sub.value, body)?;
        let Some(Type::Union(every)) = self.ctx.krate.types.get(Self::expr_ty(body, value)).cloned() else {
            return Ok(false);
        };
        let members = self.held_members(value, every, body);
        let mut of_member = sub.clone();
        *of_member.value = name_at(UNION_MEMBER, sub.value.range());
        let written = Stmt::Delete(ruff_python_ast::StmtDelete { node_index: ruff_python_ast::AtomicNodeIndex::default(), range: sub.range, targets: vec![Expr::Subscript(of_member)] });
        let outer = self.scope.locals.remove(UNION_MEMBER);
        let result = self.on_each_member((value, &members), body, block, |this, inner, branch| this.statement_in_block(&written, inner, branch));
        self.restore_local(UNION_MEMBER, outer);
        result.map(|()| true)
    }

    /// `one op other` where one of them is one of several containers. `None` for any
    /// other pair, and where Rust's equality of the two unions is Python's.
    fn union_compared(&mut self, op: CmpOp, (one, other): AskedPair, span: Span, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        match op {
            CmpOp::Is | CmpOp::IsNot => self.union_identity(op, (one, other), span, body),
            CmpOp::Eq | CmpOp::NotEq if [one, other].into_iter().any(|side| self.is_compared_by_member(Self::expr_ty(body, side))) => {
                let compare = |this: &mut Self, left, right, inner: &mut Body| {
                    let pair = (this.items_view(left, None, inner), this.items_view(right, None, inner));
                    this.compare_values(op, pair, span, inner)
                };
                // The items of a view are a plain list once a name holds them.
                let sides = (self.whole_tuple(one, body), self.whole_tuple(other, body));
                self.union_binary_dispatch(sides.0, sides.1, span, body, compare).map(Some)
            }
            _ => Ok(None),
        }
    }

    /// `one op other` of sets, where one of them is a set or another container: the
    /// set each member makes. `None` for any other pair.
    fn union_combined(&mut self, op: Operator, (one, other): AskedPair, span: Span, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let is_combined = matches!(op, Operator::BitOr | Operator::BitAnd | Operator::BitXor | Operator::Sub);
        if !is_combined || ![one, other].into_iter().any(|side| self.is_set_in_union(Self::expr_ty(body, side))) {
            return Ok(None);
        }
        let combine = |this: &mut Self, left, right, inner: &mut Body| {
            let [one_set, other_set] = [left, right].map(|side| {
                let set = this.view_as_set(side, inner);
                this.items_view(set, None, inner)
            });
            if let Some(made) = this.set_operator_expression(op, one_set, other_set, span, inner)? {
                return Ok(made);
            }
            let arithmetic = Self::python_arithmetic_op(op).ok_or_else(|| SmeltError::unsupported(span, format!("binary operator '{op}' is not supported")))?;
            this.python_arithmetic(arithmetic, one_set, other_set, span, inner)
        };
        // The members of a frozen set are a plain set once a name holds them.
        let sides = (self.whole_tuple(one, body), self.whole_tuple(other, body));
        self.union_binary_dispatch(sides.0, sides.1, span, body, combine).map(Some)
    }

    /// Whether a value of the union `ty` can be a set, or what combines as one.
    fn is_set_in_union(&self, ty: TypeId) -> bool {
        let Some(Type::Union(members)) = self.ctx.krate.types.get(ty) else {
            return false;
        };
        members.iter().any(|member| {
            matches!(self.ctx.krate.types.get(*member), Some(Type::Set(_))) || self.frozen_members(*member).is_some() || matches!(self.view_of(*member), Some((View::Keys | View::Items, _)))
        })
    }

    /// Whether a value of type `ty` is one of several containers, of which some are
    /// equal to one of another type, as a frozen set is to a set, or to one of its
    /// own by more than its Rust type compares.
    fn is_compared_by_member(&mut self, ty: TypeId) -> bool {
        let Some(Type::Union(members)) = self.ctx.krate.types.get(ty).cloned() else {
            return false;
        };
        self.is_one_of_containers(ty) && members.into_iter().any(|member| self.is_read_as_items(member) || self.py_collection_of(member).is_some())
    }

    /// `one is other` (or `is not`) where one of them is one of several containers:
    /// they are one object where both are of the same type and that object. `None`
    /// for any other pair.
    fn union_identity(&mut self, op: CmpOp, (one, other): AskedPair, span: Span, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if let Some(told) = self.optional_union_identity(op, (one, other), span, body)? {
            return Ok(Some(told));
        }
        let (split, beside) = if self.is_one_of_containers(Self::expr_ty(body, one)) { (one, other) } else { (other, one) };
        let beside_ty = Self::expr_ty(body, beside);
        if !self.is_one_of_containers(Self::expr_ty(body, split)) || matches!(self.ctx.krate.types.get(beside_ty), Some(Type::None(_) | Type::Optional(..) | Type::PyValue)) {
            return Ok(None);
        }
        let bool_ty = self.intern_type(Type::Bool);
        let block = body.push_block(span);
        let whole = self.whole_tuple(beside, body);
        let whole_ty = Self::expr_ty(body, whole);
        let held = self.bind_temporary(whole, span, body, block);
        let arms = match self.ctx.krate.types.get(whole_ty) {
            Some(Type::Union(arms)) => arms.clone(),
            _ => vec![whole_ty],
        };
        let same = self.union_member_dispatch(split, span, body, |this, member, inner| {
            let ty = Self::expr_ty(inner, member);
            let read = |arena: &mut Body| arena.push_expr(HirExpr { kind: ExprKind::Local(held), ty: whole_ty, span });
            if !arms.contains(&ty) {
                return Ok(inner.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Bool(op == CmpOp::IsNot)), ty: bool_ty, span }));
            }
            let value = read(inner);
            if whole_ty == ty {
                let pair = (this.items_view(member, None, inner), this.items_view(value, None, inner));
                return this.compare_values(op, pair, span, inner);
            }
            let tested = read(inner);
            let is_arm = inner.push_expr(HirExpr { kind: ExprKind::UnionArmTest { value: tested, arms: vec![ty] }, ty: bool_ty, span });
            let cast = inner.push_expr(HirExpr { kind: ExprKind::UnknownCast { value, target: ty }, ty, span });
            let pair = (this.items_view(member, None, inner), this.items_view(cast, None, inner));
            let found = this.compare_values(CmpOp::Is, pair, span, inner)?;
            let both = this.short_circuit(BinOp::And, is_arm, found, span, inner);
            Ok(if op == CmpOp::Is { both } else { inner.push_expr(HirExpr { kind: ExprKind::UnaryOp { op: UnaryOp::Not, operand: both }, ty: bool_ty, span }) })
        })?;
        Self::block_result(Some(block), same, body).map(Some)
    }

    /// [`Self::union_identity`] where `one`, `other` or both may be `None`: both are, or
    /// neither is and the two are one object. `None` for any other pair.
    fn optional_union_identity(&mut self, op: CmpOp, (one, other): AskedPair, span: Span, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let types = [one, other].map(|side| Self::expr_ty(body, side));
        let present = types.map(|ty| match self.ctx.krate.types.get(ty) {
            Some(&Type::Optional(inner, _)) => inner,
            _ => ty,
        });
        let is_open = present.into_iter().any(|ty| matches!(self.ctx.krate.types.get(ty), Some(Type::None(_) | Type::Optional(..) | Type::PyValue)));
        if types == present || is_open || !present.into_iter().any(|ty| self.is_one_of_containers(ty)) {
            return Ok(None);
        }
        let bool_ty = self.intern_type(Type::Bool);
        let none_ty = self.intern_type(Type::UNDEFINED);
        let block = body.push_block(span);
        let sides = [one, other].map(|side| self.bind_temporary(side, span, body, block));
        // Whether each side is `None`, asked where it is needed: no place reads a test that another branch made.
        let is_none = |this: &mut Self, side: usize, inner: &mut Body| {
            let read = inner.push_expr(HirExpr { kind: ExprKind::Local(sides[side]), ty: types[side], span });
            let none = inner.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty: none_ty, span });
            this.compare_pair(CmpOp::Is, read, none, span, inner)
        };
        let choose = |(cond, then_expr, else_expr), inner: &mut Body| inner.push_expr(HirExpr { kind: ExprKind::Conditional { cond, then_expr, else_expr }, ty: bool_ty, span });
        let read = |this: &mut Self, side: usize, inner: &mut Body| this.narrowed_local_read(sides[side], present[side], span, inner);
        let operands = (read(self, 0, body), read(self, 1, body));
        let mut same = self.compare_values(CmpOp::Is, operands, span, body)?;
        if types[1] != present[1] {
            let no = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Bool(false)), ty: bool_ty, span });
            same = choose((is_none(self, 1, body)?, no, same), body);
        }
        if types[0] != present[0] {
            let both = if types[1] == present[1] { body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Bool(false)), ty: bool_ty, span }) } else { is_none(self, 1, body)? };
            same = choose((is_none(self, 0, body)?, both, same), body);
        }
        let told = if op == CmpOp::Is { same } else { body.push_expr(HirExpr { kind: ExprKind::UnaryOp { op: UnaryOp::Not, operand: same }, ty: bool_ty, span }) };
        Self::block_result(Some(block), told, body).map(Some)
    }

    /// The type that the container `ty` keeps the value of `c[k] = value` at.
    fn stored_item_type(&mut self, ty: TypeId) -> Option<TypeId> {
        match self.ctx.krate.types.get(ty) {
            Some(Type::List(item) | Type::Dict(_, item)) => Some(*item),
            _ => self.py_collection_of(ty).map(|container| container.value),
        }
    }

    /// The items of `value` one after the other, as the loops of Python step
    /// through them: a container changed meanwhile gives what it holds by then or
    /// raises. `None` when the items have no one type.
    fn steps_of(&mut self, value: smelt_hir::ExprId, range: TextRange, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let ty = Self::expr_ty(body, value);
        if matches!(self.ctx.krate.types.get(ty), Some(Type::Union(_))) {
            return self.union_steps(value, range, body);
        }
        // The steps of a loop over it, where it is a container that loops walk.
        let steps = self.walked_iterable(value, body);
        if matches!(self.ctx.krate.types.get(Self::expr_ty(body, steps)), Some(Type::Generator { .. })) {
            return Ok(Some(steps));
        }
        if self.iterator_method(ty).is_some() {
            return self.protocol_method_expr(ProtocolMethodCall { receiver: value, method: "__iter__".to_owned(), args: Vec::new() }, body).map(Some);
        }
        let Some(item) = self.itertools_item_ty(ty) else {
            return Ok(None);
        };
        let params = [TemplateParam { name: "__smelt_items".to_owned(), value }];
        self.generator_template(EACH_ITEM, &params, item, range, body, |_, _| Ok(())).map(Some)
    }

    /// The items of the union `value` as a list a loop can walk in its place: the list it
    /// is itself, or the items of a tuple, a frozen set or a text, which never change.
    /// `None` where it may be anything else.
    fn live_list(&mut self, value: smelt_hir::ExprId, body: &mut Body) -> Option<smelt_hir::ExprId> {
        let Some(Type::Union(members)) = self.ctx.krate.types.get(Self::expr_ty(body, value)).cloned() else {
            return None;
        };
        let mut lists = Vec::new();
        for member in members {
            match self.ctx.krate.types.get(member) {
                Some(Type::List(_)) => lists.push(member),
                Some(Type::Tuple(_) | Type::PyStr) => {}
                _ if self.frozen_members(member).is_some() || self.any_length_item(member).is_some() => {}
                _ => return None,
            }
        }
        // A list with items of another type is copied.
        let listed = self.union_as_list(value, body)?;
        lists.iter().all(|list| *list == Self::expr_ty(body, listed)).then_some(listed)
    }

    /// [`Self::steps_of`] the member that the union `value` holds.
    fn union_steps(&mut self, value: smelt_hir::ExprId, range: TextRange, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let span = self.span(range);
        let Some(Type::Union(members)) = self.ctx.krate.types.get(Self::expr_ty(body, value)).cloned() else {
            return Ok(None);
        };
        let mut items = Vec::with_capacity(members.len());
        for member in self.held_members(value, members, body) {
            let Some(item) = self.iter_item_type(member, span)? else {
                return Ok(None);
            };
            items.push(item);
        }
        let item = self.union_from_types(items, span)?;
        self.union_member_dispatch(value, span, body, |this, member, inner| {
            let operand = this.items_view(member, None, inner);
            let steps = this.steps_of(operand, range, inner)?.ok_or_else(|| SmeltError::unsupported(span, "this iterable has items of several types"))?;
            if matches!(this.ctx.krate.types.get(Self::expr_ty(inner, steps)), Some(&Type::Generator { yield_ty, .. }) if yield_ty == item) {
                return Ok(steps);
            }
            // The items at the type that holds those of every member.
            let params = [TemplateParam { name: "__smelt_items".to_owned(), value: steps }];
            this.generator_template(EACH_ITEM, &params, item, range, inner, |_, _| Ok(()))
        })
        .map(Some)
    }
}
