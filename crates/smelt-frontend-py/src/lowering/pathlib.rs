// Native pathlib operations. Only the imported class and its instances
// participate, so user classes can define the same methods.
use smelt_hir::PyPathOp;

impl ModuleBuilder<'_> {
    /// Intern the class that the Rust backend represents as `PathBuf`.
    fn path_type(&mut self) -> TypeId {
        let name = self.intern_synthesized_name(smelt_stdlib::PY_PATH_CLASS_NAME);
        self.intern_type(Type::Class {
            name,
            args: Vec::new(),
        })
    }

    /// Recognize a native path by its reserved class symbol.
    fn is_path(&self, ty: TypeId) -> bool {
        matches!(self.ctx.krate.types.get(ty), Some(Type::Class { name, .. })
            if self.ctx.krate.symbols.get(*name) == Some(smelt_stdlib::PY_PATH_CLASS_NAME))
    }

    /// The checker reports the original class name even after an aliased
    /// import. Follow the initializer so a user class named Path stays distinct.
    fn path_initializer(&self, expr: &Expr, known: &impl Fn(&str) -> bool) -> bool {
        match expr {
            Expr::Name(name) => known(name.id.as_str()),
            Expr::Call(call) => {
                self.qualified_callee(call).as_deref() == Some("pathlib.Path")
                    || matches!(call.func.as_ref(), Expr::Attribute(attr)
                        if matches!(attr.attr.as_str(), "resolve" | "relative_to")
                            && self.path_initializer(&attr.value, known))
            }
            Expr::Attribute(attr) if attr.attr.as_str() == "parent" => {
                self.path_initializer(&attr.value, known)
            }
            Expr::BinOp(binary) if binary.op == Operator::Div => {
                self.path_initializer(&binary.left, known)
                    || self.path_initializer(&binary.right, known)
            }
            _ => false,
        }
    }

    /// Assign the Python result type for a native filesystem operation.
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
            PyPathOp::FileRead
            | PyPathOp::Text
            | PyPathOp::Name
            | PyPathOp::Read
            | PyPathOp::ReadLossy => self.intern_type(Type::PyStr),
            PyPathOp::IsDir | PyPathOp::IsFile | PyPathOp::Exists => self.intern_type(Type::Bool),
            PyPathOp::Open => self.text_file_type(),
            PyPathOp::ReadBytes => self.bytes_type(),
            PyPathOp::FileWrite | PyPathOp::Write | PyPathOp::WriteBytes => {
                self.intern_type(Type::PyInt)
            }
            PyPathOp::Close | PyPathOp::Mkdir { .. } | PyPathOp::Unlink => {
                self.intern_type(Type::UNDEFINED)
            }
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

    /// Accept a path unchanged or construct one from a string component.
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
        // A JSON field is dynamically typed. Check the string boundary
        // before passing the component to the native path constructor.
        let text = self.intern_type(Type::PyStr);
        let component = self.at_dynamic_slot(value, text, body)?;
        if Self::expr_ty(body, component) != text {
            return Err(SmeltError::unsupported(
                span,
                "a path component must be a string or path",
            ));
        }
        Ok(self.path_operation(PyPathOp::New, vec![component], span, body))
    }

    /// Lower imported path constructors and methods on path instances.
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
            ("read_bytes", []) => PyPathOp::ReadBytes,
            ("write_bytes", [_]) => PyPathOp::WriteBytes,
            ("write_text", [_]) => PyPathOp::Write,
            ("unlink", []) => PyPathOp::Unlink,
            ("mkdir", []) => PyPathOp::Mkdir {
                parents: false,
                exist_ok: false,
            },
            _ => return Ok(None),
        };
        let receiver = self.expression(&attr.value, body)?;
        if !self.is_path(Self::expr_ty(body, receiver)) {
            return Ok(None);
        }
        let mut method = op;
        for keyword in &call.arguments.keywords {
            if let PyPathOp::Mkdir { parents, exist_ok } = &mut method {
                let Expr::BooleanLiteral(flag) = &keyword.value else {
                    return Ok(None);
                };
                match keyword
                    .arg
                    .as_ref()
                    .map(ruff_python_ast::Identifier::as_str)
                {
                    Some("parents") => *parents = flag.value,
                    Some("exist_ok") => *exist_ok = flag.value,
                    _ => return Ok(None),
                }
                continue;
            }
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
                (PyPathOp::Read | PyPathOp::Write, Some("encoding"), Some("utf-8" | "utf8"))
                | (PyPathOp::Read, Some("errors"), Some("strict")) => {}
                (PyPathOp::Read, Some("errors"), Some("replace")) => method = PyPathOp::ReadLossy,
                _ => return Ok(None),
            }
        }
        let mut operands = vec![receiver];
        if let [arg] = args {
            let value = self.expression(arg, body)?;
            if op == PyPathOp::WriteBytes {
                if Self::expr_ty(body, value) != self.bytes_type() {
                    return Ok(None);
                }
                operands.push(value);
            } else if op == PyPathOp::Write {
                if !matches!(
                    self.ctx.krate.types.get(Self::expr_ty(body, value)),
                    Some(Type::PyStr)
                ) {
                    return Ok(None);
                }
                operands.push(value);
            } else {
                operands.push(self.path_part(value, span, body)?);
            }
        }
        Ok(Some(self.path_operation(method, operands, span, body)))
    }
}

impl ModuleBuilder<'_> {
    /// A shared open file, distinct from its path.
    fn text_file_type(&mut self) -> TypeId {
        let name = self.intern_synthesized_name(smelt_stdlib::PY_TEXT_FILE_CLASS_NAME);
        self.intern_type(Type::Class {
            name,
            args: Vec::new(),
        })
    }

    /// Open text streams and dispatch operations on their handles.
    fn text_file_call(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let span = self.span(call.range());
        let args = call.arguments.args.as_ref();
        if matches!(call.func.as_ref(), Expr::Name(name) if name.id.as_str() == "open")
            && !self.program_binds_name("open")
        {
            let [path_expr, rest @ ..] = args else {
                return Ok(None);
            };
            let mut mode_arg = match rest {
                [] => None,
                [mode] => Some(mode),
                _ => return Ok(None),
            };
            for keyword in &call.arguments.keywords {
                match keyword
                    .arg
                    .as_ref()
                    .map(ruff_python_ast::Identifier::as_str)
                {
                    Some("encoding")
                        if matches!(&keyword.value, Expr::StringLiteral(s)
                        if matches!(s.value.to_str(), "utf-8" | "utf8")) => {}
                    Some("mode") if mode_arg.is_none() => mode_arg = Some(&keyword.value),
                    _ => return Ok(None),
                }
            }
            let mode = match mode_arg {
                None => "r",
                Some(Expr::StringLiteral(s)) => s.value.to_str(),
                _ => return Ok(None),
            };
            if !matches!(mode, "r" | "rt" | "w" | "wt" | "a" | "at" | "x" | "xt") {
                return Ok(None);
            }
            let given = self.expression(path_expr, body)?;
            let path = self.path_part(given, span, body)?;
            let flag = self.string_literal_expr(mode, call.range(), body);
            return Ok(Some(self.path_operation(
                PyPathOp::Open,
                vec![path, flag],
                span,
                body,
            )));
        }
        let Expr::Attribute(attr) = call.func.as_ref() else {
            return Ok(None);
        };
        let op = match (attr.attr.as_str(), args) {
            ("read", []) => PyPathOp::FileRead,
            ("write", [_]) => PyPathOp::FileWrite,
            ("close", []) => PyPathOp::Close,
            _ => return Ok(None),
        };
        if !call.arguments.keywords.is_empty()
            || self.static_receiver_type(&attr.value, body) != Some(self.text_file_type())
        {
            return Ok(None);
        }
        let mut operands = vec![self.expression(&attr.value, body)?];
        if let [text] = args {
            let value = self.expression(text, body)?;
            self.require_string_exprs(&[value], body, call.range())?;
            operands.push(value);
        }
        Ok(Some(self.path_operation(op, operands, span, body)))
    }
}
