impl ModuleBuilder<'_> {
    /// Lower a command whose argument list is written at the call site.
    /// Keep each argument separate, including paths containing spaces.
    fn subprocess_run(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        output: smelt_hir::PyProcessOutput,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if self.qualified_callee(call).as_deref() != Some("subprocess.run") {
            return Ok(None);
        }
        let [Expr::List(words)] = call.arguments.args.as_ref() else {
            return Ok(None);
        };
        let (mut check, mut capture, mut text) = (false, false, false);
        for keyword in &call.arguments.keywords {
            let Expr::BooleanLiteral(flag) = &keyword.value else {
                return Ok(None);
            };
            match keyword
                .arg
                .as_ref()
                .map(ruff_python_ast::Identifier::as_str)
            {
                Some("check") => check = flag.value,
                Some("capture_output") => capture = flag.value,
                Some("text") => text = flag.value,
                _ => return Ok(None),
            }
        }
        let inherit = output == smelt_hir::PyProcessOutput::Inherit;
        if capture == inherit || (capture && !text) {
            return Ok(None);
        }
        let span = self.span(call.range());
        let string = self.intern_type(Type::PyStr);
        let mut argv = Vec::with_capacity(words.elts.len());
        for word in &words.elts {
            let value = self.expression(word, body)?;
            let ty = Self::expr_ty(body, value);
            let class = self.library_class_of(ty).map(|row| row.class);
            if class == Some(smelt_stdlib::PyLibraryClass::Path) {
                let word_span = self.span(word.range());
                argv.push(self.python_text_expr(value, false, word_span, body)?);
            } else if ty == string {
                argv.push(value);
            } else {
                return Ok(None);
            }
        }
        let ty = if inherit {
            self.intern_type(Type::UNDEFINED)
        } else {
            string
        };
        Ok(Some(body.push_expr(HirExpr {
            kind: ExprKind::PyProcessRun {
                argv,
                check,
                output,
            },
            ty,
            span,
        })))
    }
}
