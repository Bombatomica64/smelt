// Python exceptions: exception classes, `raise`, and `try`/`except`.
//
// A raised exception crosses the error channel as one HIR type, the reserved
// `PY_EXCEPTION_CLASS_NAME` class, which codegen renders as the runtime's
// `SmeltPyException`: the chain an `except` clause matches (the class's own
// name, then each base up to `BaseException`), and either the constructor
// arguments of a builtin exception (`ExprKind::PyExceptionNew`) or the instance
// of a user exception class (`ExprKind::PyExceptionFromInstance`).
//
// A user exception class is an ordinary class item: fields, methods and
// overriding lower as for any class. Its topmost program class (the *exception
// root*, whose base is a builtin exception class) has no HIR base and gets the
// members `BaseException` contributes: the `args` field and default `__str__`
// / `__repr__` methods. An `except` clause naming only user classes binds the
// caught instance at their nearest common class (`ExprKind::PyExceptionInstance`).
// See `docs/design/python-exceptions.md`.

/// The chain of the builtin exception class `name`: its own name, then each
/// base up to `BaseException` (`smelt_stdlib::py_exceptions`).
fn builtin_exception_chain(name: &str) -> Option<Vec<String>> {
    smelt_stdlib::py_exceptions::builtin_exception_chain(name)
        .map(|chain| chain.into_iter().map(ToOwned::to_owned).collect())
}

/// How instances of one user exception class are constructed
/// (`docs/design/python-exceptions.md` §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ExceptionConstructor {
    /// Whether `args` still holds the constructor's positional arguments when
    /// construction ends (`BaseException.__new__` stored them and no
    /// `BaseException.__init__` call overwrote them). Such a class's
    /// constructor takes them packed as a leading hidden parameter.
    keeps_args: bool,
    /// Whether the class or a program base defines `__init__`; without one
    /// every constructor argument goes to `args` only.
    has_init: bool,
}

/// The `__init__` a class statement defines itself.
fn own_init(class: &StmtClassDef) -> Option<&StmtFunctionDef> {
    class.body.iter().find_map(|stmt| match stmt {
        Stmt::FunctionDef(function) if function.name.as_str() == "__init__" => Some(function),
        _ => None,
    })
}

/// The classes `body` declares with those in their bodies, each by its
/// qualified name and in the order Python makes them: `Outer.Inner` before
/// `Outer`. `outer` is the name of the class whose body it is.
fn classes_by_path<'a>(body: &'a [Stmt], outer: &str) -> Vec<(String, &'a StmtClassDef)> {
    let mut found = Vec::new();
    for class in body.iter().filter_map(Stmt::as_class_def_stmt) {
        let name = if outer.is_empty() { class.name.to_string() } else { format!("{outer}.{}", class.name) };
        found.extend(classes_by_path(&class.body, &name));
        found.push((name, class));
    }
    found
}

/// Whether `stmt` is the expression statement `super().__init__(...)`.
fn is_super_init_statement(stmt: &Stmt) -> bool {
    matches!(stmt, Stmt::Expr(expr) if matches!(
        expr.value.as_ref(),
        Expr::Call(call) if ModuleBuilder::super_receiver_method(call) == Some("__init__")
    ))
}

/// Whether `stmt` reads or writes an attribute named `args` anywhere in it.
fn mentions_args_attribute(stmt: &Stmt) -> bool {
    /// Finds an `.args` attribute.
    struct Finder(bool);
    impl<'a> ruff_python_ast::visitor::Visitor<'a> for Finder {
        fn visit_expr(&mut self, expr: &'a Expr) {
            if let Expr::Attribute(attribute) = expr
                && attribute.attr.as_str() == "args"
            {
                self.0 = true;
            }
            ruff_python_ast::visitor::walk_expr(self, expr);
        }
    }
    let mut finder = Finder(false);
    ruff_python_ast::visitor::Visitor::visit_stmt(&mut finder, stmt);
    finder.0
}

/// The lowered `except` clauses of a `try`.
#[derive(Debug, Default)]
struct Handlers {
    /// The local that holds the caught exception.
    catch_binding: Option<smelt_hir::LocalId>,
    /// The block that runs the clause of its class.
    catch_body: Option<smelt_hir::BlockId>,
    /// What holds at the end of each clause that goes on, if one does.
    end: Option<Facts>,
}

impl ModuleBuilder<'_> {
    /// Record every top-level class of `module` that derives from an exception
    /// class, builtin or one recorded before it, with its chain, and how each
    /// is constructed.
    ///
    /// Runs before any body is lowered, so a function may construct or catch
    /// a class defined after it, as Python allows.
    fn collect_exception_classes(&mut self, module: &ModModule) {
        let module_names: HashSet<&str> = module
            .body
            .iter()
            .filter_map(|stmt| match stmt {
                Stmt::ClassDef(class) => Some(class.name.as_str()),
                Stmt::FunctionDef(function) => Some(function.name.as_str()),
                _ => None,
            })
            .collect();
        let mut statements: HashMap<String, &StmtClassDef> = HashMap::new();
        for (name, class) in classes_by_path(&module.body, "") {
            let [base_expr] = class.arguments.as_deref().map_or_else(<&[Expr]>::default, |arguments| arguments.args.as_ref()) else {
                continue;
            };
            let Some(base) = dotted_name(base_expr) else {
                continue;
            };
            // A bare name in a class body is one of that body first.
            let sibling = name.rsplit_once('.').and_then(|(outer, _)| self.exception_classes.get(&format!("{outer}.{base}")));
            let found = sibling.or_else(|| self.exception_classes.get(&base)).cloned().or_else(|| {
                (!module_names.contains(base.as_str()) && !self.import_aliases.contains_key(&base))
                    .then(|| builtin_exception_chain(&base))
                    .flatten()
            });
            if let Some(base_chain) = found {
                let mut chain = vec![name.clone()];
                chain.extend(base_chain);
                self.exception_classes.insert(name.clone(), chain);
                statements.insert(name, class);
            }
        }
        let names: Vec<String> = statements.keys().cloned().collect();
        for name in names {
            let constructor = ExceptionConstructor {
                keeps_args: self.exception_keeps_args(&name, &statements),
                has_init: Self::chain_defines_init(&self.exception_classes[&name], &statements),
            };
            self.exception_constructors.insert(name, constructor);
        }
    }

    /// Whether constructing the user exception class `name` leaves its
    /// constructor's positional arguments in `args`: its effective `__init__`
    /// (its own or the nearest program base's) does not call
    /// `super().__init__(...)` as a top-level statement before mentioning
    /// `args`, or that call reaches a program base that keeps them. A class with
    /// no `__init__` in its program chain keeps them (`BaseException.__init__`
    /// stores its arguments).
    fn exception_keeps_args(&self, name: &str, statements: &HashMap<String, &StmtClassDef>) -> bool {
        let Some(chain) = self.exception_classes.get(name) else {
            return true;
        };
        for (index, class_name) in chain.iter().enumerate() {
            let Some(class) = statements.get(class_name) else {
                return true;
            };
            let Some(init) = own_init(class) else {
                continue;
            };
            for stmt in &init.body {
                if is_super_init_statement(stmt) {
                    // The call reaches the parent's effective `__init__`, or
                    // `BaseException.__init__` (which overwrites `args`) when
                    // no program class above defines one.
                    let above = chain.get(index..).and_then(|rest| rest.get(1..)).unwrap_or_default();
                    return match above.first() {
                        Some(parent) if Self::chain_defines_init(above, statements) => {
                            self.exception_keeps_args(parent, statements)
                        }
                        _ => false,
                    };
                }
                if mentions_args_attribute(stmt) {
                    return true;
                }
            }
            return true;
        }
        true
    }

    /// Whether a program class of `chain` (a class's own name and its bases,
    /// in order) defines `__init__`.
    fn chain_defines_init(chain: &[String], statements: &HashMap<String, &StmtClassDef>) -> bool {
        chain.iter().map_while(|class| statements.get(class)).any(|class| own_init(class).is_some())
    }

    /// Whether `super().__init__(...)` in a method of `class_name` reaches
    /// `BaseException.__init__`: the class is an exception root, or no program
    /// base above it defines `__init__`.
    fn super_init_reaches_base_exception(&self, class_name: &str) -> bool {
        self.is_exception_root(class_name)
            || self.exception_classes.get(class_name).is_some_and(|chain| {
                chain
                    .get(1)
                    .and_then(|parent| self.exception_constructors.get(parent))
                    .is_some_and(|parent| !parent.has_init)
            })
    }

    /// Whether `name` is an exception root: a user exception class whose base
    /// is a builtin exception class.
    fn is_exception_root(&self, name: &str) -> bool {
        self.exception_classes
            .get(name)
            .and_then(|chain| chain.get(1))
            .is_some_and(|parent| !self.exception_classes.contains_key(parent))
    }

    /// The exception root of the user exception class `name` and the builtin
    /// class it derives from.
    fn exception_root_and_builtin(&self, name: &str) -> Option<(&str, &str)> {
        let chain = self.exception_classes.get(name)?;
        let builtin = chain.iter().position(|class| !self.exception_classes.contains_key(class))?;
        let root = chain.get(builtin.checked_sub(1)?)?;
        Some((root.as_str(), chain.get(builtin)?.as_str()))
    }

    /// The type of `e.args`, the runtime's `SmeltPyExceptionArgs`.
    fn py_exception_args_type(&mut self) -> TypeId {
        let name = self.intern_synthesized_name(smelt_stdlib::PY_EXCEPTION_ARGS_CLASS_NAME);
        self.intern_type(Type::Class { name, args: vec![] })
    }

    /// The user exception class a value of type `ty` is an instance of.
    fn user_exception_class_of(&self, ty: TypeId) -> Option<Symbol> {
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(ty) else {
            return None;
        };
        let spelled = self.ctx.krate.symbols.get(*name)?;
        self.exception_classes.contains_key(spelled).then_some(*name)
    }

    /// The members an exception root gets from `BaseException`, added before
    /// its own methods are lowered so they can read them: the `args` field, its
    /// getter (which codegen's `SmeltPyExceptionObject` impl calls), and
    /// `BaseException.__str__`/`__repr__` unless the root defines its own.
    ///
    /// Returns the synthesized method items.
    fn exception_root_members(
        &mut self,
        class: &StmtClassDef,
        target: &MaterializedClassTarget<'_>,
        fields: &mut Vec<Field>,
    ) -> Result<Vec<ItemId>, SmeltError> {
        let span = target.span;
        let args_sym = self.intern_name("args");
        if fields.iter().any(|field| field.name == args_sym) {
            return Err(SmeltError::unsupported(
                span,
                format!(
                    "exception class '{}': an instance field named `args` would replace `BaseException.args`",
                    target.name
                ),
            ));
        }
        let args_ty = self.py_exception_args_type();
        let field = Field { name: args_sym, ty: args_ty, visibility: Visibility::Public, optional: false, span };
        self.class_fields.entry(target.name.to_owned()).or_default().push(field.clone());
        fields.push(field);
        let getter = self.synthesize_exception_method(target, "__smelt$args", args_ty, |_, body, receiver| {
            body.push_expr(HirExpr { kind: ExprKind::Field { receiver, field: args_sym }, ty: args_ty, span })
        });
        self.exception_args_getters.insert(target.name.to_owned(), getter);
        let mut methods = vec![getter];
        methods.extend(self.exception_context_member(target, fields));
        let str_ty = self.intern_type(Type::PyStr);
        for (name, repr) in [("__str__", false), ("__repr__", true)] {
            let defined = class
                .body
                .iter()
                .any(|stmt| matches!(stmt, Stmt::FunctionDef(function) if function.name.as_str() == name));
            if defined {
                continue;
            }
            let method = self.synthesize_exception_method(target, name, str_ty, |_, body, instance| {
                body.push_expr(HirExpr { kind: ExprKind::PyExceptionDefaultText { instance, repr }, ty: str_ty, span })
            });
            self.class_methods.entry(target.name.to_owned()).or_default().insert(name.to_owned(), method);
            methods.push(method);
        }
        Ok(methods)
    }

    /// A synthesized instance method `name(self) -> return_ty` of the class
    /// `target` returning what `value` builds from a read of `self`.
    fn synthesize_exception_method(
        &mut self,
        target: &MaterializedClassTarget<'_>,
        name: &str,
        return_ty: TypeId,
        value: impl FnOnce(&mut Self, &mut Body, smelt_hir::ExprId) -> smelt_hir::ExprId,
    ) -> ItemId {
        let span = target.span;
        let class_ty = target.ty;
        let (fn_body, self_local) = self.with_fn_scope(FnKind::Sync, |this| {
            let mut fn_body = Body::new(None, span);
            let self_local =
                fn_body.push_local(LocalDecl { name: Some(this.intern_name("self")), ty: class_ty, mutable: false, span });
            fn_body.params.push(self_local);
            let receiver = fn_body.push_expr(HirExpr { kind: ExprKind::Local(self_local), ty: class_ty, span });
            let result = value(this, &mut fn_body, receiver);
            let root = fn_body.root;
            fn_body.push_stmt_to_block(root, HirStmt::Return(Some(result)));
            (fn_body, self_local)
        });
        let body_id = self.ctx.krate.push_body(fn_body);
        let self_param = Param { name: self.intern_name("self"), local: self_local, ty: class_ty, span };
        let method_sym = if name.contains('$') { self.intern_synthesized_name(name) } else { self.intern_name(name) };
        self.ctx.krate.push_item(Item::Function(Function {
            name: method_sym,
            span,
            type_params: Vec::new(),
            params: vec![self_param],
            rest: None,
            required_params: None,
            length: None,
            return_ty,
            is_async: false,
            is_test: false,
            body: Some(body_id),
            owner: FunctionOwner::ClassMethod { class: target.symbol, method: method_sym },
        }))
    }

    /// Give the constructor `init` of an exception class that keeps its
    /// constructor arguments the leading hidden parameter `__smelt_args`, and
    /// start its body with `self.args = __smelt_args`
    /// (`docs/design/python-exceptions.md` §3).
    fn add_exception_args_param(&mut self, init: ItemId, class_ty: TypeId, span: Span) -> Result<(), SmeltError> {
        let args_ty = self.py_exception_args_type();
        let args_sym = self.intern_name("args");
        let param_sym = self.intern_synthesized_name("__smelt_args");
        let index = usize::try_from(init.0).map_err(|error| SmeltError::unsupported(span, error.to_string()))?;
        let Some(Item::Function(function)) = self.ctx.krate.items.get(index).cloned() else {
            return Err(SmeltError::unsupported(span, "internal error: exception constructor is not a function"));
        };
        let Some(body_id) = function.body else {
            return Err(SmeltError::unsupported(span, "internal error: exception constructor has no body"));
        };
        let body_index = usize::try_from(body_id.0).map_err(|error| SmeltError::unsupported(span, error.to_string()))?;
        let self_sym = self.intern_name("self");
        let Some(body) = self.ctx.krate.bodies.get_mut(body_index) else {
            return Err(SmeltError::unsupported(span, "internal error: exception constructor body is missing"));
        };
        let Some(self_local) = body
            .locals
            .iter()
            .position(|local| local.name == Some(self_sym))
            .and_then(|position| u32::try_from(position).ok())
            .map(smelt_hir::LocalId)
        else {
            return Err(SmeltError::unsupported(span, "internal error: exception constructor has no `self`"));
        };
        let param_local = body.push_local(LocalDecl { name: Some(param_sym), ty: args_ty, mutable: false, span });
        body.params.insert(0, param_local);
        let receiver = body.push_expr(HirExpr { kind: ExprKind::Local(self_local), ty: class_ty, span });
        let target = body.push_expr(HirExpr { kind: ExprKind::Field { receiver, field: args_sym }, ty: args_ty, span });
        let value = body.push_expr(HirExpr { kind: ExprKind::Local(param_local), ty: args_ty, span });
        let root = body.root;
        let stmt = body.push_stmt_to_block(root, HirStmt::Assign { target, value });
        let root_index = usize::try_from(root.0).map_err(|error| SmeltError::unsupported(span, error.to_string()))?;
        if let Some(block) = body.blocks.get_mut(root_index) {
            block.stmts.pop();
            block.stmts.insert(0, stmt);
        }
        let mut updated = function;
        updated.params.insert(0, Param { name: param_sym, local: param_local, ty: args_ty, span });
        updated.required_params = updated.required_params.map(|count| count.saturating_add(1));
        if let Some(slot) = self.ctx.krate.items.get_mut(index) {
            *slot = Item::Function(updated);
        }
        Ok(())
    }

    /// The constructor of an exception root with no `__init__`:
    /// `BaseException.__init__(*args)`, which stores its arguments, taken
    /// packed as the hidden parameter.
    fn synthesize_exception_root_init(&mut self, class_sym: Symbol, class_ty: TypeId, span: Span) -> Result<ItemId, SmeltError> {
        let init = self.synthesize_default_init(class_sym, class_ty, span)?;
        self.add_exception_args_param(init, class_ty, span)?;
        Ok(init)
    }

    /// The protocol every user exception class carries: its builtin base and
    /// its root's `args` getter.
    fn exception_class_protocol(&mut self, class_name: &str, span: Span) -> Result<Option<ClassProtocol>, SmeltError> {
        let Some((root, builtin_name)) = self
            .exception_root_and_builtin(class_name)
            .map(|(root, builtin)| (root.to_owned(), builtin.to_owned()))
        else {
            return Ok(None);
        };
        let Some(&args) = self.exception_args_getters.get(&root) else {
            return Err(SmeltError::unsupported(
                span,
                format!("exception class '{class_name}': its base class '{root}' did not lower"),
            ));
        };
        let builtin_base = self.intern_name(&builtin_name);
        let shown = self.intern_synthesized_name(&format!("{}.{class_name}", self.module_name()));
        let context = self.exception_context_getters.get(&root).copied();
        Ok(Some(ClassProtocol::PyException { builtin_base, shown, args, context }))
    }

    /// `super().__init__(args)` reaching `BaseException.__init__` (see
    /// `super_init_reaches_base_exception`), which stores `args` on the
    /// instance `receiver` (`self`, a local of type `class_ty`).
    fn exception_root_super_init(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        (self_local, class_ty): (smelt_hir::LocalId, TypeId),
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let span = self.span(call.range());
        if !call.arguments.keywords.is_empty() {
            return Err(SmeltError::unsupported(span, "`BaseException.__init__` takes no keyword arguments"));
        }
        let args = self.exception_args_values(&call.arguments.args, body)?;
        let of_os_error = self.user_exception_class_of(class_ty).is_some_and(|class| self.is_os_error_class(class));
        let args_ty = self.py_exception_args_type();
        let args_sym = self.intern_name("args");
        let packed = body.push_expr(HirExpr { kind: ExprKind::PyExceptionArgsNew { args, of_os_error }, ty: args_ty, span });
        let self_read = body.push_expr(HirExpr { kind: ExprKind::Local(self_local), ty: class_ty, span });
        let target = body.push_expr(HirExpr { kind: ExprKind::Field { receiver: self_read, field: args_sym }, ty: args_ty, span });
        body.push_stmt_to_block(block, HirStmt::Assign { target, value: packed });
        Ok(())
    }

    /// Lower the values `BaseException` keeps as `args`: each needs a Python
    /// `str` and `repr`.
    fn exception_args_values(&mut self, args: &[Expr], body: &mut Body) -> Result<Vec<smelt_hir::ExprId>, SmeltError> {
        let mut lowered = Vec::with_capacity(args.len());
        for arg in args {
            if matches!(arg, Expr::Starred(_)) {
                return Err(SmeltError::unsupported(
                    self.span(arg.range()),
                    "a starred exception constructor argument is not supported",
                ));
            }
            let given = self.expression(arg, body)?;
            let value = self.whole_tuple(given, body);
            self.require_exception_arg_text(value, arg.range(), body)?;
            lowered.push(value);
        }
        Ok(lowered)
    }

    /// Refuse a value an exception keeps in `args` when it has no Python text.
    fn require_exception_arg_text(&self, value: smelt_hir::ExprId, range: TextRange, body: &Body) -> Result<(), SmeltError> {
        if self.has_python_text(Self::expr_ty(body, value)) {
            return Ok(());
        }
        Err(SmeltError::unsupported(
            self.span(range),
            "an exception keeps this argument in `args`, so it must be a str, int, float, bool, None, an instance of a class, or a list or tuple of those",
        ))
    }

    /// `C(args)` for the user exception class `class_name`: an ordinary
    /// construction, whose constructor first takes the positional arguments
    /// packed when the class keeps them as `args` (each evaluated once).
    /// `call` is `None` for a class raised without a call.
    fn user_exception_new(
        &mut self,
        class_name: &str,
        call: Option<&ruff_python_ast::ExprCall>,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let call_args = call.map_or(&[][..], |written| &written.arguments.args);
        let Some(&item_id) = self.items.get(class_name) else {
            return Err(if self.failed_definitions.contains(class_name) {
                SmeltError::cascade(span, class_name)
            } else {
                SmeltError::unsupported(span, format!("exception class '{class_name}' is not defined here"))
            });
        };
        let Item::Class(class) = self.item_ref(item_id) else {
            return Err(SmeltError::unsupported(span, format!("'{class_name}' is not a class")));
        };
        if matches!(class.kind, ClassKind::Abstract) {
            return Err(SmeltError::unsupported(span, format!("abstract class '{class_name}' cannot be constructed")));
        }
        let class_sym = class.name;
        let init = MemberCallee { item: class.constructor, label: &format!("class '{class_name}'"), is_bound: true, receiver: None };
        let class_ty = self.intern_type(Type::Class { name: class_sym, args: vec![] });
        let constructor = self
            .exception_constructors
            .get(class_name)
            .copied()
            .unwrap_or(ExceptionConstructor { keeps_args: true, has_init: false });
        if !constructor.keeps_args {
            let args = call.map_or_else(|| Ok(Vec::new()), |written| self.member_call_args(written, init, body))?;
            return Ok(body.push_expr(HirExpr { kind: ExprKind::New { class: class_sym, args, type_args: smelt_hir::TypeArguments::NOT_ASKED }, ty: class_ty, span }));
        }
        let args_ty = self.py_exception_args_type();
        let of_os_error = self.is_os_error_class(class_sym);
        let keyword_call = call.filter(|written| !written.arguments.keywords.is_empty());
        if !constructor.has_init {
            if keyword_call.is_some() {
                return Err(SmeltError::unsupported(span, format!("{} takes no keyword arguments", init.label)));
            }
            let values = self.exception_args_values(call_args, body)?;
            let packed = body.push_expr(HirExpr { kind: ExprKind::PyExceptionArgsNew { args: values, of_os_error }, ty: args_ty, span });
            return Ok(body.push_expr(HirExpr { kind: ExprKind::New { class: class_sym, args: vec![packed], type_args: smelt_hir::TypeArguments::NOT_ASKED }, ty: class_ty, span }));
        }
        // Each argument is packed and also passed on to `__init__`: it is read
        // twice, so anything but a local is bound once to a temporary.
        let block = body.push_block(span);
        let mut packed_reads = Vec::with_capacity(call_args.len());
        let mut passed = Vec::with_capacity(call_args.len());
        // `args` keeps the positional arguments only; `__init__` takes them all.
        let mut by_parameter = keyword_call.map(|written| self.member_call_args(written, init, body)).transpose()?.unwrap_or_default().into_iter();
        let mut declared = self.parameter_types(init).into_iter();
        for arg in call_args {
            if matches!(arg, Expr::Starred(_)) {
                return Err(SmeltError::unsupported(
                    self.span(arg.range()),
                    "a starred exception constructor argument is not supported",
                ));
            }
            let value = match by_parameter.next() {
                Some(value) => value,
                None => self.expression(arg, body)?,
            };
            self.require_exception_arg_text(value, arg.range(), body)?;
            let ty = Self::expr_ty(body, value);
            let index = usize::try_from(value.0).unwrap_or(usize::MAX);
            let local = if let Some(ExprKind::Local(local)) = body.exprs.get(index).map(|expr| &expr.kind) {
                *local
            } else {
                let name = self.intern_synthesized_name("__smelt_exception_arg");
                let local = body.push_local(LocalDecl { name: Some(name), ty, mutable: false, span });
                let pat = body.push_pattern(HirPattern::Binding(local));
                body.push_stmt_to_block(block, HirStmt::Let { pat, ty, value: Some(value) });
                local
            };
            // `OSError` leaves its arguments to an `__init__` of the program.
            if !of_os_error {
                packed_reads.push(body.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span }));
            }
            let given = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span });
            passed.push(declared.next().map_or(Ok(given), |slot| self.float_at_slot(given, slot, body))?);
        }
        let packed = body.push_expr(HirExpr { kind: ExprKind::PyExceptionArgsNew { args: packed_reads, of_os_error: false }, ty: args_ty, span });
        let mut args = vec![packed];
        args.extend(passed);
        args.extend(by_parameter);
        let constructed = body.push_expr(HirExpr { kind: ExprKind::New { class: class_sym, args, type_args: smelt_hir::TypeArguments::NOT_ASKED }, ty: class_ty, span });
        let block_index = usize::try_from(block.0).map_err(|error| SmeltError::unsupported(span, error.to_string()))?;
        body.blocks[block_index].tail = Some(constructed);
        Ok(body.push_expr(HirExpr { kind: ExprKind::Block(block), ty: class_ty, span }))
    }

    /// The chain of the exception class `name` denotes here, or `None` when
    /// it denotes no exception class: a user exception class, or a builtin
    /// one the program does not shadow.
    fn exception_class_chain(&self, name: &str) -> Option<Vec<String>> {
        if self.scope.locals.contains_key(name) {
            return None;
        }
        if let Some(chain) = self.exception_classes.get(name) {
            return Some(chain.clone());
        }
        if self.program_binds_name(name) {
            return None;
        }
        builtin_exception_chain(name)
    }

    /// The chain of the exception class an expression names: `NotFound`,
    /// `Outer.Broken`, `shop.NotFound`.
    fn exception_class_denoted(&self, expr: &Expr) -> Option<Vec<String>> {
        match expr {
            _ if let Some(chain) = self.library_exception_chain(expr) => Some(chain),
            Expr::Name(name) => self.exception_class_chain(name.id.as_str()),
            other => self.exception_classes.get(&self.attribute_class(other)?).cloned(),
        }
    }

    /// The one HIR type of every Python exception value.
    fn py_exception_type(&mut self) -> TypeId {
        let name = self.intern_synthesized_name(smelt_stdlib::PY_EXCEPTION_CLASS_NAME);
        self.intern_type(Type::Class { name, args: vec![] })
    }

    /// Whether the code generator knows `ty` only occurs in a Python crate
    /// (its `is_python_only_type`): `int`, `str`, a class with `__repr__`, an
    /// exception, or a container of one. A union holding such a member gets
    /// the generated `SmeltPyRepr` impl.
    fn is_python_only_type(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::PyInt | Type::PyStr) => true,
            Some(Type::Class { .. }) => self.library_class_of(ty).is_some() || self.class_text_method(ty, true).is_some() || self.user_exception_class_of(ty).is_some(),
            Some(Type::List(item) | Type::Set(item) | Type::Optional(item, _)) => self.is_python_only_type(*item),
            Some(Type::Dict(key, value)) => self.is_python_only_type(*key) || self.is_python_only_type(*value),
            Some(Type::Tuple(items)) => items.iter().any(|item| self.is_python_only_type(*item)),
            _ => false,
        }
    }

    /// Whether the runtime writes Python's `str` and `repr` of a value of type
    /// `ty` (its `SmeltPyRepr`): a number, a string, a boolean, `None`, an
    /// exception or its `args`, and a list, tuple, set or dict of those. Such a
    /// value can be an exception constructor argument and the operand of
    /// `str()`, `repr()` and an f-string interpolation.
    fn has_python_text(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            // The type argument writes the text of a type parameter's value.
            Some(Type::PyInt | Type::Float | Type::Bool | Type::PyStr | Type::PyValue | Type::None(_) | Type::TypeParam { .. }) => true,
            Some(Type::Optional(item, _) | Type::List(item) | Type::Set(item)) => self.has_python_text(*item),
            // A union of such members writes its live member's text (the
            // emitter's `union_has_py_repr` holds the same condition).
            Some(Type::Union(union_members)) => {
                let members = union_members.clone();
                members.iter().any(|member| self.is_python_only_type(*member))
                    && members.iter().all(|member| {
                        !matches!(self.ctx.krate.types.get(*member), Some(Type::Union(_))) && self.has_python_text(*member)
                    })
            }
            // The runtime writes the `repr` of a tuple of up to six elements.
            Some(Type::Tuple(items)) => {
                items.len() <= 6 && items.iter().all(|item| self.has_python_text(*item))
            }
            Some(Type::Dict(key, value)) => self.has_python_text(*key) && self.has_python_text(*value),
            // A class instance shows its `__repr__` inside a container, or
            // what `object` writes: its class and its address.
            Some(Type::Class { args, .. }) if self.py_collection_item_type(ty).is_some() || self.is_immutable_container(ty) => {
                let items = args.clone();
                items.iter().all(|arg| self.has_python_text(*arg))
            }
            Some(Type::Class { name, .. }) if self.repr_being_written == Some(*name) => true,
            // The object held at a protocol writes it.
            Some(Type::Class { .. }) if self.is_protocol_value(ty) || self.library_class_of(ty).is_some() => true,
            Some(Type::Class { .. }) if self.class_text_method(ty, true).is_some() || self.has_object_text(ty) => true,
            Some(Type::Class { name, .. }) => matches!(
                self.ctx.krate.symbols.get(*name),
                Some(
                    smelt_stdlib::PY_EXCEPTION_CLASS_NAME
                        | smelt_stdlib::PY_EXCEPTION_ARGS_CLASS_NAME
                        | smelt_stdlib::PY_EXCEPTION_VALUE_CLASS_NAME
                )
            ),
            _ => false,
        }
    }

    /// Whether `print` asks for the text of a `ty` as `str(x)` does, instead of
    /// leaving it to the console: a class instance, a container of
    /// `collections`, and a value that is, or holds, one of a type parameter.
    fn prints_through_text(&self, ty: TypeId) -> bool {
        self.class_text_method(ty, false).is_some()
            || self.holds_protocol_value(ty)
            || self.has_object_text(ty)
            || self.py_collection_item_type(ty).is_some()
            || self.is_immutable_container(ty)
            || self.holds_type_param(ty) && self.has_python_text(ty)
    }

    /// Whether `ty` is a class of the program that leaves its `repr` to
    /// `object`. An exception class does not, nor does a dataclass, which has
    /// none only when Smelt cannot write one of its fields.
    fn has_object_text(&self, ty: TypeId) -> bool {
        let Some(&Type::Class { name, .. }) = self.ctx.krate.types.get(ty) else {
            return false;
        };
        let is_exception = self.ctx.krate.symbols.get(name).is_some_and(|class| self.exception_classes.contains_key(class));
        let has_generated_text = || {
            self.class_mro(name).into_iter().filter_map(|owner| self.class_item_named(owner)).any(|class| matches!(class.kind, ClassKind::DataclassLike { .. }))
        };
        self.class_item_named(name).is_some() && !is_exception && self.class_text_method(ty, true).is_none() && !has_generated_text()
    }

    /// Whether a value of type `ty` is, or holds, one of a type parameter.
    fn holds_type_param(&self, ty: TypeId) -> bool {
        self.ctx.krate.types.get(ty).is_some_and(|kind| {
            matches!(kind, Type::TypeParam { .. }) || kind.children().any(|child| self.holds_type_param(child))
        })
    }

    /// The method that answers `repr(x)` (`repr`) or `str(x)` for a class
    /// instance of type `ty`: `__repr__`, and for `str` the class's `__str__`
    /// or, without one, its `__repr__` (`object.__str__` calls `repr`).
    fn class_text_method(&self, ty: TypeId, repr: bool) -> Option<&'static str> {
        let candidates: &[&'static str] = if repr { &["__repr__"] } else { &["__str__", "__repr__"] };
        candidates.iter().copied().find(|method| self.class_method_dispatch(ty, method).is_some())
    }

    /// `ascii(value)`: `repr(value)` with every non-ASCII code point escaped
    /// (`\xe9`, `\u20ac`, `\U0001f600`), as `CPython` writes it for any
    /// object; also `!a` in an f-string and `%a`.
    fn python_ascii_expr(
        &mut self,
        value: smelt_hir::ExprId,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let text = self.python_text_expr(value, true, span, body)?;
        let ty = self.intern_type(Type::PyStr);
        Ok(body.push_expr(HirExpr {
            kind: ExprKind::PyStrCall { op: smelt_hir::PyStrOp::AsciiEscape, args: vec![text] },
            ty,
            span,
        }))
    }

    /// `str(value)` or `repr(value)` of a lowered value with Python text:
    /// a primitive `str()` stays the `ToString` cast every other path uses.
    fn python_text_expr(
        &mut self,
        given: smelt_hir::ExprId,
        repr: bool,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let shown = self.held(given, body);
        let value = self.whole_object(shown, body);
        let value_ty = Self::expr_ty(body, value);
        let str_ty = self.intern_type(Type::PyStr);
        if !repr && value_ty == str_ty {
            return Ok(value);
        }
        self.special_methods_ran(&[value], TEXT_METHODS, body);
        // A class instance's text is its own `__str__`/`__repr__`.
        if let Some(method) = self.class_text_method(value_ty, repr) {
            return self.protocol_method_expr(
                ProtocolMethodCall { receiver: value, method: method.to_owned(), args: Vec::new() },
                body,
            );
        }
        if !repr && matches!(self.ctx.krate.types.get(value_ty), Some(Type::Bool | Type::PyInt | Type::Float)) {
            return Ok(body.push_expr(HirExpr {
                kind: ExprKind::PrimitiveCast { op: PrimitiveCastOp::ToString, operand: value },
                ty: str_ty,
                span,
            }));
        }
        if !self.has_python_text(value_ty) {
            return Err(SmeltError::unsupported(
                span,
                "str()/repr() needs a str, int, float, bool, None, an exception, or a list, tuple, set or dict of those",
            ));
        }
        let kind = if repr { ExprKind::PyRepr { value } } else { ExprKind::PyStr { value } };
        Ok(body.push_expr(HirExpr { kind, ty: str_ty, span }))
    }

    /// An instance of the exception class whose chain is `chain`, built from
    /// the arguments of `call` (`None` for a class raised without one): a
    /// builtin exception's `SmeltPyException`, or for a user exception class an
    /// ordinary construction raised through `PyExceptionFromInstance`.
    fn exception_new_expr(
        &mut self,
        chain: &[String],
        call: Option<&ruff_python_ast::ExprCall>,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        if let Some(class) = chain.first()
            && self.exception_classes.contains_key(class)
        {
            return self.user_exception_new(&class.clone(), call, span, body);
        }
        if call.is_some_and(|written| !written.arguments.keywords.is_empty()) {
            return Err(SmeltError::unsupported(span, "keyword arguments to a builtin exception's constructor are not supported"));
        }
        let lowered = self.exception_args_values(call.map_or(&[][..], |written| &written.arguments.args), body)?;
        let classes = chain.iter().map(|class| self.intern_name(class)).collect();
        let ty = self.py_exception_type();
        Ok(body.push_expr(HirExpr {
            kind: ExprKind::PyExceptionNew { classes, args: lowered },
            ty,
            span,
        }))
    }

    /// Lower `C(args)` where `C` denotes an exception class.
    fn exception_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(chain) = self.exception_class_denoted(&call.func) else {
            return Ok(None);
        };
        self.exception_new_expr(&chain, Some(call), self.span(call.range()), body)
            .map(Some)
    }

    /// The `SmeltPyException` a `raise` of `value` raises: the value itself,
    /// or the exception carrying it when it is an instance of a user
    /// exception class. `None` when `value` is not an exception.
    fn raised_exception(&mut self, value: smelt_hir::ExprId, span: Span, body: &mut Body) -> Option<smelt_hir::ExprId> {
        let ty = self.py_exception_type();
        let value_ty = Self::expr_ty(body, value);
        if value_ty == ty {
            return Some(value);
        }
        // One of several classes goes out by the one it holds.
        if self.instances_fit(value_ty, ty) && self.user_exception_class_of(value_ty).is_none() {
            return Some(body.push_expr(HirExpr { kind: ExprKind::TypeAssert { value }, ty, span }));
        }
        self.user_exception_class_of(value_ty)?;
        Some(body.push_expr(HirExpr { kind: ExprKind::PyExceptionFromInstance { instance: value }, ty, span }))
    }

    /// Lower `raise`, `raise E`, `raise E(args)` and `raise E from cause`.
    ///
    /// A bare `raise` re-raises the exception the innermost enclosing `except`
    /// clause caught. A class named without a call is instantiated with no
    /// arguments, as Python does. The `from` cause only sets `__cause__`, which
    /// nothing but a traceback shows; it is evaluated after the exception, as
    /// `CPython` does, unless it is a name or `None` (whose evaluation cannot be
    /// observed).
    fn raise_statement(
        &mut self,
        raise_stmt: &ruff_python_ast::StmtRaise,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let span = self.span(raise_stmt.range);
        let exception = match raise_stmt.exc.as_deref() {
            None => {
                let Some(caught) = self.handled_exceptions.last().copied() else {
                    return Err(SmeltError::unsupported(
                        span,
                        "a bare `raise` outside an `except` clause is not supported",
                    ));
                };
                let ty = self.py_exception_type();
                body.push_expr(HirExpr { kind: ExprKind::Local(caught), ty, span })
            }
            Some(class) if let Some(chain) = self.exception_class_denoted(class) => {
                let value = self.exception_new_expr(&chain, None, span, body)?;
                self.raised_exception(value, span, body)
                    .ok_or_else(|| SmeltError::unsupported(span, "`raise` needs an exception class or instance"))?
            }
            Some(exc) => {
                let value = self.expression(exc, body)?;
                self.raised_exception(value, span, body).ok_or_else(|| {
                    SmeltError::unsupported(self.span(exc.range()), "`raise` needs an exception class or instance")
                })?
            }
        };
        // An exception raised again gets a new context.
        let exception = if self.names_exception_context() && raise_stmt.exc.is_some() {
            self.handling_step(smelt_hir::PyHandlingStep::Raised, exception, body)
        } else {
            exception
        };
        let thrown = match raise_stmt.cause.as_deref() {
            None | Some(Expr::Name(_) | Expr::NoneLiteral(_)) => exception,
            Some(cause) => {
                // The exception is evaluated first: bind it, then evaluate the
                // cause for its effects.
                let ty = self.py_exception_type();
                let name = self.intern_synthesized_name("__smelt_raised");
                let local = body.push_local(LocalDecl { name: Some(name), ty, mutable: false, span });
                let pat = body.push_pattern(HirPattern::Binding(local));
                body.push_stmt_to_block(block, HirStmt::Let { pat, ty, value: Some(exception) });
                let cause_value = self.expression(cause, body)?;
                let cause_ty = Self::expr_ty(body, cause_value);
                if cause_ty != ty && !self.instances_fit(cause_ty, ty) {
                    return Err(SmeltError::unsupported(
                        self.span(cause.range()),
                        "`raise ... from` needs an exception class, an exception instance or None",
                    ));
                }
                body.push_stmt_to_block(block, HirStmt::Expr(cause_value));
                body.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span })
            }
        };
        body.push_stmt_to_block(block, HirStmt::Throw(thrown));
        Ok(())
    }

    /// The class chains an `except` clause's type expression names: one class
    /// or a tuple of them.
    fn except_clause_chains(&self, type_expr: &Expr) -> Result<Vec<Vec<String>>, SmeltError> {
        let names: Vec<&Expr> = match type_expr {
            Expr::Tuple(tuple) => tuple.elts.iter().collect(),
            other => vec![other],
        };
        names
            .into_iter()
            .map(|name| {
                if let Some(chain) = self.library_exception_chain(name) {
                    return Ok(chain);
                }
                let class = match name {
                    Expr::Name(own) => own.id.to_string(),
                    other => self.attribute_class(other).ok_or_else(|| {
                        SmeltError::unsupported(
                            self.span(name.range()),
                            "an `except` clause must name exception classes",
                        )
                    })?,
                };
                self.exception_class_chain(&class).ok_or_else(|| {
                    SmeltError::unsupported(
                        self.span(name.range()),
                        format!("`{class}` is not an exception class"),
                    )
                })
            })
            .collect()
    }

    /// The chain of an exception class of a library module that `name` spells:
    /// `asyncio.CancelledError`, `io.UnsupportedOperation`.
    fn library_exception_chain(&self, name: &Expr) -> Option<Vec<String>> {
        let chain = smelt_stdlib::py_library_exception_chain(&self.qualified_reference(name)?)?;
        Some(chain.iter().map(|class| (*class).to_owned()).collect())
    }

    /// Lower a Python `try` statement to [`HirStmt::TryCatch`].
    ///
    /// The handlers become one catch block that binds the caught exception and
    /// tests each `except` clause in source order, running the first whose
    /// classes the exception's chain names and re-raising it when none does.
    ///
    /// An `else:` suite runs only when the `try` suite raised nothing, after it
    /// and before `finally:`, and an exception it raises is not caught by the
    /// statement's handlers. It is lowered as
    ///
    /// ```text
    /// try:                      # only when there is a `finally:`
    ///     completed = False
    ///     try: body; completed = True
    ///     except ...: ...
    ///     if completed: else-suite
    /// finally: finally-suite
    /// ```
    fn try_statement(
        &mut self,
        try_stmt: &StmtTry,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        let span = self.span(try_stmt.range);
        if try_stmt.is_star {
            return Err(SmeltError::unsupported(span, "`except*` exception groups are not supported"));
        }
        let finally_body = if try_stmt.finalbody.is_empty() {
            None
        } else {
            Some(self.block_from_stmts(&try_stmt.finalbody, body)?)
        };
        if let Some(cleanup) = finally_body.filter(|_| self.names_exception_context()) {
            let guarded = StmtTry { finalbody: ruff_python_ast::Suite::default(), ..try_stmt.clone() };
            let inner = body.push_block(span);
            self.try_statement(&guarded, body, inner)?;
            self.forget_stored(&try_stmt.finalbody);
            self.finally_while_raising(inner, cleanup, span, body, block);
            return Ok(());
        }
        if try_stmt.orelse.is_empty() {
            let (try_block, completed) = self.branch(&[], &try_stmt.body, body)?;
            let Handlers { catch_binding, catch_body, end } = self.except_handlers(&try_stmt.handlers, span, body)?;
            self.after_try(try_stmt, completed, end);
            body.push_stmt_to_block(
                block,
                HirStmt::TryCatch { body: try_block, catch_binding, catch_body, finally_body },
            );
            return Ok(());
        }

        let outer = if finally_body.is_some() { body.push_block(span) } else { block };
        let bool_ty = self.intern_type(Type::Bool);
        let completed = body.push_local(self.synthetic_local("__smelt_try_completed", bool_ty, true, span));
        let completed_pat = body.push_pattern(HirPattern::Binding(completed));
        let false_expr = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Bool(false)), ty: bool_ty, span });
        body.push_stmt_to_block(outer, HirStmt::Let { pat: completed_pat, ty: bool_ty, value: Some(false_expr) });
        let (try_block, body_end) = self.branch(&[], &try_stmt.body, body)?;
        let completed_target = body.push_expr(HirExpr { kind: ExprKind::Local(completed), ty: bool_ty, span });
        let true_expr = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Bool(true)), ty: bool_ty, span });
        body.push_stmt_to_block(try_block, HirStmt::Assign { target: completed_target, value: true_expr });
        let Handlers { catch_binding, catch_body, end } = self.except_handlers(&try_stmt.handlers, span, body)?;
        body.push_stmt_to_block(
            outer,
            HirStmt::TryCatch { body: try_block, catch_binding, catch_body, finally_body: None },
        );
        let enclosing = std::mem::replace(&mut self.scope.narrowed, body_end.unwrap_or_default());
        let completed_branch = self.branch(&[], &try_stmt.orelse, body);
        self.scope.narrowed = enclosing;
        let (else_block, else_end) = completed_branch?;
        self.after_try(try_stmt, else_end, end);
        let completed_read = body.push_expr(HirExpr { kind: ExprKind::Local(completed), ty: bool_ty, span });
        body.push_stmt_to_block(
            outer,
            HirStmt::If { cond: completed_read, then_block: else_block, else_block: None },
        );
        if finally_body.is_some() {
            body.push_stmt_to_block(
                block,
                HirStmt::TryCatch { body: outer, catch_binding: None, catch_body: None, finally_body },
            );
        }
        Ok(())
    }

    /// Set the facts that hold after `guarded`: those at the end of what it
    /// guards and of every handler that goes on, but for what its `finally`
    /// stores.
    fn after_try(&mut self, guarded: &StmtTry, completed: Option<Facts>, handled: Option<Facts>) {
        if let Some(after) = Self::join_branches(completed, handled) {
            self.scope.narrowed = after;
        }
        self.forget_stored(&guarded.finalbody);
    }

    /// The catch binding and catch block of a `try` statement's `except`
    /// clauses, or neither when it has none.
    fn except_handlers(
        &mut self,
        handlers: &[ExceptHandler],
        span: Span,
        body: &mut Body,
    ) -> Result<Handlers, SmeltError> {
        if handlers.is_empty() {
            return Ok(Handlers::default());
        }
        let mut end = None;
        let exception_ty = self.py_exception_type();
        let caught = body.push_local(self.synthetic_local("__smelt_exception", exception_ty, false, span));
        let catch_block = body.push_block(span);
        self.note_exception(caught, body, catch_block);
        let mut current = catch_block;
        let mut exhaustive = false;
        for ExceptHandler::ExceptHandler(handler) in handlers {
            let handler_span = self.span(handler.range);
            // A clause naming no class catches everything, so it runs straight
            // in the block the earlier clauses fell through to.
            let test = handler
                .type_
                .as_deref()
                .map(|type_expr| self.except_clause_test(type_expr, caught, handler_span, body))
                .transpose()?;
            let clause_block = if test.is_some() { body.push_block(handler_span) } else { current };
            let handler_block = self.handler_block(caught, body, clause_block);
            // A clause naming only user classes binds the caught instance at
            // their nearest common class; any other binds the exception.
            let bound_class = match handler.type_.as_deref() {
                Some(type_expr) if handler.name.is_some() => self.except_clause_common_class(type_expr)?,
                _ => None,
            };
            self.with_block_scope(|this| {
                if let Some(name) = &handler.name {
                    let caught_read = body.push_expr(HirExpr { kind: ExprKind::Local(caught), ty: exception_ty, span: handler_span });
                    let (binding_ty, value) = bound_class.map_or((exception_ty, caught_read), |class| {
                        let class_ty = this.intern_type(Type::Class { name: class, args: vec![] });
                        let instance = body.push_expr(HirExpr {
                            kind: ExprKind::PyExceptionInstance { exception: caught_read, class },
                            ty: class_ty,
                            span: handler_span,
                        });
                        (class_ty, instance)
                    });
                    let local = body.push_local(LocalDecl {
                        name: Some(this.intern_name(name.as_str())),
                        ty: binding_ty,
                        mutable: true,
                        span: this.span(name.range),
                    });
                    if let Some(owner) = handler.type_.as_deref().and_then(|expr| this.qualified_reference(expr))
                        && smelt_stdlib::py_library_exception_chain(&owner).is_some()
                    {
                        this.scope.caught_library_classes.insert(local, owner);
                    }
                    this.scope.locals.insert(name.as_str().to_owned(), local);
                    let pat = body.push_pattern(HirPattern::Binding(local));
                    body.push_stmt_to_block(handler_block, HirStmt::Let { pat, ty: binding_ty, value: Some(value) });
                }
                this.handled_exceptions.push(caught);
                let lowered = this.with_narrowings(&[], |handling| {
                    handler
                        .body
                        .iter()
                        .try_for_each(|stmt| handling.statement_in_block(stmt, body, handler_block))
                });
                this.handled_exceptions.pop();
                lowered
            })?;
            let handled = std::mem::take(&mut self.scope.block_end);
            if !Self::always_leaves(&handler.body) {
                end = Self::join_branches(end, Some(handled));
            }
            let Some(cond) = test else {
                exhaustive = true;
                break;
            };
            let next = body.push_block(handler_span);
            body.push_stmt_to_block(
                current,
                HirStmt::If { cond, then_block: clause_block, else_block: Some(next) },
            );
            current = next;
        }
        if !exhaustive {
            let rethrown = body.push_expr(HirExpr { kind: ExprKind::Local(caught), ty: exception_ty, span });
            body.push_stmt_to_block(current, HirStmt::Throw(rethrown));
        }
        Ok(Handlers { catch_binding: Some(caught), catch_body: Some(catch_block), end })
    }

    /// The class an `except` clause naming `type_expr` binds its caught
    /// instance as: the nearest class every named class derives from, when
    /// each is a user exception class and that common class is one too.
    fn except_clause_common_class(&mut self, type_expr: &Expr) -> Result<Option<Symbol>, SmeltError> {
        let chains = self.except_clause_chains(type_expr)?;
        let Some((first, rest)) = chains.split_first() else {
            return Ok(None);
        };
        let common = first.iter().find(|class| {
            self.exception_classes.contains_key(*class) && rest.iter().all(|chain| chain.contains(class))
        });
        Ok(match common {
            Some(class) if self.items.contains_key(class) => Some(self.intern_name(class)),
            _ => None,
        })
    }

    /// The test of one `except` clause naming `type_expr`: whether the caught
    /// exception's chain names any of its classes.
    ///
    /// A clause naming a builtin class also catches an error the runtime
    /// raised without recording a class, since that error is some builtin
    /// exception; a clause naming only user classes never does.
    fn except_clause_test(
        &mut self,
        type_expr: &Expr,
        caught: smelt_hir::LocalId,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let chains = self.except_clause_chains(type_expr)?;
        let catches_unclassified = chains
            .iter()
            .any(|chain| chain.first().is_none_or(|class| !self.exception_classes.contains_key(class)));
        let classes = chains
            .iter()
            .filter_map(|chain| chain.first())
            .map(|class| self.intern_name(class))
            .collect();
        let exception_ty = self.py_exception_type();
        let bool_ty = self.intern_type(Type::Bool);
        let exception = body.push_expr(HirExpr { kind: ExprKind::Local(caught), ty: exception_ty, span });
        Ok(body.push_expr(HirExpr {
            kind: ExprKind::PyExceptionCaughtBy { exception, classes, catches_unclassified },
            ty: bool_ty,
            span,
        }))
    }

    /// Whether the user exception class `class` derives from `OSError`.
    fn is_os_error_class(&self, class: Symbol) -> bool {
        let chain = self.ctx.krate.symbols.get(class).and_then(|name| self.exception_classes.get(name));
        chain.is_some_and(|classes| classes.iter().any(|name| name == "OSError"))
    }

    /// Lower `e.errno` and what else an `OSError` tells of a failed system call,
    /// `None` for any other attribute and for one that the class of `value`, a
    /// subclass of the program, declares itself.
    fn os_error_attribute(&mut self, value: smelt_hir::ExprId, attr: &ruff_python_ast::ExprAttribute, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(function) = smelt_stdlib::py_library_functions(&format!("builtins.OSError.{}", attr.attr)).next() else {
            return Ok(None);
        };
        if let Some(class) = self.user_exception_class_of(Self::expr_ty(body, value)) {
            let field = self.intern_name(attr.attr.as_str());
            let classes = self.ctx.krate.symbols.get(class).and_then(|name| self.exception_classes.get(name)).cloned().unwrap_or_default();
            let is_own = classes.iter().any(|name| {
                let above = self.intern_name(name);
                self.declares_instance_field(above, field) || self.own_properties(above).any(|property| property == attr.attr.as_str())
            });
            if is_own || !self.is_os_error_class(class) {
                return Ok(None);
            }
        }
        let span = self.span(attr.range);
        let Some(exception) = self.raised_exception(value, span, body) else {
            return Ok(None);
        };
        self.library_method_op(function, vec![exception], span, body).map(Some)
    }

    /// Lower `e.attr` on an exception: `e.args`, the constructor arguments,
    /// and `e.value`, a `StopIteration`'s first argument or `None` (what an
    /// exhausted generator returned).
    ///
    /// `BaseException.args` is `tuple[Any, ...]`, whose elements have no static
    /// type, so it is the runtime's `SmeltPyExceptionArgs`, a value whose
    /// `str` and `repr` are those of the tuple and that offers nothing else;
    /// `StopIteration.value` is `Any`, the runtime's `SmeltPyExceptionArg`,
    /// likewise text only. (`ty` refuses `.value` on another exception class.)
    fn exception_attribute_expr(
        &mut self,
        exception: smelt_hir::ExprId,
        attr: &ruff_python_ast::ExprAttribute,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(attr.range);
        if attr.attr.as_str() == "value" {
            let name = self.intern_synthesized_name(smelt_stdlib::PY_EXCEPTION_VALUE_CLASS_NAME);
            let ty = self.intern_type(Type::Class { name, args: vec![] });
            return Ok(body.push_expr(HirExpr { kind: ExprKind::PyExceptionValue { exception }, ty, span }));
        }
        if let Some(answer) = self.exception_own_attribute(exception, attr, body) {
            return Ok(answer);
        }
        // The same spelling can mean different things on different errors,
        // for example SystemExit.code and HTTPError.code.
        if let Some(ExprKind::Local(local)) = Self::expr_kind(body, exception)
            && let Some(owner) = self.scope.caught_library_classes.get(local)
            && let Some(function) = smelt_stdlib::py_library_functions(&format!("{owner}.{}", attr.attr))
                .find(|function| function.row().kind == smelt_stdlib::PyLibraryKind::Property)
        {
            return self.library_method_op(function, vec![exception], span, body);
        }
        if let Some(told) = self.os_error_attribute(exception, attr, body)? {
            return Ok(told);
        }
        if let Some(function) = smelt_stdlib::py_library_exception_attribute(attr.attr.as_str()) {
            return self.library_method_op(function, vec![exception], span, body);
        }
        if attr.attr.as_str() != "args" {
            return Err(SmeltError::unsupported(
                span,
                format!("exception attribute `{}` is not supported; only `args`, `value`, `__class__` and `__context__` are", attr.attr),
            ));
        }
        let name = self.intern_synthesized_name(smelt_stdlib::PY_EXCEPTION_ARGS_CLASS_NAME);
        let ty = self.intern_type(Type::Class { name, args: vec![] });
        Ok(body.push_expr(HirExpr { kind: ExprKind::PyExceptionArgs { exception }, ty, span }))
    }
}
