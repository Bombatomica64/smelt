// `d.keys()` and `d.items()` where Python uses them as the sets they are:
// `d.keys() == e.keys()`, `d.keys() & names`, `d.items() <= e.items()`.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// A view is lowered as the list of what it shows. Its order says nothing in a
// comparison, so there it is the set of them.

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
        use smelt_hir::PyCollectionMethod as Method;
        let is_view = view_method(written).is_some()
            && matches!(
                Self::expr_kind(body, value),
                Some(ExprKind::DictProjection { op: DictProjectionOp::Keys | DictProjectionOp::Entries, .. } | ExprKind::PyCollectionOp { method: Method::Keys | Method::Items, .. })
            );
        let Some(&Type::List(item)) = self.ctx.krate.types.get(Self::expr_ty(body, value)).filter(|_| is_view) else {
            return value;
        };
        let (ty, span) = (self.intern_type(Type::Set(item)), Self::expr_span(body, value));
        body.push_expr(HirExpr { kind: ExprKind::ListToSet { list: value }, ty, span })
    }
}

/// `keys` or `items`, when `written` is a call of that method.
fn view_method(written: &Expr) -> Option<&str> {
    let Expr::Call(call) = written else {
        return None;
    };
    let Expr::Attribute(method) = call.func.as_ref() else {
        return None;
    };
    Some(method.attr.as_str()).filter(|name| call.arguments.is_empty() && matches!(*name, "keys" | "items"))
}
