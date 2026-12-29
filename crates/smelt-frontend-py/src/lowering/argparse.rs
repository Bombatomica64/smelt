// Local parsers with statically declared arguments. Each namespace field
// becomes a typed local, so a test for presence narrows an optional argument.
impl ModuleBuilder<'_> {
    /// A dotted key cannot collide with a Python variable.
    fn parser_field(&self, attr: &ruff_python_ast::ExprAttribute) -> Option<String> {
        if self.scope.parsers.is_empty() {
            return None;
        }
        let Expr::Name(owner) = attr.value.as_ref() else {
            return None;
        };
        let key = format!("{}.{}", owner.id, attr.attr);
        self.scope.locals.contains_key(&key).then_some(key)
    }

    /// Python evaluates configuration when the parser is built, before argv.
    fn parser_value(
        &mut self,
        owner: &str,
        expr: &Expr,
        expected: TypeId,
        (body, block): (&mut Body, smelt_hir::BlockId),
    ) -> Result<usize, SmeltError> {
        let value = self.expression_with_hint(expr, body, Some(expected))?;
        let span = self.span(expr.range());
        if Self::expr_ty(body, value) != expected {
            return Err(SmeltError::unsupported(
                span,
                "argument parser configuration has an incompatible type",
            ));
        }
        let local =
            body.push_local(self.synthetic_local("__smelt_parser_value", expected, false, span));
        let pat = body.push_pattern(HirPattern::Binding(local));
        body.push_stmt_to_block(
            block,
            HirStmt::Let {
                pat,
                ty: expected,
                value: Some(value),
            },
        );
        let values = self
            .scope
            .parser_values
            .entry(owner.to_owned())
            .or_default();
        let index = values.len();
        values.push((local, expected));
        Ok(index)
    }

    /// Read the configuration locals in the same order as their declarations.
    fn parser_operands(&self, owner: &str, body: &mut Body, span: Span) -> Vec<smelt_hir::ExprId> {
        self.scope
            .parser_values
            .get(owner)
            .into_iter()
            .flatten()
            .map(|&(local, ty)| {
                body.push_expr(HirExpr {
                    kind: ExprKind::Local(local),
                    ty,
                    span,
                })
            })
            .collect()
    }

    /// Record an argument declaration or emit an explicit usage error.
    fn parser_statement(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<bool, SmeltError> {
        use smelt_hir::PyArgumentKind as Kind;
        let Expr::Attribute(method) = call.func.as_ref() else {
            return Ok(false);
        };
        let Expr::Name(receiver) = method.value.as_ref() else {
            return Ok(false);
        };
        let owner = receiver.id.as_str();
        let Some(mut parser) = self.scope.parsers.get(owner).cloned() else {
            return Ok(false);
        };
        let text = self.intern_type(Type::PyStr);
        if method.attr.as_str() == "error"
            && call.arguments.keywords.is_empty()
            && let [message] = call.arguments.args.as_ref()
        {
            let span = self.span(call.range());
            let error = Some(self.expression_with_hint(message, body, Some(text))?);
            let values = self.parser_operands(owner, body, span);
            let ty = self.intern_type(Type::UNDEFINED);
            let expr = body.push_expr(HirExpr {
                kind: ExprKind::PyParseArgs {
                    parser,
                    values,
                    error,
                    argv: None,
                },
                ty,
                span,
            });
            body.push_stmt_to_block(block, HirStmt::Expr(expr));
            return Ok(true);
        }
        if method.attr.as_str() != "add_argument" {
            return Ok(false);
        }
        let [Expr::StringLiteral(name)] = call.arguments.args.as_ref() else {
            return Ok(false);
        };
        let spelling = name.value.to_str();
        let option = spelling.strip_prefix("--");
        if spelling.is_empty() || (spelling.starts_with('-') && option.is_none()) {
            return Ok(false);
        }
        let mut arg = smelt_hir::PyArgument {
            spelling: spelling.to_owned(),
            destination: option.unwrap_or(spelling).replace('-', "_"),
            help: None,
            required: option.is_none(),
            kind: Kind::Text,
            default: None,
            metavar: None,
        };
        for kw in &call.arguments.keywords {
            match (
                kw.arg.as_ref().map(ruff_python_ast::Identifier::as_str),
                &kw.value,
            ) {
                (Some("type"), value)
                    if self.qualified_reference(value).as_deref() == Some("pathlib.Path") =>
                {
                    arg.kind = Kind::Path;
                }
                (Some("action"), Expr::StringLiteral(s))
                    if s.value.to_str() == "store_true" && option.is_some() =>
                {
                    arg.kind = Kind::Flag;
                }
                (Some("nargs"), Expr::StringLiteral(s))
                    if s.value.to_str() == "*" && option.is_none() =>
                {
                    arg.kind = Kind::Many;
                    arg.required = false;
                }
                (Some("metavar"), Expr::StringLiteral(s)) => {
                    arg.metavar = Some(s.value.to_str().to_owned());
                }
                (Some("required"), Expr::BooleanLiteral(b)) if option.is_some() => {
                    arg.required = b.value;
                }
                (Some("dest"), Expr::StringLiteral(s)) if option.is_some() => {
                    s.value.to_str().clone_into(&mut arg.destination);
                }
                (Some("help" | "default"), _) => {}
                _ => return Ok(false),
            }
        }
        if parser
            .arguments
            .iter()
            .any(|other| other.destination == arg.destination)
        {
            return Ok(false);
        }
        for kw in &call.arguments.keywords {
            match kw.arg.as_ref().map(ruff_python_ast::Identifier::as_str) {
                Some("help") => {
                    arg.help = Some(self.parser_value(owner, &kw.value, text, (body, block))?);
                }
                Some("default") if matches!(arg.kind, Kind::Path | Kind::Text) => {
                    let ty = if arg.kind == Kind::Path {
                        self.library_class_type(smelt_stdlib::PyLibraryClass::Path.row())
                    } else {
                        text
                    };
                    arg.default = Some(self.parser_value(owner, &kw.value, ty, (body, block))?);
                }
                Some("default") => return Ok(false),
                _ => {}
            }
        }
        parser.arguments.push(arg);
        self.scope.parsers.insert(owner.to_owned(), parser);
        Ok(true)
    }

    /// Materialize a namespace only for a single binding, keeping all
    /// positional and option reads tied to one parse.
    fn parser_assignment(
        &mut self,
        assign: &StmtAssign,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<bool, SmeltError> {
        let ([Expr::Name(target)], Expr::Call(call)) =
            (assign.targets.as_slice(), assign.value.as_ref())
        else {
            return Ok(false);
        };
        let name = target.id.as_str();
        if !self.scope.single_binding.contains(name)
            || self.scope.locals.contains_key(name)
            || self.scope.globals.contains(name)
        {
            return Ok(false);
        }
        if call.arguments.args.is_empty()
            && self.qualified_callee(call).as_deref() == Some("argparse.ArgumentParser")
        {
            let mut declaration = smelt_hir::PyParser::default();
            let text = self.intern_type(Type::PyStr);
            for kw in &call.arguments.keywords {
                match kw.arg.as_ref().map(ruff_python_ast::Identifier::as_str) {
                    Some("description") => {
                        declaration.description =
                            Some(self.parser_value(name, &kw.value, text, (body, block))?);
                    }
                    Some("formatter_class")
                        if self.qualified_reference(&kw.value).as_deref()
                            == Some("argparse.RawDescriptionHelpFormatter") => {}
                    _ => return Ok(false),
                }
            }
            self.scope.parsers.insert(name.to_owned(), declaration);
            return Ok(true);
        }
        let Expr::Attribute(method) = call.func.as_ref() else {
            return Ok(false);
        };
        let Expr::Name(owner) = method.value.as_ref() else {
            return Ok(false);
        };
        if method.attr.as_str() != "parse_args" || !call.arguments.keywords.is_empty() {
            return Ok(false);
        }
        let Some(parser) = self.scope.parsers.get(owner.id.as_str()).cloned() else {
            return Ok(false);
        };
        let text = self.intern_type(Type::PyStr);
        let argv = match call.arguments.args.as_ref() {
            [] => None,
            [words] => {
                let list = self.intern_type(Type::List(text));
                let value = self.expression_with_hint(words, body, Some(list))?;
                if Self::expr_ty(body, value) != list {
                    return Ok(false);
                }
                Some(value)
            }
            _ => return Ok(false),
        };
        let span = self.span(assign.range);
        let mut types = Vec::new();
        let mut fields = Vec::new();
        for arg in &parser.arguments {
            use smelt_hir::PyArgumentKind as Kind;
            let base = match arg.kind {
                Kind::Text => text,
                Kind::Path => self.library_class_type(smelt_stdlib::PyLibraryClass::Path.row()),
                Kind::Many => self.intern_type(Type::List(text)),
                Kind::Flag => self.intern_type(Type::Bool),
            };
            let ty = if arg.required
                || arg.default.is_some()
                || matches!(arg.kind, Kind::Flag | Kind::Many)
            {
                base
            } else {
                self.intern_type(Type::Optional(base, smelt_hir::Absence::Undefined))
            };
            let key = format!("{name}.{}", arg.destination);
            let local = body.push_local(self.synthetic_local(
                &format!("__smelt_arg_{}", arg.destination),
                ty,
                false,
                span,
            ));
            self.scope.single_binding.insert(key.clone());
            self.scope.own_names.insert(key.clone());
            self.scope.locals.insert(key, local);
            fields.push(body.push_pattern(HirPattern::Binding(local)));
            types.push(ty);
        }
        let ty = self.intern_type(Type::Tuple(types));
        let pat = body.push_pattern(HirPattern::Tuple(fields));
        let values = self.parser_operands(owner.id.as_str(), body, span);
        let value = body.push_expr(HirExpr {
            kind: ExprKind::PyParseArgs {
                parser,
                argv,
                values,
                error: None,
            },
            ty,
            span,
        });
        body.push_stmt_to_block(
            block,
            HirStmt::Let {
                pat,
                ty,
                value: Some(value),
            },
        );
        Ok(true)
    }
}
