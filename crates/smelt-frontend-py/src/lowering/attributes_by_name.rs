// `getattr(x, "n")`, `getattr(x, "n", 0)`, `hasattr(x, "n")` and
// `setattr(x, "n", v)` with a name the program writes.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// Each is the attribute itself: `x.n`, and for the two that ask whether there is one
// the `try` of `CPython`'s own definition, over `x` as a value of no static type, which
// any attribute may be asked of.

impl ModuleBuilder<'_> {
    /// `call` when it names an attribute by a text. `None` for any other call.
    fn attribute_by_name(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let (Expr::Name(called), [receiver, Expr::StringLiteral(name), rest @ ..], []) = (call.func.as_ref(), call.arguments.args.as_ref(), call.arguments.keywords.as_ref()) else {
            return Ok(None);
        };
        let function = called.id.as_str();
        if self.program_binds_name(function) || !ruff_python_stdlib::identifiers::is_identifier(name.value.to_str()) {
            return Ok(None);
        }
        let (range, span) = (call.range(), self.span(call.range()));
        let of = |owner: &Expr, ctx| {
            let (node_index, attr) = (ruff_python_ast::AtomicNodeIndex::default(), ruff_python_ast::Identifier::new(name.value.to_str(), range));
            Expr::Attribute(ruff_python_ast::ExprAttribute { node_index, range, value: Box::new(owner.clone()), attr, ctx })
        };
        let load = ruff_python_ast::ExprContext::Load;
        let block = body.push_block(span);
        let statements = match (function, rest) {
            ("getattr", []) if self.names_attribute(receiver, name.value.to_str(), body) => return self.expression(&of(receiver, load), body).map(Some),
            ("setattr", [value]) if self.names_attribute(receiver, name.value.to_str(), body) => {
                let targets = vec![of(receiver, ruff_python_ast::ExprContext::Store)];
                let store = StmtAssign { node_index: ruff_python_ast::AtomicNodeIndex::default(), range, targets, value: Box::new(value.clone()) };
                self.statement_in_block(&Stmt::Assign(store), body, block)?;
                let ty = self.intern_type(Type::UNDEFINED);
                let none = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty, span });
                return Self::block_result(Some(block), none, body).map(Some);
            }
            ("getattr", []) => "__smelt_found = __smelt_object.NAME\n",
            ("getattr", [_]) => "try:\n    __smelt_found = __smelt_object.NAME\nexcept AttributeError:\n    __smelt_found = __smelt_other\n",
            ("hasattr", []) => "try:\n    __smelt_object.NAME\n    __smelt_found = True\nexcept AttributeError:\n    __smelt_found = False\n",
            ("setattr", [_]) => "__smelt_object.NAME = __smelt_other\n",
            _ => return Ok(None),
        };
        let any = self.intern_type(Type::PyValue);
        let found_ty = if function == "hasattr" { self.intern_type(Type::Bool) } else { any };
        let object = self.expression_with_hint(receiver, body, Some(any))?;
        let mut given = vec![("__smelt_object", object)];
        if let [other] = rest {
            given.push(("__smelt_other", self.dynamic_argument(other, body)?));
        }
        let written = Self::template_statements(&statements.replace("NAME", name.value.to_str()), range, span)?;
        let answer = self.with_block_scope(|this| {
            for (known, value) in given {
                let held = this.at_dynamic_slot(value, any, body)?;
                let local = this.bind_temporary(held, span, body, block);
                this.scope.locals.insert(known.to_owned(), local);
            }
            let found = body.push_local(this.synthetic_local("__smelt_found", found_ty, true, span));
            let pat = body.push_pattern(HirPattern::Binding(found));
            body.push_stmt_to_block(block, HirStmt::Let { pat, ty: found_ty, value: None });
            this.scope.locals.insert("__smelt_found".to_owned(), found);
            this.with_builtins(|inner| written.iter().try_for_each(|statement| inner.statement_in_block(statement, body, block)))?;
            if function == "setattr" {
                let ty = this.intern_type(Type::UNDEFINED);
                return Ok(body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty, span }));
            }
            Ok(body.push_expr(HirExpr { kind: ExprKind::Local(found), ty: found_ty, span }))
        })?;
        Self::block_result(Some(block), answer, body).map(Some)
    }

    /// Whether the static type of `receiver` has an attribute `name`.
    fn names_attribute(&mut self, receiver: &Expr, name: &str, body: &Body) -> bool {
        let Some(ty) = self.static_receiver_type(receiver, body) else {
            return false;
        };
        let Some(&Type::Class { name: class, .. }) = self.ctx.krate.types.get(ty) else {
            return false;
        };
        self.has_attribute(ty, name) || self.class_variable(class, name).is_some()
    }

    /// The method by which a value of no static type reads the method `name` of `class`: a
    /// function that holds the instance.
    fn method_reader(&mut self, class: (Symbol, TypeId), name: &str, span: Span) -> Result<ItemId, SmeltError> {
        let mut body = Body::new(None, span);
        let self_name = self.intern_name("self");
        let local = body.push_local(LocalDecl { name: Some(self_name), ty: class.1, mutable: false, span });
        body.params.push(local);
        let (root, range) = (body.root, TextRange::new(span.start.into(), span.end.into()));
        let member = ruff_python_ast::ExprAttribute {
            node_index: ruff_python_ast::AtomicNodeIndex::default(),
            range,
            value: Box::new(name_expr("self", range)),
            attr: ruff_python_ast::Identifier::new(name, range),
            ctx: ruff_python_ast::ExprContext::Load,
        };
        let read = self.with_fn_scope(FnKind::Sync, |this| {
            this.scope.locals.insert("self".to_owned(), local);
            this.expression(&Expr::Attribute(member), &mut body)
        })?;
        let return_ty = Self::expr_ty(&body, read);
        body.push_stmt_to_block(root, HirStmt::Return(Some(read)));
        let field = self.intern_name(name);
        let method = crate::protocol_accessors::protocol_accessors(&mut self.ctx.krate, field).read;
        let body_id = self.ctx.krate.push_body(body);
        Ok(self.ctx.krate.push_item(Item::Function(Function {
            name: method,
            span,
            type_params: Vec::new(),
            params: vec![Param { name: self_name, local, ty: class.1, span }],
            rest: None,
            required_params: None,
            length: None,
            return_ty,
            is_async: false,
            is_test: false,
            body: Some(body_id),
            owner: FunctionOwner::ClassMethod { class: class.0, method },
        })))
    }
}
