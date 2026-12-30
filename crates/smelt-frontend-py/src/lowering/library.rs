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
    /// A text or a pattern, passed as the pattern.
    Pattern,
    /// The flags the pattern of the call is made with, not passed.
    PatternFlags,
    /// A group that takes part in every match, by its number or its name.
    TakenGroup {
        /// Whether it is a name.
        is_name: bool,
    },
    /// A written `0`, not passed.
    WholeMatch,
    /// A written `None`, not passed.
    Absent,
    /// One of the values its annotation writes, not passed.
    Written,
    /// A text, or a list of texts and paths.
    Command,
    /// A value of one of the types a trait of the runtime takes, as it is.
    AsGiven,
    /// A text, a path or `None`, passed as the text or `None`.
    OptionalPath,
    /// Any value, not passed.
    Unused,
}

/// Whether a signature says that a call answers the path it was given.
fn is_given_path(annotation: &Expr) -> bool {
    matches!(annotation, Expr::Name(name) if name.id.as_str() == "GivenPath")
}

impl LibraryParameter {
    /// What `annotation` asks.
    fn of(annotation: &Expr) -> Self {
        match annotation {
            Expr::Name(name) => match name.id.as_str() {
                "StrPath" | "GivenPath" => Self::Path,
                "Utf8" => Self::Utf8,
                "Utf8Label" => Self::Utf8Label,
                "OpenTextMode" => Self::Mode { is_binary: false },
                "OpenBinaryMode" => Self::Mode { is_binary: true },
                "StarredPaths" => Self::StarredPaths,
                "CompiledPattern" | "TakenGroupsPattern" => Self::Pattern,
                "TakenNumber" | "TakenName" => Self::TakenGroup { is_name: name.id.as_str() == "TakenName" },
                "PatternFlags" => Self::PatternFlags,
                "WholeMatch" => Self::WholeMatch,
                "Unused" => Self::Unused,
                "Command" => Self::Command,
                "Stream" | "Seconds" => Self::AsGiven,
                _ => Self::Value,
            },
            Expr::NoneLiteral(_) => Self::Absent,
            Expr::Subscript(sub) if matches!(sub.value.as_ref(), Expr::Name(name) if name.id.as_str() == "Literal") => Self::Written,
            Expr::BinOp(union) if Self::of(&union.left) == Self::Path => Self::OptionalPath,
            _ => Self::Value,
        }
    }

    /// Whether the overload is one for `argument`, which only a written value
    /// can tell.
    fn takes(self, annotation: &Expr, argument: &Expr, groups: Option<&PatternGroups>) -> bool {
        match self {
            Self::Written => {
                let Expr::Subscript(literal) = annotation else { return false };
                let values = match literal.slice.as_ref() {
                    Expr::Tuple(several) => several.elts.as_slice(),
                    value => std::slice::from_ref(value),
                };
                let written = |value: &Expr| ruff_python_ast::comparable::ComparableExpr::from(value) == ruff_python_ast::comparable::ComparableExpr::from(argument);
                values.iter().any(written)
            }
            Self::Command | Self::AsGiven | Self::OptionalPath | Self::Value | Self::Path | Self::StarredPaths | Self::Pattern | Self::PatternFlags | Self::Unused => true,
            Self::WholeMatch => matches!(argument, Expr::NumberLiteral(number) if matches!(&number.value, Number::Int(value) if value.as_u8() == Some(0))),
            Self::TakenGroup { is_name } => argument.is_string_literal_expr() == is_name && ModuleBuilder::is_group_taken(groups, argument),
            Self::Absent => argument.is_none_literal_expr(),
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
    /// receiver is no argument. `groups` are those of the call's pattern.
    fn bind(function: smelt_hir::PyLibraryFunction, given: &'a ruff_python_ast::Arguments, groups: Option<&PatternGroups>) -> Option<Self> {
        let signature = function.row().signature;
        if function.row().needs_taken_groups() && !groups.is_some_and(|known| known.always.iter().all(|always| *always)) {
            return None;
        }
        let declared = library_declaration(&signature.replace("GroupTexts", &ModuleBuilder::group_texts(groups)))?;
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
            if !asks.takes(&annotation, &value, groups) {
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
        let options = if class.class.holds_options() { self.options_type() } else { None };
        self.intern_type(Type::Class { name, args: options.into_iter().collect() })
    }

    /// The type of a finished process whose streams are `stream`.
    fn completed_type(&mut self, stream: TypeId) -> TypeId {
        let name = self.intern_synthesized_name(smelt_stdlib::PyLibraryClass::Completed.row().symbol);
        self.intern_type(Type::Class { name, args: vec![stream] })
    }

    /// The type of the record `argparse` stores the module's options in.
    fn options_type(&mut self) -> Option<TypeId> {
        let record = self.options_record.clone()?;
        self.name_annotation(&record, TextRange::default()).ok()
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
        // What a checker calls the options: the module's record of them.
        if matches!(written, Expr::Name(name) if name.id.as_str() == "Namespace" && !self.program_binds_name("Namespace")) {
            return self.options_type();
        }
        let class = self.library_class_named(written)?;
        if class.class == smelt_stdlib::PyLibraryClass::Completed {
            let Expr::Subscript(sub) = annotation else { return None };
            return self.library_type(&sub.slice).map(|stream| self.completed_type(stream));
        }
        Some(self.library_class_type(class))
    }

    /// The type an annotation of a row's signature says. The names in it are
    /// the library's, whatever the program calls its own.
    fn library_type(&mut self, annotation: &Expr) -> Option<TypeId> {
        match annotation {
            Expr::NoneLiteral(_) => Some(self.intern_type(Type::UNDEFINED)),
            Expr::Name(name) => match name.id.as_str() {
                "str" | "StrPath" | "GivenPath" | "OpenTextMode" | "OpenBinaryMode" | "Utf8" | "Utf8Label" | "TakenName" | "HelpFormat" => Some(self.intern_type(Type::PyStr)),
                "int" | "TakenNumber" => Some(self.intern_type(Type::PyInt)),
                "bool" => Some(self.intern_type(Type::Bool)),
                "float" => Some(self.intern_type(Type::Float)),
                "Options" => self.options_type(),
                "BaseException" => Some(self.py_exception_type()),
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
                if container.id.as_str() == "Callable"
                    && let Expr::Tuple(shape) = sub.slice.as_ref()
                    && let [Expr::List(taken), returned] = shape.elts.as_slice()
                {
                    let params = taken.elts.iter().map(|param| self.library_type(param)).collect::<Option<Vec<_>>>()?;
                    let return_ty = self.library_type(returned)?;
                    return Some(self.intern_type(Type::Function(FunctionType::new(params, return_ty))));
                }
                let parts: Vec<&Expr> = match sub.slice.as_ref() {
                    Expr::Tuple(tuple) => tuple.elts.iter().collect(),
                    part => vec![part],
                };
                let is_any_length = parts.last().is_some_and(|part| part.is_ellipsis_literal_expr());
                let types = parts.into_iter().filter(|part| !part.is_ellipsis_literal_expr()).map(|part| self.library_type(part)).collect::<Option<Vec<_>>>()?;
                match (container.id.as_str(), types.as_slice()) {
                    ("list", [item]) => Some(self.intern_type(Type::List(*item))),
                    ("set", [item]) => Some(self.intern_type(Type::Set(*item))),
                    ("CompletedProcess", [stream]) => Some(self.completed_type(*stream)),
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

    /// The rows of the member `name` of the library class `ty` that are for a
    /// receiver of that type, as the annotation of `self` says.
    fn library_members_of(&mut self, ty: TypeId, name: &str) -> Vec<smelt_hir::PyLibraryFunction> {
        let Some(class) = self.library_class_of(ty) else { return Vec::new() };
        let mut rows: Vec<_> = Self::library_members(class, name).collect();
        rows.retain(|function| {
            let receiver = library_declaration(function.row().signature).and_then(|declared| declared.parameters.iter_non_variadic_params().next().and_then(|first| first.parameter.annotation.as_deref().cloned()));
            receiver.is_none_or(|annotation| self.library_type(&annotation) == Some(ty))
        });
        rows
    }

    /// The type the method `name` of the library class `ty` answers.
    fn library_answer(&mut self, ty: TypeId, name: &str) -> Option<TypeId> {
        let function = self.library_members_of(ty, name).into_iter().next()?;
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
        if let Expr::Subscript(sub) = expr {
            return self.library_static_type(&Expr::Call(Self::item_call(sub)), body);
        }
        let variable = self.qualified_reference(expr).and_then(|name| smelt_stdlib::py_library_variable(&name));
        if let Some(known) = variable {
            return self.library_type(library_declaration(known.row().signature)?.returns.as_deref()?);
        }
        let functions: Vec<_> = match expr {
            Expr::BytesLiteral(_) => return Some(self.library_class_type(smelt_stdlib::PyLibraryClass::Bytes.row())),
            // The JSON encoder accepts heterogeneous inputs, but its result
            // is always text, including when a method is chained directly.
            Expr::Call(call) if self.stdlib_call_rule(call) == Some(smelt_stdlib::RuleId::PyJsonDumps) => {
                return Some(self.intern_type(Type::PyStr));
            }
            Expr::Call(call) => {
                if let Some(name) = self.library_function_name(&call.func) {
                    smelt_stdlib::py_library_functions(&name).collect()
                } else {
                    let Expr::Attribute(method) = call.func.as_ref() else { return None };
                    let owner = self.static_receiver_type(&method.value, body)?;
                    self.library_members_of(owner, method.attr.as_str())
                }
            }
            Expr::Attribute(attribute) => {
                if let Some(function) = self.library_class_attribute(expr) {
                    return self.library_type(library_declaration(function.row().signature)?.returns.as_deref()?);
                }
                let owner = self.static_receiver_type(&attribute.value, body)?;
                self.library_members_of(owner, attribute.attr.as_str())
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
        if let Expr::Call(call) = expr {
            let groups = self.call_pattern_groups(&functions, call).ok().flatten();
            let bound = self.library_overload(&functions, call, groups.as_ref(), body)?;
            return self.library_type(&bound.answer);
        }
        functions.iter().find_map(|function| self.library_type(library_declaration(function.row().signature)?.returns.as_deref()?))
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
        if owner.is_some_and(|ty| ty == self.py_exception_type()) {
            let kind = smelt_stdlib::PyLibraryKind::Method;
            let rows: Vec<_> = if let Expr::Name(name) = method.value.as_ref()
                && let Some(local) = self.scope.locals.get(name.id.as_str())
                && let Some(class) = self.scope.caught_library_classes.get(local)
            {
                smelt_stdlib::py_library_functions(&format!("{class}.{}", method.attr))
                    .filter(|function| function.row().kind == kind)
                    .collect()
            } else {
                smelt_stdlib::py_library_exception_members(method.attr.as_str(), kind).collect()
            };
            if !rows.is_empty() {
                let receiver = self.expression(&method.value, body)?;
                return self.library_call(&rows, Some(receiver), call, body).map(Some);
            }
        }
        let primitive = match owner.and_then(|ty| self.ctx.krate.types.get(ty)) {
            Some(Type::PyStr) => Some("str"),
            Some(Type::PyInt) => Some("int"),
            None if matches!(method.value.as_ref(), Expr::NumberLiteral(number) if matches!(number.value, Number::Int(_))) => Some("int"),
            _ => None,
        };
        if let Some(name) = primitive {
            let rows: Vec<_> = smelt_stdlib::py_library_functions(&format!("builtins.{name}.{}", method.attr))
                .filter(|function| function.row().kind == smelt_stdlib::PyLibraryKind::Method)
                .collect();
            if rows.is_empty() {
                return Ok(None);
            }
            let receiver = self.expression(&method.value, body)?;
            return self.library_call(&rows, Some(receiver), call, body).map(Some);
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
            if class.name == "argparse.ArgumentParser"
                && method.attr.as_str() == "add_argument"
                && let Some(argument) = crate::command_line::refused_argument(call)
            {
                return Err(self.no_library_argument("argparse.ArgumentParser.add_argument", argument, call.range()));
            }
            return Err(self.no_library_member(class, &method.attr, call.range()));
        }
        self.library_call(&functions, Some(receiver), call, body).map(Some)
    }

    /// `owner[index]` as the call of the method it runs.
    fn item_call(sub: &ruff_python_ast::ExprSubscript) -> ruff_python_ast::ExprCall {
        let method = ruff_python_ast::ExprAttribute {
            node_index: ruff_python_ast::AtomicNodeIndex::default(),
            range: sub.range,
            value: sub.value.clone(),
            attr: ruff_python_ast::Identifier::new("__getitem__", sub.range),
            ctx: ruff_python_ast::ExprContext::Load,
        };
        let arguments = ruff_python_ast::Arguments { range: sub.slice.range(), node_index: ruff_python_ast::AtomicNodeIndex::default(), args: std::iter::once(sub.slice.as_ref().clone()).collect(), keywords: std::iter::empty().collect() };
        ruff_python_ast::ExprCall { node_index: ruff_python_ast::AtomicNodeIndex::default(), range_start: sub.range.start(), func: Box::new(Expr::Attribute(method)), arguments }
    }

    /// The item `sub` reads of `owner`, when it is an instance of a library
    /// class whose items are read so.
    fn library_item(&mut self, owner: smelt_hir::ExprId, sub: &ruff_python_ast::ExprSubscript, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(class) = self.library_class_of(Self::expr_ty(body, owner)) else { return Ok(None) };
        let functions: Vec<_> = Self::library_members(class, "__getitem__").collect();
        if functions.is_empty() {
            return Ok(None);
        }
        self.library_call(&functions, Some(owner), &Self::item_call(sub), body).map(Some)
    }

    /// Whether `expr` is written as a text: `"a"`, `f"{x}"`.
    fn is_text_expression(expr: &Expr) -> bool {
        matches!(expr, Expr::StringLiteral(_) | Expr::FString(_))
    }

    /// The refusal of a member no row has.
    fn no_library_member(&self, class: &smelt_stdlib::PyLibraryClassRow, name: &ruff_python_ast::Identifier, range: TextRange) -> SmeltError {
        SmeltError::unsupported(self.span(range), format!("`{}.{name}` is not supported: Smelt has no mapping for this library API", class.name))
    }

    /// The first keyword of `call` that no row of `functions` has a parameter for.
    fn unmapped_argument<'a>(functions: &[smelt_hir::PyLibraryFunction], call: &'a ruff_python_ast::ExprCall) -> Option<&'a str> {
        let declared: Vec<_> = functions.iter().filter_map(|function| library_declaration(function.row().signature)).collect();
        let is_mapped = |name: &str| declared.iter().any(|function| function.parameters.iter_non_variadic_params().any(|parameter| parameter.name() == name));
        let written = call.arguments.keywords.iter().filter_map(|keyword| keyword.arg.as_ref());
        written.map(ruff_python_ast::Identifier::as_str).find(|name| !is_mapped(name))
    }

    /// The refusal of a call for one of its arguments.
    fn no_library_argument(&self, function: &str, argument: &str, range: TextRange) -> SmeltError {
        SmeltError::unsupported(self.span(range), format!("the argument `{argument}` of `{function}` is not supported: Smelt has no mapping for it"))
    }

    /// The call of the first of `functions` that takes the arguments of `call`.
    fn library_call(&mut self, functions: &[smelt_hir::PyLibraryFunction], receiver: Option<smelt_hir::ExprId>, call: &ruff_python_ast::ExprCall, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(call.range());
        let groups = self.call_pattern_groups(functions, call)?;
        let Some(bound) = self.library_overload(functions, call, groups.as_ref(), body) else {
            let name = functions.first().map_or("", |function| function.row().name);
            if let Some(argument) = Self::unmapped_argument(functions, call) {
                return Err(self.no_library_argument(name, argument, call.range()));
            }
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
            let lowered = match argument.asks {
                LibraryParameter::Pattern => {
                    let flags = bound.arguments.iter().find(|other| other.asks == LibraryParameter::PatternFlags).filter(|other| is_borrowed(other));
                    let given = self.expression(&argument.value, body)?;
                    Some(self.compiled_pattern(given, flags.map(|written| written.value.as_ref()), span, body)?)
                }
                _ => self.library_argument(argument, body)?,
            };
            let Some(mut value) = lowered else { continue };
            // A written text is passed as it is, which a slot that may hold `None`
            // does not take.
            let optional = self.library_type(&argument.annotation).filter(|ty| argument.value.is_string_literal_expr() && matches!(self.ctx.krate.types.get(*ty), Some(Type::Optional(..))));
            if optional.is_some() || (!starts.is_sorted() && is_borrowed(argument)) {
                is_held = true;
                let ty = optional.unwrap_or_else(|| Self::expr_ty(body, value));
                let local = body.push_local(self.synthetic_local("__smelt_operand", ty, false, span));
                let pat = body.push_pattern(HirPattern::Binding(local));
                body.push_stmt_to_block(block, HirStmt::Let { pat, ty, value: Some(value) });
                value = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span });
            }
            if let Some(slot) = args.get_mut(at) {
                *slot = Some(value);
            }
        }
        let returned = bound.arguments.iter().zip(&args).find(|(argument, _)| is_given_path(&argument.annotation)).and_then(|(_, value)| *value).filter(|_| is_given_path(&answer)).map(|value| Self::expr_ty(body, value));
        let operands = receiver_first.into_iter().chain(args.into_iter().flatten()).collect();
        let answered = match returned {
            Some(ty) => body.push_expr(HirExpr { kind: ExprKind::PyLibraryCall { function, args: operands }, ty, span }),
            None => self.library_op(function, operands, &answer, span, body)?,
        };
        Self::block_result(is_held.then_some(block), answered, body)
    }

    /// The first of `functions` that takes the arguments of `call`: by how many
    /// there are and how they are written, then by the types known of them.
    fn library_overload<'a>(&mut self, functions: &[smelt_hir::PyLibraryFunction], call: &'a ruff_python_ast::ExprCall, groups: Option<&PatternGroups>, body: &Body) -> Option<LibraryCall<'a>> {
        let mut bound: Vec<_> = functions.iter().filter_map(|function| LibraryCall::bind(*function, &call.arguments, groups)).collect();
        let fits = |this: &mut Self, way: &LibraryCall<'_>| way.arguments.iter().all(|argument| this.may_be_for_parameter(argument, body));
        let at = if bound.len() > 1 { bound.iter().position(|way| fits(self, way)).unwrap_or(0) } else { 0 };
        (at < bound.len()).then(|| bound.swap_remove(at))
    }

    /// Whether what is known of an argument before it is lowered lets it be one
    /// for its parameter.
    fn may_be_for_parameter(&mut self, argument: &LibraryArgument<'_>, body: &Body) -> bool {
        if argument.asks != LibraryParameter::Value {
            return true;
        }
        let Some(wanted) = self.library_type(&argument.annotation) else { return true };
        let wants_function = matches!(self.ctx.krate.types.get(wanted), Some(Type::Function(_)));
        let value = argument.value.as_ref();
        // A mapping and a sequence can have the same call syntax. Resolve
        // their overloads without evaluating a nested library call twice.
        if matches!(self.ctx.krate.types.get(wanted), Some(Type::Dict(..) | Type::List(_))) {
            let wants_dict = matches!(self.ctx.krate.types.get(wanted), Some(Type::Dict(..)));
            match value {
                Expr::Dict(_) | Expr::DictComp(_) => return wants_dict,
                Expr::List(_) | Expr::ListComp(_) => return !wants_dict,
                _ => {}
            }
            let actual = self.static_receiver_type(value, body).or_else(|| self.library_static_type(value, body));
            match actual.and_then(|ty| self.ctx.krate.types.get(ty)) {
                Some(Type::Dict(..)) => return wants_dict,
                Some(Type::List(_)) => return !wants_dict,
                _ => {}
            }
        }
        let known = match value {
            Expr::Lambda(_) => return wants_function,
            Expr::StringLiteral(_) | Expr::FString(_) => Some(Type::PyStr),
            Expr::NumberLiteral(_) => Some(Type::PyInt),
            _ => {
                let actual = self.static_receiver_type(value, body);
                if matches!(self.ctx.krate.types.get(wanted), Some(Type::PyStr))
                    && actual.and_then(|ty| self.library_class_of(ty)).is_some_and(|class| class.class == smelt_stdlib::PyLibraryClass::Bytes)
                {
                    return false;
                }
                actual.and_then(|ty| self.ctx.krate.types.get(ty).cloned())
            }
        };
        match known {
            Some(Type::Function(_)) => wants_function,
            Some(ty @ (Type::PyStr | Type::PyInt)) => self.ctx.krate.types.get(wanted) == Some(&ty),
            Some(_) => true,
            // A name with no type of its own is a function's or a method's.
            None if matches!(value, Expr::Name(_) | Expr::Attribute(_)) => wants_function || !self.denotes_function(value),
            None => !wants_function,
        }
    }

    /// Whether `expr` names a function of the module or of an import.
    fn denotes_function(&self, expr: &Expr) -> bool {
        match expr {
            Expr::Name(name) => self.items.get(name.id.as_str()).is_some_and(|item| matches!(self.item_ref(*item), Item::Function(_))),
            _ => false,
        }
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
        if matches!(argument.asks, LibraryParameter::Utf8 | LibraryParameter::PatternFlags | LibraryParameter::WholeMatch | LibraryParameter::Absent | LibraryParameter::Written | LibraryParameter::Unused) {
            return Ok(None);
        }
        match argument.asks {
            LibraryParameter::StarredPaths => return self.spread_paths(&argument.value, body).map(Some),
            LibraryParameter::Command => return self.command_argument(&argument.value, body).map(Some),
            LibraryParameter::AsGiven if argument.value.is_none_literal_expr() => {
                let ty = self.intern_type(Type::Bool);
                return Ok(Some(body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Bool(false)), ty, span })));
            }
            LibraryParameter::AsGiven => return self.expression(&argument.value, body).map(Some),
            LibraryParameter::OptionalPath if !argument.value.is_none_literal_expr() => return self.optional_path(&argument.value, body).map(Some),
            _ => {}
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
        if self.is_python_value(ty) {
            return self.at_dynamic_slot(value, ty, body).map(Some);
        }
        if let Some(read) = self.read_at_type(value, ty, body)? {
            return Ok(Some(read));
        }
        // The function makes a list of a tuple itself.
        let given = Self::expr_ty(body, value);
        let held = match self.ctx.krate.types.get(given) {
            Some(Type::Optional(held, _)) => *held,
            _ => given,
        };
        let is_tuple = matches!(self.ctx.krate.types.get(held), Some(Type::Tuple(_))) || self.any_length_item(held).is_some();
        let source = match (is_tuple, held == given) {
            (true, true) => Some("list(__smelt_given)"),
            (true, false) => Some("None if __smelt_given is None else list(__smelt_given)"),
            (false, _) => None,
        };
        let listed = source.map(|written| self.template_value(written, None, value, argument.value.range(), body)).transpose()?;
        listed
            .map_or(Ok(None), |list| self.read_at_type(list, ty, body))?
            .ok_or_else(|| SmeltError::unsupported(span, "this argument does not have the type the library's function takes"))
            .map(Some)
    }

    /// `command` where the library takes a text or a list of texts and paths. A
    /// list that holds both keeps each as it is, which an error shows.
    fn command_argument(&mut self, command: &Expr, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let given = self.expression(command, body)?;
        let is_word = |this: &Self, item: TypeId| this.ctx.krate.types.get(item) == Some(&Type::PyStr) || this.library_class_of(item).is_some_and(|class| class.class == smelt_stdlib::PyLibraryClass::Path);
        let is_known = match self.ctx.krate.types.get(Self::expr_ty(body, given)) {
            Some(Type::PyStr) => true,
            Some(Type::List(item)) => is_word(self, *item) || self.is_python_value(*item),
            _ => false,
        };
        if is_known {
            return Ok(given);
        }
        let item = self.python_value(smelt_hir::ErasureReason::SourceUnknown, self.span(command.range()), "object");
        let words = self.intern_type(Type::List(item));
        self.template_value("[__smelt_word for __smelt_word in __smelt_given]", Some(words), given, command.range(), body)
    }

    /// `path`, a text, a path or `None`, as the text or `None`.
    fn optional_path(&mut self, path: &Expr, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let given = self.expression(path, body)?;
        let members = vec![self.intern_type(Type::PyStr), self.intern_type(Type::UNDEFINED)];
        let text = self.union_from_types(members, self.span(path.range()))?;
        let given_ty = Self::expr_ty(body, given);
        let is_text = given_ty == text || self.ctx.krate.types.get(given_ty) == Some(&Type::PyStr);
        let may_be_none = matches!(self.ctx.krate.types.get(given_ty), Some(Type::Union(_) | Type::Optional(..))) || self.is_python_value(given_ty);
        let read = if is_text {
            given
        } else {
            let source = if may_be_none { "None if __smelt_given is None else str(__smelt_given)" } else { "str(__smelt_given)" };
            self.template_value(source, Some(text), given, path.range(), body)?
        };
        self.read_at_type(read, text, body)?.ok_or_else(|| SmeltError::unsupported(self.span(path.range()), "a path must be a `str` or a `Path`"))
    }

    /// `spread`, a list of texts and paths, as a list of one of the two.
    fn spread_paths(&mut self, spread: &Expr, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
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
        self.template_value("[str(__smelt_part) for __smelt_part in __smelt_given]", None, parts, range, body)
    }

    /// The value of the expression `source`, in which `__smelt_given` is `given`.
    #[expect(clippy::too_many_arguments, reason = "the template and its lowering position")]
    fn template_value(&mut self, source: &str, hint: Option<TypeId>, given: smelt_hir::ExprId, range: TextRange, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        self.template_value_of(source, hint, &[("__smelt_given", given)], range, body)
    }

    /// The value of the expression `source`, in which each name of `given` is
    /// its value, computed once and in this order.
    #[expect(clippy::too_many_arguments, reason = "the template and its lowering position")]
    fn template_value_of(&mut self, source: &str, hint: Option<TypeId>, given: &[(&str, smelt_hir::ExprId)], range: TextRange, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(range);
        let statements = Self::template_statements(source, range, span)?;
        let [Stmt::Expr(written)] = statements.as_slice() else {
            return Err(SmeltError::unsupported(span, "internal error: the template is one expression"));
        };
        let block = body.push_block(span);
        let value = self.with_block_scope(|this| {
            for (name, value) in given {
                let local = this.bind_temporary(*value, span, body, block);
                this.scope.locals.insert((*name).to_owned(), local);
            }
            this.expression_with_hint(&written.value, body, hint)
        })?;
        Self::block_result(Some(block), value, body)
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
        let property = self.library_members_of(Self::expr_ty(body, receiver), attr.attr.as_str()).into_iter().find(|function| function.row().kind == smelt_stdlib::PyLibraryKind::Property);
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
