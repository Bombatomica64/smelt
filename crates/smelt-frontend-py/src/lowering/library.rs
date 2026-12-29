// Python's standard library by table: a use of a function, method or attribute
// that `smelt_stdlib::py_library` has a row for.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// A row's signature is Python text. It is parsed as the declaration it is, the
// call's arguments are bound to its parameters by Python's rules, and each is
// read at the type its annotation says. Nothing here knows a function by name.

/// What a signature's annotation asks of an argument besides a type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LibraryParameter {
    /// A value of the annotation's type.
    Value,
    /// A text or a path, passed as it is.
    Path,
    /// A name of UTF-8 or `None`, written in the call and not passed.
    Utf8,
    /// A mode of `open`, written in the call: of a text or of a binary file.
    Mode {
        /// Whether the file is binary.
        is_binary: bool,
    },
    /// The same, passed as the program writes it, which the file shows.
    Utf8Label,
    /// The texts and paths of a call that spreads a list of them, passed as
    /// one list.
    StarredPaths,
    /// Any value, not passed.
    Unused,
}

impl LibraryParameter {
    /// What `annotation` asks.
    fn of(annotation: &Expr) -> Self {
        match annotation {
            Expr::Name(name) => match name.id.as_str() {
                "StrPath" => Self::Path,
                "Utf8" => Self::Utf8,
                "Utf8Label" => Self::Utf8Label,
                "OpenTextMode" => Self::Mode { is_binary: false },
                "OpenBinaryMode" => Self::Mode { is_binary: true },
                "StarredPaths" => Self::StarredPaths,
                "Unused" => Self::Unused,
                _ => Self::Value,
            },
            _ => Self::Value,
        }
    }

    /// Whether the overload is one for `argument`, which only a written value
    /// can tell.
    fn takes(self, argument: &Expr) -> bool {
        match self {
            Self::Value | Self::Path | Self::StarredPaths | Self::Unused => true,
            Self::Utf8 | Self::Utf8Label => match argument {
                Expr::NoneLiteral(_) => true,
                Expr::StringLiteral(text) => matches!(text.value.to_str().to_ascii_lowercase().replace('_', "-").as_str(), "utf-8" | "utf8"),
                _ => false,
            },
            Self::Mode { is_binary } => matches!(argument, Expr::StringLiteral(text) if is_open_mode(text.value.to_str(), is_binary)),
        }
    }
}

/// Whether `mode` is one `open` takes, of a binary or of a text file.
fn is_open_mode(mode: &str, is_binary: bool) -> bool {
    let count = |letter: char| mode.chars().filter(|given| *given == letter).count();
    let once = |letters: &str| letters.chars().map(count).sum::<usize>();
    mode.chars().all(|letter| "rwxabt+".contains(letter)) && once("rwxa") == 1 && count('+') <= 1 && count('b') == usize::from(is_binary) && count('t') <= usize::from(!is_binary)
}

/// A call's argument for one parameter of a row.
struct LibraryArgument<'a> {
    /// What the parameter asks.
    asks: LibraryParameter,
    /// Its annotation.
    annotation: Expr,
    /// The value, written in the call or the parameter's default.
    value: std::borrow::Cow<'a, Expr>,
}

/// The row that takes a call, with the call's arguments in the row's order.
struct LibraryCall<'a> {
    /// The function.
    function: smelt_hir::PyLibraryFunction,
    /// One for each value the call gives or leaves to a default.
    arguments: Vec<LibraryArgument<'a>>,
    /// The annotation of the answer.
    answer: Expr,
}

/// The declaration a signature is of.
fn library_declaration(signature: &str) -> Option<StmtFunctionDef> {
    let parsed = ruff_python_parser::parse_module(&format!("def f{signature}: ...")).ok()?;
    match parsed.into_syntax().body.into_iter().next() {
        Some(Stmt::FunctionDef(function)) => Some(function),
        _ => None,
    }
}

impl<'a> LibraryCall<'a> {
    /// `function` called with `given`, when its signature takes them. A bound
    /// receiver is no argument.
    fn bind(function: smelt_hir::PyLibraryFunction, given: &'a ruff_python_ast::Arguments) -> Option<Self> {
        let declared = library_declaration(function.row().signature)?;
        let parameters = *declared.parameters;
        let is_bound = parameters.posonlyargs.iter().chain(&parameters.args).next().is_some_and(|first| first.name() == "self");
        let positional: Vec<_> = parameters.posonlyargs.iter().map(|parameter| (parameter, false)).chain(parameters.args.iter().map(|parameter| (parameter, true))).skip(usize::from(is_bound)).collect();
        let mut written = given.args.iter();
        let mut named: Vec<&ruff_python_ast::Keyword> = given.keywords.iter().collect();
        let mut arguments = Vec::new();
        let mut take_named = |name: &str| {
            let at = named.iter().position(|keyword| keyword.arg.as_ref().is_some_and(|given_name| given_name == name))?;
            Some(&named.remove(at).value)
        };
        let keyword_only = parameters.kwonlyargs.iter().map(|parameter| (parameter, true, false));
        let packed = parameters.vararg.as_deref();
        for (parameter, takes_name, takes_place) in positional.into_iter().map(|(parameter, takes_name)| (parameter, takes_name, true)).chain(keyword_only) {
            let placed = if takes_place { written.next() } else { None };
            let value = match placed.or_else(|| if takes_name { take_named(parameter.name().as_str()) } else { None }) {
                Some(value) if value.is_starred_expr() => return None,
                Some(value) => std::borrow::Cow::Borrowed(value),
                None => std::borrow::Cow::Owned(parameter.default.as_deref()?.clone()),
            };
            let annotation = parameter.parameter.annotation.as_deref()?.clone();
            let asks = LibraryParameter::of(&annotation);
            if !asks.takes(&value) {
                return None;
            }
            arguments.push(LibraryArgument { asks, annotation, value });
        }
        if let Some(annotation) = packed.and_then(|parameter| parameter.annotation.as_deref())
            && LibraryParameter::of(annotation) == LibraryParameter::StarredPaths
        {
            let spread = ruff_python_ast::ExprList { elts: written.by_ref().cloned().collect(), ctx: ruff_python_ast::ExprContext::Load, range: given.range, node_index: ruff_python_ast::AtomicNodeIndex::default() };
            arguments.push(LibraryArgument { asks: LibraryParameter::StarredPaths, annotation: annotation.clone(), value: std::borrow::Cow::Owned(Expr::List(spread)) });
        }
        for value in written {
            let annotation = packed?.annotation.as_deref()?.clone();
            if value.is_starred_expr() {
                return None;
            }
            arguments.push(LibraryArgument { asks: LibraryParameter::of(&annotation), annotation, value: std::borrow::Cow::Borrowed(value) });
        }
        named.is_empty().then_some(())?;
        Some(Self { function, arguments, answer: *declared.returns? })
    }
}

impl ModuleBuilder<'_> {
    /// The type of an instance of a library class.
    fn library_class_type(&mut self, class: &smelt_stdlib::PyLibraryClassRow) -> TypeId {
        let name = self.intern_synthesized_name(class.symbol);
        self.intern_type(Type::Class { name, args: Vec::new() })
    }

    /// The library class `ty` is.
    fn library_class_of(&self, ty: TypeId) -> Option<&'static smelt_stdlib::PyLibraryClassRow> {
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(ty) else {
            return None;
        };
        smelt_stdlib::py_library_class_of_symbol(self.ctx.krate.symbols.get(*name)?)
    }

    /// The library class a written name denotes: `Path` where the module
    /// imports it, or a class a checker's spelling names and the program does
    /// not (`TextIOWrapper`).
    fn library_class_named(&self, written: &Expr) -> Option<&'static smelt_stdlib::PyLibraryClassRow> {
        if let Some(qualified) = self.qualified_reference(written) {
            return smelt_stdlib::py_library_class_named(&qualified);
        }
        let Expr::Name(identifier) = written else { return None };
        let name = identifier.id.as_str();
        // Module globals are typed before the item table has the program's
        // classes. Their declarations already reserve those names.
        if self.program_binds_name(name) || self.module_classes.contains_key(name)
            || self.type_aliases.contains_key(name) || self.function_type_params.iter().any(|param| param == name)
        {
            return None;
        }
        smelt_stdlib::py_library_class_spelled(name)
    }

    /// The type an annotation gives when it names a library class. What a
    /// checker says of the buffer inside a file is not kept.
    fn library_class_annotation(&mut self, annotation: &Expr) -> Option<TypeId> {
        let written = match annotation {
            Expr::Subscript(sub) => &sub.value,
            _ => annotation,
        };
        let class = self.library_class_named(written)?;
        Some(self.library_class_type(class))
    }

    /// The type an annotation of a row's signature says. The names in it are
    /// the library's, whatever the program calls its own.
    fn library_type(&mut self, annotation: &Expr) -> Option<TypeId> {
        match annotation {
            Expr::NoneLiteral(_) => Some(self.intern_type(Type::UNDEFINED)),
            Expr::Name(name) => match name.id.as_str() {
                "str" | "StrPath" | "OpenTextMode" | "OpenBinaryMode" | "Utf8" | "Utf8Label" => Some(self.intern_type(Type::PyStr)),
                "int" => Some(self.intern_type(Type::PyInt)),
                "bool" => Some(self.intern_type(Type::Bool)),
                "float" => Some(self.intern_type(Type::Float)),
                "object" => Some(self.python_value(smelt_hir::ErasureReason::SourceUnknown, Span::new(self.file_id, 0, 0), "object")),
                spelled => {
                    let class = smelt_stdlib::py_library_class_spelled(spelled)?;
                    Some(self.library_class_type(class))
                }
            },
            Expr::BinOp(union) => {
                let members = vec![self.library_type(&union.left)?, self.library_type(&union.right)?];
                self.union_from_types(members, Span::new(self.file_id, 0, 0)).ok()
            }
            Expr::Subscript(sub) => {
                let Expr::Name(container) = sub.value.as_ref() else { return None };
                let parts: Vec<&Expr> = match sub.slice.as_ref() {
                    Expr::Tuple(tuple) => tuple.elts.iter().collect(),
                    part => vec![part],
                };
                let is_any_length = parts.last().is_some_and(|part| part.is_ellipsis_literal_expr());
                let types = parts.into_iter().filter(|part| !part.is_ellipsis_literal_expr()).map(|part| self.library_type(part)).collect::<Option<Vec<_>>>()?;
                match (container.id.as_str(), types.as_slice()) {
                    ("list", [item]) => Some(self.intern_type(Type::List(*item))),
                    ("dict", [key, value]) => Some(self.intern_type(Type::Dict(*key, *value))),
                    ("tuple", [item]) if is_any_length => Some(self.any_length_tuple(*item)),
                    ("tuple", _) => Some(self.intern_type(Type::Tuple(types))),
                    ("Iterator", [item]) => {
                        let none = self.intern_type(Type::UNDEFINED);
                        Some(self.intern_type(Type::Generator { is_async: false, yield_ty: *item, return_ty: none, next_ty: none }))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The qualified name of the library function `callee` denotes by its own
    /// name, when the table has it: `pathlib.Path`, `open`.
    fn library_function_name(&self, callee: &Expr) -> Option<String> {
        let qualified = match callee {
            Expr::Name(name) if !self.program_binds_name(name.id.as_str()) => format!("builtins.{}", name.id),
            Expr::Attribute(member) => {
                if let Expr::Name(owner) = member.value.as_ref()
                    && !self.program_binds_name(owner.id.as_str())
                {
                    let name = format!("builtins.{}.{}", owner.id, member.attr);
                    let is_class_method = smelt_stdlib::py_library_functions(&name)
                        .any(|function| function.row().kind == smelt_stdlib::PyLibraryKind::ClassMethod);
                    return is_class_method.then_some(name);
                }
                self.qualified_reference(callee)?
            }
            _ => self.qualified_reference(callee)?,
        };
        let named = smelt_stdlib::py_library_class_named(&qualified).map_or(qualified, |class| class.name.to_owned());
        let is_mapped = smelt_stdlib::py_library_functions(&named).any(|function| function.row().kind != smelt_stdlib::PyLibraryKind::ClassAttribute);
        is_mapped.then_some(named)
    }

    /// Read a class attribute by its imported binding, including module aliases.
    fn library_class_attribute(&self, expr: &Expr) -> Option<smelt_hir::PyLibraryFunction> {
        let name = self.qualified_reference(expr)?;
        smelt_stdlib::py_library_functions(&name).find(|function| function.row().kind == smelt_stdlib::PyLibraryKind::ClassAttribute)
    }

    /// The rows of the member `name` of a library class.
    fn library_members(class: &smelt_stdlib::PyLibraryClassRow, name: &str) -> impl Iterator<Item = smelt_hir::PyLibraryFunction> {
        let qualified = format!("{}.{name}", class.name);
        smelt_stdlib::py_library_functions(&qualified).collect::<Vec<_>>().into_iter()
    }

    /// The type the method `name` of the library class `ty` answers.
    fn library_answer(&mut self, ty: TypeId, name: &str) -> Option<TypeId> {
        let function = Self::library_members(self.library_class_of(ty)?, name).next()?;
        self.library_type(library_declaration(function.row().signature)?.returns.as_deref()?)
    }

    /// Whether `ty` is a library class with the method `name`.
    fn has_library_method(&self, ty: TypeId, name: &str) -> bool {
        self.library_class_of(ty).is_some_and(|class| Self::library_members(class, name).next().is_some())
    }

    /// The type `expr` has when it is a use of the library whose answer has one
    /// type, before it is lowered. A method of one is then not taken for a
    /// `str`'s of the same name.
    fn library_static_type(&mut self, expr: &Expr, body: &Body) -> Option<TypeId> {
        let functions: Vec<_> = match expr {
            Expr::BytesLiteral(_) => return Some(self.library_class_type(smelt_stdlib::PyLibraryClass::Bytes.row())),
            Expr::Call(call) => {
                if let Some(name) = self.library_function_name(&call.func) {
                    smelt_stdlib::py_library_functions(&name).collect()
                } else {
                    let Expr::Attribute(method) = call.func.as_ref() else { return None };
                    let owner = self.static_receiver_type(&method.value, body)?;
                    Self::library_members(self.library_class_of(owner)?, method.attr.as_str()).collect()
                }
            }
            Expr::Attribute(attribute) => {
                if let Some(function) = self.library_class_attribute(expr) {
                    return self.library_type(library_declaration(function.row().signature)?.returns.as_deref()?);
                }
                let owner = self.static_receiver_type(&attribute.value, body)?;
                Self::library_members(self.library_class_of(owner)?, attribute.attr.as_str()).collect()
            }
            Expr::BinOp(operation) => {
                let method = operation.op.dunder();
                let left = self.static_receiver_type(&operation.left, body).and_then(|ty| self.library_class_of(ty)).map(|class| Self::library_members(class, method).collect::<Vec<_>>());
                if let Some(rows) = left.filter(|rows| !rows.is_empty()) {
                    rows
                } else {
                    let right = self.static_receiver_type(&operation.right, body)?;
                    Self::library_members(self.library_class_of(right)?, operation.op.reflected_dunder()).collect()
                }
            }
            _ => return None,
        };
        let answers: Vec<TypeId> = functions
            .iter()
            .filter(|function| !matches!(expr, Expr::Call(call) if LibraryCall::bind(**function, &call.arguments).is_none()))
            .filter_map(|function| self.library_type(library_declaration(function.row().signature)?.returns.as_deref()?))
            .collect();
        answers.first().copied()
    }

    /// A call of a function, class or method of the library.
    fn library_call_expression(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if let Some(name) = self.library_function_name(&call.func) {
            let functions: Vec<_> = smelt_stdlib::py_library_functions(&name).collect();
            return self.library_call(&functions, None, call, body).map(Some);
        }
        let Expr::Attribute(method) = call.func.as_ref() else {
            return Ok(None);
        };
        let owner = self.static_receiver_type(&method.value, body).or_else(|| Self::is_text_expression(&method.value).then(|| self.intern_type(Type::PyStr)));
        if owner.is_some_and(|ty| self.ctx.krate.types.get(ty) == Some(&Type::PyStr)) {
            let rows: Vec<_> = smelt_stdlib::py_library_functions(&format!("builtins.str.{}", method.attr)).collect();
            if rows.is_empty() {
                return Ok(None);
            }
            let text = self.expression(&method.value, body)?;
            return self.library_call(&rows, Some(text), call, body).map(Some);
        }
        if owner.and_then(|ty| self.library_class_of(ty)).is_none() {
            return Ok(None);
        }
        let receiver = self.expression(&method.value, body)?;
        self.library_method_call(receiver, method, call, body)
    }

    /// The call of the method `method` of `receiver`, when it is an instance of
    /// a library class.
    fn library_method_call(&mut self, receiver: smelt_hir::ExprId, method: &ruff_python_ast::ExprAttribute, call: &ruff_python_ast::ExprCall, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(class) = self.library_class_of(Self::expr_ty(body, receiver)) else {
            return Ok(None);
        };
        let functions: Vec<_> = Self::library_members(class, method.attr.as_str()).collect();
        if functions.is_empty() {
            return Err(self.no_library_member(class, &method.attr, call.range()));
        }
        self.library_call(&functions, Some(receiver), call, body).map(Some)
    }

    /// Whether `expr` is written as a text: `"a"`, `f"{x}"`.
    fn is_text_expression(expr: &Expr) -> bool {
        matches!(expr, Expr::StringLiteral(_) | Expr::FString(_))
    }

    /// The refusal of a member no row has.
    fn no_library_member(&self, class: &smelt_stdlib::PyLibraryClassRow, name: &ruff_python_ast::Identifier, range: TextRange) -> SmeltError {
        SmeltError::unsupported(self.span(range), format!("`{}.{name}` is not supported: Smelt has no mapping for this library API", class.name))
    }

    /// The call of the first of `functions` that takes the arguments of `call`.
    fn library_call(&mut self, functions: &[smelt_hir::PyLibraryFunction], receiver: Option<smelt_hir::ExprId>, call: &ruff_python_ast::ExprCall, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(call.range());
        let Some(bound) = functions.iter().find_map(|function| LibraryCall::bind(*function, &call.arguments)) else {
            let name = functions.first().map_or("", |function| function.row().name);
            return Err(SmeltError::unsupported(span, format!("this call of `{name}` is not supported: Smelt has no mapping for the arguments it passes")));
        };
        let answer = bound.answer.clone();
        let function = bound.function;
        // The arguments run in the order the call writes them, which keywords
        // may change.
        let block = body.push_block(span);
        let mut is_held = false;
        let written = |value: &Expr| value.range().start();
        let is_borrowed = |argument: &LibraryArgument<'_>| matches!(argument.value, std::borrow::Cow::Borrowed(_));
        let starts: Vec<_> = bound.arguments.iter().filter(|argument| is_borrowed(argument)).map(|argument| written(&argument.value)).collect();
        let mut args: Vec<Option<smelt_hir::ExprId>> = vec![None; bound.arguments.len()];
        let mut order: Vec<usize> = (0..bound.arguments.len()).collect();
        if !starts.is_sorted() {
            order.sort_by_key(|&at| bound.arguments.get(at).filter(|argument| is_borrowed(argument)).map(|argument| written(&argument.value)));
        }
        let receiver_first = match receiver {
            Some(value) if !starts.is_sorted() => {
                is_held = true;
                let ty = Self::expr_ty(body, value);
                let local = self.bind_temporary(value, span, body, block);
                Some(body.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span }))
            }
            other => other,
        };
        for at in order {
            let Some(argument) = bound.arguments.get(at) else { continue };
            let Some(mut value) = self.library_argument(argument, body)? else { continue };
            if !starts.is_sorted() && is_borrowed(argument) {
                is_held = true;
                let ty = Self::expr_ty(body, value);
                let local = self.bind_temporary(value, span, body, block);
                value = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span });
            }
            if let Some(slot) = args.get_mut(at) {
                *slot = Some(value);
            }
        }
        let operands = receiver_first.into_iter().chain(args.into_iter().flatten()).collect();
        let answered = self.library_op(function, operands, &answer, span, body)?;
        Self::block_result(is_held.then_some(block), answered, body)
    }

    /// The operation that calls `function`.
    #[expect(clippy::too_many_arguments, reason = "the operation and its lowering position")]
    fn library_op(&mut self, function: smelt_hir::PyLibraryFunction, args: Vec<smelt_hir::ExprId>, answer: &Expr, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let ty = self.library_type(answer).ok_or_else(|| SmeltError::unsupported(span, format!("internal error: the answer of `{}` has no type", function.row().name)))?;
        if function.calls_back() {
            self.program_code_ran();
        }
        Ok(body.push_expr(HirExpr { kind: ExprKind::PyLibraryCall { function, args }, ty, span }))
    }

    /// The operand a call passes for `argument`, or `None` when it passes none.
    fn library_argument(&mut self, argument: &LibraryArgument<'_>, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let span = self.span(argument.value.range());
        if matches!(argument.asks, LibraryParameter::Utf8 | LibraryParameter::Unused) {
            return Ok(None);
        }
        if argument.asks == LibraryParameter::StarredPaths {
            return self.spread_paths(&argument.value, body).map(Some);
        }
        let ty = self.library_type(&argument.annotation).ok_or_else(|| SmeltError::unsupported(span, "internal error: a library parameter has no type"))?;
        if argument.asks == LibraryParameter::Utf8Label && argument.value.is_none_literal_expr() {
            return Ok(Some(body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::String("UTF-8".to_owned())), ty, span })));
        }
        if argument.asks == LibraryParameter::Path {
            let value = self.expression(&argument.value, body)?;
            return self.path_argument(value, span, body).map(Some);
        }
        let value = self.expression_with_hint(&argument.value, body, Some(ty))?;
        self.read_at_type(value, ty, body)?
            .ok_or_else(|| SmeltError::unsupported(span, "this argument does not have the type the library's function takes"))
            .map(Some)
    }

    /// `spread`, a list of texts and paths, as a list of one of the two.
    fn spread_paths(&mut self, spread: &Expr, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        const TEXTS: &str = "[str(__smelt_part) for __smelt_part in __smelt_parts]";
        let (range, span) = (spread.range(), self.span(spread.range()));
        let parts = self.expression(spread, body)?;
        let item = match self.ctx.krate.types.get(Self::expr_ty(body, parts)) {
            Some(Type::List(item)) => *item,
            _ => return Err(SmeltError::unsupported(span, "the paths a call spreads must be a list")),
        };
        let is_path = self.library_class_of(item).is_some_and(|class| class.class == smelt_stdlib::PyLibraryClass::Path);
        if is_path || self.ctx.krate.types.get(item) == Some(&Type::PyStr) {
            return Ok(parts);
        }
        let statements = Self::template_statements(TEXTS, range, span)?;
        let [Stmt::Expr(texts)] = statements.as_slice() else {
            return Err(SmeltError::unsupported(span, "internal error: a list of texts is one expression"));
        };
        let block = body.push_block(span);
        let listed = self.with_block_scope(|this| {
            let local = this.bind_temporary(parts, span, body, block);
            this.scope.locals.insert("__smelt_parts".to_owned(), local);
            this.expression(&texts.value, body)
        })?;
        Self::block_result(Some(block), listed, body)
    }

    /// `value` where the library takes a text or a path: as it is when it is
    /// one of them, and the text `os.fspath` answers for any other.
    fn path_argument(&mut self, given: smelt_hir::ExprId, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let value = self.member_text(given, body);
        let ty = Self::expr_ty(body, value);
        // What it holds says which of the two it is.
        if self.is_python_value(ty) {
            let members = vec![self.intern_type(Type::PyStr), self.library_class_type(smelt_stdlib::PyLibraryClass::Path.row())];
            let either = self.union_from_types(members, span)?;
            if let Some(read) = self.read_at_type(value, either, body)? {
                return self.path_argument(read, span, body);
            }
        }
        let is_text_or_path = |this: &Self, member: TypeId| matches!(this.ctx.krate.types.get(member), Some(Type::PyStr)) || this.library_class_of(member).is_some_and(|class| class.class == smelt_stdlib::PyLibraryClass::Path);
        if is_text_or_path(self, ty) {
            return Ok(value);
        }
        if let Some(Type::Union(members)) = self.ctx.krate.types.get(ty)
            && members.iter().all(|member| is_text_or_path(self, *member))
        {
            return self.python_text_expr(value, false, span, body);
        }
        if self.class_method_dispatch(ty, "__fspath__").is_some() {
            return self.protocol_method_expr(ProtocolMethodCall { receiver: value, method: "__fspath__".to_owned(), args: Vec::new() }, body);
        }
        let text = self.intern_type(Type::PyStr);
        self.read_at_type(value, text, body)?.ok_or_else(|| SmeltError::unsupported(span, "a path must be a `str` or a `Path`"))
    }

    /// The attribute `attr` of `receiver`, an instance of a library class.
    fn library_attribute(&mut self, receiver: smelt_hir::ExprId, attr: &ruff_python_ast::ExprAttribute, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(class) = self.library_class_of(Self::expr_ty(body, receiver)) else {
            return Ok(None);
        };
        let property = Self::library_members(class, attr.attr.as_str()).find(|function| function.row().kind == smelt_stdlib::PyLibraryKind::Property);
        let Some(function) = property else {
            return Err(self.no_library_member(class, &attr.attr, attr.range));
        };
        self.library_method_op(function, vec![receiver], self.span(attr.range), body).map(Some)
    }

    /// The call of a method that takes `args` as they are, the receiver first.
    fn library_method_op(&mut self, function: smelt_hir::PyLibraryFunction, args: Vec<smelt_hir::ExprId>, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let returns = library_declaration(function.row().signature).and_then(|declared| declared.returns);
        let answer = returns.ok_or_else(|| SmeltError::unsupported(span, "internal error: a library signature does not parse"))?;
        self.library_op(function, args, &answer, span, body)
    }

    /// `receiver.method()`, for a method Python calls by itself (`__iter__`).
    fn library_special_method(&mut self, receiver: smelt_hir::ExprId, method: &str, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(class) = self.library_class_of(Self::expr_ty(body, receiver)) else {
            return Ok(None);
        };
        let Some(function) = Self::library_members(class, method).next() else {
            return Ok(None);
        };
        let span = Self::expr_span(body, receiver);
        self.library_method_op(function, vec![receiver], span, body).map(Some)
    }

    /// `value` as the one argument the method `function` takes, or `None` when
    /// it takes no value of that type.
    fn library_operand(&mut self, function: smelt_hir::PyLibraryFunction, value: smelt_hir::ExprId, span: Span, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let declared = library_declaration(function.row().signature).and_then(|declared| declared.parameters.iter_non_variadic_params().nth(1).and_then(|parameter| parameter.parameter.annotation.as_deref().cloned()));
        let Some(annotation) = declared else { return Ok(None) };
        if LibraryParameter::of(&annotation) == LibraryParameter::Path {
            return self.path_argument(value, span, body).map(Some);
        }
        let ty = self.library_type(&annotation).ok_or_else(|| SmeltError::unsupported(span, "internal error: a library parameter has no type"))?;
        self.read_at_type(value, ty, body)
    }

    /// `receiver.method(argument)`, for a method Python calls by itself
    /// (`__contains__`), of a value already lowered.
    #[expect(clippy::too_many_arguments, reason = "the call and its lowering position")]
    fn library_method_of(&mut self, receiver: smelt_hir::ExprId, method: &str, argument: smelt_hir::ExprId, span: Span, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(class) = self.library_class_of(Self::expr_ty(body, receiver)) else {
            return Ok(None);
        };
        let Some(function) = Self::library_members(class, method).next() else {
            return Ok(None);
        };
        let Some(operand) = self.library_operand(function, argument, span, body)? else {
            return Ok(None);
        };
        self.library_method_op(function, vec![receiver, operand], span, body).map(Some)
    }

    /// `left op right` where one of the two is an instance of a library class
    /// with the operator.
    #[expect(clippy::too_many_arguments, reason = "the operation and its lowering position")]
    fn library_operator(&mut self, op: Operator, left: smelt_hir::ExprId, right: smelt_hir::ExprId, span: Span, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        for (receiver, other, method) in [(left, right, op.dunder()), (right, left, op.reflected_dunder())] {
            let Some(class) = self.library_class_of(Self::expr_ty(body, receiver)) else {
                continue;
            };
            let Some(function) = Self::library_members(class, method).next() else {
                continue;
            };
            let Some(operand) = self.library_operand(function, other, span, body)? else { continue };
            if receiver == left {
                return self.library_method_op(function, vec![receiver, operand], span, body).map(Some);
            }
            // The left operand runs first.
            let block = body.push_block(span);
            let held_ty = Self::expr_ty(body, operand);
            let local = self.bind_temporary(operand, span, body, block);
            let held = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty: held_ty, span });
            let answer = self.library_method_op(function, vec![receiver, held], span, body)?;
            return Self::block_result(Some(block), answer, body).map(Some);
        }
        Ok(None)
    }
}
