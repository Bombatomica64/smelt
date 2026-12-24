// `==` and `is` of two instances of program classes.
// Included into lowering.rs via include!, so this file uses plain comments.

impl ModuleBuilder<'_> {
    /// `lhs <op> rhs` of two instances, or containers of some, where their
    /// classes say more than their Rust types do: held at a class and one below
    /// it they compare as the upper one, two of classes nothing can be both of
    /// are never equal, a dataclass's `__eq__` raises for a field the instance
    /// is without, and `is` does not ask it. `None` for any other pair.
    #[expect(clippy::too_many_arguments, reason = "one operation, its operands and its lowering position")]
    fn compare_instances(&mut self, op: CmpOp, lhs: smelt_hir::ExprId, rhs: smelt_hir::ExprId, span: Span, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if !matches!(op, CmpOp::Eq | CmpOp::NotEq | CmpOp::Is | CmpOp::IsNot) {
            return Ok(None);
        }
        let (lhs_ty, rhs_ty) = (Self::expr_ty(body, lhs), Self::expr_ty(body, rhs));
        if lhs_ty != rhs_ty {
            for (value, slot) in [(lhs, rhs_ty), (rhs, lhs_ty)] {
                if self.instances_fit(Self::expr_ty(body, value), slot) {
                    let upper = body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value }, ty: slot, span });
                    let (left, right) = if value == lhs { (upper, rhs) } else { (lhs, upper) };
                    return self.compare_pair(op, left, right, span, body).map(Some);
                }
            }
        }
        let (Some(left), Some(right)) = (self.compared_class(lhs_ty), self.compared_class(rhs_ty)) else {
            return Ok(None);
        };
        if left == right {
            return match op {
                CmpOp::Eq | CmpOp::NotEq if lhs_ty == rhs_ty => self.compare_possibly_unset(op, (left, lhs, rhs), span, body),
                CmpOp::Is | CmpOp::IsNot if self.compared_dataclass_fields(left).is_some() => {
                    let ty = self.intern_type(Type::Bool);
                    let identity = if op == CmpOp::Is { BinOp::JsStrictEq } else { BinOp::JsStrictNotEq };
                    Ok(Some(body.push_expr(HirExpr { kind: ExprKind::BinOp { op: identity, lhs, rhs }, ty, span })))
                }
                _ => Ok(None),
            };
        }
        if self.may_share_an_instance(left, right) {
            return Ok(None);
        }
        let block = body.push_block(span);
        self.bind_temporary(lhs, span, body, block);
        self.bind_temporary(rhs, span, body, block);
        let ty = self.intern_type(Type::Bool);
        let answer = Literal::Bool(matches!(op, CmpOp::NotEq | CmpOp::IsNot));
        let never = body.push_expr(HirExpr { kind: ExprKind::Literal(answer), ty, span });
        Self::block_result(Some(block), never, body).map(Some)
    }

    /// Whether a value of type `ty` goes in a slot of the other type `slot` by
    /// holding its instances at the classes above them.
    fn instances_fit(&self, ty: TypeId, slot: TypeId) -> bool {
        let types = &self.ctx.krate.types;
        match (types.get(ty), types.get(slot)) {
            (Some(Type::Class { name, .. }), Some(Type::Class { name: upper, .. })) => {
                name != upper && self.compared_class(ty).is_some() && self.compared_class(slot).is_some() && self.class_mro(*name).contains(upper)
            }
            (Some(Type::Union(members)), Some(Type::Class { .. })) => members.iter().all(|member| *member == slot || self.instances_fit(*member, slot)),
            (Some(Type::List(item)), Some(Type::List(upper))) | (Some(Type::Optional(item, _)), Some(Type::Optional(upper, _))) => self.instances_fit(*item, *upper),
            (Some(_), Some(Type::Optional(upper, _))) => self.instances_fit(ty, *upper),
            _ => false,
        }
    }

    /// The fields the `__eq__` of a dataclass, `class` or one above it,
    /// compares.
    fn compared_dataclass_fields(&self, class: Symbol) -> Option<Vec<Symbol>> {
        self.class_mro(class).into_iter().find_map(|owner| match self.class_item_named(owner).map(|found| &found.kind) {
            Some(ClassKind::DataclassLike { compared, .. }) => compared.clone(),
            _ => None,
        })
    }

    /// The class of `ty`, one of the program whose instances are told apart by
    /// identity or a dataclass's `__eq__`. A named tuple compares as a tuple
    /// and an `IntEnum` member as an `int`.
    fn compared_class(&self, ty: TypeId) -> Option<Symbol> {
        let Some(&Type::Class { name, .. }) = self.ctx.krate.types.get(ty) else {
            return None;
        };
        let text = self.ctx.krate.symbols.get(name)?;
        let compares_otherwise = self.named_tuple_fields.contains_key(text) || self.enum_members.contains_key(text);
        (!compares_otherwise && self.class_item_named(name).is_some()).then_some(name)
    }

    /// Whether some class is below both `left` and `right`.
    fn may_share_an_instance(&self, left: Symbol, right: Symbol) -> bool {
        let symbols = &self.ctx.krate.symbols;
        let (Some(left_name), Some(right_name)) = (symbols.get(left), symbols.get(right)) else {
            return true;
        };
        let hierarchy = self.program_classes.hierarchy();
        hierarchy.below(left_name).iter().any(|below| hierarchy.below(right_name).contains(below))
    }

    /// `==` of two instances of `class`, a dataclass some compared field of
    /// which an instance may be without: the comparison its `__eq__` writes,
    /// `self is other or self.a == other.a and ..`, whose reads raise.
    fn compare_possibly_unset(&mut self, op: CmpOp, (class, lhs, rhs): (Symbol, smelt_hir::ExprId, smelt_hir::ExprId), span: Span, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let has_subclass = self.ctx.krate.symbols.get(class).is_none_or(|name| !self.program_classes.hierarchy().below(name).is_empty());
        let Some(fields) = self.compared_dataclass_fields(class).filter(|fields| !has_subclass && fields.iter().any(|field| self.may_be_unset(class, *field))) else {
            return Ok(None);
        };
        let ty = Self::expr_ty(body, lhs);
        let block = body.push_block(span);
        let (left, right) = (self.bind_temporary(lhs, span, body, block), self.bind_temporary(rhs, span, body, block));
        let read = |local, target: &mut Body| target.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span });
        let bool_ty = self.intern_type(Type::Bool);
        let mut equal: Option<smelt_hir::ExprId> = None;
        for field in fields {
            let (left_read, right_read) = (read(left, body), read(right, body));
            let (left_value, right_value) = (self.attribute_read(left_read, field, span, body)?, self.attribute_read(right_read, field, span, body)?);
            let same = self.compare_pair(CmpOp::Eq, left_value, right_value, span, body)?;
            equal = Some(equal.map_or(same, |previous| self.short_circuit(BinOp::And, previous, same, span, body)));
        }
        let (left_read, right_read) = (read(left, body), read(right, body));
        let is_same = body.push_expr(HirExpr { kind: ExprKind::BinOp { op: BinOp::JsStrictEq, lhs: left_read, rhs: right_read }, ty: bool_ty, span });
        let answer = equal.map_or(is_same, |all| self.short_circuit(BinOp::Or, is_same, all, span, body));
        let told = if op == CmpOp::NotEq { body.push_expr(HirExpr { kind: ExprKind::UnaryOp { op: UnaryOp::Not, operand: answer }, ty: bool_ty, span }) } else { answer };
        Self::block_result(Some(block), told, body).map(Some)
    }
}
