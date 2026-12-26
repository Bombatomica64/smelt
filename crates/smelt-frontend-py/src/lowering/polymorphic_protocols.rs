// Protocols that a function generic on its own implements.
// Included into lowering.rs via include!, so this file uses plain comments.
//
//     class Same(Protocol):
//         def __call__[T](self, value: T) -> T: ...
//
//     def pick(loud: bool) -> Same:
//         return shout if loud else quiet
//
// No Rust function pointer or closure is generic: `Fn(T) -> T` is one type's.
// So such a protocol is a class that holds the function at values of any type,
// and whose `__call__` is generic and gives back what it was called for:
//
//     class Same:
//         def __init__(self, held: Callable[[Any], Any]) -> None: ...
//         def __call__[T](self, value: T) -> T:
//             return self.held(value)
//
// A function given where one is expected is that class of it. The parameters
// of `__call__` that are inside a container stay as they are, refused: holding
// them would copy the container.

/// The attribute with the function.
const HELD_FUNCTION: &str = "__smelt_function";

/// The class that `class` is when it is a protocol of a function generic on
/// its own. `vars` are the type variables the module declares.
fn polymorphic_protocol(class: &StmtClassDef, vars: &HashSet<String>) -> Option<StmtClassDef> {
    let method = lone_call_method(class)?;
    let params = listed_params(class);
    let mut own = ModuleBuilder::declared_type_param_names(method.type_params.as_deref());
    own.extend(vars.iter().filter(|var| !params.contains(var)).cloned());
    let written = &method.parameters;
    let is_positional = written.vararg.is_none() && written.kwarg.is_none() && written.kwonlyargs.is_empty() && written.iter_non_variadic_params().all(|param| param.default.is_none());
    let annotations = written.iter_non_variadic_params().skip(1).map(|param| param.parameter.annotation.as_deref()).collect::<Option<Vec<_>>>()?;
    let answer_type = method.returns.as_deref()?;
    let names_own = |annotation: &Expr| mentions_one_of(annotation, own.iter().map(String::as_str));
    if !is_positional || !annotations.iter().copied().chain([answer_type]).any(names_own) {
        return None;
    }
    let held = |annotation: &Expr| match annotation {
        plain if !names_own(plain) => Some(plain.clone()),
        whole if is_type_or_none(whole) => Some(name_expr("Any", whole.range())),
        _ => None,
    };
    let takes = annotations.into_iter().map(held).collect::<Option<Vec<_>>>()?;
    let gives = held(answer_type)?;
    let passed = written.iter_non_variadic_params().skip(1).map(|param| param.name().as_str()).collect::<Vec<_>>().join(", ");
    let slots = vec!["Any"; takes.len()].join(", ");
    let source = format!("def __init__(self, {HELD_FUNCTION}: Callable[[{slots}], Any]) -> None:\n    self.{HELD_FUNCTION} = {HELD_FUNCTION}\nreturn self.{HELD_FUNCTION}({passed})");
    let mut parts = synthesized_statements(&source, method.range).into_iter();
    let (Some(Stmt::FunctionDef(mut init)), Some(answer)) = (parts.next(), parts.next()) else {
        return None;
    };
    let callable = init.parameters.args.last_mut()?.parameter.annotation.as_deref_mut()?;
    if let Expr::Subscript(subscript) = callable
        && let Expr::Tuple(signature) = subscript.slice.as_mut()
        && let [Expr::List(slot_types), result] = signature.elts.as_mut_slice()
    {
        slot_types.elts = takes;
        *result = gives;
    }
    let mut call = method.clone();
    call.body = std::iter::once(answer).collect();
    let mut made = class.clone();
    made.body = [Stmt::FunctionDef(init), Stmt::FunctionDef(call)].into_iter().collect();
    made.arguments = class.arguments.clone().filter(|_| !params.is_empty() && class.type_params.is_none());
    for base in made.arguments.iter_mut().flat_map(|arguments| arguments.args.iter_mut()) {
        if let Expr::Subscript(subscript) = base
            && expr_type_name(&subscript.value) == Some("Protocol")
        {
            *subscript.value = name_expr("Generic", subscript.value.range());
        }
    }
    Some(made)
}

/// The type parameters of `class`: its own `[A, B]`, which may have the name of
/// a type variable of the module, and those its bases list, `Protocol[A, B]`.
fn listed_params(class: &StmtClassDef) -> Vec<String> {
    let mut names = ModuleBuilder::declared_type_param_names(class.type_params.as_deref());
    for base in class.arguments.iter().flat_map(|arguments| &arguments.args) {
        if let Expr::Subscript(subscript) = base {
            let listed = subscript.slice.as_tuple_expr().map_or_else(|| std::slice::from_ref(subscript.slice.as_ref()), |tuple| &tuple.elts);
            names.extend(listed.iter().filter_map(expr_simple_name).map(str::to_owned));
        }
    }
    names
}

/// Whether `annotation` is a name, or one that may be `None`.
fn is_type_or_none(annotation: &Expr) -> bool {
    match annotation {
        Expr::BinOp(union) => [&union.left, &union.right].into_iter().all(|arm| is_type_or_none(arm)),
        other => other.is_name_expr() || other.is_none_literal_expr(),
    }
}

impl ModuleBuilder<'_> {
    /// `module` with the protocols of functions generic on their own written as
    /// classes, or `None` when it has none.
    fn with_polymorphic_protocols_written(&self, module: &ModModule) -> Option<ModModule> {
        let vars = module.body.iter().filter_map(type_param_declaration_name).map(str::to_owned).chain(self.type_param_names.iter().cloned()).collect::<HashSet<_>>();
        let made = |stmt: &Stmt| match stmt {
            Stmt::ClassDef(class) => polymorphic_protocol(class, &vars),
            _ => None,
        };
        let classes = module.body.iter().map(made).collect::<Vec<_>>();
        if classes.iter().all(Option::is_none) {
            return None;
        }
        let mut rewritten = module.clone();
        for (stmt, class) in rewritten.body.iter_mut().zip(classes) {
            if let Some(class) = class {
                *stmt = Stmt::ClassDef(class);
            }
        }
        Some(rewritten)
    }

    /// The class that a protocol of functions generic on their own is, when `ty`
    /// is one, or one that may be `None`.
    fn polymorphic_protocol_class(&mut self, ty: TypeId) -> Option<Symbol> {
        let present = match self.ctx.krate.types.get(ty)? {
            Type::Optional(present, _) => *present,
            _ => ty,
        };
        let Type::Class { name, .. } = self.ctx.krate.types.get(present)? else {
            return None;
        };
        let class = *name;
        let field = self.intern_name(HELD_FUNCTION);
        self.field_type(present, field).ok().map(|_| class)
    }

    /// Whether a function given for a `ty` takes its types from it.
    fn takes_functions(&mut self, ty: TypeId) -> bool {
        self.callable_type(ty).is_some() || self.polymorphic_protocol_class(ty).is_some()
    }

    /// The class to make of `function` where `slot` is expected: a protocol of
    /// functions generic on their own, given a function.
    fn polymorphic_wrapper(&mut self, function: &Expr, slot: TypeId, body: &Body) -> Option<ruff_python_ast::ExprCall> {
        let class = self.polymorphic_protocol_class(slot)?;
        let is_function = match function {
            Expr::Lambda(_) => true,
            Expr::Name(name) => match self.scope.locals.get(name.id.as_str()) {
                Some(local) => matches!(self.ctx.krate.types.get(Self::local_ty(body, *local)), Some(Type::Function(_))),
                None => self.items.get(name.id.as_str()).is_some_and(|item| matches!(self.item_ref(*item), Item::Function(_))),
            },
            _ => false,
        };
        let is_other_instance = self.callable_instance(function, body).is_some_and(|instance| !matches!(self.ctx.krate.types.get(instance), Some(Type::Class { name, .. }) if *name == class));
        if !is_function && !is_other_instance {
            return None;
        }
        let item = self.ctx.krate.items.iter().position(|item| matches!(item, Item::Class(found) if found.name == class))?;
        // Under a name of its own: the module may not import the protocol.
        let maker = format!("__smelt_protocol_{}", self.ctx.krate.symbols.get(class)?);
        self.items.insert(maker.clone(), ItemId(u32::try_from(item).ok()?));
        match synthesized_expression(&format!("{maker}(None)"), function.range())? {
            Expr::Call(mut call) => {
                call.arguments.args = std::iter::once(function.clone()).collect();
                Some(call)
            }
            _ => None,
        }
    }

    /// Refuse to compare a function held as a protocol with anything but
    /// `None`: which function it is is not kept.
    fn require_one_function(&mut self, pair: [smelt_hir::ExprId; 2], span: Span, body: &Body) -> Result<(), SmeltError> {
        let types = pair.map(|value| Self::expr_ty(body, value));
        let is_absent = types.iter().any(|ty| self.ctx.krate.types.get(*ty).is_some_and(Type::is_bare_absent));
        if !is_absent && types.into_iter().any(|ty| self.polymorphic_protocol_class(ty).is_some()) {
            return Err(SmeltError::unsupported(span, "comparing functions held as a protocol with a generic `__call__` is not supported"));
        }
        Ok(())
    }
}
