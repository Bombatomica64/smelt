// A tuple whose length only the run tells: `*args`, `tuple[T, ...]`.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// It is the class `smelt_stdlib::PY_TUPLE_CLASS_NAME` over its item type, which
// the backend renders as the runtime's `SmeltPyTuple<T>`. A tuple of a written
// length stays `Type::Tuple`, one type for each item.
//
// A tuple and a list differ in few operations: the text, `==` and the order
// against the other, `hash`, `type` and `isinstance`, what `+`, `*` and a slice
// answer, and what a variable or a container then holds. Everything else (a
// loop, `len`, `in`, `sum`, `", ".join`, unpacking) reads the items of either
// alike. So an expression of such a tuple is read as the list of its items
// ([`ModuleBuilder::items_view`], which copies nothing), and the operations
// that tell the two apart ask for the tuple back ([`ModuleBuilder::whole_tuple`]).

impl ModuleBuilder<'_> {
    /// `tuple[item, ...]`.
    fn any_length_tuple(&mut self, item: TypeId) -> TypeId {
        let name = self.intern_synthesized_name(smelt_stdlib::PY_TUPLE_CLASS_NAME);
        self.intern_type(Type::Class { name, args: vec![item] })
    }

    /// The item type of `ty`, when it is a tuple of any length.
    fn any_length_item(&self, ty: TypeId) -> Option<TypeId> {
        let Some(Type::Class { name, args }) = self.ctx.krate.types.get(ty) else {
            return None;
        };
        let is_tuple = self.ctx.krate.symbols.get(*name) == Some(smelt_stdlib::PY_TUPLE_CLASS_NAME);
        args.first().copied().filter(|_| is_tuple)
    }

    /// The type an expression of type `ty` is read at: a tuple of any length as
    /// the list of its items, a frozen set as the set of them, a view of a
    /// dictionary as the list of what it shows, a `range` as that of its numbers.
    fn viewed_type(&mut self, ty: TypeId) -> TypeId {
        let shown = self.any_length_item(ty).or_else(|| self.view_of(ty).map(|(_, item)| item));
        let item = if self.is_range(ty) { Some(self.intern_type(Type::PyInt)) } else { shown };
        let list = item.map(|held| self.intern_type(Type::List(held)));
        list.or_else(|| self.frozen_members(ty)).unwrap_or(ty)
    }

    /// Whether an operand of type `ty` is read as its items ([`Self::viewed_type`]).
    fn is_read_as_items(&self, ty: TypeId) -> bool {
        self.is_immutable_container(ty) || self.view_of(ty).is_some() || self.is_range(ty)
    }

    /// `value` as an operand: at its [`Self::viewed_type`], unless `hint` asks for
    /// the container itself.
    fn items_view(&mut self, value: smelt_hir::ExprId, hint: Option<TypeId>, body: &mut Body) -> smelt_hir::ExprId {
        let ty = Self::expr_ty(body, value);
        if !self.is_read_as_items(ty) || hint == Some(ty) {
            return value;
        }
        let viewed = self.viewed_type(ty);
        Self::py_collection_op(smelt_hir::PyCollectionMethod::Items, value, Vec::new(), viewed, Self::expr_span(body, value), body)
    }

    /// The tuple, frozen set, view or range `value` is the items of
    /// ([`Self::items_view`]); any other value is itself.
    fn whole_tuple(&self, value: smelt_hir::ExprId, body: &Body) -> smelt_hir::ExprId {
        match Self::expr_kind(body, value) {
            Some(&ExprKind::PyCollectionOp { method: smelt_hir::PyCollectionMethod::Items, receiver, .. })
                if self.is_read_as_items(Self::expr_ty(body, receiver)) =>
            {
                receiver
            }
            _ => Self::written_view(value, body).unwrap_or(value),
        }
    }

    /// The values an expression is one of (`a or b`, `a if c else b`), each a
    /// tuple where it is one. A tuple beside a list of the same items is read as
    /// one too, for the expression has one type; so is a frozen set beside a set.
    fn whole_alternatives(&mut self, (one, other): AskedPair, body: &Body) -> AskedPair {
        let whole = (self.whole_tuple(one, body), self.whole_tuple(other, body));
        let types = (Self::expr_ty(body, whole.0), Self::expr_ty(body, whole.1));
        let is_mutable = |this: &Self, ty| matches!(this.ctx.krate.types.get(ty), Some(Type::List(_) | Type::Set(_)));
        let reads_one = is_mutable(self, types.0) && self.viewed_type(types.1) == types.0;
        let reads_other = is_mutable(self, types.1) && self.viewed_type(types.0) == types.1;
        if types.0 != types.1 && (reads_one || reads_other) { (one, other) } else { whole }
    }

    /// The tuple of the items of `list`, a list nothing else holds.
    fn tuple_of_items(&mut self, list: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let Some(&Type::List(item)) = self.ctx.krate.types.get(Self::expr_ty(body, list)) else {
            return list;
        };
        let (ty, span) = (self.any_length_tuple(item), Self::expr_span(body, list));
        let kind = ExprKind::PyCollectionNew { ctor: smelt_hir::PyCollectionCtor::Tuple, args: vec![list] };
        body.push_expr(HirExpr { kind, ty, span })
    }

    /// Whether a slot of type `slot` may hold such a container as itself:
    /// one of its type, of no static type, or of a type the program's caller
    /// chooses.
    fn slot_holds_tuple(&self, slot: TypeId) -> bool {
        self.is_read_as_items(slot)
            || match self.ctx.krate.types.get(slot) {
                Some(Type::PyValue | Type::TypeParam { .. }) => true,
                Some(Type::Optional(inner, _)) => self.slot_holds_tuple(*inner),
                Some(Type::Union(arms)) => arms.iter().any(|arm| self.slot_holds_tuple(*arm)),
                _ => false,
            }
    }

    /// The tuple of any length a slot of type `slot` declares, alone or beside
    /// other types.
    fn declared_tuple(&self, slot: TypeId) -> Option<TypeId> {
        match self.ctx.krate.types.get(slot) {
            Some(Type::Optional(inner, _)) => self.declared_tuple(*inner),
            Some(Type::Union(arms)) => arms.iter().find_map(|arm| self.declared_tuple(*arm)),
            _ => self.any_length_item(slot),
        }
    }

    /// `given` for a slot of type `slot`: as itself where the slot holds a
    /// tuple or a frozen set, and a tuple of a written length as one of any
    /// length where the slot declares that.
    fn tuple_at_slot(&mut self, given: smelt_hir::ExprId, slot: TypeId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        if !self.slot_holds_tuple(slot) {
            return Ok(given);
        }
        let whole = self.whole_tuple(given, body);
        // A range where only a list of its numbers is taken.
        let whole_ty = Self::expr_ty(body, whole);
        if self.is_range(whole_ty) && !self.is_value_of(whole_ty, slot) {
            let numbers = self.viewed_type(whole_ty);
            if self.is_value_of(numbers, slot) {
                return Ok(self.items_view(whole, None, body));
            }
        }
        if let Some(declared) = self.declared_frozen_set(slot)
            && self.frozen_members(Self::expr_ty(body, whole)).is_some()
        {
            return self.frozen_set_at_slot(whole, declared, body);
        }
        let Some(item) = self.declared_tuple(slot) else {
            return Ok(whole);
        };
        let given_ty = Self::expr_ty(body, whole);
        let held = self.any_length_item(given_ty);
        let is_arm = matches!(self.ctx.krate.types.get(slot), Some(Type::Union(arms)) if arms.contains(&given_ty));
        if held == Some(item) || is_arm {
            return Ok(whole);
        }
        // The one of several values that is a tuple: `path` in
        // `for path in [(1,), (1, 2)]`, `xs` in `for xs in ([1], (1, 2))`.
        if let Some(Type::Union(members)) = self.ctx.krate.types.get(given_ty).cloned() {
            let (tuples, others): (Vec<_>, Vec<_>) = members.into_iter().partition(|member| matches!(self.ctx.krate.types.get(*member), Some(Type::Tuple(_))) || self.any_length_item(*member).is_some());
            if tuples.is_empty() || !others.iter().all(|other| self.is_value_of(*other, slot)) {
                return Ok(whole);
            }
            let span = Self::expr_span(body, whole);
            return self.union_member_dispatch(whole, span, body, |this, member, inner| {
                let put = this.tuple_at_slot(member, slot, inner)?;
                Ok(if others.is_empty() || Self::expr_ty(inner, put) == slot { put } else { inner.push_expr(HirExpr { kind: ExprKind::TypeAssert { value: put }, ty: slot, span }) })
            });
        }
        let list = self.intern_type(Type::List(item));
        let own_items = if held.is_some() { Some(self.items_view(whole, None, body)) } else { self.items_of_tuple(whole, item, body)? };
        let Some(items) = own_items else {
            return Ok(whole);
        };
        let mut stored = self.numbers_at_slot(items, list, body)?;
        // Each item of a `tuple[int, ...]` is one of a `tuple[int | str, ...]`.
        if Self::expr_ty(body, stored) != list && held.is_some_and(|narrower| self.is_value_of(narrower, item)) {
            let span = Self::expr_span(body, stored);
            stored = body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value: stored }, ty: list, span });
        }
        Ok(if Self::expr_ty(body, stored) == list { self.tuple_of_items(stored, body) } else { whole })
    }

    /// The items of `value`, a tuple of a written length whose items are all
    /// values of `item`, as a new list.
    fn items_of_tuple(&mut self, value: smelt_hir::ExprId, item: TypeId, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let (ty, span) = (Self::expr_ty(body, value), Self::expr_span(body, value));
        let Some(Type::Tuple(parts)) = self.ctx.krate.types.get(ty).cloned() else {
            return Ok(None);
        };
        if !parts.iter().all(|part| self.is_item_of(*part, item)) {
            return Ok(None);
        }
        let list = self.intern_type(Type::List(item));
        if let Some(ExprKind::TupleLit(written)) = Self::expr_kind(body, value).cloned() {
            let items = written.into_iter().map(|part| self.at_dynamic_slot(part, item, body)).collect::<Result<_, _>>()?;
            return Ok(Some(body.push_expr(HirExpr { kind: ExprKind::ListLit(items), ty: list, span })));
        }
        let block = body.push_block(span);
        let whole = self.bind_temporary(value, span, body, block);
        let mut items = Vec::with_capacity(parts.len());
        for (index, part) in parts.into_iter().enumerate() {
            let tuple = body.push_expr(HirExpr { kind: ExprKind::Local(whole), ty, span });
            let read = body.push_expr(HirExpr { kind: ExprKind::TupleIndex { tuple, index }, ty: part, span });
            items.push(self.at_dynamic_slot(read, item, body)?);
        }
        let all = body.push_expr(HirExpr { kind: ExprKind::ListLit(items), ty: list, span });
        Self::block_result(Some(block), all, body).map(Some)
    }

    /// Whether a value of type `part` can be an item of type `item`: it is one, or it is a
    /// tuple of a written length of such items where a tuple of any length is declared.
    fn is_item_of(&mut self, part: TypeId, item: TypeId) -> bool {
        let inner = match self.ctx.krate.types.get(part) {
            Some(Type::Tuple(parts)) => self.declared_tuple(item).map(|items| (parts.clone(), items)),
            _ => None,
        };
        self.is_value_of(part, item) || inner.is_some_and(|(parts, items)| parts.iter().all(|own| self.is_item_of(*own, items)))
    }

    /// The operands of `left op right` where one is a tuple of any length: two
    /// tuples of one type, their items for an order, and otherwise the Python
    /// values the two are, for a tuple never equals a list. The item sought in
    /// a container of tuples is a tuple.
    fn tuple_operands(&mut self, op: CmpOp, (left, right): AskedPair, body: &mut Body) -> Result<AskedPair, SmeltError> {
        if matches!(op, CmpOp::In | CmpOp::NotIn) {
            let container = Self::expr_ty(body, right);
            let item = match self.ctx.krate.types.get(container) {
                Some(&(Type::List(item) | Type::Set(item) | Type::Dict(item, _))) => item,
                Some(Type::PyValue) => container,
                _ => return Ok((left, right)),
            };
            // A set is looked up as the frozen set of its members.
            let is_set = self.frozen_members(item) == Some(Self::expr_ty(body, left)) && !self.is_frozen_view(left, body);
            let sought = if is_set { self.frozen(left, body) } else { left };
            return Ok((self.tuple_at_slot(sought, item, body)?, right));
        }
        let (one, other) = (self.whole_tuple(left, body), self.whole_tuple(right, body));
        let items = (self.any_length_item(Self::expr_ty(body, one)), self.any_length_item(Self::expr_ty(body, other)));
        let is_absent = |this: &Self, value| this.ctx.krate.types.get(Self::expr_ty(body, value)).is_some_and(Type::is_bare_absent);
        if items == (None, None) || matches!(op, CmpOp::Is | CmpOp::IsNot) || is_absent(self, one) || is_absent(self, other) {
            return Ok((left, right));
        }
        let orders = matches!(op, CmpOp::Lt | CmpOp::LtE | CmpOp::Gt | CmpOp::GtE);
        let shared = Self::expr_ty(body, if items.0.is_some() { one } else { other });
        // An `int` is no `float` here: Python compares the two exactly.
        let shared_item = items.0.or(items.1);
        let loses_digits = [(one, items.0), (other, items.1)].into_iter().any(|(tuple, item)| {
            let parts = match (item, self.ctx.krate.types.get(Self::expr_ty(body, tuple)).cloned()) {
                (Some(own), _) => vec![own],
                (None, Some(Type::Tuple(parts))) => parts,
                _ => Vec::new(),
            };
            parts.into_iter().any(|part| shared_item.is_some_and(|slot| self.has_int_at_float(part, slot)))
        });
        if orders
            && (loses_digits || (items.0.is_some() && items.1.is_some()))
            && let (Some(ones), Some(others)) = (self.own_items(one, body)?, self.own_items(other, body)?)
        {
            return Ok((ones, others));
        }
        if loses_digits {
            let dynamic = self.intern_type(Type::PyValue);
            return Ok((self.at_dynamic_slot(one, dynamic, body)?, self.at_dynamic_slot(other, dynamic, body)?));
        }
        let pair = (self.tuple_at_slot(one, shared, body)?, self.tuple_at_slot(other, shared, body)?);
        if Self::expr_ty(body, pair.0) == shared && Self::expr_ty(body, pair.1) == shared {
            return Ok(if orders { (self.items_view(pair.0, None, body), self.items_view(pair.1, None, body)) } else { pair });
        }
        let dynamic = self.intern_type(Type::PyValue);
        Ok((self.at_dynamic_slot(one, dynamic, body)?, self.at_dynamic_slot(other, dynamic, body)?))
    }

    /// The items of the tuple `value` as a list, at the types they have. `None`
    /// when it is no tuple.
    fn own_items(&mut self, value: smelt_hir::ExprId, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let ty = Self::expr_ty(body, value);
        if self.any_length_item(ty).is_some() {
            return Ok(Some(self.items_view(value, None, body)));
        }
        let Some(Type::Tuple(parts)) = self.ctx.krate.types.get(ty).cloned() else {
            return Ok(None);
        };
        if parts.is_empty() {
            return Ok(None);
        }
        let item = self.union_from_types(parts, Self::expr_span(body, value))?;
        self.items_of_tuple(value, item, body)
    }

    /// The order `op` of two tuples or two lists of different types: that of the
    /// first two items that are not equal, each compared at its own type, or of
    /// the lengths. Rust orders two of one type. `None` for any other operands.
    fn items_ordered(&mut self, op: CmpOp, (left, right): AskedPair, span: Span, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let types = (Self::expr_ty(body, left), Self::expr_ty(body, right));
        let text = op.as_str();
        let source = match (self.ctx.krate.types.get(types.0), self.ctx.krate.types.get(types.1)) {
            _ if types.0 == types.1 => return Ok(None),
            (Some(Type::Tuple(ones)), Some(Type::Tuple(others))) => {
                let lengths = (ones.len(), others.len());
                (0..lengths.0.min(lengths.1)).rev().fold(format!("{} {text} {}", lengths.0, lengths.1), |rest, index| {
                    let (one, other) = (format!("__smelt_left[{index}]"), format!("__smelt_right[{index}]"));
                    format!("({one} {text} {other}) if {one} != {other} else ({rest})")
                })
            }
            (Some(Type::List(_)), Some(Type::List(_))) => {
                format!("next((__smelt_one {text} __smelt_other for __smelt_one, __smelt_other in zip(__smelt_left, __smelt_right) if __smelt_one != __smelt_other), len(__smelt_left) {text} len(__smelt_right))")
            }
            _ => return Ok(None),
        };
        let range = TextRange::new(span.start.into(), span.end.into());
        let given = [("__smelt_left", left), ("__smelt_right", right)];
        self.with_builtins(|this| this.template_value_of(&source, None, &given, range, body)).map(Some)
    }

    /// `left + right` and `tuple * n` where an operand is a tuple of any
    /// length: a new tuple.
    #[expect(clippy::too_many_arguments, reason = "one operation, its operands and its lowering position")]
    fn tuple_arithmetic(
        &mut self,
        op: PythonArithmetic,
        left: smelt_hir::ExprId,
        right: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let (one, other) = (self.whole_tuple(left, body), self.whole_tuple(right, body));
        let is_whole = |this: &Self, value| this.any_length_item(Self::expr_ty(body, value)).is_some();
        let tuple = match (is_whole(self, one), is_whole(self, other)) {
            (true, _) => one,
            (_, true) => other,
            _ => return Ok(None),
        };
        let shared = Self::expr_ty(body, tuple);
        let operands = match op {
            PythonArithmetic::Plain(BinOp::Add) => (self.tuple_at_slot(one, shared, body)?, self.tuple_at_slot(other, shared, body)?),
            PythonArithmetic::Plain(BinOp::Mul) => (one, other),
            _ => return Ok(None),
        };
        let (lhs, rhs) = (self.items_view(operands.0, None, body), self.items_view(operands.1, None, body));
        let kinds = [lhs, rhs].map(|operand| self.ctx.krate.types.get(Self::expr_ty(body, operand)).cloned());
        let PythonArithmetic::Plain(sequence_op) = op else {
            return Ok(None);
        };
        let joined = self.sequence_arithmetic(sequence_op, &kinds.into(), lhs, rhs, span, body)?;
        Ok(joined.map(|list| self.tuple_of_items(list, body)))
    }

    /// `t[i]` of a tuple of any length or a `range`, where `receiver` is its items.
    fn any_length_subscript(&mut self, receiver: smelt_hir::ExprId, index: &Expr, span: Span, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let tuple = self.whole_tuple(receiver, body);
        let int = self.intern_type(Type::PyInt);
        let ty = Self::expr_ty(body, tuple);
        let Some(item) = self.any_length_item(ty).or_else(|| self.is_range(ty).then_some(int)) else {
            return Ok(None);
        };
        let asked = self.expression(index, body)?;
        let number = self.number_beside(asked, int, body);
        if Self::expr_ty(body, number) != int {
            return Err(SmeltError::unsupported(span, "tuple indices must be integers or slices"));
        }
        let position = self.py_int_as_index(number, body);
        Ok(Some(Self::py_collection_op(smelt_hir::PyCollectionMethod::GetIndex, tuple, vec![position], item, span, body)))
    }

    /// `t.count(x)` and `t.index(x)` of a tuple of any length or a `range`.
    fn any_length_method(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let (Expr::Attribute(attr), [sought], []) = (call.func.as_ref(), call.arguments.args.as_ref(), call.arguments.keywords.as_ref()) else {
            return Ok(None);
        };
        let method = match attr.attr.as_str() {
            "count" => smelt_hir::PyCollectionMethod::Count,
            "index" => smelt_hir::PyCollectionMethod::Index,
            _ => return Ok(None),
        };
        let int = self.intern_type(Type::PyInt);
        let is_range = |this: &Self, ty| this.is_range(ty).then_some(int);
        let is_written = matches!(attr.value.as_ref(), Expr::Call(made) if expr_simple_name(&made.func) == Some("range") && !self.program_binds_name("range"));
        let held = self.static_held_type(&attr.value, body).and_then(|ty| self.any_length_item(ty).or_else(|| is_range(self, ty)));
        let Some(item) = held.or_else(|| is_written.then_some(int)) else {
            return Ok(None);
        };
        let items = self.expression(&attr.value, body)?;
        let tuple = self.whole_tuple(items, body);
        let value = self.compared_item(sought, item, body)?;
        let ty = Self::expr_ty(body, tuple);
        if self.any_length_item(ty).or_else(|| is_range(self, ty)).is_none() || Self::expr_ty(body, value) != item {
            return Ok(None);
        }
        Ok(Some(Self::py_collection_op(method, tuple, vec![value], int, self.span(call.range()), body)))
    }
}
