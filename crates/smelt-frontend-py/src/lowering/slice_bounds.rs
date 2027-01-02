// The bounds of a slice (`items[start:stop:step]`), of which each may be `None`.
// Included into lowering.rs via include!, so this file uses plain comments.

/// The bounds of a slice, each `None` where nothing gives it, and the block that
/// holds what they read, if they need one.
pub(crate) struct SliceBounds {
    /// Where it starts, where it ends, and its step.
    pub(crate) bounds: [Option<smelt_hir::ExprId>; 3],
    /// The block the slice is the value of.
    pub(crate) held: Option<smelt_hir::BlockId>,
}

impl ModuleBuilder<'_> {
    /// The bounds of `slice` as machine integers.
    ///
    /// One that may be `None` when it runs (`items[:limit]`) is then the end of the
    /// sequence its place stands for, which depends on the sign of the step.
    pub(crate) fn slice_bounds(&mut self, slice: &ruff_python_ast::ExprSlice, body: &mut Body) -> Result<SliceBounds, SmeltError> {
        let mut given = [None; 3];
        for (place, written) in given.iter_mut().zip([&slice.lower, &slice.upper, &slice.step]) {
            let bound = written.as_deref().filter(|expr| !expr.is_none_literal_expr());
            *place = bound.map(|expr| self.slice_bound(expr, true, body)).transpose()?;
        }
        let is_backwards = given[2].map_or(Some(false), |step| Self::small_int_constant(step, body).map(|by| by < 0));
        let has_open_end = given[..2].iter().flatten().any(|bound| self.may_be_open(*bound, body));
        // A step that only the run knows is asked for its sign too.
        let held = (has_open_end && is_backwards.is_none()).then(|| body.push_block(self.span(slice.range)));
        if let Some(block) = held {
            for bound in given.iter_mut().flatten() {
                let span = Self::expr_span(body, *bound);
                let local = self.bind_temporary(*bound, span, body, block);
                *bound = Self::held_read(local, span, body);
            }
        }
        let [start, end, step] = given;
        let by = step.map(|value| self.bound_or(value, [1, 1], None, body));
        let start = start.map(|value| self.bound_or(value, [0, i64::MAX], by.filter(|_| is_backwards != Some(false)), body));
        let end = end.map(|value| self.bound_or(value, [i64::MAX, i64::MIN], by.filter(|_| is_backwards != Some(false)), body));
        Ok(SliceBounds { bounds: [start, end, by].map(|bound| bound.map(|value| self.py_int_as_clamped_bound(value, body))), held })
    }

    /// Whether the slice bound `bound` may be `None`.
    fn may_be_open(&self, bound: smelt_hir::ExprId, body: &Body) -> bool {
        matches!(self.ctx.krate.types.get(Self::expr_ty(body, bound)), Some(Type::Optional(..)))
    }

    /// `bound`, or where it is `None` the first of `ends`: the second where the step
    /// `by` is negative.
    fn bound_or(&mut self, bound: smelt_hir::ExprId, ends: [i64; 2], by: Option<smelt_hir::ExprId>, body: &mut Body) -> smelt_hir::ExprId {
        if !self.may_be_open(bound, body) {
            return bound;
        }
        let (int, span) = (self.intern_type(Type::PyInt), Self::expr_span(body, bound));
        let number = |value, arena: &mut Body| arena.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Int(value)), ty: int, span });
        let [forwards, backwards] = ends.map(|end| number(end, body));
        let fallback = match by {
            None => forwards,
            Some(step) => {
                let (rhs, ty) = (number(0, body), self.intern_type(Type::Bool));
                let cond = body.push_expr(HirExpr { kind: ExprKind::BinOp { op: BinOp::Lt, lhs: step, rhs }, ty, span });
                body.push_expr(HirExpr { kind: ExprKind::Conditional { cond, then_expr: backwards, else_expr: forwards }, ty: int, span })
            }
        };
        body.push_expr(HirExpr { kind: ExprKind::OptionalCoalesce { optional: bound, fallback }, ty: int, span })
    }

    /// Lower and validate a Python slice bound: an `int`, or where it `takes_none` one
    /// that may be `None`.
    pub(crate) fn slice_bound(&mut self, expr: &Expr, takes_none: bool, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let bound = self.number_operand(expr, body)?;
        let span = self.span(expr.range());
        let int = self.intern_type(Type::PyInt);
        let optional = self.intern_type(Type::Optional(int, smelt_hir::Absence::Undefined));
        match self.ctx.krate.types.get(Self::expr_ty(body, bound)) {
            Some(Type::PyInt) => Ok(bound),
            Some(&Type::Optional(held, _)) if takes_none && held == int => Ok(bound),
            Some(Type::PyValue) => {
                let block = body.push_block(span);
                let given = self.bind_temporary(bound, span, body, block);
                let (unless, or, slot) = if takes_none { ("bound is not None and ", "or None ", optional) } else { ("", "", int) };
                let check = format!("if {unless}not isinstance(bound, int):\n    raise TypeError(\"slice indices must be integers {or}or have an __index__ method\")\n");
                self.inline_template(&check, &[("bound", given)], expr.range(), body, block)?;
                let held = Self::held_read(given, span, body);
                let read = self.at_dynamic_slot(held, slot, body)?;
                Self::block_result(Some(block), read, body)
            }
            _ => Err(SmeltError::unsupported(span, "slice bounds must be integers")),
        }
    }
}
