/// Why the items of an argument do not go into a set.
const SET_ITEMS: &str = "the items of a set and those of its argument have no type in common";

impl ModuleBuilder<'_> {
    // Each builtin method checks its receiver's type before its arity: a
    // method of the same name on another receiver (a user class's `get`)
    // is not this builtin and must not be rejected by its arity rule.
    /// Lower Python `list.count(item)` calls.
    pub(super) fn list_count_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Attribute(attr) = call.func.as_ref() else {
            return Ok(None);
        };
        if attr.attr.as_str() != "count" {
            return Ok(None);
        }
        let receiver = self.expression(&attr.value, body)?;
        let list = self.listed_tuple(receiver, body);
        let list_ty = Self::expr_ty(body, list);
        let Some(Type::List(list_element_ty)) = self.ctx.krate.types.get(list_ty) else {
            return Ok(None);
        };
        if call.arguments.args.len() != 1 {
            return Err(SmeltError::unsupported(
                self.span(call.range()),
                "list.count() requires exactly one item argument",
            ));
        }
        let element_ty = *list_element_ty;
        let item = self.compared_item(&call.arguments.args[0], element_ty, body)?;
        if Self::expr_ty(body, item) != element_ty || self.compares_protocol_value(element_ty) {
            return self.item_call_at_run_time((list, "count", vec![item]), Some(Type::PyInt), self.span(call.range()), body).map(Some);
        }
        let span = self.span(call.range());
        Ok(Some(self.machine_int_as_py_int(ExprKind::ListCount { list, item }, span, body)))
    }

    /// Lower Python `list.copy()` calls.
    pub(super) fn list_copy_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Attribute(attr) = call.func.as_ref() else {
            return Ok(None);
        };
        if attr.attr.as_str() != "copy" {
            return Ok(None);
        }
        let list = self.expression(&attr.value, body)?;
        let list_ty = Self::expr_ty(body, list);
        if !matches!(self.ctx.krate.types.get(list_ty), Some(Type::List(_))) {
            return Ok(None);
        }
        if !call.arguments.args.is_empty() {
            return Err(SmeltError::unsupported(
                self.span(call.range()),
                "list.copy() requires no arguments",
            ));
        }
        Ok(Some(body.push_expr(HirExpr {
            kind: ExprKind::ListCopy { list },
            ty: list_ty,
            span: self.span(call.range()),
        })))
    }

    /// Lower Python `dict.copy()` calls.
    pub(super) fn dict_copy_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Attribute(attr) = call.func.as_ref() else {
            return Ok(None);
        };
        if attr.attr.as_str() != "copy" {
            return Ok(None);
        }
        let dict = self.expression(&attr.value, body)?;
        let dict_ty = Self::expr_ty(body, dict);
        if !matches!(self.ctx.krate.types.get(dict_ty), Some(Type::Dict(_, _))) {
            return Ok(None);
        }
        if !call.arguments.args.is_empty() {
            return Err(SmeltError::unsupported(
                self.span(call.range()),
                "dict.copy() requires no arguments",
            ));
        }
        Ok(Some(body.push_expr(HirExpr {
            kind: ExprKind::DictCopy { dict },
            ty: dict_ty,
            span: self.span(call.range()),
        })))
    }

    /// Lower Python `dict.update(other, key=value)`: `other` is a mapping or an
    /// iterable of pairs, and the keywords are the entries that go in last.
    pub(super) fn dict_update_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Attribute(attr) = call.func.as_ref() else {
            return Ok(None);
        };
        if attr.attr.as_str() != "update" {
            return Ok(None);
        }
        let dict = self.expression(&attr.value, body)?;
        let dict_ty = Self::expr_ty(body, dict);
        if !matches!(self.ctx.krate.types.get(dict_ty), Some(Type::Dict(_, _))) {
            return Ok(None);
        }
        let (span, ty) = (self.span(call.range()), self.intern_type(Type::UNDEFINED));
        let kind = match self.update_entries(&call.arguments, dict_ty, span, body)? {
            UpdateEntries::Typed(other) => ExprKind::DictUpdate { dict, other },
            UpdateEntries::Dynamic(given) => return self.dynamic_update((dict, given), &call.arguments.keywords, span, body).map(Some),
        };
        Ok(Some(body.push_expr(HirExpr { kind, ty, span })))
    }

    /// Lower Python `dict.pop(key[, default])` calls.
    pub(super) fn dict_pop_call_expression(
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
        let dict = self.expression(&attr.value, body)?;
        let dict_ty = Self::expr_ty(body, dict);
        let Some(Type::Dict(dict_key_ty, dict_value_ty)) = self.ctx.krate.types.get(dict_ty) else {
            return Ok(None);
        };
        if call.arguments.args.is_empty() || call.arguments.args.len() > 2 {
            return Err(SmeltError::unsupported(
                self.span(call.range()),
                "dict.pop() requires a key and optional default",
            ));
        }
        let key_ty = *dict_key_ty;
        let value_ty = *dict_value_ty;
        let key = self.sought_key(&call.arguments.args[0], key_ty, body)?;
        let default = call
            .arguments
            .args
            .get(1)
            .map(|default| self.stored_value(default, value_ty, "dict.pop() default must match the dict value type", body))
            .transpose()?;
        Ok(Some(body.push_expr(HirExpr {
            kind: ExprKind::DictPop { dict, key, default },
            ty: value_ty,
            span: self.span(call.range()),
        })))
    }

    /// Lower Python `dict.popitem()`: the last-inserted `(key, value)` pair.
    pub(super) fn dict_popitem_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Attribute(attr) = call.func.as_ref() else {
            return Ok(None);
        };
        if attr.attr.as_str() != "popitem" {
            return Ok(None);
        }
        let dict = self.expression(&attr.value, body)?;
        let dict_ty = Self::expr_ty(body, dict);
        let Some(Type::Dict(key_ty, value_ty)) = self.ctx.krate.types.get(dict_ty).cloned() else {
            return Ok(None);
        };
        if !call.arguments.args.is_empty() || !call.arguments.keywords.is_empty() {
            return Err(SmeltError::unsupported(
                self.span(call.range()),
                "dict.popitem() takes no arguments",
            ));
        }
        let ty = self.intern_type(Type::Tuple(vec![key_ty, value_ty]));
        Ok(Some(body.push_expr(HirExpr {
            kind: ExprKind::DictPopItem { dict },
            ty,
            span: self.span(call.range()),
        })))
    }

    /// Lower Python `dict.get(key[, default])` calls.
    pub(super) fn dict_get_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Attribute(attr) = call.func.as_ref() else {
            return Ok(None);
        };
        if attr.attr.as_str() != "get" {
            return Ok(None);
        }
        let dict = self.expression(&attr.value, body)?;
        let dict_ty = Self::expr_ty(body, dict);
        let Some(Type::Dict(dict_key_ty, dict_value_ty)) = self.ctx.krate.types.get(dict_ty) else {
            return Ok(None);
        };
        if call.arguments.args.is_empty() || call.arguments.args.len() > 2 {
            return Err(SmeltError::unsupported(
                self.span(call.range()),
                "dict.get() requires a key and optional default",
            ));
        }
        let key_ty = *dict_key_ty;
        let value_ty = *dict_value_ty;
        let key = self.sought_key(&call.arguments.args[0], key_ty, body)?;
        let default = match call.arguments.args.get(1) {
            // An absent key answers `None` without it too.
            Some(Expr::NoneLiteral(_)) | None => None,
            Some(written) => {
                // A tuple beside lists, `d.get(key, ())`, is the tuple it is.
                let is_other = written.is_tuple_expr() && matches!(self.ctx.krate.types.get(value_ty), Some(Type::List(_) | Type::Set(_) | Type::Dict(..)));
                let value = self.expression_with_hint(written, body, (!is_other).then_some(value_ty))?;
                if is_other || !self.is_value_of(Self::expr_ty(body, value), value_ty) {
                    // The answer is one of two types.
                    let given = [("__smelt_dict", dict), ("__smelt_key", key), ("__smelt_default", value)];
                    return self.template_value_of("__smelt_dict[__smelt_key] if __smelt_key in __smelt_dict else __smelt_default", None, &given, call.range(), body).map(Some);
                }
                Some(self.float_at_slot(value, value_ty, body)?)
            }
        };
        let ty = if default.is_some() {
            value_ty
        } else {
            smelt_hir::type_normalize::optional_of(&mut self.ctx.krate.types, value_ty)
        };
        Ok(Some(body.push_expr(HirExpr {
            kind: ExprKind::DictGet { dict, key, default },
            ty,
            span: self.span(call.range()),
        })))
    }

    /// Lower Python `dict.setdefault(key, default)` calls.
    pub(super) fn dict_setdefault_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Attribute(attr) = call.func.as_ref() else {
            return Ok(None);
        };
        if attr.attr.as_str() != "setdefault" {
            return Ok(None);
        }
        let dict = self.expression(&attr.value, body)?;
        let dict_ty = Self::expr_ty(body, dict);
        let Some(Type::Dict(dict_key_ty, dict_value_ty)) = self.ctx.krate.types.get(dict_ty) else {
            return Ok(None);
        };
        if call.arguments.args.len() != 2 {
            return Err(SmeltError::unsupported(
                self.span(call.range()),
                "dict.setdefault() currently requires key and default arguments",
            ));
        }
        let key_ty = *dict_key_ty;
        let value_ty = *dict_value_ty;
        // A key it does not find is stored.
        let mismatch = "dict.setdefault() key must match the dict key type";
        let given = self.stored_value(&call.arguments.args[0], key_ty, mismatch, body)?;
        let key = self.at_dynamic_slot(given, key_ty, body)?;
        let default = self.stored_value(
            &call.arguments.args[1],
            value_ty,
            "dict.setdefault() default must match the dict value type",
            body,
        )?;
        Ok(Some(body.push_expr(HirExpr {
            kind: ExprKind::DictSetDefault { dict, key, default },
            ty: value_ty,
            span: self.span(call.range()),
        })))
    }

    /// Lower Python `list.clear()`, `dict.clear()`, and `set.clear()` calls.
    pub(super) fn collection_clear_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Attribute(attr) = call.func.as_ref() else {
            return Ok(None);
        };
        if attr.attr.as_str() != "clear" {
            return Ok(None);
        }
        let collection = self.expression(&attr.value, body)?;
        let collection_ty = Self::expr_ty(body, collection);
        let kind = match self.ctx.krate.types.get(collection_ty) {
            Some(Type::List(_)) => ExprKind::ListClear { list: collection },
            Some(Type::Dict(_, _)) => ExprKind::DictClear { dict: collection },
            Some(Type::Set(_)) => ExprKind::SetClear { set: collection },
            _ => return Ok(None),
        };
        if !call.arguments.args.is_empty() {
            return Err(SmeltError::unsupported(
                self.span(call.range()),
                "collection clear requires no arguments",
            ));
        }
        let ty = self.intern_type(Type::UNDEFINED);
        Ok(Some(body.push_expr(HirExpr {
            kind,
            ty,
            span: self.span(call.range()),
        })))
    }

    /// Lower Python set methods (mutations, algebra and relation queries) with direct `HashSet` semantics.
    pub(super) fn set_method_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Attribute(attr) = call.func.as_ref() else {
            return Ok(None);
        };
        let method = attr.attr.as_str();
        if !matches!(
            method,
            "add"
                | "discard"
                | "remove"
                | "copy"
                | "union"
                | "intersection"
                | "difference"
                | "symmetric_difference"
                | "update"
                | "intersection_update"
                | "difference_update"
                | "symmetric_difference_update"
                | "isdisjoint"
                | "issubset"
                | "issuperset"
        ) {
            return Ok(None);
        }
        let receiver = self.expression(&attr.value, body)?;
        // The one method of a set that `d.keys()` and `d.items()` have.
        let set = if method == "isdisjoint" { self.view_as_set(receiver, body) } else { receiver };
        let set_ty = Self::expr_ty(body, set);
        let Some(Type::Set(set_element_ty)) = self.ctx.krate.types.get(set_ty) else {
            return Ok(None);
        };
        let element_ty = *set_element_ty;
        let is_frozen = self.is_frozen_view(set, body);
        if is_frozen {
            Self::require_frozen_set_method(method, self.span(call.range()))?;
        }
        if method == "copy" {
            if !call.arguments.args.is_empty() || !call.arguments.keywords.is_empty() {
                return Err(SmeltError::unsupported(
                    self.span(call.range()),
                    "set.copy() requires no arguments",
                ));
            }
            if is_frozen {
                return Ok(Some(self.whole_tuple(set, body)));
            }
            return Ok(Some(body.push_expr(HirExpr {
                kind: ExprKind::SetCopy { set },
                ty: set_ty,
                span: self.span(call.range()),
            })));
        }
        if matches!(method, "add" | "discard" | "remove") {
            return self.set_item_method(method, (set, element_ty), call, body);
        }
        let span = self.span(call.range());
        let others = self.set_operands(set_ty, call, body)?;
        let algebra = match method {
            "union" => Some(SetBinaryOp::Union),
            "intersection" => Some(SetBinaryOp::Intersection),
            "difference" => Some(SetBinaryOp::Difference),
            "symmetric_difference" => Some(SetBinaryOp::SymmetricDifference),
            _ => None,
        };
        if let Some(op) = algebra {
            let mut made = body.push_expr(HirExpr { kind: ExprKind::SetCopy { set }, ty: set_ty, span });
            for (index, other) in others.into_iter().enumerate() {
                let left = if index == 0 { set } else { made };
                made = self.set_algebra(op, (left, other), (SET_ITEMS, span), body)?;
            }
            return Ok(Some(if is_frozen { self.frozen(made, body) } else { made }));
        }
        let update = match method {
            // Each takes every item of the others, or drops it.
            "update" => Some((SetBinaryOp::Union, SetBinaryOp::Union)),
            "difference_update" => Some((SetBinaryOp::Difference, SetBinaryOp::Union)),
            "intersection_update" => Some((SetBinaryOp::Intersection, SetBinaryOp::Intersection)),
            "symmetric_difference_update" => Some((SetBinaryOp::SymmetricDifference, SetBinaryOp::SymmetricDifference)),
            _ => None,
        };
        if let Some((op, joined)) = update {
            let ty = self.intern_type(Type::UNDEFINED);
            let mut sets = others.into_iter();
            let Some(first) = sets.next() else {
                return Ok(Some(body.push_expr(HirExpr { kind: ExprKind::Literal(smelt_hir::Literal::None), ty, span })));
            };
            let given = sets.try_fold(first, |made, other| self.set_algebra(joined, (made, other), (SET_ITEMS, span), body))?;
            let other = self.read_at_type(given, set_ty, body)?.ok_or_else(|| SmeltError::unsupported(span, SET_ITEMS))?;
            return Ok(Some(body.push_expr(HirExpr { kind: ExprKind::SetUpdate { op, set, other }, ty, span })));
        }
        let [other] = others.as_slice() else {
            return Err(SmeltError::unsupported(span, format!("set.{method}() takes one argument")));
        };
        let (left, right) = self.read_together(set, *other, body)?.ok_or_else(|| SmeltError::unsupported(span, SET_ITEMS))?;
        let kind = match method {
            "isdisjoint" => ExprKind::SetDisjoint { left, right },
            "issubset" => ExprKind::SetRelation { op: SetRelationOp::IsSubset, left, right },
            _ => ExprKind::SetRelation { op: SetRelationOp::IsSuperset, left, right },
        };
        let ty = self.intern_type(Type::Bool);
        Ok(Some(body.push_expr(HirExpr { kind, ty, span })))
    }

    /// The arguments of the set method `call` as sets: any iterable gives its items.
    fn set_operands(&mut self, set_ty: smelt_hir::TypeId, call: &ruff_python_ast::ExprCall, body: &mut Body) -> Result<Vec<smelt_hir::ExprId>, SmeltError> {
        if !call.arguments.keywords.is_empty() {
            return Err(SmeltError::unsupported(self.span(call.range()), "the methods of a set take no keywords"));
        }
        let mut operands = Vec::with_capacity(call.arguments.args.len());
        for arg in &call.arguments.args {
            let span = self.span(arg.range());
            // An empty display has the items of the set.
            let is_empty = matches!(arg, Expr::List(list) if list.elts.is_empty())
                || matches!(arg, Expr::Tuple(tuple) if tuple.elts.is_empty())
                || matches!(arg, Expr::Dict(dict) if dict.items.is_empty());
            if is_empty {
                operands.push(body.push_expr(HirExpr { kind: ExprKind::SetLit(Vec::new()), ty: set_ty, span }));
                continue;
            }
            let given = self.drained_iterable(arg, body)?;
            let is_set = matches!(self.ctx.krate.types.get(Self::expr_ty(body, given)), Some(Type::Set(_)));
            operands.push(if is_set {
                given
            } else {
                self.set_of_items(given, arg, body, span)?.ok_or_else(|| SmeltError::unsupported(span, SET_ITEMS))?
            });
        }
        Ok(operands)
    }

    /// `set.add(item)`, `set.discard(item)` and `set.remove(item)`.
    fn set_item_method(
        &mut self,
        method: &str,
        (set, element_ty): (smelt_hir::ExprId, smelt_hir::TypeId),
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if call.arguments.args.len() != 1 || !call.arguments.keywords.is_empty() {
            return Err(SmeltError::unsupported(
                self.span(call.range()),
                "set add/discard/remove require exactly one item argument",
            ));
        }
        let item_arg = &call.arguments.args[0];
        let mismatch = "set add/discard/remove item must match the set element type";
        // `add` stores the item at the set's type. The other two look it up, so
        // an `Any` of another type is no member rather than a `TypeError`.
        let item = if method == "add" {
            let stored = self.stored_value(item_arg, element_ty, mismatch, body)?;
            self.at_dynamic_slot(stored, element_ty, body)?
        } else {
            self.sought_key(item_arg, element_ty, body)?
        };
        let ty = self.intern_type(Type::UNDEFINED);
        let kind = match method {
            "add" => ExprKind::SetAdd { set, item },
            "discard" => ExprKind::SetRemove {
                op: SetRemoveOp::Discard,
                set,
                item,
            },
            "remove" => ExprKind::SetRemove {
                op: SetRemoveOp::Remove,
                set,
                item,
            },
            _ => return Ok(None),
        };
        Ok(Some(body.push_expr(HirExpr {
            kind,
            ty,
            span: self.span(call.range()),
        })))
    }
}
