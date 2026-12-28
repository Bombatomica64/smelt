// `d.keys()` and `d.items()` where Python uses them as the sets they are:
// `d.keys() == e.keys()`, `d.keys() & names`, `d.items() <= e.items()`.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// A view is lowered as the list of what it shows. Its order says nothing in a
// comparison, so there it is the set of them. `d.values()` is no set and has no
// equality: every call makes another view, equal to nothing but itself.

impl ModuleBuilder<'_> {
    /// The operands of `lhs op rhs` as Python compares them, each with the source
    /// it was lowered from.
    fn compared_views(
        &mut self,
        op: CmpOp,
        (left, lhs): (&Expr, smelt_hir::ExprId),
        (right, rhs): (&Expr, smelt_hir::ExprId),
        body: &mut Body,
    ) -> AskedPair {
        let is_equality = matches!(op, CmpOp::Eq | CmpOp::NotEq);
        if !is_equality && !matches!(op, CmpOp::Lt | CmpOp::LtE | CmpOp::Gt | CmpOp::GtE) {
            return (lhs, rhs);
        }
        // Two dictionaries with equal items are equal, and the values need no hash.
        if is_equality
            && let (Some(one), Some(other)) = (self.viewed_items(left, lhs, body), self.viewed_items(right, rhs, body))
        {
            return (one, other);
        }
        (self.view_as_set(left, lhs, body), self.view_as_set(right, rhs, body))
    }

    /// `lhs op rhs` where a view written there answers it alone: `d.values()` equals
    /// nothing, and no view just made is an object that was there before. The two
    /// operands are still evaluated. `None` for any other comparison.
    fn fresh_view_compared(
        &mut self,
        op: CmpOp,
        (left, lhs): (&Expr, smelt_hir::ExprId),
        (right, rhs): (&Expr, smelt_hir::ExprId),
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let shown = [(left, lhs), (right, rhs)].map(|(written, value)| Self::dict_view(written, value, body));
        let is_answered = match op {
            CmpOp::Is | CmpOp::IsNot => shown.iter().any(Option::is_some),
            // The other operand may have an `__eq__` that takes a view.
            CmpOp::Eq | CmpOp::NotEq => {
                shown.contains(&Some(View::Values))
                    && ![lhs, rhs].into_iter().any(|operand| self.may_be_instance(Self::expr_ty(body, operand)))
            }
            _ => false,
        };
        if !is_answered {
            return Ok(None);
        }
        let span = Self::expr_span(body, lhs);
        let block = body.push_block(span);
        for operand in [lhs, rhs] {
            body.push_stmt_to_block(block, HirStmt::Expr(operand));
        }
        let ty = self.intern_type(Type::Bool);
        let answer = Literal::Bool(matches!(op, CmpOp::IsNot | CmpOp::NotEq));
        let told = body.push_expr(HirExpr { kind: ExprKind::Literal(answer), ty, span });
        Self::block_result(Some(block), told, body).map(Some)
    }

    /// Whether a value of type `ty` may be an instance of a class of the program.
    fn may_be_instance(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Class { .. } | Type::TypeParam { .. }) => true,
            Some(Type::Optional(held, _)) => self.may_be_instance(*held),
            Some(Type::Union(members)) => members.iter().any(|member| self.may_be_instance(*member)),
            _ => false,
        }
    }

    /// The view that `value`, written as the call that makes it, is.
    fn dict_view(written: &Expr, value: smelt_hir::ExprId, body: &Body) -> Option<View> {
        use smelt_hir::PyCollectionMethod as Method;
        view_method(written)?;
        match Self::expr_kind(body, value)? {
            ExprKind::DictProjection { op: DictProjectionOp::Keys, .. } | ExprKind::PyCollectionOp { method: Method::Keys, .. } => Some(View::Keys),
            ExprKind::DictProjection { op: DictProjectionOp::Entries, .. } | ExprKind::PyCollectionOp { method: Method::Items, .. } => Some(View::Items),
            ExprKind::DictProjection { op: DictProjectionOp::Values, .. } | ExprKind::PyCollectionOp { method: Method::Values, .. } => Some(View::Values),
            _ => None,
        }
    }

    /// The dictionary whose items `value`, written `d.items()`, shows. A mapping of
    /// `collections` is the plain one of its items.
    fn viewed_items(&mut self, written: &Expr, value: smelt_hir::ExprId, body: &mut Body) -> Option<smelt_hir::ExprId> {
        view_method(written).filter(|method| *method == "items")?;
        let shown = match Self::expr_kind(body, value)? {
            ExprKind::DictProjection { op: DictProjectionOp::Entries, dict } => return Some(*dict),
            ExprKind::PyCollectionOp { method: smelt_hir::PyCollectionMethod::Items, receiver, .. } => *receiver,
            _ => return None,
        };
        self.py_collection_to_dict(shown, Self::expr_span(body, value), body)
    }

    /// `value`, as a set when it is written `d.keys()` or `d.items()` of a
    /// dictionary.
    fn view_as_set(&mut self, written: &Expr, value: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let is_view = matches!(Self::dict_view(written, value, body), Some(View::Keys | View::Items));
        let Some(&Type::List(item)) = self.ctx.krate.types.get(Self::expr_ty(body, value)).filter(|_| is_view) else {
            return value;
        };
        let (ty, span) = (self.intern_type(Type::Set(item)), Self::expr_span(body, value));
        body.push_expr(HirExpr { kind: ExprKind::ListToSet { list: value }, ty, span })
    }
}

/// What a view of a dictionary shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    /// `d.keys()`.
    Keys,
    /// `d.values()`.
    Values,
    /// `d.items()`.
    Items,
}

/// `keys`, `values` or `items`, when `written` is a call of that method.
fn view_method(written: &Expr) -> Option<&str> {
    let Expr::Call(call) = written else {
        return None;
    };
    let Expr::Attribute(method) = call.func.as_ref() else {
        return None;
    };
    Some(method.attr.as_str()).filter(|name| call.arguments.is_empty() && matches!(*name, "keys" | "values" | "items"))
}
