// Python `enum.Enum` classes.
//
// An `Enum` class is an ordinary reference class whose instances are its
// members, each a singleton:
//
// - every member is a module global holding one instance, built once by an
//   initializer (`Color("RED", 1)` through the class's constructor), and
//   `Color.RED` reads that global, so `is` and `==` (identity, as for any
//   class without `__eq__`) compare members;
// - an instance has the fields `name: str` and `value: T`, `T` the type every
//   member's value shares; `auto()` numbers members from 1 after the previous
//   integer value, as `Enum._generate_next_value_` does;
// - `str(member)` is `Color.RED` and `repr(member)` is `<Color.RED: 1>`;
// - `Color(v)` is a lookup by value (`ValueError: 3 is not a valid Color` for
//   no match), not a construction, and `Color["RED"]` one by name;
// - a second name for a value (`CRIMSON = 1`) is another name of the member;
// - the class used as a value (`for m in Color`, `list(Color)`, `len(Color)`)
//   is the list of its members in definition order.
//
// Methods and properties declared in the class body are ordinary methods.
// An `IntEnum` is one whose members are also numbers, a `StrEnum` one whose
// members are also texts (`lowering/int_enums.rs`).
//
// Not modelled (refused): a custom `__init__`, a `__new__` outside an
// `IntEnum`, member values of different types.

/// One member as the class body spells it.
struct EnumMemberDef<'a> {
    /// The member's name.
    name: String,
    /// Its value.
    value: Literal,
    /// What the class body gives for it.
    given: &'a [Expr],
    /// Where it is declared.
    span: Span,
}

/// The members an `Enum`'s body declares.
struct EnumDefinitions<'a> {
    /// Each member under its first name.
    members: Vec<EnumMemberDef<'a>>,
    /// Every other name, with the first one of the same member.
    aliases: Vec<(String, String)>,
    /// The type every member's value has.
    value_ty: TypeId,
}

/// The parts of an `Enum` class added to its class item.
struct EnumParts {
    /// The `name` and `value` fields.
    fields: Vec<Field>,
    /// One class variable per member, read from the member's global.
    static_fields: Vec<smelt_hir::StaticField>,
    /// The constructor the member initializers call, unless the class body
    /// has it.
    constructor: Option<ItemId>,
    /// `__str__` and `__repr__`, unless the class declares them.
    methods: Vec<ItemId>,
}

/// A module function that finds a member of an `Enum`.
struct EnumLookup {
    /// The function's name.
    function: String,
    /// The class's instance type.
    class_ty: TypeId,
    /// The parameter's name.
    wanted: Symbol,
    /// The parameter's type.
    wanted_ty: TypeId,
    /// The exception raised when no member is found.
    error: &'static str,
    /// What its message says after the `repr` of the argument; `None` when
    /// the argument itself is the exception's.
    suffix: Option<String>,
    /// The span of what it is made for.
    span: Span,
}

/// One `Enum` class as every item synthesized for it sees it: the class,
/// its two instance fields, and the class statement's span.
#[derive(Debug, Clone, Copy)]
struct EnumShape<'a> {
    /// The class's qualified name (`Outer.Color` for a nested class).
    name: &'a str,
    /// Its own name, as `str`/`repr` show it.
    display_name: &'a str,
    /// The class symbol.
    symbol: Symbol,
    /// The class's instance type.
    ty: TypeId,
    /// The `name` field's symbol.
    name_field: Symbol,
    /// `str`, the `name` field's type.
    str_ty: TypeId,
    /// The `value` field's symbol.
    value_field: Symbol,
    /// The type every member's value shares, the `value` field's type.
    value_ty: TypeId,
    /// Whether a member's `str` is that of its value.
    shows_value: bool,
    /// The class statement's span.
    span: Span,
}

impl ModuleBuilder<'_> {
    /// The members `class`'s body declares (`NAME = <literal>` or
    /// `NAME = auto()`), and the type their values share.
    fn enum_member_definitions<'a>(
        &mut self,
        class: &'a StmtClassDef,
        class_name: &str,
        base: EnumBase,
    ) -> Result<EnumDefinitions<'a>, SmeltError> {
        let scope = self.bindings.class_statement_scope(class.range.start());
        let owner = format!("class '{class_name}'");
        let mut members: Vec<EnumMemberDef<'_>> = Vec::new();
        let mut aliases: Vec<(String, String)> = Vec::new();
        let mut last_int: Option<i64> = None;
        let mut shared_value_ty: Option<TypeId> = None;
        for statement in &class.body {
            let Stmt::Assign(assign) = statement else {
                continue;
            };
            if is_class_metadata_assignment(assign) {
                continue;
            }
            let span = self.span(assign.range);
            let [Expr::Name(target)] = assign.targets.as_slice() else {
                return Err(SmeltError::unsupported(span, format!("{owner}: an Enum member must be one name")));
            };
            let name = target.id.as_str().to_owned();
            // `ALSO = OK` and `ALSO = Class.OK` name a member again.
            let named = match assign.value.as_ref() {
                Expr::Name(other) => Some(other.id.as_str()),
                Expr::Attribute(other) if matches!(other.value.as_ref(), Expr::Name(receiver) if receiver.id.as_str() == class_name) => Some(other.attr.as_str()),
                _ => None,
            };
            if let Some(first) = named.and_then(|other| Self::first_name(other, &members, &aliases)) {
                aliases.push((name, first));
                continue;
            }
            // The number of an `IntEnum` member is the first of the values its
            // `__new__` takes.
            let given = if base == EnumBase::IntEnum { Self::member_arguments(class_name, &assign.value) } else { std::slice::from_ref(assign.value.as_ref()) };
            let value = match given.first() {
                Some(Expr::Call(call))
                    if call.arguments.args.is_empty()
                        && call.arguments.keywords.is_empty()
                        && self.denoted_stdlib_name(&call.func, scope, &owner)? == Some(StdlibName::Auto) =>
                {
                    if base == EnumBase::StrEnum {
                        Literal::String(name.to_lowercase())
                    } else {
                        Literal::Int(last_int.map_or(Some(1), |last| last.checked_add(1)).ok_or_else(|| {
                        SmeltError::unsupported(span, format!("{owner}: auto() value out of range"))
                    })?)
                    }
                }
                Some(negative @ Expr::UnaryOp(_)) => self.match_value_literal(negative)?,
                Some(other) => self.class_var_literal(other)?.map(|(literal, _)| literal).ok_or_else(|| {
                    SmeltError::unsupported(
                        span,
                        format!("{owner}: an Enum member value must be a literal or auto()"),
                    )
                })?,
                None => return Err(SmeltError::unsupported(span, format!("{owner}: the member '{name}' has no value"))),
            };
            let ty = match &value {
                Literal::Int(int) if base.also() != Some(smelt_hir::PyEnumData::Str) => {
                    last_int = Some(*int);
                    self.intern_type(Type::PyInt)
                }
                _ if base.also() == Some(smelt_hir::PyEnumData::Int) => {
                    return Err(SmeltError::unsupported(span, format!("{owner}: an IntEnum member value must be an int")));
                }
                Literal::String(_) => self.intern_type(Type::PyStr),
                _ if base.also().is_some() => {
                    return Err(SmeltError::unsupported(span, format!("{owner}: a StrEnum member value must be a str")));
                }
                Literal::Float(_) => self.intern_type(Type::Float),
                Literal::Bool(_) => self.intern_type(Type::Bool),
                _ => {
                    return Err(SmeltError::unsupported(
                        span,
                        format!("{owner}: an Enum member value must be an int, str, float or bool"),
                    ));
                }
            };
            if shared_value_ty.is_some_and(|shared| shared != ty) {
                return Err(SmeltError::unsupported(
                    span,
                    format!("{owner}: Enum members of different value types are not supported"),
                ));
            }
            shared_value_ty = Some(ty);
            if let Some(first) = members.iter().find(|member| member.value == value) {
                aliases.push((name, first.name.clone()));
                continue;
            }
            members.push(EnumMemberDef { name, value, given, span });
        }
        let value_ty = shared_value_ty.ok_or_else(|| {
            SmeltError::unsupported(self.span(class.range), format!("{owner}: an Enum needs at least one member"))
        })?;
        Ok(EnumDefinitions { members, aliases, value_ty })
    }

    /// The first name of the member already declared as `name`.
    fn first_name(name: &str, members: &[EnumMemberDef<'_>], aliases: &[(String, String)]) -> Option<String> {
        let own = members.iter().find(|member| member.name == name).map(|member| member.name.clone());
        own.or_else(|| aliases.iter().find_map(|(alias, first)| (alias == name).then(|| first.clone())))
    }

    /// Lower the members, constructor, text methods and lookup of the
    /// `Enum` class `class` (see the file header).
    fn lower_enum_parts(
        &mut self,
        class: &StmtClassDef,
        target: &MaterializedClassTarget<'_>,
        base: EnumBase,
    ) -> Result<EnumParts, SmeltError> {
        let (class_name, class_sym, class_ty, span) = (target.name, target.symbol, target.ty, target.span);
        let is_int = base == EnumBase::IntEnum;
        // An `IntEnum`'s `__new__`, as `with_member_constructor` left it.
        let own_constructor = method_named(class, "__init__").filter(|function| {
            is_int && function.parameters.args.get(1).is_some_and(|param| param.parameter.name.as_str() == MEMBER_NAME)
        });
        for statement in &class.body {
            if let Stmt::FunctionDef(function) = statement
                && own_constructor.is_none()
                && matches!(function.name.as_str(), "__init__" | "__new__")
            {
                return Err(SmeltError::unsupported(
                    self.span(function.range),
                    format!("class '{class_name}': an Enum with a custom {} is not supported", function.name),
                ));
            }
        }
        let EnumDefinitions { members: definitions, aliases, value_ty } = self.enum_member_definitions(class, class_name, base)?;
        let str_ty = self.intern_type(Type::PyStr);
        let name_sym = self.intern_name("name");
        let value_sym = self.intern_name("value");
        let mut fields = vec![
            Field { name: name_sym, ty: str_ty, visibility: Visibility::Public, optional: false, span },
            Field { name: value_sym, ty: value_ty, visibility: Visibility::Public, optional: false, span },
        ];
        // The class's own constructor declares them too.
        let declared = self.class_fields.get(class_name).cloned().unwrap_or_default();
        fields.retain(|field| declared.iter().all(|known| known.name != field.name));
        for field in &fields {
            self.class_fields.entry(class_name.to_owned()).or_default().push(field.clone());
        }
        let shown = self.program_classes.distinct_classes().shown_name(class_name).to_owned();
        let shape = EnumShape {
            name: class_name,
            display_name: &shown,
            symbol: class_sym,
            ty: class_ty,
            name_field: name_sym,
            str_ty,
            value_field: value_sym,
            value_ty,
            shows_value: base.shows_value(),
            span,
        };
        let constructor = own_constructor.is_none().then(|| self.enum_constructor(shape));
        let mut static_fields = Vec::with_capacity(definitions.len());
        let mut members = Vec::with_capacity(definitions.len());
        let mut static_field = |this: &mut Self, name: &str, global: ItemId| {
            static_fields.push(smelt_hir::StaticField {
                name: this.intern_name(name),
                ty: class_ty,
                visibility: Visibility::Public,
                value: None,
                mutable: false,
                storage: Some(global),
                span,
                inherited: None,
            });
        };
        for definition in &definitions {
            let global = self.enum_member_global(shape, definition, own_constructor)?;
            members.push((definition.name.clone(), global));
            static_field(self, &definition.name, global);
        }
        let mut other_names = Vec::with_capacity(aliases.len());
        for (alias, first) in aliases {
            let Some(global) = members.iter().find_map(|(name, global)| (*name == first).then_some(*global)) else {
                continue;
            };
            static_field(self, &alias, global);
            other_names.push((alias, global));
        }
        let has_method = |name: &str| {
            class.body.iter().any(|statement| matches!(statement, Stmt::FunctionDef(function) if function.name.as_str() == name))
        };
        let mut methods = Vec::new();
        if !has_method("__str__") {
            methods.push(self.enum_text_method(shape, false)?);
        }
        if !has_method("__repr__") {
            methods.push(self.enum_text_method(shape, true)?);
        }
        let lookup = self.enum_lookup_function(shape, &members)?;
        let is_given = own_constructor.is_none_or(Self::keeps_given_number);
        let known = members.iter().zip(&definitions).filter(|_| is_given);
        let values = known.map(|((_, global), definition)| (*global, definition.value.clone())).collect();
        self.ctx.enum_classes.insert(
            class_name.to_owned(),
            crate::enum_class::EnumClass { class: class_sym, members, aliases: other_names, lookup, lookup_by_name: None, also: base.also(), shows_value: base.shows_value(), values },
        );
        Ok(EnumParts { fields, static_fields, constructor, methods })
    }

    /// The constructor the member initializers call: `self.name = name`,
    /// `self.value = value`.
    fn enum_constructor(&mut self, shape: EnumShape<'_>) -> ItemId {
        let EnumShape { symbol: class_sym, ty: class_ty, name_field: name_sym, str_ty, value_field: value_sym, value_ty, span, .. } = shape;
        let (body, params) = self.with_fn_scope(FnKind::Sync, |this| {
            let mut body = Body::new(None, span);
            let self_local = body.push_local(LocalDecl { name: Some(this.intern_name("self")), ty: class_ty, mutable: false, span });
            let mut params = Vec::new();
            let root = body.root;
            for (field, ty) in [(name_sym, str_ty), (value_sym, value_ty)] {
                let local = body.push_local(LocalDecl { name: Some(field), ty, mutable: false, span });
                body.params.push(local);
                params.push(Param { name: field, local, ty, span });
                let receiver = body.push_expr(HirExpr { kind: ExprKind::Local(self_local), ty: class_ty, span });
                let target = body.push_expr(HirExpr { kind: ExprKind::Field { receiver, field }, ty, span });
                let value = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span });
                body.push_stmt_to_block(root, HirStmt::Assign { target, value });
            }
            let result = body.push_expr(HirExpr { kind: ExprKind::Local(self_local), ty: class_ty, span });
            body.blocks[usize::try_from(root.0).unwrap_or(0)].tail = Some(result);
            (body, params)
        });
        let body_id = self.ctx.krate.push_body(body);
        let init_sym = self.intern_name("__init__");
        self.ctx.krate.push_item(Item::Function(Function {
            name: init_sym,
            span,
            type_params: Vec::new(),
            params,
            rest: None,
            required_params: None,
            length: None,
            return_ty: class_ty,
            is_async: false,
            is_test: false,
            body: Some(body_id),
            owner: FunctionOwner::Constructor { class: class_sym },
        }))
    }

    /// The module global holding member `definition`, initialized once with
    /// `Class(name, value)`, or through the class's `own_constructor` with
    /// everything the class body gives.
    fn enum_member_global(
        &mut self,
        shape: EnumShape<'_>,
        definition: &EnumMemberDef<'_>,
        own_constructor: Option<&StmtFunctionDef>,
    ) -> Result<ItemId, SmeltError> {
        let EnumShape { name: class_name, symbol: class_sym, ty: class_ty, str_ty, value_ty, .. } = shape;
        let span = definition.span;
        let mut init_body = Body::new(None, span);
        let args = match own_constructor {
            Some(init) => self.with_fn_scope(FnKind::Sync, |this| this.member_construction(&definition.name, definition.given, init, &mut init_body))?,
            None => vec![
                init_body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::String(definition.name.clone())), ty: str_ty, span }),
                init_body.push_expr(HirExpr { kind: ExprKind::Literal(definition.value.clone()), ty: value_ty, span }),
            ],
        };
        let member = init_body.push_expr(HirExpr { kind: ExprKind::New { class: class_sym, args, type_args: smelt_hir::TypeArguments::SYNTHESIZED_USE }, ty: class_ty, span });
        init_body.push_stmt(HirStmt::Return(Some(member)));
        let body_id = self.ctx.krate.push_body(init_body);
        let spelled = format!("{}${}", class_name.replace('.', "$"), definition.name);
        let global_name = self.intern_synthesized_name(&format!("smelt_enum${spelled}"));
        let global = self.ctx.krate.push_item(Item::MutableGlobal(smelt_hir::MutableGlobalItem {
            name: global_name,
            ty: class_ty,
            init: smelt_hir::MutableGlobalInit::Pending,
            visibility: Visibility::Private,
            span,
        }));
        let init_name = self.intern_synthesized_name(&format!("smelt_global_init$enum${spelled}"));
        let init_item = self.ctx.krate.push_item(Item::Function(Function {
            name: init_name,
            span,
            type_params: Vec::new(),
            params: Vec::new(),
            rest: None,
            required_params: Some(0),
            length: None,
            return_ty: class_ty,
            is_async: false,
            is_test: false,
            body: Some(body_id),
            owner: FunctionOwner::Module,
        }));
        if let Some(Item::MutableGlobal(item)) = self.ctx.krate.items.get_mut(usize::try_from(global.0).unwrap_or(usize::MAX)) {
            item.init = smelt_hir::MutableGlobalInit::Initializer(init_item);
        }
        self.pending_module_items.push(init_item);
        self.pending_module_items.push(global);
        Ok(global)
    }

    /// `__str__` (`Color.RED`; the value of an `IntEnum`'s or a `StrEnum`'s) or, with `repr`, `__repr__` (`<Color.RED: 1>`,
    /// the value's `repr`).
    fn enum_text_method(&mut self, shape: EnumShape<'_>, repr: bool) -> Result<ItemId, SmeltError> {
        let EnumShape { name: class_name, symbol: class_sym, ty: class_ty, name_field: name_sym, str_ty, value_field: value_sym, value_ty, shows_value, span, .. } = shape;
        let display_name = shape.display_name.to_owned();
        let (body, self_param) = self.with_fn_scope(FnKind::Sync, |this| -> Result<(Body, Param), SmeltError> {
            let mut body = Body::new(None, span);
            let self_sym = this.intern_name("self");
            let self_local = body.push_local(LocalDecl { name: Some(self_sym), ty: class_ty, mutable: false, span });
            body.params.push(self_local);
            let literal_text = |text_body: &mut Body, content: &str| {
                text_body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::String(content.to_owned())), ty: str_ty, span })
            };
            let self_field = |field_body: &mut Body, field: Symbol, field_ty: TypeId| {
                let receiver = field_body.push_expr(HirExpr { kind: ExprKind::Local(self_local), ty: class_ty, span });
                field_body.push_expr(HirExpr { kind: ExprKind::Field { receiver, field }, ty: field_ty, span })
            };
            if shows_value && !repr {
                let value = self_field(&mut body, value_sym, value_ty);
                let text = if value_ty == str_ty { value } else { body.push_expr(HirExpr { kind: ExprKind::PyRepr { value }, ty: str_ty, span }) };
                body.push_stmt(HirStmt::Return(Some(text)));
                return Ok((body, Param { name: self_sym, local: self_local, ty: class_ty, span }));
            }
            let mut parts = vec![literal_text(&mut body, &format!("{}{display_name}.", if repr { "<" } else { "" })), self_field(&mut body, name_sym, str_ty)];
            if repr {
                parts.push(literal_text(&mut body, ": "));
                let value = self_field(&mut body, value_sym, value_ty);
                parts.push(body.push_expr(HirExpr { kind: ExprKind::PyRepr { value }, ty: str_ty, span }));
                parts.push(literal_text(&mut body, ">"));
            }
            let mut joined = parts[0];
            for part in parts.into_iter().skip(1) {
                joined = this.python_arithmetic(PythonArithmetic::Plain(BinOp::Add), joined, part, span, &mut body)?;
            }
            body.push_stmt(HirStmt::Return(Some(joined)));
            Ok((body, Param { name: self_sym, local: self_local, ty: class_ty, span }))
        })?;
        let body_id = self.ctx.krate.push_body(body);
        let method = self.intern_name(if repr { "__repr__" } else { "__str__" });
        let item = self.ctx.krate.push_item(Item::Function(Function {
            name: method,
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
            owner: FunctionOwner::ClassMethod { class: class_sym, method },
        }));
        self.class_methods
            .entry(class_name.to_owned())
            .or_default()
            .insert(if repr { "__repr__" } else { "__str__" }.to_owned(), item);
        Ok(item)
    }

    /// The module function answering `Class(value)`: the member whose value
    /// equals `value`, else `ValueError: <repr(value)> is not a valid Class`.
    fn enum_lookup_function(&mut self, shape: EnumShape<'_>, members: &[(String, ItemId)]) -> Result<ItemId, SmeltError> {
        let EnumShape { name: class_name, ty: class_ty, value_field, value_ty, span, .. } = shape;
        let asked = EnumLookup {
            function: format!("smelt_enum_lookup${}", class_name.replace('.', "$")),
            class_ty,
            wanted: value_field,
            wanted_ty: value_ty,
            error: "ValueError",
            suffix: Some(format!(" is not a valid {}", shape.display_name)),
            span,
        };
        self.enum_search(&asked, members, |member, body| body.push_expr(HirExpr { kind: ExprKind::Field { receiver: member.1, field: value_field }, ty: value_ty, span }))
    }

    /// The module function answering `Class[name]`, made when the program
    /// first asks it: the member called `name`, else `KeyError: <repr(name)>`.
    fn enum_name_lookup(&mut self, enum_class: &crate::enum_class::EnumClass, class_ty: TypeId, range: TextRange) -> Result<ItemId, SmeltError> {
        if let Some(known) = enum_class.lookup_by_name {
            return Ok(known);
        }
        let span = self.span(range);
        let class_name = self.ctx.krate.symbols.get(enum_class.class).unwrap_or_default().to_owned();
        let str_ty = self.intern_type(Type::PyStr);
        let asked = EnumLookup {
            function: format!("smelt_enum_named${}", class_name.replace('.', "$")),
            class_ty,
            wanted: self.intern_name("name"),
            wanted_ty: str_ty,
            error: "KeyError",
            suffix: None,
            span,
        };
        let names = enum_class.members.iter().chain(&enum_class.aliases).cloned().collect::<Vec<_>>();
        let lookup = self.enum_search(&asked, &names, |member, body| {
            body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::String(member.0.to_owned())), ty: str_ty, span })
        })?;
        if let Some(class) = self.ctx.enum_classes.get_mut(&class_name) {
            class.lookup_by_name = Some(lookup);
        }
        Ok(lookup)
    }

    /// The module function `asked` describes: the first of `members` whose
    /// `key` equals its argument, else the error. `key` is given a member's
    /// name and the read of the member.
    fn enum_search(
        &mut self,
        asked: &EnumLookup,
        members: &[(String, ItemId)],
        key: impl Fn((&str, smelt_hir::ExprId), &mut Body) -> smelt_hir::ExprId,
    ) -> Result<ItemId, SmeltError> {
        let &EnumLookup { class_ty, wanted: wanted_name, wanted_ty, span, .. } = asked;
        let str_ty = self.intern_type(Type::PyStr);
        let (body, param) = self.with_fn_scope(FnKind::Sync, |this| -> Result<(Body, Param), SmeltError> {
            let mut body = Body::new(None, span);
            let local = body.push_local(LocalDecl { name: Some(wanted_name), ty: wanted_ty, mutable: false, span });
            body.params.push(local);
            let root = body.root;
            for (name, global) in members {
                let member = body.push_expr(HirExpr { kind: ExprKind::GlobalGet { item: *global }, ty: class_ty, span });
                let member_key = key((name, member), &mut body);
                let wanted = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty: wanted_ty, span });
                let test = this.compare_pair(CmpOp::Eq, member_key, wanted, span, &mut body)?;
                let found = body.push_block(span);
                let answer = body.push_expr(HirExpr { kind: ExprKind::GlobalGet { item: *global }, ty: class_ty, span });
                body.push_stmt_to_block(found, HirStmt::Return(Some(answer)));
                body.push_stmt_to_block(root, HirStmt::If { cond: test, then_block: found, else_block: None });
            }
            let wanted = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty: wanted_ty, span });
            let message = if let Some(suffix) = &asked.suffix {
                let shown = body.push_expr(HirExpr { kind: ExprKind::PyRepr { value: wanted }, ty: str_ty, span });
                let rest = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::String(suffix.clone())), ty: str_ty, span });
                this.python_arithmetic(PythonArithmetic::Plain(BinOp::Add), shown, rest, span, &mut body)?
            } else {
                wanted
            };
            let chain: &[&str] = if asked.error == "KeyError" { &["KeyError", "LookupError"] } else { &["ValueError"] };
            let classes = chain.iter().chain(&["Exception", "BaseException"]).map(|class| this.intern_name(class)).collect();
            let exception_ty = this.py_exception_type();
            let error = body.push_expr(HirExpr { kind: ExprKind::PyExceptionNew { classes, args: vec![message] }, ty: exception_ty, span });
            body.push_stmt_to_block(root, HirStmt::Throw(error));
            Ok((body, Param { name: wanted_name, local, ty: wanted_ty, span }))
        })?;
        let body_id = self.ctx.krate.push_body(body);
        let name = self.intern_synthesized_name(&asked.function);
        let item = self.ctx.krate.push_item(Item::Function(Function {
            name,
            span,
            type_params: Vec::new(),
            params: vec![param],
            rest: None,
            required_params: Some(1),
            length: None,
            return_ty: class_ty,
            is_async: false,
            is_test: false,
            body: Some(body_id),
            owner: FunctionOwner::Module,
        }));
        self.pending_module_items.push(item);
        Ok(item)
    }

    /// The `Enum` class an expression names: `Color`, `Outer.Color`.
    fn enum_class_denoted(&self, expr: &Expr) -> Option<&crate::enum_class::EnumClass> {
        match expr {
            Expr::Name(name) if self.scope.locals.contains_key(name.id.as_str()) => None,
            Expr::Name(name) => self.enum_class_named(name.id.as_str()),
            other => self.ctx.enum_classes.get(&self.attribute_class(other)?),
        }
    }

    /// The `Enum` class the module names `spelled`, also by an import's alias.
    fn enum_class_named(&self, spelled: &str) -> Option<&crate::enum_class::EnumClass> {
        let name = match self.items.get(spelled).map(|item| self.item_ref(*item)) {
            Some(Item::Class(class)) => self.ctx.krate.symbols.get(class.name)?,
            _ => spelled,
        };
        self.ctx.enum_classes.get(name)
    }

    /// `Class["NAME"]` for an `Enum` class: the member of that name, or the
    /// `KeyError` when there is none.
    fn enum_subscript_expression(&mut self, sub: &ruff_python_ast::ExprSubscript, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(enum_class) = self.enum_class_denoted(&sub.value).cloned() else {
            return Ok(None);
        };
        let span = self.span(sub.range);
        let class_ty = self.intern_type(Type::Class { name: enum_class.class, args: Vec::new() });
        if let Expr::StringLiteral(wanted) = sub.slice.as_ref()
            && let Some(item) = enum_class.member(wanted.value.to_str())
        {
            return Ok(Some(body.push_expr(HirExpr { kind: ExprKind::GlobalGet { item }, ty: class_ty, span })));
        }
        let wanted = self.expression(&sub.slice, body)?;
        let lookup = self.enum_name_lookup(&enum_class, class_ty, sub.range)?;
        let ty = self.item_expr_type(lookup);
        let callee = body.push_expr(HirExpr { kind: ExprKind::Item(lookup, smelt_hir::TypeArguments::SYNTHESIZED_USE), ty, span });
        Ok(Some(body.push_expr(HirExpr { kind: ExprKind::Call { callee, args: vec![wanted] }, ty: class_ty, span })))
    }

    /// `Class(value)` for an `Enum` class: the member lookup.
    fn enum_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(enum_class) = self.enum_class_denoted(&call.func).cloned() else {
            return Ok(None);
        };
        let span = self.span(call.range());
        let [value_arg] = call.arguments.args.as_ref() else {
            return Err(SmeltError::unsupported(span, "an Enum class called takes one value to look up"));
        };
        if !call.arguments.keywords.is_empty() {
            return Err(SmeltError::unsupported(span, "an Enum class called takes no keyword argument"));
        }
        let given = self.expression(value_arg, body)?;
        // `Level(Level.LOW)` is that member, and one of another `IntEnum` is
        // looked up by its number.
        let class_ty = self.intern_type(Type::Class { name: enum_class.class, args: Vec::new() });
        if Self::expr_ty(body, given) == class_ty {
            return Ok(Some(given));
        }
        let value = self.member_value(given, body);
        let callee_ty = self.item_expr_type(enum_class.lookup);
        let callee = body.push_expr(HirExpr { kind: ExprKind::Item(enum_class.lookup, smelt_hir::TypeArguments::SYNTHESIZED_USE), ty: callee_ty, span });
        Ok(Some(body.push_expr(HirExpr { kind: ExprKind::Call { callee, args: vec![value] }, ty: class_ty, span })))
    }

    /// The `Enum` class `class` names, used as a value: the list of its members
    /// in definition order.
    fn enum_members_expression(&mut self, class: &Expr, body: &mut Body) -> Option<smelt_hir::ExprId> {
        let span = self.span(class.range());
        let enum_class = self.enum_class_denoted(class)?.clone();
        let class_ty = self.intern_type(Type::Class { name: enum_class.class, args: Vec::new() });
        let list_ty = self.intern_type(Type::List(class_ty));
        let items = enum_class
            .members
            .iter()
            .map(|(_, global)| body.push_expr(HirExpr { kind: ExprKind::GlobalGet { item: *global }, ty: class_ty, span }))
            .collect();
        Some(body.push_expr(HirExpr { kind: ExprKind::ListLit(items), ty: list_ty, span }))
    }
}
