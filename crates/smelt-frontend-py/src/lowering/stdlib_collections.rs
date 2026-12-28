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
        if Self::expr_ty(body, item) != element_ty {
            return Err(SmeltError::unsupported(
                self.span(call.arguments.args[0].range()),
                "list.count() item must match the list element type",
            ));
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

    /// Lower Python `dict.update(other, key=value)` calls for same-typed
    /// dictionaries. The keywords are the entries that go in last.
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
        let span = self.span(call.range());
        let (positional, keywords) = (&call.arguments.args, &call.arguments.keywords);
        if positional.len() > 1 || (positional.is_empty() && keywords.is_empty()) {
            return Err(SmeltError::unsupported(span, "dict.update() requires exactly one dict argument"));
        }
        let mut others = Vec::new();
        for arg in positional {
            let given = self.expression_with_hint(arg, body, Some(dict_ty))?;
            if Self::expr_ty(body, given) != dict_ty {
                return Err(SmeltError::unsupported(
                    self.span(arg.range()),
                    "dict.update() argument must match the receiver dict type",
                ));
            }
            others.push(given);
        }
        if let Some(&Type::Dict(key_ty, value_ty)) = self.ctx.krate.types.get(dict_ty).filter(|_| !keywords.is_empty()) {
            if self.ctx.krate.types.get(key_ty) != Some(&Type::PyStr) {
                return Err(SmeltError::unsupported(span, "dict.update() keywords need a dict with str keys"));
            }
            others.push(self.kwargs_argument(&keywords.iter().collect::<Vec<_>>(), value_ty, span, body)?);
        }
        let other = match *others {
            [only] => only,
            _ => Self::merged_dicts(others, dict_ty, span, body),
        };
        let ty = self.intern_type(Type::UNDEFINED);
        Ok(Some(body.push_expr(HirExpr {
            kind: ExprKind::DictUpdate { dict, other },
            ty,
            span: self.span(call.range()),
        })))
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
        let key = self.compared_item(&call.arguments.args[0], key_ty, body)?;
        if Self::expr_ty(body, key) != key_ty {
            return Err(SmeltError::unsupported(
                self.span(call.arguments.args[0].range()),
                "dict.pop() key must match the dict key type",
            ));
        }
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
        let key = self.compared_item(&call.arguments.args[0], key_ty, body)?;
        if Self::expr_ty(body, key) != key_ty {
            return Err(SmeltError::unsupported(
                self.span(call.arguments.args[0].range()),
                "dict.get() key must match the dict key type",
            ));
        }
        let default = call
            .arguments
            .args
            .get(1)
            .map(|default| self.stored_value(default, value_ty, "dict.get() default must match the dict value type", body))
            .transpose()?;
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
        let key = self.compared_item(&call.arguments.args[0], key_ty, body)?;
        if Self::expr_ty(body, key) != key_ty {
            return Err(SmeltError::unsupported(
                self.span(call.arguments.args[0].range()),
                "dict.setdefault() key must match the dict key type",
            ));
        }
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
        let set = self.expression(&attr.value, body)?;
        let set_ty = Self::expr_ty(body, set);
        let Some(Type::Set(set_element_ty)) = self.ctx.krate.types.get(set_ty) else {
            return Ok(None);
        };
        let element_ty = *set_element_ty;
        if method == "copy" {
            if !call.arguments.args.is_empty() || !call.arguments.keywords.is_empty() {
                return Err(SmeltError::unsupported(
                    self.span(call.range()),
                    "set.copy() requires no arguments",
                ));
            }
            return Ok(Some(body.push_expr(HirExpr {
                kind: ExprKind::SetCopy { set },
                ty: set_ty,
                span: self.span(call.range()),
            })));
        }
        if matches!(
            method,
            "union" | "intersection" | "difference" | "symmetric_difference"
        ) {
            if call.arguments.args.len() != 1 || !call.arguments.keywords.is_empty() {
                return Err(SmeltError::unsupported(
                    self.span(call.range()),
                    "set union/intersection/difference/symmetric_difference require exactly one iterable argument",
                ));
            }
            let right = self.set_method_operand(&call.arguments.args[0], body)?;
            if Self::expr_ty(body, right) != set_ty {
                return Err(SmeltError::unsupported(
                    self.span(call.arguments.args[0].range()),
                    "set algebra argument must match the receiver set type",
                ));
            }
            let op = match method {
                "union" => SetBinaryOp::Union,
                "intersection" => SetBinaryOp::Intersection,
                "difference" => SetBinaryOp::Difference,
                "symmetric_difference" => SetBinaryOp::SymmetricDifference,
                _ => return Ok(None),
            };
            return Ok(Some(body.push_expr(HirExpr {
                kind: ExprKind::SetBinary {
                    op,
                    left: set,
                    right,
                },
                ty: set_ty,
                span: self.span(call.range()),
            })));
        }
        if let Some(op) = match method {
            "update" => Some(SetBinaryOp::Union),
            "intersection_update" => Some(SetBinaryOp::Intersection),
            "difference_update" => Some(SetBinaryOp::Difference),
            "symmetric_difference_update" => Some(SetBinaryOp::SymmetricDifference),
            _ => None,
        } {
            let [other_arg] = call.arguments.args.as_ref() else {
                return Err(SmeltError::unsupported(
                    self.span(call.range()),
                    "set update methods require exactly one iterable argument",
                ));
            };
            if !call.arguments.keywords.is_empty() {
                return Err(SmeltError::unsupported(self.span(call.range()), "set update methods take no keywords"));
            }
            let other = self.set_method_operand(other_arg, body)?;
            if Self::expr_ty(body, other) != set_ty {
                return Err(SmeltError::unsupported(
                    self.span(call.arguments.args[0].range()),
                    "set update argument must match the receiver set type",
                ));
            }
            let ty = self.intern_type(Type::UNDEFINED);
            return Ok(Some(body.push_expr(HirExpr {
                kind: ExprKind::SetUpdate { op, set, other },
                ty,
                span: self.span(call.range()),
            })));
        }
        if method == "isdisjoint" {
            if call.arguments.args.len() != 1 || !call.arguments.keywords.is_empty() {
                return Err(SmeltError::unsupported(
                    self.span(call.range()),
                    "set.isdisjoint() requires exactly one iterable argument",
                ));
            }
            let right = self.set_method_operand(&call.arguments.args[0], body)?;
            if Self::expr_ty(body, right) != set_ty {
                return Err(SmeltError::unsupported(
                    self.span(call.arguments.args[0].range()),
                    "set.isdisjoint() argument must match the receiver set type",
                ));
            }
            let ty = self.intern_type(Type::Bool);
            return Ok(Some(body.push_expr(HirExpr {
                kind: ExprKind::SetDisjoint { left: set, right },
                ty,
                span: self.span(call.range()),
            })));
        }
        if matches!(method, "issubset" | "issuperset") {
            if call.arguments.args.len() != 1 || !call.arguments.keywords.is_empty() {
                return Err(SmeltError::unsupported(
                    self.span(call.range()),
                    "set.issubset()/issuperset() require exactly one iterable argument",
                ));
            }
            let right = self.set_method_operand(&call.arguments.args[0], body)?;
            if Self::expr_ty(body, right) != set_ty {
                return Err(SmeltError::unsupported(
                    self.span(call.arguments.args[0].range()),
                    "set.issubset()/issuperset() argument must match the receiver set type",
                ));
            }
            let op = match method {
                "issubset" => SetRelationOp::IsSubset,
                "issuperset" => SetRelationOp::IsSuperset,
                _ => return Ok(None),
            };
            let ty = self.intern_type(Type::Bool);
            return Ok(Some(body.push_expr(HirExpr {
                kind: ExprKind::SetRelation {
                    op,
                    left: set,
                    right,
                },
                ty,
                span: self.span(call.range()),
            })));
        }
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
            let found = self.compared_item(item_arg, element_ty, body)?;
            if !self.is_same_item(Self::expr_ty(body, found), element_ty) {
                return Err(SmeltError::unsupported(self.span(item_arg.range()), mismatch));
            }
            found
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
