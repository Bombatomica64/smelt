// `thing[i]`, `thing[i] = v`, `thing[i] += v`, `del thing[i]` and `x in thing`,
// of a class that writes `__getitem__`, `__setitem__`, `__delitem__` or
// `__contains__`: the call of that method.
//
// Each is lowered as the call the program could have written, so overloads, type
// parameters, bounds and copies per call need nothing here. `CPython` evaluates
// the stored value before the target, and `x` before `thing`: what is written
// first is held in a local where the two may not trade places.

/// `callee(arguments)`.
fn call_expr(callee: Expr, arguments: Vec<Expr>, range: TextRange) -> Expr {
    Expr::Call(ruff_python_ast::ExprCall {
        node_index: ruff_python_ast::AtomicNodeIndex::default(),
        range_start: range.start(),
        func: Box::new(callee),
        arguments: ruff_python_ast::Arguments { node_index: ruff_python_ast::AtomicNodeIndex::default(), range, args: arguments.into(), keywords: Vec::new().into() },
    })
}

/// `receiver.method(arguments)`.
fn method_call_expr(receiver: &Expr, method: &str, arguments: Vec<Expr>, range: TextRange) -> Expr {
    let member = ruff_python_ast::ExprAttribute {
        node_index: ruff_python_ast::AtomicNodeIndex::default(),
        range,
        value: Box::new(receiver.clone()),
        attr: ruff_python_ast::Identifier::new(method, range),
        ctx: ruff_python_ast::ExprContext::Load,
    };
    call_expr(Expr::Attribute(member), arguments, range)
}

impl ModuleBuilder<'_> {
    /// Whether `receiver` is an instance of a class that writes `method`, or a
    /// value of no static type, which answers it when the program runs.
    fn answers_item_method(&mut self, receiver: &Expr, method: &str, body: &mut Body) -> bool {
        // `in` asks a value of no static type otherwise.
        if method != "__contains__" && self.is_dynamic(receiver, body) {
            return true;
        }
        if !self.program_classes.writes_method(method) {
            return false;
        }
        let read = GivenArgument { name: String::new(), annotation: receiver.clone(), declared: None, value: receiver.clone(), is_rest: false };
        self.argument_type(&read, body).and_then(|ty| self.class_method_dispatch(ty, method)).is_some_and(|found| !found.receiver_free)
    }

    /// `thing[i]` as `thing.__getitem__(i)`.
    fn item_method_read(&mut self, sub: &ruff_python_ast::ExprSubscript, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if let Some(item) = self.typed_dict_read(sub, body)? {
            return Ok(Some(item));
        }
        if !self.answers_item_method(&sub.value, "__getitem__", body) {
            return Ok(None);
        }
        let call = method_call_expr(&sub.value, "__getitem__", vec![Expr::clone(&sub.slice)], sub.range);
        self.expression(&call, body).map(Some)
    }

    /// `thing[i] = value` as `thing.__setitem__(i, value)`, and the attribute of a value
    /// of no static type by the method that stores it. Whether it is one.
    fn item_method_store(&mut self, target: &Expr, value: &Expr, body: &mut Body, block: smelt_hir::BlockId) -> Result<bool, SmeltError> {
        if let Expr::Attribute(attribute) = target
            && self.is_dynamic(&attribute.value, body)
        {
            self.require_asked_attribute(attribute.attr.as_str(), self.span(attribute.range))?;
            let mut stored = value.clone();
            if !self.may_swap(value, &attribute.value) {
                self.hold_value(&mut stored, block, body)?;
            }
            let call = self.expression(&method_call_expr(&attribute.value, &format!("{STORES}{}", attribute.attr), vec![stored], attribute.range), body)?;
            body.push_stmt_to_block(block, HirStmt::Expr(call));
            return Ok(true);
        }
        let Expr::Subscript(sub) = target else {
            return Ok(false);
        };
        let (method, mut arguments) = match self.typed_dict_store(sub, body) {
            Some(Ok(call)) => call,
            Some(Err(field)) => {
                let store = StmtAssign { node_index: ruff_python_ast::AtomicNodeIndex::default(), range: sub.range, targets: vec![field], value: Box::new(value.clone()) };
                return self.statement_in_block(&Stmt::Assign(store), body, block).map(|()| true);
            }
            None if self.answers_item_method(&sub.value, "__setitem__", body) => ("__setitem__".to_owned(), vec![Expr::clone(&sub.slice)]),
            None => return Ok(false),
        };
        let mut stored = value.clone();
        if !(self.may_swap(value, &sub.value) && self.may_swap(value, &sub.slice)) {
            self.hold_value(&mut stored, block, body)?;
        }
        arguments.push(stored);
        let call = self.expression(&method_call_expr(&sub.value, &method, arguments, sub.range), body)?;
        body.push_stmt_to_block(block, HirStmt::Expr(call));
        Ok(true)
    }

    /// Store the evaluated `item` in `thing[i]`. Whether that is a call.
    fn item_method_store_of(&mut self, target: &Expr, item: smelt_hir::ExprId, body: &mut Body, block: smelt_hir::BlockId) -> Result<bool, SmeltError> {
        let (ty, span) = (Self::expr_ty(body, item), self.span(target.range()));
        let local = body.push_local(LocalDecl { name: None, ty, mutable: false, span });
        let name = format!("__smelt_held_{}", local.0);
        self.scope.locals.insert(name.clone(), local);
        let pat = body.push_pattern(HirPattern::Binding(local));
        body.push_stmt_to_block(block, HirStmt::Let { pat, ty, value: Some(item) });
        self.item_method_store(target, &name_expr(&name, target.range()), body, block)
    }

    /// `thing[i] op= value`: the item read, updated and stored again, with
    /// `thing` and `i` evaluated once. Whether it is one.
    fn item_method_update(&mut self, aug: &StmtAugAssign, body: &mut Body, block: smelt_hir::BlockId) -> Result<bool, SmeltError> {
        if let Expr::Attribute(attribute) = aug.target.as_ref()
            && self.is_dynamic(&attribute.value, body)
        {
            let mut place = attribute.clone();
            self.hold_argument(&mut place.value, block, body)?;
            place.ctx = ruff_python_ast::ExprContext::Load;
            return self.update_through(aug, &Expr::Attribute(place), body, block);
        }
        let Expr::Subscript(sub) = aug.target.as_ref() else {
            return Ok(false);
        };
        let typed = self.typed_dict_store(sub, body);
        if let Some(Err(field)) = typed {
            let mut update = aug.clone();
            *update.target = field;
            return self.statement_in_block(&Stmt::AugAssign(update), body, block).map(|()| true);
        }
        if typed.is_none() && !self.answers_item_method(&sub.value, "__setitem__", body) {
            return Ok(false);
        }
        let mut place = sub.clone();
        self.hold_argument(&mut place.value, block, body)?;
        self.hold_argument(&mut place.slice, block, body)?;
        self.update_through(aug, &Expr::Subscript(place), body, block)
    }

    /// `place op= value`: what `place` gives read, updated and stored by a call.
    fn update_through(&mut self, aug: &StmtAugAssign, place: &Expr, body: &mut Body, block: smelt_hir::BlockId) -> Result<bool, SmeltError> {
        let read = self.expression(place, body)?;
        let (ty, span) = (Self::expr_ty(body, read), self.span(aug.range));
        let local = body.push_local(LocalDecl { name: None, ty, mutable: true, span });
        let name = format!("__smelt_held_{}", local.0);
        self.scope.locals.insert(name.clone(), local);
        let pat = body.push_pattern(HirPattern::Binding(local));
        body.push_stmt_to_block(block, HirStmt::Let { pat, ty, value: Some(read) });
        let item = name_expr(&name, place.range());
        let mut update = aug.clone();
        *update.target = item.clone();
        self.aug_assign(&update, body, block)?;
        self.item_method_store(place, &item, body, block)
    }

    /// `del thing[i]` as `thing.__delitem__(i)`. Whether it is one.
    fn item_method_delete(&mut self, sub: &ruff_python_ast::ExprSubscript, body: &mut Body, block: smelt_hir::BlockId) -> Result<bool, SmeltError> {
        if let Some(removal) = self.typed_dict_delete(sub, body)? {
            let call = self.expression(&removal, body)?;
            body.push_stmt_to_block(block, HirStmt::Expr(call));
            return Ok(true);
        }
        if !self.answers_item_method(&sub.value, "__delitem__", body) {
            return Ok(false);
        }
        let call = self.expression(&method_call_expr(&sub.value, "__delitem__", vec![Expr::clone(&sub.slice)], sub.range), body)?;
        body.push_stmt_to_block(block, HirStmt::Expr(call));
        Ok(true)
    }

    /// `x in thing` or `x not in thing` as the truth of `thing.__contains__(x)`.
    fn item_method_contains(&mut self, compare: &ruff_python_ast::ExprCompare, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let ([op @ (CmpOp::In | CmpOp::NotIn)], [searched]) = (&*compare.ops, compare.comparators()) else {
            return Ok(None);
        };
        if let Some(test) = self.typed_dict_contains(compare, body) {
            return self.expression(&test, body).map(Some);
        }
        if self.typed_dicts_of(searched, body).len() < 2 && !self.answers_item_method(searched, "__contains__", body) {
            return Ok(None);
        }
        let span = self.span(compare.range);
        let mut asked = compare.first_operand().clone();
        let held = if self.may_swap(&asked, searched) {
            None
        } else {
            let block = body.push_block(span);
            self.hold_value(&mut asked, block, body)?;
            Some(block)
        };
        let said = self.expression(&method_call_expr(searched, "__contains__", vec![asked], compare.range), body)?;
        let found = self.python_truth(said, span, body)?;
        let answer = if *op == CmpOp::NotIn {
            let ty = self.intern_type(Type::Bool);
            body.push_expr(HirExpr { kind: ExprKind::UnaryOp { op: UnaryOp::Not, operand: found }, ty, span })
        } else {
            found
        };
        Self::block_result(held, answer, body).map(Some)
    }
}
