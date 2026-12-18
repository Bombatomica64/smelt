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
            let index = self.expression(index_arg, body)?;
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
        // The element type is the item's expected type (a lambda needs it).
        let item = self.expression_with_hint(&call.arguments.args[0], body, Some(element_ty))?;
        if Self::expr_ty(body, item) != element_ty {
            return Err(SmeltError::unsupported(
                self.span(call.range()),
                "list.append() argument must match the list element type",
            ));
        }
        let ty = self.intern_type(Type::UNDEFINED);
        Ok(Some(body.push_expr(HirExpr {
            kind: ExprKind::ListPush { list, item },
            ty,
            span: self.span(call.range()),
        })))
    }

    /// Lower Python list and string slicing with Python-style clamped bounds.
    pub(super) fn slice_subscript(
        &mut self,
        sub: &ExprSubscript,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Slice(slice) = sub.slice.as_ref() else {
            return Ok(None);
        };
        let receiver = self.expression(&sub.value, body)?;
        let receiver_ty = Self::expr_ty(body, receiver);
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
                    kind: ExprKind::StringSlice {
                        operand: receiver,
                        start: lower,
                        end: upper,
                        kind: smelt_hir::StringSliceKind::Slice,
                    },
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

    /// Lower and validate a Python slice bound.
    pub(super) fn slice_bound(
        &mut self,
        expr: &Expr,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let bound = self.expression(expr, body)?;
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
