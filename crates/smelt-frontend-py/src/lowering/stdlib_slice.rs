impl ModuleBuilder<'_> {
    /// Lower Python `list.pop()` calls without an index argument.
    pub(super) fn list_pop_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Attribute(attr) = call.func.as_ref() else {
            return Ok(None);
        };
        if attr.attr.as_str() != "pop" {
            return Ok(None);
        }
        let list = self.expression(&attr.value, body)?;
        let list_ty = Self::expr_ty(body, list);
        let Some(Type::List(list_element_ty)) = self.ctx.krate.types.get(list_ty) else {
            return Ok(None);
        };
        let ty = *list_element_ty;
        if let [index_arg] = call.arguments.args.as_ref() {
            let index = self.number_operand(index_arg, body)?;
            if !matches!(self.ctx.krate.types.get(Self::expr_ty(body, index)), Some(Type::PyInt)) {
                return Err(SmeltError::unsupported(self.span(call.range()), "list.pop() index must be an int"));
            }
            // A position past a machine word is out of range, which the
            // saturated bound reports as `IndexError` like any other.
            let position = self.py_int_as_clamped_bound(index, body);
            return Ok(Some(body.push_expr(HirExpr {
                kind: ExprKind::PyListPopAt { list, index: position },
                ty,
                span: self.span(call.range()),
            })));
        }
        if !call.arguments.args.is_empty() {
            return Err(SmeltError::unsupported(
                self.span(call.range()),
                "list.pop() takes at most one index argument",
            ));
        }
        Ok(Some(body.push_expr(HirExpr {
            kind: ExprKind::ListPop { list, raises_when_empty: true },
            ty,
            span: self.span(call.range()),
        })))
    }

    /// Lower Python `list.reverse()` calls.
    pub(super) fn list_reverse_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Attribute(attr) = call.func.as_ref() else {
            return Ok(None);
        };
        if attr.attr.as_str() != "reverse" {
            return Ok(None);
        }
        if !call.arguments.args.is_empty() {
            return Err(SmeltError::unsupported(
                self.span(call.range()),
                "list.reverse() requires no arguments",
            ));
        }
        let list = self.expression(&attr.value, body)?;
        let list_ty = Self::expr_ty(body, list);
        if !matches!(self.ctx.krate.types.get(list_ty), Some(Type::List(_))) {
            return Ok(None);
        }
        let ty = self.intern_type(Type::UNDEFINED);
        Ok(Some(body.push_expr(HirExpr {
            kind: ExprKind::ListReverse { list },
            ty,
            span: self.span(call.range()),
        })))
    }

    /// Lower Python `list.append(...)` calls.
    pub(super) fn list_append_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Attribute(attr) = call.func.as_ref() else {
            return Ok(None);
        };
        if attr.attr.as_str() != "append" {
            return Ok(None);
        }
        if call.arguments.args.len() != 1 {
            return Err(SmeltError::unsupported(
                self.span(call.range()),
                "list.append() requires exactly one item argument",
            ));
        }
        let list = self.expression(&attr.value, body)?;
        let list_ty = Self::expr_ty(body, list);
        let Some(Type::List(list_element_ty)) = self.ctx.krate.types.get(list_ty) else {
            return Ok(None);
        };
        let element_ty = *list_element_ty;
        let item = self.stored_value(
            &call.arguments.args[0],
            element_ty,
            "list.append() argument must match the list element type",
            body,
        )?;
        let ty = self.intern_type(Type::UNDEFINED);
        Ok(Some(body.push_expr(HirExpr {
            kind: ExprKind::ListPush { list, item },
            ty,
            span: self.span(call.range()),
        })))
    }

    /// `s[a:b:c]`; a slice of a tuple of any length is one too.
    pub(super) fn slice_subscript(&mut self, sub: &ExprSubscript, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if !matches!(sub.slice.as_ref(), Expr::Slice(_)) {
            return Ok(None);
        }
        let receiver = self.expression(&sub.value, body)?;
        self.slice_of(sub, receiver, body).map(Some)
    }

    /// The slice `sub` of `receiver`, for a union that of the member it holds.
    fn slice_of(&mut self, sub: &ExprSubscript, receiver: smelt_hir::ExprId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        if matches!(self.ctx.krate.types.get(Self::expr_ty(body, receiver)), Some(Type::Union(_))) {
            return self.union_member_dispatch(receiver, self.span(sub.range), body, |this, member, inner| this.slice_of(sub, member, inner));
        }
        if let Expr::Slice(slice) = sub.slice.as_ref()
            && let Some(range) = self.range_slice(receiver, slice, self.span(sub.range), body)?
        {
            return Ok(range);
        }
        // The slice of a tuple of any length is that of its items.
        let items = self.items_view(receiver, None, body);
        let block = body.push_block(self.span(sub.range));
        let Some(taken) = self.sequence_slice(sub, items, block, body)? else {
            return Err(SmeltError::unsupported(self.span(sub.range), "internal error: a slice has a slice for its index"));
        };
        let has_steps = usize::try_from(block.0).is_ok_and(|index| body.blocks.get(index).is_some_and(|held| !held.stmts.is_empty()));
        let sliced = Self::block_result(has_steps.then_some(block), taken, body)?;
        if self.whole_tuple(items, body) == items {
            return Ok(sliced);
        }
        Ok(self.tuple_of_items(sliced, body))
    }

    /// Lower Python list and string slicing with Python-style clamped bounds. What has to
    /// run first goes to `block`.
    fn sequence_slice(
        &mut self,
        sub: &ExprSubscript,
        given: smelt_hir::ExprId,
        block: smelt_hir::BlockId,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Slice(slice) = sub.slice.as_ref() else {
            return Ok(None);
        };
        let receiver_ty = Self::expr_ty(body, given);
        let mut receiver = given;
        let [lower, upper, by] = self.slice_bounds(slice, (&mut receiver, &sub.value), block, body)?;
        if let Some(step) = by {
            if let Some(Type::Tuple(items)) = self.ctx.krate.types.get(receiver_ty) {
                let taken = Self::stepped_items(items.len(), slice)?.ok_or_else(|| {
                    SmeltError::unsupported(self.span(slice.range), "tuple slice bounds must be static integer literals")
                })?;
                return self.tuple_reads(receiver, taken, |elts| Self::tuple_display(elts, sub.range), body).map(Some);
            }
            if !matches!(self.ctx.krate.types.get(receiver_ty), Some(Type::List(_) | Type::PyStr)) {
                return Err(SmeltError::unsupported(
                    self.span(slice.range),
                    "a slice step needs a list or string receiver",
                ));
            }
            return Ok(Some(body.push_expr(HirExpr {
                kind: ExprKind::PythonStepSlice { sequence: receiver, start: lower, end: upper, step },
                ty: receiver_ty,
                span: self.span(sub.range),
            })));
        }
        match self.ctx.krate.types.get(receiver_ty) {
            Some(Type::List(_)) => Ok(Some(body.push_expr(HirExpr {
                kind: ExprKind::ListSlice {
                    list: receiver,
                    start: lower,
                    end: upper,
                },
                ty: receiver_ty,
                span: self.span(sub.range),
            }))),
            Some(Type::PyStr) => {
                let ty = self.intern_type(Type::PyStr);
                Ok(Some(body.push_expr(HirExpr {
                    kind: ExprKind::PyStrSlice { text: receiver, start: lower, end: upper },
                    ty,
                    span: self.span(sub.range),
                })))
            }
            Some(Type::Tuple(items)) => {
                let item_tys = items.clone();
                let raw_start = match slice.lower.as_deref() {
                    Some(expr) => Self::static_int_literal(expr)?.ok_or_else(|| {
                        SmeltError::unsupported(
                            self.span(expr.range()),
                            "tuple slice bounds must be static integer literals",
                        )
                    })?,
                    None => 0,
                };
                let raw_end = match slice.upper.as_deref() {
                    Some(expr) => Self::static_int_literal(expr)?.ok_or_else(|| {
                        SmeltError::unsupported(
                            self.span(expr.range()),
                            "tuple slice bounds must be static integer literals",
                        )
                    })?,
                    None => i64::try_from(item_tys.len()).map_err(|_err| {
                        SmeltError::unsupported(self.span(sub.range), "tuple length is too large")
                    })?,
                };
                let (normalized_start, normalized_end) =
                    Self::normalize_tuple_slice(raw_start, raw_end, item_tys.len())?;
                let ty = self.intern_type(Type::Tuple(
                    item_tys[normalized_start..normalized_end].to_vec(),
                ));
                Ok(Some(body.push_expr(HirExpr {
                    kind: ExprKind::TupleSlice {
                        tuple: receiver,
                        start: normalized_start,
                        end: normalized_end,
                    },
                    ty,
                    span: self.span(sub.range),
                })))
            }
            _ => Err(SmeltError::unsupported(
                self.span(sub.range),
                "slicing requires a list, string, or tuple receiver",
            )),
        }
    }

    /// The start, end and step of `slice`. One that may be `None` is then where Python
    /// begins or stops. `sequence` is the value of `written`; what has to run before the
    /// slice goes to `block`.
    pub(super) fn slice_bounds(&mut self, slice: &ruff_python_ast::ExprSlice, (sequence, written): (&mut smelt_hir::ExprId, &Expr), block: smelt_hir::BlockId, body: &mut Body) -> Result<[Option<smelt_hir::ExprId>; 3], SmeltError> {
        let asked = [&slice.lower, &slice.upper, &slice.step].map(|bound| bound.as_deref().filter(|given| !given.is_none_literal_expr()));
        let mut bounds = [None; 3];
        for (bound, given) in bounds.iter_mut().zip(asked) {
            *bound = given.map(|expr| self.number_operand(expr, body)).transpose()?;
        }
        let may_raise = bounds.iter().flatten().any(|bound| self.is_python_value(Self::expr_ty(body, *bound)));
        // `None` is at the other end where the step is negative.
        let step_sign = bounds[2].map_or(Some(1), |step| Self::small_int_constant(step, body));
        if may_raise || step_sign.is_none() {
            // Python has all the values before it looks at one.
            if !asked.iter().flatten().all(|given| self.may_swap(written, given)) {
                *sequence = self.held_value(*sequence, block, body);
            }
            for bound in bounds.iter_mut().flatten() {
                *bound = self.held_value(*bound, block, body);
            }
        }
        let span = self.span(slice.range);
        let mut step = bounds[2];
        if let Some(given) = &mut step {
            let one = self.itertools_int_value(1, span, body);
            *given = self.slice_bound_or(*given, one, body)?;
            if step_sign.is_none() {
                *given = self.held_value(*given, block, body);
            }
        }
        for (bound, forth, back) in [(0, 0, i64::MAX), (1, i64::MAX, i64::MIN)] {
            let Some(given) = bounds[bound] else { continue };
            let (ahead, behind) = (self.itertools_int_value(forth, span, body), self.itertools_int_value(back, span, body));
            let open = match (step_sign, step) {
                (None, Some(lhs)) => {
                    let (rhs, ty, flag) = (self.itertools_int_value(0, span, body), Self::expr_ty(body, ahead), self.intern_type(Type::Bool));
                    let cond = body.push_expr(HirExpr { kind: ExprKind::BinOp { op: BinOp::Lt, lhs, rhs }, ty: flag, span });
                    body.push_expr(HirExpr { kind: ExprKind::Conditional { cond, then_expr: behind, else_expr: ahead }, ty, span })
                }
                _ => if step_sign < Some(0) { behind } else { ahead },
            };
            bounds[bound] = Some(self.slice_bound_or(given, open, body)?);
        }
        Ok([bounds[0], bounds[1], step].map(|bound| bound.map(|number| self.py_int_as_clamped_bound(number, body))))
    }

    /// The slice bound `given`, or `open` where it is `None`. One without a static type,
    /// the read of a local, is asked for its index.
    fn slice_bound_or(&mut self, given: smelt_hir::ExprId, open: smelt_hir::ExprId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let (given_ty, span, ty) = (Self::expr_ty(body, given), Self::expr_span(body, given), self.intern_type(Type::PyInt));
        let kind = match self.ctx.krate.types.get(given_ty) {
            Some(Type::PyInt) => return Ok(given),
            Some(Type::None(_)) => return Ok(open),
            Some(Type::Optional(inner, _)) if *inner == ty => ExprKind::OptionalCoalesce { optional: given, fallback: open },
            Some(Type::PyValue) => {
                let (none, flag) = (self.intern_type(Type::UNDEFINED), self.intern_type(Type::Bool));
                let rhs = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty: none, span });
                let cond = body.push_expr(HirExpr { kind: ExprKind::BinOp { op: BinOp::Eq, lhs: given, rhs }, ty: flag, span });
                let else_expr = body.push_expr(HirExpr { kind: ExprKind::PyValueMeasured { measure: smelt_hir::PyValueMeasure::Index, value: given }, ty, span });
                self.program_code_ran();
                ExprKind::Conditional { cond, then_expr: open, else_expr }
            }
            _ => return Err(SmeltError::unsupported(span, "slice bounds must be integers")),
        };
        Ok(body.push_expr(HirExpr { kind, ty, span }))
    }

    /// The places that `slice`, which has a step, takes of `len` items. `None`
    /// when a bound is not written as a number.
    fn stepped_items(len: usize, slice: &ruff_python_ast::ExprSlice) -> Result<Option<Vec<usize>>, SmeltError> {
        let written = |bound: Option<&Expr>| bound.map(Self::static_int_literal).transpose();
        let (lower, upper, step) = (written(slice.lower.as_deref())?, written(slice.upper.as_deref())?, written(slice.step.as_deref())?);
        let (Some(Some(by)), false, Ok(count)) = (step, lower == Some(None) || upper == Some(None), i64::try_from(len)) else {
            return Ok(None);
        };
        if by == 0 {
            return Ok(None);
        }
        let (least, most) = if by > 0 { (0, count) } else { (-1, count.saturating_sub(1)) };
        let place = |bound: Option<Option<i64>>, open: i64| match bound.flatten() {
            Some(index) if index < 0 => index.saturating_add(count).clamp(least, most),
            Some(index) => index.clamp(least, most),
            None => open,
        };
        let (start, end) = if by > 0 { (place(lower, least), place(upper, most)) } else { (place(lower, most), place(upper, least)) };
        let mut taken = Vec::new();
        let mut index = start;
        while if by > 0 { index < end } else { index > end } {
            taken.extend(usize::try_from(index));
            index = index.saturating_add(by);
        }
        Ok(Some(taken))
    }

    /// Lower and validate a Python slice bound.
    pub(super) fn slice_bound(
        &mut self,
        expr: &Expr,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let bound = self.number_operand(expr, body)?;
        if self.ctx.krate.types.get(Self::expr_ty(body, bound)) != Some(&Type::PyInt) {
            return Err(SmeltError::unsupported(
                self.span(expr.range()),
                "slice bounds must be integers",
            ));
        }
        Ok(self.py_int_as_clamped_bound(bound, body))
    }

    /// Normalize Python tuple slice bounds for statically-known tuple lengths.
    fn normalize_tuple_slice(
        start: i64,
        end: i64,
        len: usize,
    ) -> Result<(usize, usize), SmeltError> {
        let span = Span::new(FileId(0), 0, 0);
        let len_i64 = i64::try_from(len)
            .map_err(|_err| SmeltError::unsupported(span, "tuple length is too large"))?;
        let normalize = |index: i64| -> Result<i64, SmeltError> {
            if index < 0 {
                let shifted = len_i64
                    .checked_add(index)
                    .ok_or_else(|| SmeltError::unsupported(span, "tuple slice bound is invalid"))?;
                Ok(shifted.clamp(0, len_i64))
            } else {
                Ok(index.clamp(0, len_i64))
            }
        };
        let normalized_start = normalize(start)?;
        let normalized_end = normalize(end)?;
        let start_index = usize::try_from(normalized_start)
            .map_err(|_err| SmeltError::unsupported(span, "tuple slice start is invalid"))?;
        let end_index = usize::try_from(normalized_end)
            .map_err(|_err| SmeltError::unsupported(span, "tuple slice end is invalid"))?;
        Ok((start_index, end_index.max(start_index)))
    }
}
