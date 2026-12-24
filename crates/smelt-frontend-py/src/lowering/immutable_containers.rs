// Python's immutable containers of any length: `tuple[T, ...]` and
// `frozenset[T]`.
//
// A tuple whose type says its length (`tuple[int, str]`) is `Type::Tuple`. One
// whose type does not is the class `smelt_stdlib::PY_TUPLE_CLASS_NAME` over its
// item type, and a frozen set is `smelt_stdlib::PY_FROZEN_SET_CLASS_NAME` over
// its member type, as the `collections` containers are (see
// `stdlib_py_collections.rs`, which lowers their reads, lengths and methods).
//
// This file holds what makes them values among others:
// * a tuple of known length goes where `tuple[T, ...]` is declared when each of
//   its items does, so the slot builds one from its items; both containers are
//   covariant, since nothing can be written to them;
// * a `set` compares with a frozen set, and finds one among a set's members, by
//   its members, as CPython's `set.__eq__` and `set.__contains__` do;
// * the operators: `+`, `*` and slices of a tuple, the algebra of frozen sets
//   (`s | t` has the type of `s`), and the orders of both.

impl ModuleBuilder<'_> {
    /// The item type of `ty` when it is the container `class`.
    fn immutable_item(&self, class: PyCollectionClass, ty: TypeId) -> Option<TypeId> {
        let Some(Type::Class { name, args }) = self.ctx.krate.types.get(ty) else {
            return None;
        };
        (self.ctx.krate.symbols.get(*name)? == class.class_name()).then(|| args.first().copied()).flatten()
    }

    /// The item type of a `tuple[T, ...]`.
    pub(crate) fn var_tuple_item(&self, ty: TypeId) -> Option<TypeId> {
        self.immutable_item(PyCollectionClass::VarTuple, ty)
    }

    /// The member type of a `frozenset[T]`.
    pub(crate) fn frozen_set_item(&self, ty: TypeId) -> Option<TypeId> {
        self.immutable_item(PyCollectionClass::FrozenSet, ty)
    }

    /// The item types of `source` and `slot` when both are the same one of the
    /// two containers.
    fn immutable_pair(&self, source: TypeId, slot: TypeId) -> Option<(PyCollectionClass, TypeId, TypeId)> {
        [PyCollectionClass::VarTuple, PyCollectionClass::FrozenSet]
            .into_iter()
            .find_map(|class| Some((class, self.immutable_item(class, source)?, self.immutable_item(class, slot)?)))
    }

    /// The item type of the container `declared` and those of a `supplied` that
    /// goes into it: the same container, or a tuple of known length. Its items
    /// are read only, so each may be of a narrower type.
    fn immutable_items_beside(&self, declared: TypeId, supplied: TypeId) -> Option<(TypeId, Vec<TypeId>)> {
        if let Some((_, item, held)) = self.immutable_pair(declared, supplied) {
            return Some((item, vec![held]));
        }
        match self.ctx.krate.types.get(supplied) {
            Some(Type::Tuple(parts)) => Some((self.var_tuple_item(declared)?, parts.clone())),
            _ => None,
        }
    }

    /// The type of `literal` where it is compared with a value of type `other`
    /// that mentions one of the two containers. A set display beside a frozen
    /// set is a `set` of the same items.
    fn literal_beside(&mut self, literal: &Expr, other: TypeId) -> Option<TypeId> {
        match self.frozen_set_item(other) {
            Some(item) if matches!(literal, Expr::Set(_) | Expr::SetComp(_)) => Some(self.intern_type(Type::Set(item))),
            _ => self.holds_immutable(other).then_some(other),
        }
    }

    /// Whether `ty` mentions one of the two containers, whose literal is typed
    /// by the slot it is for: `(1, 2)` alone is a pair.
    fn holds_immutable(&self, ty: TypeId) -> bool {
        self.var_tuple_item(ty).or_else(|| self.frozen_set_item(ty)).is_some()
            || self.ctx.krate.types.get(ty).is_some_and(|kind| kind.children().any(|child| self.holds_immutable(child)))
    }

    /// Whether a value of type `source` is built anew for a slot of type `slot`
    /// that declares one of the two containers: a tuple of known length whose
    /// items the slot takes, or a container of a narrower item type.
    pub(crate) fn rebuilds_container(&self, source: TypeId, slot: TypeId) -> bool {
        let types = &self.ctx.krate.types;
        if source == slot {
            return false;
        }
        if let (Some(Type::Tuple(parts)), Some(item)) = (types.get(source), self.var_tuple_item(slot)) {
            return parts.iter().all(|part| self.is_value_of(*part, item));
        }
        if let Some((_, held, item)) = self.immutable_pair(source, slot) {
            return self.is_value_of(held, item);
        }
        match (types.get(source), types.get(slot)) {
            (Some(Type::Tuple(parts)), Some(Type::Tuple(slots))) => {
                parts.len() == slots.len() && parts.iter().zip(slots).any(|(part, place)| self.rebuilds_container(*part, *place))
            }
            (Some(Type::Optional(inner, _)), Some(Type::Optional(place, _))) => self.rebuilds_container(*inner, *place),
            (Some(_), Some(Type::Optional(place, _))) => self.rebuilds_container(source, *place),
            (Some(Type::Union(arms)), Some(_)) => {
                arms.iter().any(|arm| self.rebuilds_container(*arm, slot)) && arms.iter().all(|arm| self.is_value_of(*arm, slot))
            }
            (Some(_), Some(Type::Union(arms))) => self.rebuilt_arm(source, arms).is_some(),
            _ => false,
        }
    }

    /// The arm of a union slot a value of type `source` is rebuilt as.
    fn rebuilt_arm(&self, source: TypeId, arms: &[TypeId]) -> Option<TypeId> {
        if arms.contains(&source) {
            return None;
        }
        arms.iter().copied().find(|arm| self.rebuilds_container(source, *arm))
    }

    /// Whether a value of type `source` changes representation in a slot of
    /// type `slot`, part by part ([`Self::number_parts_at_slot`]).
    pub(crate) fn converts_parts(&self, source: TypeId, slot: TypeId) -> bool {
        self.has_int_at_float(source, slot) || self.rebuilds_container(source, slot)
    }

    /// `value` built anew for a slot that declares one of the two containers,
    /// where [`Self::rebuilds_container`] holds at this level: its items one by
    /// one, each at the slot's item type. `None` where the change is deeper.
    fn container_at_slot(&mut self, value: smelt_hir::ExprId, slot: TypeId, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let source = Self::expr_ty(body, value);
        // An optional slot takes the value its payload takes.
        if matches!(self.ctx.krate.types.get(slot), Some(Type::Optional(..))) || !self.rebuilds_container(source, slot) {
            return Ok(None);
        }
        let span = Self::expr_span(body, value);
        match (self.ctx.krate.types.get(source).cloned(), self.ctx.krate.types.get(slot).cloned()) {
            (Some(Type::Union(_)), _) => {
                return self.union_member_dispatch(value, span, body, |this, member, inner| this.at_dynamic_slot(member, slot, inner)).map(Some);
            }
            (_, Some(Type::Union(arms))) => {
                let Some(arm) = self.rebuilt_arm(source, &arms) else {
                    return Ok(None);
                };
                return self.at_dynamic_slot(value, arm, body).map(Some);
            }
            (Some(Type::Tuple(parts)), Some(Type::Class { .. })) => {
                let Some(item) = self.var_tuple_item(slot) else {
                    return Ok(None);
                };
                return self.var_tuple_of_parts(value, &parts, item, body).map(Some);
            }
            _ => {}
        }
        let Some((class, held, item)) = self.immutable_pair(source, slot) else {
            return Ok(None);
        };
        let held_list = self.intern_type(Type::List(held));
        let listed = Self::py_collection_op(smelt_hir::PyCollectionMethod::Items, value, Vec::new(), held_list, span, body);
        let list_ty = self.intern_type(Type::List(item));
        let converted = self.list_with_items_at(listed, list_ty, body)?;
        Ok(Some(self.immutable_of_list(class, converted, span, body)))
    }

    /// A `tuple[item, ...]` of the items of `tuple`, which has the types
    /// `parts`. A tuple written out is not built first.
    fn var_tuple_of_parts(&mut self, tuple: smelt_hir::ExprId, parts: &[TypeId], item: TypeId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = Self::expr_span(body, tuple);
        let written = usize::try_from(tuple.0).ok().and_then(|index| body.exprs.get(index)).and_then(|expr| match &expr.kind {
            ExprKind::TupleLit(items) => Some(items.clone()),
            _ => None,
        });
        let read_parts = || {
            let source = Self::expr_ty(body, tuple);
            let block = body.push_block(span);
            let whole = self.bind_temporary(tuple, span, body, block);
            let read = parts
                .iter()
                .enumerate()
                .map(|(index, part)| {
                    let bound = body.push_expr(HirExpr { kind: ExprKind::Local(whole), ty: source, span });
                    body.push_expr(HirExpr { kind: ExprKind::TupleIndex { tuple: bound, index }, ty: *part, span })
                })
                .collect();
            (Some(block), read)
        };
        let (block, items) = written.map_or_else(read_parts, |items| (None, items));
        let converted = items.into_iter().map(|read| self.at_dynamic_slot(read, item, body)).collect::<Result<Vec<_>, _>>()?;
        let list_ty = self.intern_type(Type::List(item));
        let list = body.push_expr(HirExpr { kind: ExprKind::ListLit(converted), ty: list_ty, span });
        let built = self.immutable_of_list(PyCollectionClass::VarTuple, list, span, body);
        Self::block_result(block, built, body)
    }

    /// The container `class` of the items of `list`.
    pub(crate) fn immutable_of_list(&mut self, class: PyCollectionClass, list: smelt_hir::ExprId, span: Span, body: &mut Body) -> smelt_hir::ExprId {
        let item = match self.ctx.krate.types.get(Self::expr_ty(body, list)) {
            Some(&Type::List(item)) => item,
            _ => self.intern_type(Type::UNDEFINED),
        };
        let ctor = if class == PyCollectionClass::FrozenSet {
            smelt_hir::PyCollectionCtor::FrozenSet
        } else {
            smelt_hir::PyCollectionCtor::VarTuple
        };
        let ty = self.py_collection_type(class, vec![item]);
        body.push_expr(HirExpr { kind: ExprKind::PyCollectionNew { ctor, args: vec![list] }, ty, span })
    }

    /// A frozen set of the members of the `set` `value`; any other value as it
    /// is.
    fn frozen(&mut self, value: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let Some(&Type::Set(item)) = self.ctx.krate.types.get(Self::expr_ty(body, value)) else {
            return value;
        };
        let span = Self::expr_span(body, value);
        let ty = self.intern_type(Type::List(item));
        let list = body.push_expr(HirExpr { kind: ExprKind::SetProjection { op: SetProjectionOp::Values, set: value }, ty, span });
        self.immutable_of_list(PyCollectionClass::FrozenSet, list, span, body)
    }

    /// A new `set` of the members of the frozen set `value`; any other value as
    /// it is.
    fn thawed(&mut self, value: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let Some(item) = self.frozen_set_item(Self::expr_ty(body, value)) else {
            return value;
        };
        let span = Self::expr_span(body, value);
        let list_ty = self.intern_type(Type::List(item));
        let list = Self::py_collection_op(smelt_hir::PyCollectionMethod::Items, value, Vec::new(), list_ty, span, body);
        let ty = self.intern_type(Type::Set(item));
        body.push_expr(HirExpr { kind: ExprKind::ListToSet { list }, ty, span })
    }

    /// The set argument of a `set` method, a frozen one as a `set`.
    fn set_argument(&mut self, argument: &Expr, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let value = self.expression(argument, body)?;
        Ok(self.thawed(value, body))
    }

    /// `value` as it is compared with, or looked up among, values of type
    /// `other`: a `bool` as its number ([`Self::number_beside`]), a tuple of
    /// known length as the `tuple[T, ...]` it equals, a `set` as the frozen one.
    pub(crate) fn value_beside(&mut self, value: smelt_hir::ExprId, other: TypeId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let number = self.number_beside(value, other, body);
        let compared = if self.frozen_set_item(other).is_some() { self.frozen(number, body) } else { number };
        // An `int` among `float`s would round on the way.
        let source = Self::expr_ty(body, compared);
        if self.rebuilds_container(source, other) && !self.has_int_at_float(source, other) {
            return self.at_dynamic_slot(compared, other, body);
        }
        Ok(compared)
    }

    /// `lhs op rhs` where a side is one of the two containers. The sides must
    /// have one type by now ([`Self::value_beside`]). `None` for `is`, and for
    /// any other pair.
    #[expect(clippy::too_many_arguments, reason = "one operation, its operands and its lowering position")]
    fn immutable_comparison(
        &mut self,
        op: CmpOp,
        lhs: smelt_hir::ExprId,
        rhs: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        use smelt_hir::PyCollectionMethod as Method;
        let (left, right) = (Self::expr_ty(body, lhs), Self::expr_ty(body, rhs));
        let is_one = |ty: TypeId| self.var_tuple_item(ty).or_else(|| self.frozen_set_item(ty)).is_some();
        let method = match op {
            CmpOp::Eq | CmpOp::NotEq => Method::Equals,
            CmpOp::Lt => Method::Less,
            CmpOp::LtE => Method::AtMost,
            CmpOp::Gt => Method::Greater,
            CmpOp::GtE => Method::AtLeast,
            CmpOp::Is | CmpOp::IsNot | CmpOp::In | CmpOp::NotIn => return Ok(None),
        };
        let types = &self.ctx.krate.types;
        let holds_none = |ty: TypeId| types.get(ty).is_some_and(|kind| kind.is_bare_absent() || matches!(kind, Type::Optional(..)));
        if !(is_one(left) || is_one(right)) || holds_none(left) || holds_none(right) {
            return Ok(None);
        }
        if left != right {
            return Err(SmeltError::unsupported(
                span,
                "a `tuple[T, ...]` or `frozenset[T]` compares with a tuple or set of the same item type",
            ));
        }
        if method != Method::Equals && self.var_tuple_item(left).is_some_and(|item| !self.is_python_orderable(item)) {
            return Err(SmeltError::unsupported(span, "an order of two tuples needs items with an order"));
        }
        let ty = self.intern_type(Type::Bool);
        let answer = Self::py_collection_op(method, lhs, vec![rhs], ty, span, body);
        if op != CmpOp::NotEq {
            return Ok(Some(answer));
        }
        Ok(Some(body.push_expr(HirExpr { kind: ExprKind::UnaryOp { op: UnaryOp::Not, operand: answer }, ty, span })))
    }

    /// `|`, `&`, `-` and `^` where a side is a frozen set: a new container of
    /// the left side's kind, as `CPython` answers. `None` when neither is one,
    /// and when the left side is a `set`, whose own operator takes `rhs` as a
    /// `set` then.
    #[expect(clippy::too_many_arguments, reason = "one operation, its operands and its lowering position")]
    fn frozen_set_operator(
        &mut self,
        op: Operator,
        lhs: smelt_hir::ExprId,
        rhs: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        use smelt_hir::PyCollectionMethod as Method;
        let ty = Self::expr_ty(body, lhs);
        if self.frozen_set_item(ty).is_none() {
            return Ok(None);
        }
        let method = match op {
            Operator::BitOr => Method::Union,
            Operator::BitAnd => Method::Intersection,
            Operator::Sub => Method::Difference,
            Operator::BitXor => Method::SymmetricDifference,
            _ => return Ok(None),
        };
        let other = self.frozen(rhs, body);
        if Self::expr_ty(body, other) != ty {
            return Err(SmeltError::unsupported(span, "set operators require two sets of the same element type"));
        }
        Ok(Some(Self::py_collection_op(method, lhs, vec![other], ty, span, body)))
    }

    /// `+` and `*` where a side is a `tuple[T, ...]`, and `*` of a tuple of one
    /// item type by a count only the run knows: a new `tuple[T, ...]`.
    #[expect(clippy::too_many_arguments, reason = "one operation, its operands and its lowering position")]
    fn var_tuple_arithmetic(
        &mut self,
        op: BinOp,
        lhs: smelt_hir::ExprId,
        rhs: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        use smelt_hir::PyCollectionMethod as Method;
        let (left, right) = (Self::expr_ty(body, lhs), Self::expr_ty(body, rhs));
        if op == BinOp::Mul {
            let is_int = |ty: TypeId| self.ctx.krate.types.get(ty) == Some(&Type::PyInt);
            let (tuple, count) = match (is_int(left), is_int(right)) {
                (false, true) => (lhs, rhs),
                (true, false) => (rhs, lhs),
                _ => return Ok(None),
            };
            let tuple_ty = Self::expr_ty(body, tuple);
            let repeated = if self.var_tuple_item(tuple_ty).is_some() {
                tuple
            } else if let Some(Type::Tuple(items)) = self.ctx.krate.types.get(tuple_ty).cloned()
                && Self::small_int_constant(count, body).is_none()
                && let Some(first) = items.first().copied()
                && items.iter().all(|item| *item == first)
            {
                self.var_tuple_of_parts(tuple, &items, first, body)?
            } else {
                return Ok(None);
            };
            let ty = Self::expr_ty(body, repeated);
            // A count past a machine word is `CPython`'s `OverflowError`.
            let size = self.py_int_as_size(count, body);
            return Ok(Some(Self::py_collection_op(Method::Repeat, repeated, vec![size], ty, span, body)));
        }
        let ty = match (self.var_tuple_item(left), self.var_tuple_item(right)) {
            (Some(_), _) => left,
            (None, Some(_)) => right,
            (None, None) => return Ok(None),
        };
        let (first, second) = (self.at_dynamic_slot(lhs, ty, body)?, self.at_dynamic_slot(rhs, ty, body)?);
        if Self::expr_ty(body, first) != ty || Self::expr_ty(body, second) != ty {
            return Err(SmeltError::unsupported(span, "tuple + tuple needs two tuples of the same item type"));
        }
        Ok(Some(Self::py_collection_op(Method::Plus, first, vec![second], ty, span, body)))
    }

    /// `t[start:end:step]` of a `tuple[T, ...]`, whose bounds clamp as a list's
    /// do. `None` for any other receiver.
    #[expect(clippy::too_many_arguments, reason = "one operation, its operands and its lowering position")]
    fn var_tuple_slice(
        &mut self,
        receiver: smelt_hir::ExprId,
        slice: &ruff_python_ast::ExprSlice,
        span: Span,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let ty = Self::expr_ty(body, receiver);
        if self.var_tuple_item(ty).is_none() {
            return Ok(None);
        }
        let none_ty = self.intern_type(Type::UNDEFINED);
        let bounds = [&slice.lower, &slice.upper, &slice.step]
            .into_iter()
            .map(|bound| match bound.as_deref() {
                Some(written) if !matches!(written, Expr::NoneLiteral(_)) => self.slice_bound(written, body),
                _ => Ok(body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty: none_ty, span })),
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Some(Self::py_collection_op(smelt_hir::PyCollectionMethod::Slice, receiver, bounds, ty, span, body)))
    }

    /// `frozenset()` and `frozenset(iterable)`. One of a frozen set is that set.
    fn frozen_set_constructor(&mut self, call: &ruff_python_ast::ExprCall, type_hint: Option<TypeId>, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(call.range());
        let hinted = type_hint.and_then(|hint| self.slot_item(PyCollectionClass::FrozenSet, hint));
        let args = call.arguments.args.as_ref();
        if !call.arguments.keywords.is_empty() || args.len() > 1 {
            return Err(SmeltError::unsupported(span, "frozenset() takes one iterable"));
        }
        let Some(iterable) = args.first() else {
            let item = hinted.ok_or_else(|| {
                SmeltError::unsupported(span, "`frozenset()` needs its element type: annotate the target, e.g. `x: frozenset[int] = frozenset()`")
            })?;
            let list = self.py_collection_empty_list(item, span, body);
            return Ok(self.immutable_of_list(PyCollectionClass::FrozenSet, list, span, body));
        };
        let source = self.iterable_operand(iterable, hinted, body)?;
        if self.frozen_set_item(Self::expr_ty(body, source)).is_some() {
            return Ok(source);
        }
        let list = self.operand_as_list(source, span, body)?;
        if let Some(&Type::List(item)) = self.ctx.krate.types.get(Self::expr_ty(body, list)) {
            self.reject_hashed_union(item, iterable.range(), "set item")?;
        }
        Ok(self.immutable_of_list(PyCollectionClass::FrozenSet, list, span, body))
    }

    /// The item type of a slot for the container `class`, also one a `None` or
    /// another arm of a union may be in.
    fn slot_item(&self, class: PyCollectionClass, slot: TypeId) -> Option<TypeId> {
        match self.ctx.krate.types.get(slot)? {
            Type::Optional(inner, _) => self.slot_item(class, *inner),
            Type::Union(arms) => arms.iter().find_map(|arm| self.slot_item(class, *arm)),
            _ => self.immutable_item(class, slot),
        }
    }

    /// The right side of `a, b = value`: a named tuple as the tuple it is, and
    /// a list as the `tuple[T, ...]` of its items, whose number the assignment
    /// checks.
    fn unpacked_operand(&mut self, value: smelt_hir::ExprId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        if let Some(tuple) = self.named_tuple_as_tuple(value, body)? {
            return Ok(tuple);
        }
        if matches!(self.ctx.krate.types.get(Self::expr_ty(body, value)), Some(Type::List(_))) {
            return Ok(self.immutable_of_list(PyCollectionClass::VarTuple, value, Self::expr_span(body, value), body));
        }
        Ok(value)
    }

    /// `iterable` lowered for a constructor that reads all of it, its items at
    /// `item` when the context gives their type.
    fn iterable_operand(&mut self, iterable: &Expr, item: Option<TypeId>, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let Some(item) = item else {
            return self.drained_iterable(iterable, body);
        };
        let list_ty = self.intern_type(Type::List(item));
        match iterable {
            Expr::Generator(comp) => {
                let shape = ComprehensionShape { generators: &comp.generators, source: ComprehensionSource::List(&comp.elt), type_hint: Some(list_ty) };
                self.comprehension(shape, self.span(comp.range), body)
            }
            Expr::Set(_) | Expr::SetComp(_) => {
                let set_ty = self.intern_type(Type::Set(item));
                self.expression_with_hint(iterable, body, Some(set_ty))
            }
            Expr::List(_) | Expr::ListComp(_) => self.expression_with_hint(iterable, body, Some(list_ty)),
            _ => self.expression(iterable, body),
        }
    }

    /// The items of the lowered iterable `source` as a list.
    fn operand_as_list(&mut self, source: smelt_hir::ExprId, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let drained = self.generator_as_list(source, body).unwrap_or(source);
        let listed = self.iterable_as_list(drained, body);
        let ty = Self::expr_ty(body, listed);
        match self.ctx.krate.types.get(ty).cloned() {
            Some(Type::List(_)) => Ok(listed),
            Some(Type::Tuple(items)) => {
                let item = Self::homogeneous_tuple_item_ty(&items, span)?;
                let list_ty = self.intern_type(Type::List(item));
                Ok(body.push_expr(HirExpr { kind: ExprKind::TupleToList { tuple: listed }, ty: list_ty, span }))
            }
            _ => Err(SmeltError::unsupported(span, "expected a list, tuple, set, str, dict or another iterable")),
        }
    }

    /// `tuple(iterable)` where no type of known length is asked for: a
    /// `tuple[T, ...]`.
    fn var_tuple_constructor(&mut self, source: smelt_hir::ExprId, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        if self.var_tuple_item(Self::expr_ty(body, source)).is_some() {
            return Ok(source);
        }
        let list = self.operand_as_list(source, span, body)?;
        Ok(self.immutable_of_list(PyCollectionClass::VarTuple, list, span, body))
    }

    /// One method call on a `tuple[T, ...]` or a frozen set.
    #[expect(clippy::too_many_arguments, reason = "the receiver and its class, the call and its lowering position")]
    fn immutable_method(
        &mut self,
        container: &PyCollectionType,
        receiver: smelt_hir::ExprId,
        name: &str,
        args: &[Expr],
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        use smelt_hir::PyCollectionMethod as Method;
        let ty = Self::expr_ty(body, receiver);
        let bool_ty = self.intern_type(Type::Bool);
        let (method, answer) = match (container.class, name, args) {
            (PyCollectionClass::VarTuple, "count" | "index", [item]) => {
                let looked_up = self.expression(item, body)?;
                let needle = self.value_beside(looked_up, container.first, body)?;
                if !self.is_same_item(Self::expr_ty(body, needle), container.first) {
                    return Err(SmeltError::unsupported(span, format!("`tuple.{name}()` needs an item of the tuple's type")));
                }
                let int_ty = self.intern_type(Type::PyInt);
                let method = if name == "count" { Method::Count } else { Method::Index };
                return Ok(Self::py_collection_op(method, receiver, vec![needle], int_ty, span, body));
            }
            // Of one that cannot change, a copy is the set itself.
            (PyCollectionClass::FrozenSet, "copy", []) => return Ok(receiver),
            (PyCollectionClass::FrozenSet, "union", _) => (Method::Union, ty),
            (PyCollectionClass::FrozenSet, "intersection", _) => (Method::Intersection, ty),
            (PyCollectionClass::FrozenSet, "difference", _) => (Method::Difference, ty),
            (PyCollectionClass::FrozenSet, "symmetric_difference", [_]) => (Method::SymmetricDifference, ty),
            (PyCollectionClass::FrozenSet, "issubset", [_]) => (Method::AtMost, bool_ty),
            (PyCollectionClass::FrozenSet, "issuperset", [_]) => (Method::AtLeast, bool_ty),
            (PyCollectionClass::FrozenSet, "isdisjoint", [_]) => (Method::IsDisjoint, bool_ty),
            _ => {
                return Err(SmeltError::unsupported(
                    span,
                    format!("`{}.{name}()` with {} argument(s) is not supported", container.class.python_name(), args.len()),
                ));
            }
        };
        let mut result = receiver;
        for arg in args {
            let given = self.iterable_operand(arg, Some(container.first), body)?;
            let other = if Self::expr_ty(body, given) == ty {
                given
            } else {
                let list = self.operand_as_list(given, span, body)?;
                let list_ty = self.intern_type(Type::List(container.first));
                let items = self.at_dynamic_slot(list, list_ty, body)?;
                if Self::expr_ty(body, items) != list_ty {
                    return Err(SmeltError::unsupported(
                        self.span(arg.range()),
                        format!("`frozenset.{name}()` needs items of the set's element type"),
                    ));
                }
                self.immutable_of_list(PyCollectionClass::FrozenSet, items, span, body)
            };
            result = Self::py_collection_op(method, result, vec![other], answer, span, body);
        }
        Ok(result)
    }

    /// Whether `name` is a method of a `tuple` or a `frozenset`, whose receiver
    /// is then worth lowering to learn its type (`(s | t).issubset(u)`).
    fn is_immutable_method(name: &str) -> bool {
        matches!(
            name,
            "count" | "index" | "copy" | "union" | "intersection" | "difference" | "symmetric_difference" | "isdisjoint" | "issubset" | "issuperset"
        )
    }
}
