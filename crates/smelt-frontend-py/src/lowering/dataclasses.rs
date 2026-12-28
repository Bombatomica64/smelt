// What `@dataclass` generates for a class: its constructor and `__repr__`.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// The constructor takes a parameter for each field, those of the dataclasses
// above first and one given anew in its old place, and stores them; the last
// thing it does is call `__post_init__`, with the values of the parameters that
// are no fields (`InitVar[T]`). A field declared with `init=False` takes no
// argument: it gets its default, or nothing until something stores it
// (`unset_attributes.rs`).

/// One name in the body of a dataclass that its constructor deals with.
#[derive(Debug, Clone)]
struct DataclassMember {
    /// The name.
    name: Symbol,
    /// The type of its value.
    ty: TypeId,
    /// Where it is declared.
    span: Span,
    /// Its value where the constructor is given none.
    default: MemberDefault,
    /// Whether it is a value for `__post_init__` and no field: `InitVar[T]`.
    is_init_only: bool,
    /// How the constructor takes it.
    argument: MemberArgument,
    /// Whether `__repr__` shows it.
    is_shown: bool,
    /// Whether `__eq__` compares it.
    is_compared: bool,
}

/// How a dataclass's constructor takes the value of a member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MemberArgument {
    /// By position or keyword.
    Positional,
    /// By keyword, after all the others.
    Keyword,
    /// Not at all (`init=False`).
    None,
}

/// The value a member of a dataclass has where its constructor is given none.
#[derive(Debug, Clone)]
enum MemberDefault {
    /// There is none.
    Required,
    /// `= v` or `field(default=v)`: a literal, or the value the global holds.
    Value(Box<Expr>, Option<ItemId>),
    /// `field(default_factory=f)`: the call `f()`, run for each instance, or
    /// the function that makes it, for the constructors of other modules.
    Factory(Box<Expr>, Option<ItemId>),
}

/// What a `dataclasses.field(..)` call says, or a plain value.
struct FieldOptions {
    /// Its default, not yet shared.
    default: MemberDefault,
    /// `init`.
    takes_argument: bool,
    /// `repr`.
    is_shown: bool,
    /// `compare`.
    is_compared: bool,
    /// `kw_only`, if given.
    keyword_only: Option<bool>,
}

/// Whether `annotation` is `InitVar[T]`, however it is imported.
fn is_init_only(annotation: &Expr) -> bool {
    match annotation {
        Expr::Subscript(subscript) => last_name(&subscript.value) == Some("InitVar"),
        _ => last_name(annotation) == Some("InitVar"),
    }
}

/// Whether `class` has an `__init__` of its own.
fn writes_init(class: &StmtClassDef) -> bool {
    class.body.iter().any(|stmt| matches!(stmt, Stmt::FunctionDef(function) if function.name.as_str() == "__init__"))
}

/// The call `value` when it is a `field(..)` that gives no default.
fn field_call_without_value(value: &Expr) -> Option<&ruff_python_ast::ExprCall> {
    let Expr::Call(call) = value else {
        return None;
    };
    let gives_default = call.arguments.keywords.iter().any(|keyword| matches!(keyword.arg.as_deref(), Some("default" | "default_factory")));
    (last_name(&call.func) == Some("field") && !gives_default).then_some(call)
}

/// The `f` of the call `value` when it is a `field(default_factory=f)`.
fn field_factory(value: &Expr) -> Option<&Expr> {
    match value {
        Expr::Call(call) if last_name(&call.func) == Some("field") => call.arguments.find_keyword("default_factory").map(|keyword| &keyword.value),
        _ => None,
    }
}

/// Whether `call` passes `name=False`.
fn is_keyword_false(call: &ruff_python_ast::ExprCall, name: &str) -> bool {
    call.arguments.find_keyword(name).is_some_and(|keyword| matches!(&keyword.value, Expr::BooleanLiteral(literal) if !literal.value))
}

/// Whether `@dataclass` writes the `__eq__` of `class`: not with `eq=False`.
fn generates_equality(class: &StmtClassDef) -> bool {
    !class.decorator_list.iter().any(|decorator| matches!(&decorator.expression, Expr::Call(call) if last_name(&call.func) == Some("dataclass") && is_keyword_false(call, "eq")))
}

/// Whether `@dataclass` writes the `__hash__` of `class`: with `frozen=True`,
/// which is not with `eq=False`, and with `unsafe_hash=True`.
fn generates_hash(class: &StmtClassDef) -> bool {
    let is_true = |call: &ruff_python_ast::ExprCall, name: &str| {
        call.arguments.find_keyword(name).is_some_and(|keyword| matches!(&keyword.value, Expr::BooleanLiteral(literal) if literal.value))
    };
    class.decorator_list.iter().any(|decorator| {
        matches!(&decorator.expression, Expr::Call(call) if last_name(&call.func) == Some("dataclass")
            && (is_true(call, "unsafe_hash") || (is_true(call, "frozen") && !is_keyword_false(call, "eq"))))
    })
}

/// The fields the generated `__eq__` of a dataclass of `members` compares.
fn compared_members(members: &[DataclassMember]) -> Vec<Symbol> {
    members.iter().filter(|member| member.is_compared && !member.is_init_only).map(|member| member.name).collect()
}

impl ProgramClasses {
    /// Whether instances of a class below the dataclass `class` are shown by
    /// the `__repr__` it gets.
    fn is_repr_inherited(&self, class: &str) -> bool {
        let gives_repr = |name: &&String| self.sketches.get(*name).is_some_and(|sketch| sketch.is_dataclass || sketch.has_function("__repr__"));
        let hierarchy = self.hierarchy();
        hierarchy.below(class).iter().any(|below| hierarchy.mro(below).iter().find(gives_repr).is_some_and(|giver| giver == class))
    }
}

impl ModuleBuilder<'_> {
    /// Whether `expr` denotes `dataclasses.<member>` through this module's
    /// imports.
    fn names_dataclasses(&self, expr: &Expr, member: &str) -> bool {
        match expr {
            Expr::Name(name) => self.import_aliases.get(name.id.as_str()).and_then(|target| target.strip_prefix("dataclasses.")) == Some(member),
            Expr::Attribute(attr) => {
                attr.attr.as_str() == member
                    && matches!(attr.value.as_ref(), Expr::Name(module) if self.import_aliases.get(module.id.as_str()).is_some_and(|target| target == "dataclasses"))
            }
            _ => false,
        }
    }

    /// The `T` of the annotation `InitVar[T]`.
    fn init_only_type<'a>(&self, annotation: &'a Expr) -> Option<&'a Expr> {
        match annotation {
            Expr::Subscript(subscript) if self.names_dataclasses(&subscript.value, "InitVar") => Some(&subscript.slice),
            _ => None,
        }
    }

    /// What the class attribute of a dataclass's member is, whose body gives
    /// it `value`: `@dataclass` puts a `field(default=v)`'s `v` there, and takes
    /// one without a default away.
    fn member_class_value<'a>(&self, value: &'a Expr) -> Option<&'a Expr> {
        match value {
            Expr::Call(call) if self.names_dataclasses(&call.func, "field") => call.arguments.find_keyword("default").map(|keyword| &keyword.value),
            _ => Some(value),
        }
    }

    /// Read `value`, what a dataclass's body gives a member: an ordinary
    /// default, or a `dataclasses.field(..)` call.
    fn field_options(&self, value: &Expr) -> Result<FieldOptions, SmeltError> {
        let mut options = FieldOptions { default: MemberDefault::Required, takes_argument: true, is_shown: true, is_compared: true, keyword_only: None };
        let call = match value {
            Expr::Call(call) if self.names_dataclasses(&call.func, "field") => call,
            _ => {
                options.default = MemberDefault::Value(Box::new(value.clone()), None);
                return Ok(options);
            }
        };
        let span = self.span(call.range());
        let unsupported = |what: &str| SmeltError::unsupported(span, format!("`dataclasses.field` is supported with `default`, `default_factory`, `init`, `repr`, `compare`, `hash` and `kw_only`, not with {what}"));
        if !call.arguments.args.is_empty() {
            return Err(unsupported("a positional argument"));
        }
        for keyword in &call.arguments.keywords {
            let name = keyword.arg.as_ref().map_or("**", ruff_python_ast::Identifier::as_str);
            let flag = match &keyword.value {
                Expr::BooleanLiteral(literal) => Some(literal.value),
                _ => None,
            };
            match (name, flag) {
                ("default", _) => options.default = MemberDefault::Value(Box::new(keyword.value.clone()), None),
                ("default_factory", _) => options.default = MemberDefault::Factory(Box::new(Self::factory_call(&keyword.value, call.range(), span)?), None),
                ("init", Some(takes_argument)) => options.takes_argument = takes_argument,
                ("repr", Some(is_shown)) => options.is_shown = is_shown,
                ("kw_only", Some(keyword_only)) => options.keyword_only = Some(keyword_only),
                // Read by `declared_compared_fields`.
                ("hash", Some(_)) => {}
                ("hash", None) if matches!(keyword.value, Expr::NoneLiteral(_)) => {}
                ("compare", Some(is_compared)) => options.is_compared = is_compared,
                _ => return Err(unsupported(&format!("this `{name}`"))),
            }
        }
        Ok(options)
    }

    /// The call of `factory` without arguments, written at `range`.
    fn factory_call(factory: &Expr, range: TextRange, span: Span) -> Result<Expr, SmeltError> {
        let parsed = ruff_python_parser::parse_expression("__smelt_factory()").map_err(|error| SmeltError::unsupported(span, format!("internal: synthesized factory call does not parse: {error}")))?;
        let mut factory_call = *parsed.into_syntax().body;
        ruff_python_ast::relocate::relocate_expr(&mut factory_call, range);
        if let Expr::Call(synthesized) = &mut factory_call {
            *synthesized.func = factory.clone();
        }
        Ok(factory_call)
    }

    /// The members of the dataclass `class`: those of the dataclasses above it
    /// and its own, whose fields are `fields`.
    fn dataclass_members(&mut self, class: &StmtClassDef, class_sym: Symbol, fields: &[Field]) -> Result<Vec<DataclassMember>, SmeltError> {
        let mut keyword_only = class.decorator_list.iter().any(|decorator| {
            matches!(&decorator.expression, Expr::Call(call) if call.arguments.find_keyword("kw_only").is_some_and(|keyword| matches!(&keyword.value, Expr::BooleanLiteral(literal) if literal.value)))
        });
        let mut own: Vec<DataclassMember> = Vec::new();
        let mut class_only = HashSet::new();
        for stmt in &class.body {
            let Stmt::AnnAssign(ann) = stmt else {
                continue;
            };
            if self.names_dataclasses(&ann.annotation, "KW_ONLY") {
                keyword_only = true;
                continue;
            }
            let Some(text) = expr_simple_name(&ann.target) else {
                continue;
            };
            let name = self.intern_name(text);
            // The class's alone.
            if is_class_only(&ann.annotation) {
                class_only.insert(name);
                continue;
            }
            let init_only = self.init_only_type(&ann.annotation);
            let declared = fields.iter().find(|field| field.name == name);
            let (ty, span) = match (init_only, declared) {
                (Some(annotation), _) => (self.annotation_to_hir(annotation)?, self.span(ann.range)),
                (None, Some(field)) => (self.field_type_on_class(class_sym, name).unwrap_or(field.ty), field.span),
                (None, None) => continue,
            };
            let options = match ann.value.as_deref() {
                Some(value) => self.field_options(value)?,
                None => FieldOptions { default: MemberDefault::Required, takes_argument: true, is_shown: true, is_compared: true, keyword_only: None },
            };
            let argument = match (options.takes_argument, options.keyword_only.unwrap_or(keyword_only)) {
                (false, _) => MemberArgument::None,
                (true, false) => MemberArgument::Positional,
                (true, true) => MemberArgument::Keyword,
            };
            let default = self.member_default(class_sym, (text, ty), options.default, span)?;
            let member = DataclassMember { name, ty, span, default, is_init_only: init_only.is_some(), argument, is_shown: options.is_shown && init_only.is_none(), is_compared: options.is_compared };
            match own.iter_mut().find(|known| known.name == name) {
                Some(known) => *known = member,
                None => own.push(member),
            }
        }
        // A field the class got while it was specialized.
        let class_name = self.ctx.krate.symbols.get(class_sym).unwrap_or_default().to_owned();
        let added = self.materialized_class_definition(&class_name).map_or_default(|found| found.fields.iter().map(|field| field.name.clone()).collect::<HashSet<_>>());
        for field in fields {
            let is_known = class_only.contains(&field.name) || own.iter().any(|known| known.name == field.name);
            if !is_known && self.ctx.krate.symbols.get(field.name).is_some_and(|name| added.contains(name)) {
                own.push(DataclassMember { name: field.name, ty: field.ty, span: field.span, default: MemberDefault::Required, is_init_only: false, argument: MemberArgument::Positional, is_shown: true, is_compared: true });
            }
        }
        self.program_classes.dataclass_members.borrow_mut().insert(class_sym, own);
        // One of a base has the type this class sees it at: `value` of a
        // `Count(Box[int])` is an `int`.
        let own_type = self.own_class_type(class_sym);
        let mut members: Vec<DataclassMember> = Vec::new();
        for owner in self.class_mro(class_sym).into_iter().rev() {
            let declared = self.program_classes.dataclass_members.borrow().get(&owner).cloned().unwrap_or_default();
            for mut member in declared {
                member.ty = self.member_type(own_type, owner, member.ty);
                match members.iter_mut().find(|known| known.name == member.name) {
                    Some(known) => *known = member,
                    None => members.push(member),
                }
            }
        }
        Ok(members)
    }

    /// `default`, of the member `name: ty` of `class`, evaluated as the class
    /// statement does: one that is no literal is one value for all instances.
    fn member_default(&mut self, class: Symbol, (name, ty): (&str, TypeId), default: MemberDefault, span: Span) -> Result<MemberDefault, SmeltError> {
        match default {
            MemberDefault::Value(value, None) if !Self::default_is_literal(&value) => {
                // A class with its own `__init__` has it as a class attribute.
                let name_sym = self.intern_name(name);
                let evaluated = self.class_item_named(class).and_then(|item| item.static_fields.iter().find(|field| field.name == name_sym)?.storage);
                let shared = match evaluated {
                    Some(storage) => storage,
                    None => self.shared_default(name, ty, &value, span)?,
                };
                Ok(MemberDefault::Value(value, Some(shared)))
            }
            // The constructors of the dataclasses below call it too.
            MemberDefault::Factory(call, None) => {
                let class_name = self.ctx.krate.symbols.get(class).unwrap_or_default().to_owned();
                if self.program_classes.hierarchy().below(&class_name).is_empty() {
                    return Ok(MemberDefault::Factory(call, None));
                }
                let mut body = Body::new(None, span);
                let made = self.with_fn_scope(FnKind::Sync, |this| this.expression_with_hint(&call, &mut body, Some(ty)))?;
                body.push_stmt(HirStmt::Return(Some(made)));
                let body_id = self.ctx.krate.push_body(body);
                let function = self.intern_synthesized_name(&format!("{class_name}${name}$default"));
                let item = self.ctx.krate.push_item(Item::Function(Function {
                    name: function,
                    span,
                    type_params: Vec::new(),
                    params: Vec::new(),
                    rest: None,
                    required_params: Some(0),
                    length: None,
                    return_ty: ty,
                    is_async: false,
                    is_test: false,
                    body: Some(body_id),
                    owner: FunctionOwner::Module,
                }));
                self.pending_module_items.push(item);
                Ok(MemberDefault::Factory(call, Some(item)))
            }
            settled => Ok(settled),
        }
    }

    /// The default of `member`, where it has one.
    fn member_default_value(&mut self, member: &DataclassMember, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let (ty, span) = (member.ty, member.span);
        Ok(Some(match &member.default {
            MemberDefault::Required => return Ok(None),
            &MemberDefault::Value(_, Some(item)) => body.push_expr(HirExpr { kind: ExprKind::GlobalGet { item }, ty, span }),
            &MemberDefault::Factory(_, Some(item)) => {
                let callee = body.push_expr(HirExpr { kind: ExprKind::Item(item, smelt_hir::TypeArguments::NOT_ASKED), ty, span });
                body.push_expr(HirExpr { kind: ExprKind::Call { callee, args: Vec::new() }, ty, span })
            }
            MemberDefault::Value(written, None) | MemberDefault::Factory(written, None) => self.expression_with_hint(written, body, Some(ty))?,
        }))
    }

    /// Declare the constructor's parameters for `members`, and answer the local
    /// that holds the value of each.
    fn dataclass_params(&mut self, members: &[DataclassMember], params: &mut Vec<Param>, body: &mut Body) -> Result<HashMap<Symbol, smelt_hir::LocalId>, SmeltError> {
        let taken = |argument: MemberArgument| members.iter().filter(move |member| member.argument == argument);
        let mut values = HashMap::new();
        let mut defaulted = Vec::new();
        for member in taken(MemberArgument::Positional).chain(taken(MemberArgument::Keyword)) {
            // A caller that leaves an argument out passes None.
            let has_default = !matches!(member.default, MemberDefault::Required);
            let holds_none = self.type_admits_none(member.ty);
            let is_none = matches!(&member.default, MemberDefault::Value(value, _) if value.is_none_literal_expr());
            if has_default && holds_none && !is_none && !matches!(member.default, MemberDefault::Factory(..)) {
                let name = self.ctx.krate.symbols.get(member.name).unwrap_or_default();
                return Err(SmeltError::unsupported(
                    member.span,
                    format!("parameter '{name}' admits None and defaults to something else; Smelt cannot tell an omitted argument from None there"),
                ));
            }
            let is_optional = has_default && !(holds_none && is_none);
            let ty = if is_optional { self.intern_type(Type::Optional(member.ty, smelt_hir::Absence::Undefined)) } else { member.ty };
            let local = body.push_local(LocalDecl { name: Some(member.name), ty, mutable: false, span: member.span });
            body.params.push(local);
            params.push(Param { name: member.name, local, ty, span: member.span });
            values.insert(member.name, local);
            if is_optional {
                defaulted.push((member, local, ty));
            }
        }
        for (member, param, ty) in defaulted {
            let name = self.ctx.krate.symbols.get(member.name).unwrap_or_default().to_owned();
            let optional = body.push_expr(HirExpr { kind: ExprKind::Local(param), ty, span: member.span });
            if let Some(fallback) = self.member_default_value(member, body)? {
                values.insert(member.name, self.argument_or((&name, member.ty), (optional, fallback), member.span, body));
            }
        }
        Ok(values)
    }

    /// Synthesise the `__init__` of the dataclass `class` with `members`: a
    /// constructor, or where `__init__` is a method, that method.
    fn synthesize_dataclass_init(&mut self, (class_sym, class_ty): (Symbol, TypeId), members: &[DataclassMember], span: Span) -> Result<ItemId, SmeltError> {
        let none_ty = self.intern_type(Type::UNDEFINED);
        let method_init = self.ctx.krate.symbols.get(class_sym).is_some_and(|name| self.has_method_init(name));
        let (fn_body, params) = self.with_fn_scope(FnKind::Sync, |this| {
            let mut fn_body = Body::new(None, span);
            let mut params: Vec<Param> = Vec::new();
            let self_sym = this.intern_name("self");
            let self_local = fn_body.push_local(LocalDecl { name: Some(self_sym), ty: class_ty, mutable: false, span });
            if method_init {
                fn_body.params.push(self_local);
                params.push(Param { name: self_sym, local: self_local, ty: class_ty, span });
            }
            let values = this.dataclass_params(members, &mut params, &mut fn_body)?;
            this.scope.locals.insert("self".to_owned(), self_local);
            // The attributes only the class has, and those a base gives. Where
            // `__init__` is a method, each class's constructor stores its own.
            if !method_init {
                let inherited = this.instance_defaults(class_sym).into_iter().filter(|default| !members.iter().any(|member| member.name == default.value.name)).collect::<Vec<_>>();
                this.store_instance_defaults(&inherited, &mut fn_body)?;
            }
            for member in members.iter().filter(|member| !member.is_init_only) {
                let value = match values.get(&member.name) {
                    Some(&local) => {
                        let ty = Self::local_ty(&fn_body, local);
                        Some(fn_body.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span: member.span }))
                    }
                    None => this.member_default_value(member, &mut fn_body)?,
                };
                let Some(given) = value else {
                    continue;
                };
                let receiver = fn_body.push_expr(HirExpr { kind: ExprKind::Local(self_local), ty: class_ty, span });
                let target = this.attribute_place(receiver, member.name, member.span, &mut fn_body)?;
                let stored = this.stored_in(given, target, &mut fn_body);
                fn_body.push_stmt(HirStmt::Assign { target, value: stored });
            }
            this.call_post_init((class_sym, self_local), (members, &values), span, &mut fn_body)?;
            Ok::<_, SmeltError>((fn_body, params))
        })?;
        let taken = |argument: MemberArgument| members.iter().filter(move |member| member.argument == argument);
        let required = taken(MemberArgument::Positional).chain(taken(MemberArgument::Keyword)).take_while(|member| matches!(member.default, MemberDefault::Required)).count();
        let body_id = self.ctx.krate.push_body(fn_body);
        let init_sym = self.intern_name("__init__");
        let owner = if method_init { FunctionOwner::ClassMethod { class: class_sym, method: init_sym } } else { FunctionOwner::Constructor { class: class_sym } };
        Ok(self.ctx.krate.push_item(Item::Function(Function {
            name: init_sym,
            span,
            // Constructors take generics from the owning class.
            type_params: Vec::new(),
            params,
            rest: None,
            required_params: Some(required.saturating_add(usize::from(method_init))),
            length: None,
            return_ty: none_ty,
            is_async: false,
            is_test: false,
            body: Some(body_id),
            owner,
        })))
    }

    /// End the constructor of `class` with `self.__post_init__(..)`, given the
    /// `values` of the `members` that are no fields, where it has the method.
    fn call_post_init(
        &mut self,
        (class, instance): (Symbol, smelt_hir::LocalId),
        (members, values): (&[DataclassMember], &HashMap<Symbol, smelt_hir::LocalId>),
        span: Span,
        body: &mut Body,
    ) -> Result<(), SmeltError> {
        // The class itself is not in the crate yet.
        let own = self.ctx.krate.symbols.get(class).and_then(|name| self.class_methods.get(name)?.get("__post_init__").copied());
        let found = own.or_else(|| self.class_mro(class).into_iter().find_map(|owner| self.own_method_named(owner, "__post_init__")));
        let Some(Item::Function(function)) = found.map(|item| self.item_ref(item).clone()) else {
            return Ok(());
        };
        let given = members.iter().filter(|member| member.is_init_only).filter_map(|member| values.get(&member.name).copied()).collect::<Vec<_>>();
        if given.len().saturating_add(1) != function.params.len() {
            return Err(SmeltError::unsupported(
                function.span,
                format!("`__post_init__` takes {} arguments and the class declares {} `InitVar`s", function.params.len().saturating_sub(1), given.len()),
            ));
        }
        let mut args = Vec::new();
        for (local, param) in given.into_iter().zip(function.params.iter().skip(1)) {
            let ty = Self::local_ty(body, local);
            let value = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span });
            args.push(self.at_dynamic_slot(value, param.ty, body)?);
        }
        let class_ty = Self::local_ty(body, instance);
        let receiver = body.push_expr(HirExpr { kind: ExprKind::Local(instance), ty: class_ty, span });
        let method = self.intern_name("__post_init__");
        let call = body.push_expr(HirExpr { kind: ExprKind::Method { receiver, method, args, type_args: smelt_hir::TypeArguments::NOT_ASKED }, ty: function.return_ty, span });
        body.push_stmt(HirStmt::Expr(call));
        Ok(())
    }

    /// Synthesise `__repr__` for a `@dataclass` class that does not define
    /// one: `Point(x=1, y='a')`, each field's `repr` after its name, as the
    /// dataclass decorator generates. `None` when a field's type has no Python
    /// text, which leaves the class without one.
    fn synthesize_dataclass_repr(&mut self, (class_sym, class_ty): (Symbol, TypeId), members: &[DataclassMember], span: Span) -> Result<Option<ItemId>, SmeltError> {
        let shown = members.iter().filter(|member| member.is_shown).collect::<Vec<_>>();
        if shown.iter().any(|member| !self.has_python_text(member.ty)) {
            return Ok(None);
        }
        let known_name = self.ctx.krate.symbols.get(class_sym).unwrap_or_default().to_owned();
        // `NamedTuple.__repr__` shows `__name__`, a dataclass `__qualname__`.
        let qualified = !self.named_tuple_fields.contains_key(&known_name);
        let class_name = self.program_classes.distinct_classes().printed_name(&known_name, qualified);
        let is_inherited = self.program_classes.is_repr_inherited(&known_name);
        let str_ty = self.intern_type(Type::PyStr);
        let (fn_body, self_local) = self.with_fn_scope(FnKind::Sync, |this| {
            let mut fn_body = Body::new(None, span);
            let self_sym = this.intern_name("self");
            let self_local = fn_body.push_local(LocalDecl { name: Some(self_sym), ty: class_ty, mutable: false, span });
            fn_body.params.push(self_local);
            this.scope.locals.insert("self".to_owned(), self_local);
            let literal = |target: &mut Body, text: String| {
                target.push_expr(HirExpr { kind: ExprKind::Literal(Literal::String(text)), ty: str_ty, span })
            };
            let concat = |target: &mut Body, lhs, rhs| {
                target.push_expr(HirExpr { kind: ExprKind::BinOp { op: BinOp::Add, lhs, rhs }, ty: str_ty, span })
            };
            // An instance of a class below that has no `__repr__` of its own is
            // shown under its own name.
            let mut text = if is_inherited {
                let named = this.runtime_class_name((self_local, qualified), &known_name, span, &mut fn_body);
                let open = literal(&mut fn_body, "(".to_owned());
                concat(&mut fn_body, named, open)
            } else {
                literal(&mut fn_body, format!("{class_name}("))
            };
            for (index, member) in shown.iter().enumerate() {
                let name = this.ctx.krate.symbols.get(member.name).unwrap_or("").to_owned();
                let separator = if index == 0 { "" } else { ", " };
                let label = literal(&mut fn_body, format!("{separator}{name}="));
                text = concat(&mut fn_body, text, label);
                let receiver = fn_body.push_expr(HirExpr { kind: ExprKind::Local(self_local), ty: class_ty, span });
                let value = this.attribute_read(receiver, member.name, member.span, &mut fn_body)?;
                let value_text = this.python_text_expr(value, true, span, &mut fn_body)?;
                text = concat(&mut fn_body, text, value_text);
            }
            let close = literal(&mut fn_body, ")".to_owned());
            text = concat(&mut fn_body, text, close);
            fn_body.push_stmt(HirStmt::Return(Some(text)));
            Ok::<_, SmeltError>((fn_body, self_local))
        })?;
        let body_id = self.ctx.krate.push_body(fn_body);
        let self_param = Param { name: self.intern_name("self"), local: self_local, ty: class_ty, span };
        let repr_sym = self.intern_name("__repr__");
        Ok(Some(self.ctx.krate.push_item(Item::Function(Function {
            name: repr_sym,
            span,
            type_params: Vec::new(),
            params: vec![self_param],
            rest: None,
            required_params: None,
            length: None,
            return_ty: str_ty,
            is_async: false,
            is_test: false,
            body: Some(body_id),
            owner: FunctionOwner::ClassMethod { class: class_sym, method: repr_sym },
        }))))
    }
}
