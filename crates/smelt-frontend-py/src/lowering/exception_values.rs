// What a program asks of an exception it holds: its class, whether it is of a
// class, and a class of exceptions as a value.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// Every builtin exception is held at one type (`py_exception_type`), and so is
// every class of exceptions, `type[ValueError]` (`py_exception_class_type`). The
// value says which class it is when the program runs.

impl ModuleBuilder<'_> {
    /// The one HIR type of every class of exceptions held as a value.
    fn py_exception_class_type(&mut self) -> TypeId {
        let name = self.intern_synthesized_name(smelt_stdlib::PY_EXCEPTION_TYPE_CLASS_NAME);
        self.intern_type(Type::Class { name, args: vec![] })
    }

    /// The HIR type of the traceback of an exception (`TracebackType`).
    fn py_traceback_type(&mut self) -> TypeId {
        let name = self.intern_synthesized_name(smelt_stdlib::PY_TRACEBACK_CLASS_NAME);
        self.intern_type(Type::Class { name, args: vec![] })
    }

    /// The type `type[instance]` names, when `instance` is a class of
    /// exceptions.
    fn exception_class_annotation(&mut self, instance: &Expr) -> Option<TypeId> {
        let chain = self.exception_class_chain(expr_type_name(instance)?);
        chain.map(|_| self.py_exception_class_type())
    }

    /// The class of exceptions `name` denotes, as a value.
    fn exception_class_value(&mut self, name: &str, span: Span, body: &mut Body) -> Option<smelt_hir::ExprId> {
        let chain = self.exception_class_chain(name)?;
        let classes = chain.iter().map(|class| self.intern_name(class)).collect();
        let ty = self.py_exception_class_type();
        Some(body.push_expr(HirExpr { kind: ExprKind::PyExceptionClassNew { classes }, ty, span }))
    }

    /// The class of `value`, or `None` when that is no exception.
    fn exception_class_of(&mut self, value: smelt_hir::ExprId, span: Span, body: &mut Body) -> Option<smelt_hir::ExprId> {
        let exception = self.raised_exception(value, span, body)?;
        let ty = self.py_exception_class_type();
        Some(body.push_expr(HirExpr { kind: ExprKind::PyExceptionClassOf { exception }, ty, span }))
    }

    /// Lower `e.__class__` and `e.__context__` of an exception, `e.args` where the program
    /// reads them as values, and nothing else.
    fn exception_own_attribute(&mut self, value: smelt_hir::ExprId, attr: &ruff_python_ast::ExprAttribute, body: &mut Body) -> Option<smelt_hir::ExprId> {
        let span = self.span(attr.range);
        match attr.attr.as_str() {
            "__class__" => self.exception_class_of(value, span, body),
            "args" if attr.ctx.is_load() && self.keeps_exception_arguments() => {
                let exception = self.raised_exception(value, span, body)?;
                Some(self.exception_argument_values(exception, true, span, body))
            }
            "__context__" => {
                let exception = self.raised_exception(value, span, body)?;
                let held = self.py_exception_type();
                let ty = self.intern_type(Type::Optional(held, smelt_hir::Absence::Undefined));
                Some(body.push_expr(HirExpr { kind: ExprKind::PyExceptionContext { exception }, ty, span }))
            }
            _ => None,
        }
    }

    /// Lower `type(e)` of an exception.
    fn exception_type_call(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body, span: Span) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let ([subject], []) = (call.arguments.args.as_ref(), call.arguments.keywords.as_ref()) else {
            return Ok(None);
        };
        let value = self.expression(subject, body)?;
        Ok(self.exception_class_of(value, span, body))
    }

    /// Lower `issubclass(kind, C)` of a class of exceptions, `C` one class or a
    /// tuple of them.
    fn issubclass_expression(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body, span: Span) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let ([asked, named], []) = (call.arguments.args.as_ref(), call.arguments.keywords.as_ref()) else {
            return Ok(None);
        };
        let class = self.expression(asked, body)?;
        if Self::expr_ty(body, class) != self.py_exception_class_type() {
            return Ok(None);
        }
        let classes = self.except_clause_chains(named)?.iter().filter_map(|chain| chain.first()).map(|name| self.intern_name(name)).collect();
        let ty = self.intern_type(Type::Bool);
        Ok(Some(body.push_expr(HirExpr { kind: ExprKind::PyExceptionClassBelow { class, classes }, ty, span })))
    }

    /// Refuses an `==` or an `in` that may ask an exception of the builtin type
    /// and another exception whether they are equal when a class of the program
    /// writes an `__eq__`: they are compared by which object each is.
    fn require_equality_of_exceptions(&self, op: CmpOp, compared: (smelt_hir::ExprId, smelt_hir::ExprId), span: Span, body: &Body) -> Result<(), SmeltError> {
        let asks = matches!(op, CmpOp::Eq | CmpOp::NotEq | CmpOp::In | CmpOp::NotIn);
        let written = self.exception_classes.keys().filter(|class| asks && self.program_classes.equality_family(class).is_some()).min().cloned();
        let Some(class) = written else {
            return Ok(());
        };
        let sides = <[_; 2]>::from(compared).map(|side| Self::expr_ty(body, side));
        let holds_builtin = |ty: &TypeId| self.holds_part(*ty, &|part| self.is_any_exception(part));
        let holds_any = |ty: &TypeId| self.holds_part(*ty, &|part| self.is_any_exception(part) || self.user_exception_class_of(part).is_some());
        if !sides.iter().any(holds_builtin) || !sides.iter().all(holds_any) {
            return Ok(());
        }
        Err(SmeltError::unsupported(span, format!("`==` of two exceptions held as a builtin class cannot run the `__eq__` that '{class}' answers with")))
    }

    /// Whether `ty` or a part of it is one that `asked` accepts.
    fn holds_part(&self, ty: TypeId, asked: &dyn Fn(TypeId) -> bool) -> bool {
        self.ctx.krate.types.search(ty, |part, _| Step::found_or_into(asked(part)))
    }

    /// Lower `type(e) is C` and `type(e) is type(f)` where `e` and `f` are
    /// exceptions already evaluated: `sides` holds the value of each, or the
    /// class the program names. `None` when one is no exception.
    fn exception_classes_compared(&mut self, sides: [Result<smelt_hir::ExprId, &str>; 2], span: Span, body: &mut Body) -> Option<smelt_hir::ExprId> {
        let mut classes = Vec::with_capacity(2);
        for side in sides {
            classes.push(match side {
                Ok(value) => self.exception_class_of(value, span, body)?,
                Err(name) => self.exception_class_value(name, span, body)?,
            });
        }
        let &[lhs, rhs] = classes.as_slice() else {
            return None;
        };
        let ty = self.intern_type(Type::Bool);
        Some(body.push_expr(HirExpr { kind: ExprKind::BinOp { op: BinOp::Eq, lhs, rhs }, ty, span }))
    }
}
