impl ModuleBuilder<'_> {
    /// Record what the local names of an `import` statement are bound to.
    pub(super) fn record_import_aliases(&mut self, stmt: &ruff_python_ast::StmtImport) {
        for alias in &stmt.names {
            let module = alias.name.as_str();
            if let Some(local) = &alias.asname {
                self.import_aliases.insert(local.as_str().to_owned(), module.to_owned());
            } else {
                // `import a.b` binds `a`, and `a.b.c` then reads through it.
                let root = module.split('.').next().unwrap_or(module);
                self.import_aliases.insert(root.to_owned(), root.to_owned());
            }
        }
    }

    /// Record what the local names of a `from .. import` statement are bound to.
    pub(super) fn record_import_from_aliases(&mut self, stmt: &ruff_python_ast::StmtImportFrom) {
        let module = stmt.module.as_ref().map_or("", |module| module.as_str());
        if stmt.level != 0 {
            return;
        }
        for alias in &stmt.names {
            let imported = alias.name.as_str();
            let local = alias.asname.as_ref().map_or(imported, |name| name.as_str());
            self.import_aliases.insert(local.to_owned(), format!("{module}.{imported}"));
            if (module, imported) == ("typing", "AnyStr") {
                self.record_type_var(local, super::TypeParamFacts::of_any_str(stmt.range));
            }
        }
    }

    /// The diagnostic for a use of an imported name Smelt has no mapping for:
    /// `Fraction(1, 3)` after `from fractions import Fraction`, `fractions.Fraction`,
    /// `sys.version_info`. It names the API, where the generic fallback would only say
    /// that the call or name is not understood. `None` when `callee` does not
    /// reach through an import, reaches a module of this program, or is a
    /// member of a variable the library table has (`sys.stdout.name`).
    pub(super) fn unmapped_import_use(&self, callee: &Expr, span: Span) -> Option<SmeltError> {
        let path = match callee {
            Expr::Name(name) => self.qualified_import_path(name.id.as_str(), &[])?,
            Expr::Attribute(attribute) => self.qualified_attribute(attribute)?,
            _ => return None,
        };
        let is_of_variable = path.match_indices('.').any(|(end, _)| {
            path.get(..end).is_some_and(|owner| smelt_stdlib::py_library_variable(owner).is_some())
        });
        if is_of_variable {
            return None;
        }
        let module = path.split('.').next().unwrap_or(&path);
        if self.ctx.krate.modules.iter().any(|candidate| {
            candidate.name.split('.').next() == Some(module)
        }) {
            return None;
        }
        if crate::lowering::is_operator_function(&path) {
            return Some(SmeltError::unsupported(span, format!("`{path}` gives a function typed only where it is called; annotate what holds it with `Callable[...]`")));
        }
        Some(SmeltError::unsupported(
            span,
            format!("`{path}` is not supported: Smelt has no mapping for this imported API"),
        ))
    }

    /// The fully qualified name `root` plus `members` denote through the imports.
    ///
    /// A local binding of `root` is that binding, and a name no import binds
    /// denotes nothing the standard library provides.
    pub(super) fn qualified_import_path(&self, root: &str, members: &[&str]) -> Option<String> {
        if self.scope.locals.contains_key(root) {
            return None;
        }
        let mut path = self.import_aliases.get(root)?.clone();
        for member in members {
            path.push('.');
            path.push_str(member);
        }
        Some(path)
    }

    /// The fully qualified name an attribute chain denotes through the imports.
    pub(super) fn qualified_attribute(&self, attribute: &ruff_python_ast::ExprAttribute) -> Option<String> {
        let mut members = vec![attribute.attr.as_str()];
        let mut value = attribute.value.as_ref();
        loop {
            match value {
                Expr::Attribute(inner) => {
                    members.push(inner.attr.as_str());
                    value = inner.value.as_ref();
                }
                Expr::Name(root) => {
                    members.reverse();
                    return self.qualified_import_path(root.id.as_str(), &members);
                }
                _ => return None,
            }
        }
    }

    /// The fully qualified name a call's callee denotes through the imports.
    pub(super) fn qualified_callee(&self, call: &ruff_python_ast::ExprCall) -> Option<String> {
        self.qualified_reference(&call.func)
    }

    /// The qualified name of what the module imports as `expr`.
    pub(super) fn qualified_reference(&self, expr: &Expr) -> Option<String> {
        match expr {
            Expr::Name(name) => self.qualified_import_path(name.id.as_str(), &[]),
            Expr::Attribute(attribute) => self.qualified_attribute(attribute),
            _ => None,
        }
    }

    /// The shared stdlib rule a call resolves to, by binding rather than spelling.
    pub(super) fn stdlib_call_rule(&self, call: &ruff_python_ast::ExprCall) -> Option<RuleId> {
        stdlib_dispatch::call_rule(&self.qualified_callee(call)?)
    }

    /// Lower Python `json.dumps(value)` calls for JSON-compatible values.
    pub(super) fn json_dumps_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if self.stdlib_call_rule(call) != Some(RuleId::PyJsonDumps) {
            return Ok(None);
        }
        if call.arguments.args.len() != 1
            || call.arguments.keywords.iter().any(|keyword| keyword.arg.as_ref().is_none_or(|name| name.as_str() != "indent"))
        {
            return Err(SmeltError::unsupported(
                self.span(call.range()),
                "json.dumps() supports one value argument and the `indent` keyword",
            ));
        }
        let given = self.expression(&call.arguments.args[0], body)?;
        let indent = match call.arguments.keywords.first() {
            Some(keyword) => self.json_indent_text(&keyword.value, body)?,
            None => None,
        };
        let value_ty = Self::expr_ty(body, given);
        // Of any other type, what the value holds is asked when it is written: a
        // key or a part that JSON has no text for raises `TypeError` there.
        let value = if self.is_json_serializable_type(value_ty) && !self.holds_typed_dict(value_ty) {
            given
        } else {
            let any = self.python_value(smelt_hir::ErasureReason::SourceUnknown, self.span(call.arguments.args[0].range()), "json.dumps");
            self.at_dynamic_slot(given, any, body)?
        };
        if self.contains_set_type(value_ty) {
            // CPython raises `TypeError: Object of type set is not JSON
            // serializable`; encoding it as an array printed a value CPython
            // never produces.
            return Err(SmeltError::unsupported(
                self.span(call.arguments.args[0].range()),
                "json.dumps() of a set raises TypeError in CPython",
            ));
        }
        let refusable = self.holds_python_value(Self::expr_ty(body, value));
        let ty = self.intern_type(Type::PyStr);
        Ok(Some(body.push_expr(HirExpr {
            kind: ExprKind::PyJsonDumps { value, indent, refusable },
            ty,
            span: self.span(call.range()),
        })))
    }

    /// `json.dumps(..., indent=x)`'s indent as the `str` one level indents
    /// by, as `CPython`'s encoder reads it: `None` is the one-line form, an
    /// `int` is that many spaces (`" " * n`, empty when `n <= 0`, which still
    /// breaks lines), a `str` is used as given.
    fn json_indent_text(
        &mut self,
        indent: &Expr,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if matches!(indent, Expr::NoneLiteral(_)) {
            return Ok(None);
        }
        let span = self.span(indent.range());
        let value = self.expression(indent, body)?;
        match self.ctx.krate.types.get(Self::expr_ty(body, value)) {
            Some(Type::PyStr) => Ok(Some(value)),
            Some(Type::PyInt) => {
                let str_ty = self.intern_type(Type::PyStr);
                let space = body.push_expr(HirExpr {
                    kind: ExprKind::Literal(smelt_hir::Literal::String(" ".to_owned())),
                    ty: str_ty,
                    span,
                });
                self.python_arithmetic(crate::lowering::PythonArithmetic::Plain(smelt_hir::BinOp::Mul), space, value, span, body).map(Some)
            }
            _ => Err(SmeltError::unsupported(span, "json.dumps() indent must be an int, a str or None")),
        }
    }

    /// Decode text or bytes directly, or read them once from a file-like object.
    pub(super) fn json_loads_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
        type_hint: Option<smelt_hir::TypeId>,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(name) = self.qualified_callee(call).filter(|name| stdlib_dispatch::call_rule(name) == Some(RuleId::PyJsonLoads)) else {
            return Ok(None);
        };
        let file = name == "json.load";
        let parameter = if file { "fp" } else { "s" };
        let source = match (call.arguments.args.as_ref(), call.arguments.keywords.as_ref()) {
            ([one], []) => one,
            ([], [keyword]) if keyword.arg.as_ref().is_some_and(|arg| arg.as_str() == parameter) => &keyword.value,
            _ => return Err(SmeltError::unsupported(
                self.span(call.range()),
                if file {
                    "json.load() expects exactly one file argument"
                } else {
                    "json.loads() expects exactly one text argument (str or bytes)"
                },
            )),
        };
        // Python declares that it answers `Any`.
        let asked = type_hint.unwrap_or_else(|| self.intern_type(Type::PyValue));
        // `json.loads` builds lists and dicts only: a tuple or set
        // destination would hold a value the program can never receive.
        if self.contains_set_type(asked) || self.contains_tuple_type(asked) {
            return Err(SmeltError::unsupported(
                self.span(call.range()),
                format!("{name}() never returns a tuple or a set"),
            ));
        }
        // A type that JSON text does not say how to read is read from the value.
        let ty = if self.is_json_serializable_type(asked) && !self.holds_write_only_json(asked) && !self.holds_typed_dict(asked) { asked } else { self.intern_type(Type::PyValue) };
        // What stands at `Any` is made of these two, which a typed name of a
        // part then reads.
        let any = self.intern_type(Type::PyValue);
        self.intern_type(Type::List(any));
        self.intern_type(Type::Dict(any, any));
        let text = if file {
            self.expression(&super::method_call_expr(source, "read", Vec::new(), source.range()), body)?
        } else {
            self.expression(source, body)?
        };
        let input = Self::expr_ty(body, text);
        if self.ctx.krate.types.get(input) != Some(&Type::PyStr)
            && !self.library_class_of(input).is_some_and(|class| class.class == smelt_stdlib::PyLibraryClass::Bytes)
        {
            return Err(SmeltError::unsupported(
                self.span(source.range()),
                format!("{name}() requires a string or bytes"),
            ));
        }
        Ok(Some(body.push_expr(HirExpr {
            kind: ExprKind::PyJsonLoads { text },
            ty,
            span: self.span(call.range()),
        })))
    }

    /// Lower a small chrono-backed Python `datetime.datetime.*` subset.
    pub(super) fn datetime_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        match self.stdlib_call_rule(call) {
            Some(RuleId::PyDateTimeNow) => {
                if !call.arguments.args.is_empty() || !call.arguments.keywords.is_empty() {
                    return Err(SmeltError::unsupported(
                        self.span(call.range()),
                        "datetime.datetime.now()/utcnow() currently support no arguments",
                    ));
                }
                let ty = self.intern_type(Type::PyStr);
                // The clock's milliseconds are a machine timestamp, never a
                // Python value.
                let now = body.push_expr(HirExpr {
                    kind: ExprKind::DateNow,
                    ty: self.intern_type(Type::Int),
                    span: self.span(call.range()),
                });
                Ok(Some(body.push_expr(HirExpr {
                    kind: ExprKind::DateToIsoString { timestamp_ms: now },
                    ty,
                    span: self.span(call.range()),
                })))
            }
            Some(RuleId::PyDateTimeFromTimestamp) => {
                if call.arguments.args.len() != 1 || !call.arguments.keywords.is_empty() {
                    return Err(SmeltError::unsupported(
                        self.span(call.range()),
                        "datetime.datetime.fromtimestamp() requires one timestamp argument",
                    ));
                }
                let seconds = self.expression(&call.arguments.args[0], body)?;
                if !matches!(
                    self.ctx.krate.types.get(Self::expr_ty(body, seconds)),
                    Some(Type::PyInt | Type::Float)
                ) {
                    return Err(SmeltError::unsupported(
                        self.span(call.range()),
                        "datetime.datetime.fromtimestamp() requires a numeric timestamp",
                    ));
                }
                // The timestamp is milliseconds as a `float`, as the clock
                // keeps it; an `int` of seconds converts like `float(n)`.
                let seconds_float = self.promote_int_to_float(seconds, body);
                let thousand = body.push_expr(HirExpr {
                    kind: ExprKind::Literal(smelt_hir::Literal::Float(1000.0)),
                    ty: self.intern_type(Type::Float),
                    span: self.span(call.range()),
                });
                let timestamp_ms = body.push_expr(HirExpr {
                    kind: ExprKind::BinOp {
                        op: smelt_hir::BinOp::Mul,
                        lhs: seconds_float,
                        rhs: thousand,
                    },
                    ty: Self::expr_ty(body, seconds_float),
                    span: self.span(call.range()),
                });
                let ty = self.intern_type(Type::PyStr);
                Ok(Some(body.push_expr(HirExpr {
                    kind: ExprKind::DateToIsoString { timestamp_ms },
                    ty,
                    span: self.span(call.range()),
                })))
            }
            Some(_) | None => Ok(None),
        }
    }

    // JSON type compatibility lives in `stdlib_types.rs`.
}
