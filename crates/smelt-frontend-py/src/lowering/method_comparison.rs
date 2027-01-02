// `==` of instances whose classes answer it with a method.
// Included into lowering.rs via include!, so this file uses plain comments.

/// An instance and what it is asked to compare itself to.
type AskedPair = (smelt_hir::ExprId, smelt_hir::ExprId);

impl ModuleBuilder<'_> {
    /// `lhs <op> rhs` where one is an instance, optional or in a union or not,
    /// of a class whose `==` runs a method (`equality_methods.rs`). `None` for
    /// any other pair, and for `is None`.
    fn compare_by_method(&mut self, op: CmpOp, (lhs, rhs): AskedPair, span: Span, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let (left, right) = (Self::expr_ty(body, lhs), Self::expr_ty(body, rhs));
        if !self.is_compared_by_method(left) && !self.is_compared_by_method(right) {
            return Ok(None);
        }
        let is_none = |this: &Self, ty: TypeId| matches!(this.ctx.krate.types.get(ty), Some(Type::None(_)));
        let has_none = is_none(self, left) || is_none(self, right);
        let ty = self.intern_type(Type::Bool);
        if matches!(op, CmpOp::Is | CmpOp::IsNot) {
            if has_none {
                return Ok(None);
            }
            let kind = ExprKind::BinOp { op: if op == CmpOp::Is { BinOp::JsStrictEq } else { BinOp::JsStrictNotEq }, lhs, rhs };
            return Ok((left == right).then(|| body.push_expr(HirExpr { kind, ty, span })));
        }
        if has_none && !self.may_equal_another(left, None) && !self.may_equal_another(right, None) {
            return Ok(None);
        }
        if op == CmpOp::NotEq {
            if let Some(answer) = self.ask_unequal((lhs, rhs), span, body)? {
                return Ok(Some(answer));
            }
            // A builtin type has a `!=` of its own, which does not ask the `__eq__` of a
            // class below it.
            if self.is_builtin_by_method(left) || self.is_builtin_by_method(right) {
                return self.compare_as_objects(op, [lhs, rhs], span, body).map(Some);
            }
        }
        let equal = if self.is_optional(left) || self.is_optional(right) {
            self.compare_optional_instances((lhs, rhs), span, body)?
        } else if [left, right].iter().any(|side| matches!(self.ctx.krate.types.get(*side), Some(Type::Union(_)))) {
            self.union_binary_dispatch(lhs, rhs, span, body, |this, one, other, inner| this.compare_pair(CmpOp::Eq, one, other, span, inner))?
        } else {
            self.instances_equal((lhs, rhs), span, body)?
        };
        Ok(Some(if op == CmpOp::NotEq { body.push_expr(HirExpr { kind: ExprKind::UnaryOp { op: UnaryOp::Not, operand: equal }, ty, span }) } else { equal }))
    }

    /// `lhs != rhs` by a `__ne__` the program writes, of the operand Python asks.
    /// `None` when neither has one.
    fn ask_unequal(&mut self, (lhs, rhs): AskedPair, span: Span, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let classes = [lhs, rhs].map(|side| self.class_source_name(Self::expr_ty(body, side)));
        let is_asked_first = matches!(&classes, [Some(left), Some(right)] if !self.program_classes.right_asked_first(left, right, "__ne__").is_empty());
        if !is_asked_first {
            return self.ask_other(("__ne__", lhs, rhs), span, body);
        }
        let block = body.push_block(span);
        let [left, right] = [lhs, rhs].map(|side| self.bind_temporary(side, span, body, block));
        let [receiver, other] = [left, right].map(|local| Self::held_read(local, span, body));
        let answer = if let Some(told) = self.ask_other(("__ne__", receiver, other), span, body)? {
            told
        } else {
            let operand = self.compare_pair(CmpOp::Eq, receiver, other, span, body)?;
            let ty = self.intern_type(Type::Bool);
            body.push_expr(HirExpr { kind: ExprKind::UnaryOp { op: UnaryOp::Not, operand }, ty, span })
        };
        let chosen = self.unless_right_is_asked("__ne__", HeldPair { left, right, span }, answer, body)?;
        Self::block_result(Some(block), chosen, body).map(Some)
    }

    /// Whether a value of type `ty` may be an instance of a class whose `==`
    /// runs a method.
    fn is_compared_by_method(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Class { .. }) => self.compared_family(ty).is_some(),
            Some(Type::Optional(inner, _)) => self.is_compared_by_method(*inner),
            Some(Type::Union(members)) => members.iter().any(|member| self.is_compared_by_method(*member)),
            _ => false,
        }
    }

    /// Whether a value of type `ty` may be of such a class whose instances are values of
    /// a builtin type too: a named tuple, a member of an `IntEnum`.
    fn is_builtin_by_method(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Optional(inner, _)) => self.is_builtin_by_method(*inner),
            Some(Type::Union(members)) => members.iter().any(|member| self.is_builtin_by_method(*member)),
            _ => self.compared_family(ty).is_some_and(|(_, family)| family.is_builtin_value),
        }
    }

    /// `lhs op rhs` where only the objects can say.
    fn compare_as_objects(&mut self, op: CmpOp, operands: [smelt_hir::ExprId; 2], span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let ty = self.intern_type(Type::PyValue);
        let [one, other] = operands.map(|value| body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value }, ty, span }));
        self.compare_pair(op, one, other, span, body)
    }

    /// Whether `ty` is `T | None`.
    fn is_optional(&self, ty: TypeId) -> bool {
        matches!(self.ctx.krate.types.get(ty), Some(Type::Optional(..)))
    }

    /// The name of the class of `ty` and the family it is of, when the `==` of
    /// its instances runs a method.
    fn compared_family(&self, ty: TypeId) -> Option<(String, std::rc::Rc<EqualityFamily>)> {
        let name = self.ctx.krate.symbols.get(self.compared_class(ty)?)?;
        Some((name.to_owned(), self.program_classes.equality_family(name)?))
    }

    /// Whether some `__eq__` an instance in a value of type `ty` runs may take
    /// one of the class named `other`, or a value of no class, for equal.
    fn may_equal_another(&self, ty: TypeId, other: Option<&str>) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Optional(inner, _)) => return self.may_equal_another(*inner, other),
            Some(Type::Union(members)) => return members.iter().any(|member| self.may_equal_another(*member, other)),
            _ => {}
        }
        let Some((class, family)) = self.compared_family(ty) else {
            return false;
        };
        let is_related = other.is_some_and(|named| family.classes.contains(named));
        let program = &self.program_classes;
        if !is_related && program.compares_by_fields(&class) && program.hierarchy().below(&class).iter().all(|below| program.compares_by_fields(below)) {
            return false;
        }
        family.classes.iter().filter_map(|related| self.program_classes.sketches.get(related)?.own_equality()).any(|own| match own {
            OwnEquality::Written(_) => is_related || !self.program_classes.own_never_equals_another(Some(&own), &family),
            OwnEquality::Fields => false,
        })
    }

    /// `lhs == rhs` where one may be `None`, which equals itself only.
    fn compare_optional_instances(&mut self, (lhs, rhs): AskedPair, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let (left_ty, right_ty) = (Self::expr_ty(body, lhs), Self::expr_ty(body, rhs));
        let block = body.push_block(span);
        let (left, right) = (self.bind_temporary(lhs, span, body, block), self.bind_temporary(rhs, span, body, block));
        let (split, split_ty) = if self.is_optional(left_ty) { (left, left_ty) } else { (right, right_ty) };
        let Some(&Type::Optional(inner, _)) = self.ctx.krate.types.get(split_ty) else {
            return Err(SmeltError::unsupported(span, "internal: a comparison of no optional operand"));
        };
        let none_ty = self.intern_type(Type::UNDEFINED);
        let mut sides = |is_present: bool, arena: &mut Body| {
            [(left, left_ty), (right, right_ty)].map(|(local, ty)| match (local == split, is_present) {
                (true, true) => self.narrowed_local_read(local, inner, span, arena),
                (true, false) => arena.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty: none_ty, span }),
                (false, _) => arena.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span }),
            })
        };
        let ([left_value, right_value], [left_none, right_none]) = (sides(true, body), sides(false, body));
        let present = self.compare_pair(CmpOp::Eq, left_value, right_value, span, body)?;
        let absent = self.compare_pair(CmpOp::Eq, left_none, right_none, span, body)?;
        let tested = body.push_expr(HirExpr { kind: ExprKind::Local(split), ty: split_ty, span });
        let none = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty: none_ty, span });
        let cond = self.compare_pair(CmpOp::Is, tested, none, span, body)?;
        let ty = self.intern_type(Type::Bool);
        let answer = body.push_expr(HirExpr { kind: ExprKind::Conditional { cond, then_expr: absent, else_expr: present }, ty, span });
        Self::block_result(Some(block), answer, body)
    }

    /// `lhs == rhs`, one of them an instance of a class whose `==` runs a
    /// method.
    fn instances_equal(&mut self, (lhs, rhs): AskedPair, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let (left_ty, right_ty) = (Self::expr_ty(body, lhs), Self::expr_ty(body, rhs));
        if self.differ_by_arguments(left_ty, right_ty) {
            return self.compare_as_objects(CmpOp::Eq, [lhs, rhs], span, body);
        }
        if let (Some((left, family)), Some((right, _))) = (self.compared_family(left_ty), self.compared_family(right_ty))
            && family.classes.contains(&right)
            && let Some((method, slot)) = self.family_equality(&family, (&left, left_ty), (&right, right_ty))
        {
            let [receiver, other] = [lhs, rhs].map(|value| {
                if Self::expr_ty(body, value) == slot { value } else { body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value }, ty: slot, span }) }
            });
            return self.protocol_method_expr(ProtocolMethodCall { receiver, method, args: vec![other] }, body);
        }
        let block = body.push_block(span);
        let (left, right) = (self.bind_temporary(lhs, span, body, block), self.bind_temporary(rhs, span, body, block));
        let read = |local, ty, target: &mut Body| target.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span });
        let bool_ty = self.intern_type(Type::Bool);
        let as_builtin = self.builtin_values_equal((left, left_ty), (right, right_ty), span, body)?;
        let mut answer = as_builtin.unwrap_or_else(|| self.is_one_object((left, left_ty), (right, right_ty), span, body));
        for (asked, asked_ty, other, other_ty) in [(right, right_ty, left, left_ty), (left, left_ty, right, right_ty)] {
            let (receiver, operand) = (read(asked, asked_ty, body), read(other, other_ty, body));
            let Some(told) = self.ask_other(("__eq__", receiver, operand), span, body)? else {
                continue;
            };
            let told_ty = Self::expr_ty(body, told);
            if told_ty == bool_ty {
                answer = told;
                continue;
            }
            let inner = body.push_block(span);
            let said = self.bind_temporary(told, span, body, inner);
            let (tested, none_ty) = (read(said, told_ty, body), self.intern_type(Type::UNDEFINED));
            let none = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty: none_ty, span });
            let cond = self.compare_pair(CmpOp::Is, tested, none, span, body)?;
            let else_expr = self.narrowed_local_read(said, bool_ty, span, body);
            let chosen = body.push_expr(HirExpr { kind: ExprKind::Conditional { cond, then_expr: answer, else_expr }, ty: bool_ty, span });
            answer = Self::block_result(Some(inner), chosen, body)?;
        }
        Self::block_result(Some(block), answer, body)
    }

    /// Whether `left` and `right` are one generic class, or one and a class above it, at
    /// type arguments that differ: no method of either takes the other as it is.
    fn differ_by_arguments(&mut self, left: TypeId, right: TypeId) -> bool {
        [(left, right), (right, left)].into_iter().any(|(below, above)| {
            let Some(Type::Class { name, args }) = self.ctx.krate.types.get(above).cloned() else {
                return false;
            };
            self.arguments_at(below, name).is_some_and(|given| given != args)
        })
    }

    /// The method two instances of a family compare with and the type it takes
    /// both at: the topmost class's, or that of the upper of the two.
    fn family_equality(&mut self, family: &EqualityFamily, (left, left_ty): (&str, TypeId), (right, right_ty): (&str, TypeId)) -> Option<(String, TypeId)> {
        if family.is_alone && left_ty == right_ty {
            return Some((EQUALS.to_owned(), left_ty));
        }
        if let [top] = family.tops.as_slice()
            && let Some(symbol) = self.family_top(left_ty, top)
        {
            return Some((EQUALS.to_owned(), self.own_class_type(symbol)));
        }
        let hierarchy = self.program_classes.hierarchy();
        let (upper, ty) = if left == right || hierarchy.mro(right).iter().any(|above| above == left) {
            (left, left_ty)
        } else if hierarchy.mro(left).iter().any(|above| above == right) {
            (right, right_ty)
        } else {
            return None;
        };
        Some((Self::equals_of_class(upper), ty))
    }

    /// `left == right` by the builtin type of the two, where one is an instance whose
    /// class is of that type too and the other has only the `==` of the type: a named
    /// tuple beside a tuple. `None` for any other pair.
    fn builtin_values_equal(&mut self, (left, left_ty): (smelt_hir::LocalId, TypeId), (right, right_ty): (smelt_hir::LocalId, TypeId), span: Span, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if self.compared_family(left_ty).is_some() && self.compared_family(right_ty).is_some() {
            return Ok(None);
        }
        let reads = [(left, left_ty), (right, right_ty)].map(|(local, ty)| body.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span }));
        let mut values = Vec::with_capacity(reads.len());
        for read in reads {
            let tuple = self.named_tuple_as_tuple(read, body)?;
            values.push(tuple.unwrap_or_else(|| self.member_value(read, body)));
        }
        let &[one, other] = values.as_slice() else {
            return Ok(None);
        };
        if values == reads {
            return Ok(None);
        }
        self.compare_pair(CmpOp::Eq, one, other, span, body).map(Some)
    }

    /// Whether `left` and `right`, of classes neither of which is above the
    /// other, are one object.
    fn is_one_object(&mut self, (left, left_ty): (smelt_hir::LocalId, TypeId), (right, right_ty): (smelt_hir::LocalId, TypeId), span: Span, body: &mut Body) -> smelt_hir::ExprId {
        let ty = self.intern_type(Type::Bool);
        let may_be = matches!((self.compared_class(left_ty), self.compared_class(right_ty)), (Some(one), Some(other)) if self.may_share_an_instance(one, other));
        if !may_be {
            return body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Bool(false)), ty, span });
        }
        let object = self.intern_type(Type::PyValue);
        let [lhs, rhs] = [(left, left_ty), (right, right_ty)].map(|(local, local_ty)| {
            let value = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty: local_ty, span });
            body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value }, ty: object, span })
        });
        body.push_expr(HirExpr { kind: ExprKind::BinOp { op: BinOp::JsStrictEq, lhs, rhs }, ty, span })
    }

    /// `receiver.method(other)` of an `__eq__` or a `__ne__` the class of
    /// `receiver` has. `None` when it has none, or one that takes no such value
    /// for equal.
    fn ask_other(&mut self, (method, receiver, other): (&str, smelt_hir::ExprId, smelt_hir::ExprId), span: Span, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let (receiver_ty, other_ty) = (Self::expr_ty(body, receiver), Self::expr_ty(body, other));
        let other_class = self.compared_class(other_ty).and_then(|class| self.ctx.krate.symbols.get(class)).map(str::to_owned);
        let is_asked = self.compared_class(receiver_ty).is_some() && self.class_method_dispatch(receiver_ty, method).is_some();
        if !is_asked || (method == "__eq__" && !self.may_equal_another(receiver_ty, other_class.as_deref())) {
            return Ok(None);
        }
        let object = self.intern_type(Type::PyValue);
        let operand = if other_ty == object { other } else { body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value: other }, ty: object, span }) };
        self.protocol_method_expr(ProtocolMethodCall { receiver, method: method.to_owned(), args: vec![operand] }, body).map(Some)
    }
}
