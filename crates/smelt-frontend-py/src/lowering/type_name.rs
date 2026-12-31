// `type(x).__name__` and `x.__class__.__name__`: the name of `x`'s runtime
// class; `__qualname__` names a nested class with the classes around it.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// * A builtin value's class is fixed by its static type: `int`, `float`,
//   `str`, `bool`, `NoneType`, `list`, `dict`, `set`, `tuple`.
// * A class instance may be any class at or below its static class. The name
//   is decided by `isinstance` tests (`ExprKind::InstanceOf`) against the
//   class's descendants, deepest first, so the first that holds is the exact
//   class; when none holds it is the static class itself. The descendants
//   come from the program's class hierarchy as scanned before lowering
//   (`ClassHierarchy`), so a base-class method lowered before its subclasses,
//   which may be in another module, still names them.
//
// * A value of no static type (`Any`), of a union or of a type parameter answers with the
//   class of what it holds when it runs, and so does an exception an `except`
//   clause of several classes caught.
//
// `C.__name__` of a class is its name. `f.__name__` of a function is the name
// of its `def`, `<lambda>`, or with `functools.wraps(g)` the name of `g`
// (`ExprKind::FunctionName`).
//
// `x` is evaluated once (bound to a temporary unless it is a local). Any other
// static type (a callable) is refused.

impl ModuleBuilder<'_> {
    /// Lower `type(x).__name__` / `x.__class__.__name__`, or `None` when
    /// `attr` is not one of those spellings.
    fn type_name_expression(
        &mut self,
        attr: &ruff_python_ast::ExprAttribute,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let qualified = match attr.attr.as_str() {
            "__name__" => false,
            "__qualname__" => true,
            _ => return Ok(None),
        };
        // The class itself: `Shape.__name__`, and `cls.__name__` in a class
        // method, which is of one class.
        if let Some((class, _)) = self.class_object_receiver(attr, body) {
            let name = self.ctx.krate.symbols.get(class).map_or_default(|name| self.program_classes.distinct_classes().printed_name(name, qualified));
            let ty = self.intern_type(Type::PyStr);
            return Ok(Some(body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::String(name)), ty, span: self.span(attr.range) })));
        }
        if let Expr::Name(named) = attr.value.as_ref()
            && self.exception_class_chain(named.id.as_str()).is_some()
        {
            let ty = self.intern_type(Type::PyStr);
            return Ok(Some(body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::String(named.id.to_string())), ty, span: self.span(attr.range) })));
        }
        let subject = match attr.value.as_ref() {
            Expr::Call(call)
                if matches!(call.func.as_ref(), Expr::Name(name) if name.id.as_str() == "type")
                    && !self.program_binds_name("type")
                    && call.arguments.keywords.is_empty() =>
            {
                let [subject] = call.arguments.args.as_ref() else {
                    return Ok(None);
                };
                subject
            }
            Expr::Attribute(class_attr) if class_attr.attr.as_str() == "__class__" => class_attr.value.as_ref(),
            _ if qualified => return Ok(None),
            other => return self.function_name_read(other, attr, body),
        };
        let span = self.span(attr.range);
        let str_ty = self.intern_type(Type::PyStr);
        let items = self.expression(subject, body)?;
        let whole = self.whole_tuple(items, body);
        // A union says its class when it runs, as a value of no static type.
        let is_union = matches!(self.ctx.krate.types.get(Self::expr_ty(body, whole)), Some(Type::Union(_) | Type::Optional(..)));
        // A library class has subclasses it does not tell of: a file opened to
        // be read is a `BufferedReader`.
        // Nor does a view say whether its dictionary is an `OrderedDict`.
        let is_library = self.library_class_of(Self::expr_ty(body, whole)).is_some() || self.view_of(Self::expr_ty(body, whole)).is_some();
        let value = if is_union || is_library {
            let any = self.intern_type(Type::PyValue);
            self.at_dynamic_slot(whole, any, body)?
        } else {
            whole
        };
        let value_ty = Self::expr_ty(body, value);
        // An `int` slot may hold a `bool`. A literal is no slot.
        let is_int_slot = self.ctx.krate.types.get(value_ty) == Some(&Type::PyInt) && !Self::is_literal(value, body);
        if self.tests_at_run_time(value_ty) || is_int_slot {
            let kind = ExprKind::PyValueTypeName { value, qualified };
            return Ok(Some(body.push_expr(HirExpr { kind, ty: str_ty, span })));
        }
        if value_ty == self.py_exception_type() {
            let kind = ExprKind::PyExceptionTypeName { exception: value, qualified };
            return Ok(Some(body.push_expr(HirExpr { kind, ty: str_ty, span })));
        }
        let fixed = match self.ctx.krate.types.get(value_ty) {
            Some(Type::PyInt) => Some("int"),
            Some(Type::Float) => Some("float"),
            Some(Type::PyStr) => Some("str"),
            Some(Type::Bool) => Some("bool"),
            Some(Type::None(_)) => Some("NoneType"),
            Some(Type::List(_)) => Some("list"),
            Some(Type::Dict(_, _)) => Some("dict"),
            Some(Type::Set(_)) => Some("set"),
            Some(Type::Tuple(_)) => Some("tuple"),
            Some(Type::Class { .. }) if self.any_length_item(value_ty).is_some() => Some("tuple"),
            Some(Type::Class { .. }) if self.is_range(value_ty) => Some("range"),
            Some(Type::Class { .. }) if self.typed_dict_at(value_ty).is_some() => Some("dict"),
            Some(Type::Class { .. }) if self.frozen_members(value_ty).is_some() => Some("frozenset"),
            Some(Type::Class { .. }) => None,
            _ => {
                return Err(SmeltError::unsupported(
                    span,
                    "type(x).__name__ is supported for builtin values and class instances",
                ));
            }
        };
        let block = body.push_block(span);
        let name_text = |name: &str, arena: &mut Body| {
            arena.push_expr(HirExpr { kind: ExprKind::Literal(Literal::String(name.to_owned())), ty: str_ty, span })
        };
        let tail = if let Some(name) = fixed {
            // The static type decides; the operand is still evaluated.
            body.push_stmt_to_block(block, HirStmt::Expr(value));
            name_text(name, body)
        } else {
            let Some(&Type::Class { name: class_sym, .. }) = self.ctx.krate.types.get(value_ty) else {
                return Ok(None);
            };
            let class_name = self.ctx.krate.symbols.get(class_sym).unwrap_or_default().to_owned();
            // A local (`self`) is read where it is tested; any other subject
            // is bound once to a temporary.
            let value_index = usize::try_from(value.0).unwrap_or(usize::MAX);
            let local = if let ExprKind::Local(local) = body.exprs[value_index].kind {
                local
            } else {
                let local_name = self.intern_synthesized_name("__smelt_type_subject");
                let local = body.push_local(LocalDecl { name: Some(local_name), ty: value_ty, mutable: false, span });
                let pat = body.push_pattern(HirPattern::Binding(local));
                body.push_stmt_to_block(block, HirStmt::Let { pat, ty: value_ty, value: Some(value) });
                local
            };
            self.runtime_class_name((local, qualified), &class_name, span, body)
        };
        let block_index = usize::try_from(block.0).map_err(|error| SmeltError::unsupported(span, error.to_string()))?;
        body.blocks[block_index].tail = Some(tail);
        Ok(Some(body.push_expr(HirExpr { kind: ExprKind::Block(block), ty: str_ty, span })))
    }

    /// The name of the class of the instance in `local`, `class_name` or one
    /// below it; with the classes around it when `qualified`.
    fn runtime_class_name(&mut self, (local, qualified): (smelt_hir::LocalId, bool), class_name: &str, span: Span, body: &mut Body) -> smelt_hir::ExprId {
        let str_ty = self.intern_type(Type::PyStr);
        let bool_ty = self.intern_type(Type::Bool);
        let value_ty = Self::local_ty(body, local);
        let name_text = |name: &str, arena: &mut Body| {
            arena.push_expr(HirExpr { kind: ExprKind::Literal(Literal::String(name.to_owned())), ty: str_ty, span })
        };
        // Deepest descendants first, each tested before its ancestors.
        let program = std::rc::Rc::clone(&self.program_classes);
        let distinct = program.distinct_classes();
        let mut chain = name_text(&distinct.printed_name(class_name, qualified), body);
        for descendant in program.hierarchy().below(class_name) {
            let class = self.intern_name(descendant);
            let value = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty: value_ty, span });
            let cond = body.push_expr(HirExpr { kind: ExprKind::InstanceOf { value, class, rebound: false }, ty: bool_ty, span });
            let named = name_text(&distinct.printed_name(descendant, qualified), body);
            chain = body.push_expr(HirExpr { kind: ExprKind::Conditional { cond, then_expr: named, else_expr: chain }, ty: str_ty, span });
        }
        chain
    }

    /// `f.__name__` of a function, or `None` when `subject` is not one.
    fn function_name_read(&mut self, subject: &Expr, attr: &ruff_python_ast::ExprAttribute, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        // An import of a module is no value.
        if matches!(subject, Expr::Name(name) if !self.scope.locals.contains_key(name.id.as_str()) && !self.items.contains_key(name.id.as_str())) {
            return Ok(None);
        }
        let operand = self.function_named(subject, body)?;
        if Self::expr_ty(body, operand) == self.py_exception_class_type() {
            let ty = self.intern_type(Type::PyStr);
            return Ok(Some(body.push_expr(HirExpr { kind: ExprKind::PyExceptionClassName { class: operand }, ty, span: self.span(attr.range) })));
        }
        if !matches!(self.ctx.krate.types.get(Self::expr_ty(body, operand)), Some(Type::Function(_))) {
            return Ok(None);
        }
        let ty = self.intern_type(Type::PyStr);
        Ok(Some(body.push_expr(HirExpr { kind: ExprKind::FunctionName { operand }, ty, span: self.span(attr.range) })))
    }
}
