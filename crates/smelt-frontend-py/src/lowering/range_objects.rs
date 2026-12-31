// A `range` a program holds.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// It is the class `smelt_stdlib::PY_RANGE_OBJECT_CLASS_NAME`, which the backend
// renders as the runtime's `SmeltPyRangeObject`. As a tuple of any length is
// (`any_length_tuples.rs`), it is read as the list of its numbers
// ([`ModuleBuilder::items_view`]), and what keeps a range, prints it or asks for its
// class takes the range back ([`ModuleBuilder::whole_tuple`]). `len`, `in`, an index
// and a slice ask the range itself, which answers without its numbers. A range that
// is read where it is written is never made: a loop counts, and a list is filled.

impl ModuleBuilder<'_> {
    /// The class of a `range`.
    fn range_type(&mut self) -> TypeId {
        let name = self.intern_synthesized_name(smelt_stdlib::PY_RANGE_OBJECT_CLASS_NAME);
        self.intern_type(Type::Class { name, args: Vec::new() })
    }

    /// Whether `ty` is the class of a `range`.
    fn is_range(&self, ty: TypeId) -> bool {
        matches!(self.ctx.krate.types.get(ty), Some(Type::Class { name, .. }) if self.ctx.krate.symbols.get(*name) == Some(smelt_stdlib::PY_RANGE_OBJECT_CLASS_NAME))
    }

    /// The `range` that `value` is, or lists the numbers of.
    fn range_of(&self, value: smelt_hir::ExprId, body: &Body) -> Option<smelt_hir::ExprId> {
        let whole = self.whole_tuple(value, body);
        self.is_range(Self::expr_ty(body, whole)).then_some(whole)
    }

    /// `r.start`, `r.stop` or `r.step`.
    fn range_attribute(&mut self, receiver: smelt_hir::ExprId, name: &str, span: Span, body: &mut Body) -> Option<smelt_hir::ExprId> {
        let method = match name {
            "start" => smelt_hir::PyCollectionMethod::RangeStart,
            "stop" => smelt_hir::PyCollectionMethod::RangeStop,
            "step" => smelt_hir::PyCollectionMethod::RangeStep,
            _ => return None,
        };
        let range = self.range_of(receiver, body)?;
        let int = self.intern_type(Type::PyInt);
        Some(Self::py_collection_op(method, range, Vec::new(), int, span, body))
    }

    /// Whether `value`, a `range`, has a number.
    fn range_truth(&mut self, value: smelt_hir::ExprId, span: Span, body: &mut Body) -> Option<smelt_hir::ExprId> {
        let range = self.range_of(value, body)?;
        let name = self.intern_synthesized_name(smelt_stdlib::PY_RANGE_CLASS_NAME);
        let (numbers, ty) = (self.intern_type(Type::Class { name, args: Vec::new() }), self.intern_type(Type::Bool));
        let walk = Self::py_collection_op(smelt_hir::PyCollectionMethod::RangeWalk, range, Vec::new(), numbers, span, body);
        Some(Self::py_collection_op(smelt_hir::PyCollectionMethod::RangeHasNext, walk, Vec::new(), ty, span, body))
    }

    /// The slice `slice` of a `range`, a range too.
    fn range_slice(&mut self, receiver: smelt_hir::ExprId, slice: &ruff_python_ast::ExprSlice, span: Span, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(range) = self.range_of(receiver, body) else {
            return Ok(None);
        };
        let none = self.intern_type(Type::UNDEFINED);
        let mut bounds = Vec::with_capacity(3);
        for bound in [&slice.lower, &slice.upper, &slice.step] {
            bounds.push(match bound.as_deref().filter(|written| !written.is_none_literal_expr()) {
                Some(written) => self.slice_bound(written, body)?,
                None => body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty: none, span }),
            });
        }
        let ty = self.range_type();
        Ok(Some(Self::py_collection_op(smelt_hir::PyCollectionMethod::Slice, range, bounds, ty, span, body)))
    }

    /// The operands of `left op right` where one is a `range`: two ranges as they
    /// are, and otherwise the Python values the two are, for a range equals no
    /// list. Two ranges of the same numbers are equal, but two objects.
    fn ranges_compared(&mut self, op: CmpOp, (left, right): AskedPair, body: &mut Body) -> Result<AskedPair, SmeltError> {
        let ranges = (self.range_of(left, body), self.range_of(right, body));
        let is_identity = matches!(op, CmpOp::Is | CmpOp::IsNot);
        if ranges == (None, None) || !(is_identity || matches!(op, CmpOp::Eq | CmpOp::NotEq)) {
            return Ok((left, right));
        }
        let whole = (self.whole_tuple(left, body), self.whole_tuple(right, body));
        let is_absent = |this: &Self, value| this.ctx.krate.types.get(Self::expr_ty(body, value)).is_some_and(Type::is_bare_absent);
        if (!is_identity && ranges.0.is_some() && ranges.1.is_some()) || is_absent(self, whole.0) || is_absent(self, whole.1) {
            return Ok(whole);
        }
        let dynamic = self.intern_type(Type::PyValue);
        Ok((self.at_dynamic_slot(whole.0, dynamic, body)?, self.at_dynamic_slot(whole.1, dynamic, body)?))
    }
}
