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

    /// Recognize the imported constructor and static descriptions.
    fn parser_declaration(&self, call: &ruff_python_ast::ExprCall) -> Option<smelt_hir::PyParser> {
        if !call.arguments.args.is_empty()
            || self.qualified_callee(call).as_deref() != Some("argparse.ArgumentParser")
        {
            return None;
        }
        let mut parser = smelt_hir::PyParser::default();
        for kw in &call.arguments.keywords {
            match (kw.arg.as_ref()?.as_str(), &kw.value) {
                ("description", Expr::StringLiteral(s)) => {
                    parser.description = Some(s.value.to_str().to_owned())
                }
                ("description", Expr::Name(name))
                    if name.id.as_str() == "__doc__" && !self.program_binds_name("__doc__") =>
                {
                    parser.description.clone_from(&self.module_doc)
                }
                ("formatter_class", value)
                    if self.qualified_reference(value).as_deref()
                        == Some("argparse.RawDescriptionHelpFormatter") => {}
                _ => return None,
            }
        }
        Some(parser)
    }

    /// Record one positional or long option in source order.
    fn add_parser_argument(&mut self, call: &ruff_python_ast::ExprCall) -> bool {
        let Expr::Attribute(method) = call.func.as_ref() else {
            return false;
        };
        let Expr::Name(owner) = method.value.as_ref() else {
            return false;
        };
        if method.attr.as_str() != "add_argument" {
            return false;
        }
        let Some(parser) = self.scope.parsers.get_mut(owner.id.as_str()) else {
            return false;
        };
        let [Expr::StringLiteral(name)] = call.arguments.args.as_ref() else {
            return false;
        };
        let spelling = name.value.to_str();
        let option = spelling.strip_prefix("--");
        if spelling.is_empty() || (spelling.starts_with('-') && option.is_none()) {
            return false;
        }
        let mut arg = smelt_hir::PyArgument {
            spelling: spelling.to_owned(),
            destination: option.unwrap_or(spelling).replace('-', "_"),
            help: None,
            required: option.is_none(),
        };
        for kw in &call.arguments.keywords {
            match (
                kw.arg.as_ref().map(ruff_python_ast::Identifier::as_str),
                &kw.value,
            ) {
                (Some("help"), Expr::StringLiteral(s)) => {
                    arg.help = Some(s.value.to_str().to_owned())
                }
                (Some("required"), Expr::BooleanLiteral(b)) if option.is_some() => {
                    arg.required = b.value
                }
                (Some("dest"), Expr::StringLiteral(s)) if option.is_some() => {
                    arg.destination = s.value.to_str().to_owned()
                }
                _ => return false,
            }
        }
        if parser
            .arguments
            .iter()
            .any(|other| other.destination == arg.destination)
        {
            return false;
        }
        parser.arguments.push(arg);
        true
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
        if let Some(declaration) = self.parser_declaration(call) {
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
            let ty = if arg.required {
                text
            } else {
                self.intern_type(Type::Optional(text, smelt_hir::Absence::Undefined))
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
        let value = body.push_expr(HirExpr {
            kind: ExprKind::PyParseArgs { parser, argv },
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
