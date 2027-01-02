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
        let Some(sliced) = self.sequence_slice(sub, items, body)? else {
            return Err(SmeltError::unsupported(self.span(sub.range), "internal error: a slice has a slice for its index"));
        };
        if self.whole_tuple(items, body) == items {
            return Ok(sliced);
        }
        Ok(self.tuple_of_items(sliced, body))
    }

    /// Lower Python list and string slicing with Python-style clamped bounds.
    fn sequence_slice(
        &mut self,
        sub: &ExprSubscript,
        receiver: smelt_hir::ExprId,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Slice(slice) = sub.slice.as_ref() else {
            return Ok(None);
        };
        let receiver_ty = Self::expr_ty(body, receiver);
        if matches!(self.ctx.krate.types.get(receiver_ty), Some(Type::List(_) | Type::PyStr)) && self.has_open_bound(slice, body) {
            return self.open_slice(slice, receiver, body).map(Some);
        }
        let lower = slice
            .lower
            .as_deref()
            .map(|expr| self.slice_bound(expr, body))
            .transpose()?;
        let upper = slice
            .upper
            .as_deref()
            .map(|expr| self.slice_bound(expr, body))
            .transpose()?;

        if let Some(step_expr) = slice.step.as_deref() {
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
            let step = self.slice_bound(step_expr, body)?;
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

    /// Whether a bound of `slice` is not known to be an `int`: it has no static type, or
    /// may be `None`.
    fn has_open_bound(&mut self, slice: &ruff_python_ast::ExprSlice, body: &Body) -> bool {
        let bounds = [&slice.lower, &slice.upper, &slice.step];
        bounds.into_iter().flatten().any(|bound| {
            let ty = if bound.is_none_literal_expr() { Some(self.intern_type(Type::UNDEFINED)) } else { self.static_receiver_type(bound, body) };
            ty.is_some_and(|open| matches!(self.ctx.krate.types.get(open), Some(Type::PyValue | Type::Optional(..) | Type::None(_))))
        })
    }

    /// The `slice` of `receiver`, a list or a `str`, where the run says what its bounds
    /// are: that of the same value without a static type, which has the type it had.
    fn open_slice(&mut self, slice: &ruff_python_ast::ExprSlice, receiver: smelt_hir::ExprId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let (span, target) = (self.span(slice.range), Self::expr_ty(body, receiver));
        let any = self.intern_type(Type::PyValue);
        let held = self.at_dynamic_slot(receiver, any, body)?;
        let args = self.dynamic_arguments(&Expr::Slice(slice.clone()), body)?;
        let kind = ExprKind::PyValueMethod { receiver: held, method: "__getitem__".to_owned(), names: Vec::new(), args };
        let value = body.push_expr(HirExpr { kind, ty: any, span });
        Ok(body.push_expr(HirExpr { kind: ExprKind::PyValueRead { value, target, can_fail: false }, ty: target, span }))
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
