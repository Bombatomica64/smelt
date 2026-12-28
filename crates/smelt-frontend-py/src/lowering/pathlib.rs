// Native pathlib operations. Only the imported class and its instances
// participate, so user classes can define the same methods.
use smelt_hir::PyPathOp;

impl ModuleBuilder<'_> {
    fn path_type(&mut self) -> TypeId {
        let name = self.intern_synthesized_name(smelt_stdlib::PY_PATH_CLASS_NAME);
        self.intern_type(Type::Class {
            name,
            args: Vec::new(),
        })
    }

    fn is_path(&self, ty: TypeId) -> bool {
        matches!(self.ctx.krate.types.get(ty), Some(Type::Class { name, .. })
            if self.ctx.krate.symbols.get(*name) == Some(smelt_stdlib::PY_PATH_CLASS_NAME))
    }

    fn path_operation(
        &mut self,
        op: PyPathOp,
        args: Vec<smelt_hir::ExprId>,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let ty = match op {
            PyPathOp::New
            | PyPathOp::Parent
            | PyPathOp::Relative
            | PyPathOp::Join
            | PyPathOp::Resolve => self.path_type(),
            PyPathOp::Text | PyPathOp::Name | PyPathOp::Read | PyPathOp::ReadLossy => {
                self.intern_type(Type::PyStr)
            }
            PyPathOp::IsDir | PyPathOp::IsFile | PyPathOp::Exists => self.intern_type(Type::Bool),
            PyPathOp::Entries => {
                let item = self.path_type();
                self.intern_type(Type::List(item))
            }
        };
        body.push_expr(HirExpr {
            kind: ExprKind::PyPath { op, args },
            ty,
            span,
        })
    }

    fn path_part(
        &mut self,
        value: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let ty = Self::expr_ty(body, value);
        if self.is_path(ty) {
            return Ok(value);
        }
        if !matches!(self.ctx.krate.types.get(ty), Some(Type::PyStr)) {
            return Err(SmeltError::unsupported(
                span,
                "a path component must be a string or path",
            ));
        }
        Ok(self.path_operation(PyPathOp::New, vec![value], span, body))
    }

    fn path_call(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let span = self.span(call.range());
        let args = call.arguments.args.as_ref();
        if self.qualified_callee(call).as_deref() == Some("pathlib.Path")
            && call.arguments.keywords.is_empty()
        {
            let mut parts = args.iter();
            let first = match parts.next() {
                Some(part) => self.expression(part, body)?,
                None => self.string_literal_expr(".", call.range(), body),
            };
            let mut value = self.path_part(first, span, body)?;
            for part in parts {
                let given = self.expression(part, body)?;
                let next = self.path_part(given, span, body)?;
                value = self.path_operation(PyPathOp::Join, vec![value, next], span, body);
            }
            return Ok(Some(value));
        }
        let Expr::Attribute(attr) = call.func.as_ref() else {
            return Ok(None);
        };
        let op = match (attr.attr.as_str(), args) {
            ("as_posix", []) => PyPathOp::Text,
            ("is_dir", []) => PyPathOp::IsDir,
            ("is_file", []) => PyPathOp::IsFile,
            ("exists", []) => PyPathOp::Exists,
            ("resolve", []) => PyPathOp::Resolve,
            ("iterdir", []) => PyPathOp::Entries,
            ("relative_to", [_]) => PyPathOp::Relative,
            ("read_text", []) => PyPathOp::Read,
            _ => return Ok(None),
        };
        let receiver = self.expression(&attr.value, body)?;
        if !self.is_path(Self::expr_ty(body, receiver)) {
            return Ok(None);
        }
        let mut method = op;
        for keyword in &call.arguments.keywords {
            let text = match &keyword.value {
                Expr::StringLiteral(s) => Some(s.value.to_str()),
                _ => None,
            };
            match (
                op,
                keyword
                    .arg
                    .as_ref()
                    .map(ruff_python_ast::Identifier::as_str),
                text,
            ) {
                (PyPathOp::Read, Some("encoding"), Some("utf-8" | "utf8"))
                | (PyPathOp::Read, Some("errors"), Some("strict")) => {}
                (PyPathOp::Read, Some("errors"), Some("replace")) => method = PyPathOp::ReadLossy,
                _ => return Ok(None),
            }
        }
        let mut operands = vec![receiver];
        if let [arg] = args {
            let value = self.expression(arg, body)?;
            operands.push(self.path_part(value, span, body)?);
        }
        Ok(Some(self.path_operation(method, operands, span, body)))
    }
}
