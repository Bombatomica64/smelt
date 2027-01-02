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
        let span = self.span(call.range());
        let ([written], Some(keywords)) = (call.arguments.args.as_ref(), call.arguments.keywords.iter().map(|keyword| Some((json_option(keyword.arg.as_ref()?)?, &keyword.value))).collect::<Option<Vec<_>>>()) else {
            return Err(SmeltError::unsupported(span, "json.dumps() supports one value argument and the keywords of `json.dumps` except `cls` and `check_circular`"));
        };
        let value = self.expression(written, body)?;
        let value_ty = Self::expr_ty(body, value);
        // Of any other type, what the value holds is asked when it is written: a
        // key or a part that JSON has no text for raises `TypeError` there.
        let is_known = self.is_json_serializable_type(value_ty) && !self.holds_typed_dict(value_ty) && !self.contains_set_type(value_ty);
        let (mut options, mut given) = (Vec::new(), Vec::new());
        for (option, keyword) in keywords {
            // `default` is never asked about a value of a known type.
            if option == PyJsonOption::Default && is_known && !self.holds_python_value(value_ty) && matches!(keyword, Expr::Name(_) | Expr::Lambda(_)) {
                continue;
            }
            if let Some(told) = self.json_option_value(option, keyword, body)? {
                options.push(option);
                given.push(told);
            }
        }
        if self.contains_set_type(value_ty) && !options.contains(&PyJsonOption::Default) {
            // CPython raises `TypeError: Object of type set is not JSON
            // serializable`; encoding it as an array printed a value CPython
            // never produces.
            return Err(SmeltError::unsupported(self.span(written.range()), "json.dumps() of a set raises TypeError in CPython"));
        }
        let held = if is_known {
            value
        } else {
            let any = self.python_value(smelt_hir::ErasureReason::SourceUnknown, self.span(written.range()), "json.dumps");
            self.at_dynamic_slot(value, any, body)?
        };
        let refusable = options.contains(&PyJsonOption::AllowNan) || self.holds_python_value(Self::expr_ty(body, held));
        let ty = self.intern_type(Type::PyStr);
        Ok(Some(body.push_expr(HirExpr { kind: ExprKind::PyJsonDumps { value: held, options, given, refusable }, ty, span })))
    }

    /// What the keyword `option` of `json.dumps`, `written` in the source, tells the
    /// runtime, or `None` where it says what is so without it.
    fn json_option_value(&mut self, option: PyJsonOption, written: &Expr, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let span = self.span(written.range());
        match option {
            PyJsonOption::Indent | PyJsonOption::Separators | PyJsonOption::Default if matches!(written, Expr::NoneLiteral(_)) => Ok(None),
            PyJsonOption::Indent => self.json_indent_text(written, body).map(Some),
            PyJsonOption::Separators => {
                let text = self.intern_type(Type::PyStr);
                let pair = self.intern_type(Type::Tuple(vec![text, text]));
                let value = self.expression_with_hint(written, body, Some(pair))?;
                if Self::expr_ty(body, value) != pair {
                    return Err(SmeltError::unsupported(span, "json.dumps() separators must be a tuple of two str or None"));
                }
                Ok(Some(value))
            }
            PyJsonOption::Default => {
                let any = self.python_value(smelt_hir::ErasureReason::SourceUnknown, span, "json.dumps(default=)");
                // `default=str` calls it with the one value it is asked about.
                let called = self.callable_reference(written, 1, body).map(|reference| Expr::Lambda(reference.lambda));
                let function = self.dynamic_argument(called.as_ref().unwrap_or(written), body)?;
                self.at_dynamic_slot(function, any, body).map(Some)
            }
            PyJsonOption::SortKeys | PyJsonOption::SkipKeys | PyJsonOption::EnsureAscii | PyJsonOption::AllowNan => {
                let usual = matches!(option, PyJsonOption::EnsureAscii | PyJsonOption::AllowNan);
                if matches!(written, Expr::BooleanLiteral(flag) if flag.value == usual) {
                    return Ok(None);
                }
                let flag = self.expression(written, body)?;
                self.python_truth(flag, span, body).map(Some)
            }
        }
    }

    /// `json.dumps(..., indent=x)`'s indent as the `str` one level indents
    /// by, as `CPython`'s encoder reads it: an `int` is that many spaces (`" " * n`, empty when `n <= 0`, which still
    /// breaks lines), a `str` is used as given.
    fn json_indent_text(
        &mut self,
        indent: &Expr,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(indent.range());
        let value = self.expression(indent, body)?;
        match self.ctx.krate.types.get(Self::expr_ty(body, value)) {
            Some(Type::PyStr) => Ok(value),
            Some(Type::PyInt) => {
                let str_ty = self.intern_type(Type::PyStr);
                let space = body.push_expr(HirExpr {
                    kind: ExprKind::Literal(smelt_hir::Literal::String(" ".to_owned())),
                    ty: str_ty,
                    span,
                });
                self.python_arithmetic(crate::lowering::PythonArithmetic::Plain(smelt_hir::BinOp::Mul), space, value, span, body)
            }
            _ => Err(SmeltError::unsupported(span, "json.dumps() indent must be an int, a str or None")),
        }
    }

    /// Lower Python `json.loads(text)` calls with an annotated destination type.
    pub(super) fn json_loads_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
        type_hint: Option<smelt_hir::TypeId>,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if self.stdlib_call_rule(call) != Some(RuleId::PyJsonLoads) {
            return Ok(None);
        }
        if call.arguments.args.len() != 1 || !call.arguments.keywords.is_empty() {
            return Err(SmeltError::unsupported(
                self.span(call.range()),
                "json.loads() currently supports exactly one text argument",
            ));
        }
        // Python declares that it answers `Any`.
        let asked = type_hint.unwrap_or_else(|| self.intern_type(Type::PyValue));
        // `json.loads` builds lists and dicts only: a tuple or set
        // destination would hold a value the program can never receive.
        if self.contains_set_type(asked) || self.contains_tuple_type(asked) {
            return Err(SmeltError::unsupported(
                self.span(call.range()),
                "json.loads() never returns a tuple or a set",
            ));
        }
        // A type that JSON text does not say how to read is read from the value.
        let ty = if self.is_json_serializable_type(asked) && !self.holds_write_only_json(asked) && !self.holds_typed_dict(asked) { asked } else { self.intern_type(Type::PyValue) };
        // What stands at `Any` is made of these two, which a typed name of a
        // part then reads.
        let any = self.intern_type(Type::PyValue);
        self.intern_type(Type::List(any));
        self.intern_type(Type::Dict(any, any));
        let text = self.expression(&call.arguments.args[0], body)?;
        if self.ctx.krate.types.get(Self::expr_ty(body, text)) != Some(&Type::PyStr) {
            return Err(SmeltError::unsupported(
                self.span(call.arguments.args[0].range()),
                "json.loads() text argument must be a string",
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

    /// Lower `urllib.parse.urlparse(url).geturl()`.
    pub(super) fn urlparse_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Attribute(field_attr) = call.func.as_ref() else {
            return Ok(None);
        };
        let field = match field_attr.attr.as_str() {
            "geturl" => UrlField::Href,
            _ => return Ok(None),
        };
        let Expr::Call(parse_call) = field_attr.value.as_ref() else {
            return Ok(None);
        };
        let Some(url) = self.urlparse_url_argument(parse_call, body)? else {
            return Ok(None);
        };
        let ty = self.intern_type(Type::PyStr);
        Ok(Some(body.push_expr(HirExpr {
            kind: ExprKind::UrlField { field, url },
            ty,
            span: self.span(call.range()),
        })))
    }

    /// Lower URL parse attribute access such as `urlparse(url).hostname`.
    pub(super) fn urlparse_attribute_expression(
        &mut self,
        attr: &ruff_python_ast::ExprAttribute,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let field = match attr.attr.as_str() {
            "hostname" => UrlField::Hostname,
            "path" => UrlField::Pathname,
            "query" => UrlField::Search,
            "scheme" => UrlField::Protocol,
            _ => return Ok(None),
        };
        let Expr::Call(parse_call) = attr.value.as_ref() else {
            return Ok(None);
        };
        let Some(url) = self.urlparse_url_argument(parse_call, body)? else {
            return Ok(None);
        };
        let ty = self.intern_type(Type::PyStr);
        Ok(Some(body.push_expr(HirExpr {
            kind: ExprKind::UrlField { field, url },
            ty,
            span: self.span(attr.range),
        })))
    }

    /// Extract URL text from `urllib.parse.urlparse(url)`.
    fn urlparse_url_argument(
        &mut self,
        parse_call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if self.stdlib_call_rule(parse_call) != Some(RuleId::PyUrlparseField) {
            return Ok(None);
        }
        if parse_call.arguments.args.len() != 1 || !parse_call.arguments.keywords.is_empty() {
            return Err(SmeltError::unsupported(
                self.span(parse_call.range()),
                "urllib.parse.urlparse() currently requires exactly one URL argument",
            ));
        }
        let url = self.expression(&parse_call.arguments.args[0], body)?;
        self.require_string_exprs(&[url], body, parse_call.range())?;
        Ok(Some(url))
    }

    /// Ensure HIR expressions have string type.
    fn require_string_exprs(
        &self,
        exprs: &[smelt_hir::ExprId],
        body: &Body,
        range: ruff_text_size::TextRange,
    ) -> Result<(), SmeltError> {
        if exprs
            .iter()
            .all(|expr| self.ctx.krate.types.get(Self::expr_ty(body, *expr)) == Some(&Type::PyStr))
        {
            Ok(())
        } else {
            Err(SmeltError::unsupported(
                self.span(range),
                "operation requires string arguments",
            ))
        }
    }

    // JSON type compatibility lives in `stdlib_types.rs`.
}

/// The keyword `name` of `json.dumps`.
fn json_option(name: &str) -> Option<PyJsonOption> {
    use PyJsonOption::{AllowNan, Default, EnsureAscii, Indent, Separators, SkipKeys, SortKeys};
    [Indent, SortKeys, EnsureAscii, Separators, AllowNan, SkipKeys, Default].into_iter().find(|option| option.name() == name)
}
