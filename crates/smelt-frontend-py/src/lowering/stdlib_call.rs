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
    /// reach through an import, or reaches a module of this program.
    pub(super) fn unmapped_import_use(&self, callee: &Expr, span: Span) -> Option<SmeltError> {
        let path = match callee {
            Expr::Name(name) => self.qualified_import_path(name.id.as_str(), &[])?,
            Expr::Attribute(attribute) => self.qualified_attribute(attribute)?,
            _ => return None,
        };
        let module = path.split('.').next().unwrap_or(&path);
        if self.ctx.krate.modules.iter().any(|candidate| {
            candidate.name.split('.').next() == Some(module)
        }) {
            return None;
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
        let value = self.expression(&call.arguments.args[0], body)?;
        let indent = match call.arguments.keywords.first() {
            Some(keyword) => self.json_indent_text(&keyword.value, body)?,
            None => None,
        };
        let value_ty = Self::expr_ty(body, value);
        if !self.is_json_serializable_type(value_ty) {
            return Err(SmeltError::unsupported(
                self.span(call.arguments.args[0].range()),
                "json.dumps() value must be JSON-serializable",
            ));
        }
        if self.contains_set_type(value_ty) {
            // CPython raises `TypeError: Object of type set is not JSON
            // serializable`; encoding it as an array printed a value CPython
            // never produces.
            return Err(SmeltError::unsupported(
                self.span(call.arguments.args[0].range()),
                "json.dumps() of a set raises TypeError in CPython",
            ));
        }
        let ty = self.intern_type(Type::PyStr);
        Ok(Some(body.push_expr(HirExpr {
            kind: ExprKind::PyJsonDumps { value, indent },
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
        let ty = type_hint.unwrap_or_else(|| self.intern_type(Type::PyValue));
        if !self.is_json_serializable_type(ty) || self.holds_write_only_json(ty) {
            return Err(SmeltError::unsupported(
                self.span(call.range()),
                "json.loads() destination type must be JSON-compatible",
            ));
        }
        // `json.loads` builds lists and dicts only: a tuple or set
        // destination would hold a value the program can never receive.
        if self.contains_set_type(ty) || self.contains_tuple_type(ty) {
            return Err(SmeltError::unsupported(
                self.span(call.range()),
                "json.loads() never returns a tuple or a set",
            ));
        }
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

    /// Lower Python `re.search`, `re.match`, and `re.fullmatch` calls to boolean regex matches.
    pub(super) fn re_module_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(rule) = self.stdlib_call_rule(call) else {
            return Ok(None);
        };
        let op = match rule {
            RuleId::PyReSearch => RegexMatchOp::Search,
            RuleId::PyReMatch => RegexMatchOp::Match,
            RuleId::PyReFullMatch => RegexMatchOp::FullMatch,
            _ => return Ok(None),
        };
        if call.arguments.args.len() != 2 || !call.arguments.keywords.is_empty() {
            return Err(SmeltError::unsupported(
                self.span(call.range()),
                "re.search/match/fullmatch currently require pattern and text arguments only",
            ));
        }
        let pattern = self.expression(&call.arguments.args[0], body)?;
        let haystack = self.expression(&call.arguments.args[1], body)?;
        if self.ctx.krate.types.get(Self::expr_ty(body, pattern)) != Some(&Type::PyStr)
            || self.ctx.krate.types.get(Self::expr_ty(body, haystack)) != Some(&Type::PyStr)
        {
            return Err(SmeltError::unsupported(
                self.span(call.range()),
                "re.search/match/fullmatch require string pattern and text arguments",
            ));
        }
        let ty = self.intern_type(Type::Bool);
        Ok(Some(body.push_expr(HirExpr {
            kind: ExprKind::RegexIsMatch {
                op,
                pattern,
                haystack,
            },
            ty,
            span: self.span(call.range()),
        })))
    }

    /// Lower Python `re.sub` and `re.split` calls to regex-backed Rust operations.
    pub(super) fn re_expanded_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let callee = self.qualified_callee(call);
        let Some(member) = callee.as_deref().and_then(|callee| callee.strip_prefix("re.")) else {
            return Ok(None);
        };
        match member {
            "escape" if call.arguments.keywords.is_empty() && call.arguments.args.len() == 1 => {
                let text = self.expression(&call.arguments.args[0], body)?;
                self.require_string_exprs(&[text], body, call.range())?;
                let ty = self.intern_type(Type::PyStr);
                Ok(Some(body.push_expr(HirExpr {
                    kind: ExprKind::PyStrCall { op: smelt_hir::PyStrOp::RegexEscape, args: vec![text] },
                    ty,
                    span: self.span(call.range()),
                })))
            }
            "sub" => {
                if call.arguments.args.len() != 3 || !call.arguments.keywords.is_empty() {
                    return Err(SmeltError::unsupported(
                        self.span(call.range()),
                        "re.sub() currently supports pattern, replacement, and text arguments only",
                    ));
                }
                let pattern = self.expression(&call.arguments.args[0], body)?;
                let replacement = self.expression(&call.arguments.args[1], body)?;
                let haystack = self.expression(&call.arguments.args[2], body)?;
                self.require_string_exprs(&[pattern, replacement, haystack], body, call.range())?;
                let ty = self.intern_type(Type::PyStr);
                Ok(Some(body.push_expr(HirExpr {
                    kind: ExprKind::RegexReplace {
                        op: StringReplaceOp::All,
                        pattern,
                        haystack,
                        replacement,
                    },
                    ty,
                    span: self.span(call.range()),
                })))
            }
            "split" => {
                if call.arguments.args.len() != 2 || !call.arguments.keywords.is_empty() {
                    return Err(SmeltError::unsupported(
                        self.span(call.range()),
                        "re.split() currently supports pattern and text arguments only",
                    ));
                }
                let pattern = self.expression(&call.arguments.args[0], body)?;
                let haystack = self.expression(&call.arguments.args[1], body)?;
                self.require_string_exprs(&[pattern, haystack], body, call.range())?;
                let str_ty = self.intern_type(Type::PyStr);
                let ty = self.intern_type(Type::List(str_ty));
                Ok(Some(body.push_expr(HirExpr {
                    kind: ExprKind::RegexSplit { pattern, haystack },
                    ty,
                    span: self.span(call.range()),
                })))
            }
            _ => Ok(None),
        }
    }

    /// Lower simple text-mode Python `open(...).read()` and `open(...).write(text)` calls.
    pub(super) fn file_io_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Attribute(method) = call.func.as_ref() else {
            return Ok(None);
        };
        let Expr::Call(open_call) = method.value.as_ref() else {
            return Ok(None);
        };
        let Expr::Name(open_name) = open_call.func.as_ref() else {
            return Ok(None);
        };
        if open_name.id.as_str() != "open" || self.program_binds_name("open") {
            return Ok(None);
        }
        let path = self.open_path_argument(open_call, body)?;
        match method.attr.as_str() {
            "read" => {
                if !call.arguments.args.is_empty() || !call.arguments.keywords.is_empty() {
                    return Err(SmeltError::unsupported(
                        self.span(call.range()),
                        "open(...).read() currently supports no read size argument",
                    ));
                }
                let ty = self.intern_type(Type::PyStr);
                Ok(Some(body.push_expr(HirExpr {
                    kind: ExprKind::FileReadText { path },
                    ty,
                    span: self.span(call.range()),
                })))
            }
            "write" => {
                if call.arguments.args.len() != 1 || !call.arguments.keywords.is_empty() {
                    return Err(SmeltError::unsupported(
                        self.span(call.range()),
                        "open(...).write(text) requires exactly one text argument",
                    ));
                }
                let text = self.expression(&call.arguments.args[0], body)?;
                self.require_string_exprs(&[text], body, call.range())?;
                let span = self.span(call.range());
                Ok(Some(self.machine_int_as_py_int(ExprKind::FileWriteText { path, text }, span, body)))
            }
            _ => Ok(None),
        }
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

    /// Extract and validate the path argument from text-mode `open(...)`.
    fn open_path_argument(
        &mut self,
        open_call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if open_call.arguments.args.is_empty() || open_call.arguments.args.len() > 2 {
            return Err(SmeltError::unsupported(
                self.span(open_call.range()),
                "open() currently supports path and optional text mode only",
            ));
        }
        if let Some(mode) = open_call.arguments.args.get(1)
            && !matches!(mode, Expr::StringLiteral(_))
        {
            return Err(SmeltError::unsupported(
                self.span(mode.range()),
                "open() mode must be a static text mode",
            ));
        }
        let path = self.expression(&open_call.arguments.args[0], body)?;
        self.require_string_exprs(&[path], body, open_call.range())?;
        Ok(path)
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
    pub(super) fn require_string_exprs(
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
