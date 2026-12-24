// The values a class body gives its attributes: `side: float = 3.0`.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// Such a value is an attribute of the class. An instance reads it until it has
// an attribute of its own by that name, so every instance is built with it: the
// constructor stores it in the instance's field before anything else runs. The
// value is evaluated once, when the class statement runs, and is the same
// object for all of them (`items: list[int] = []` is one shared list): a
// literal is written where it is needed, anything else is a module global, as a
// parameter's default is (`default_params.rs`).
//
// A subclass that gives the attribute another value builds its instances with
// that one. Its constructor makes a base instance and copies the fields
// (`super_init_statement`, `synthesize_inherited_init`), so what the base's
// constructor does with the attribute decides:
//
// * it never looks at it: the subclass keeps its own value;
// * it stores the attribute before it could read it: the stored value is the
//   instance's, whatever the classes say;
// * it reads it, or stores it only sometimes: the base must start from the
//   subclass's value, which it takes as one more parameter
//   (`__smelt$class$<name>`), left out by every other caller.
//
// An attribute the program stores through its class (`Square.side = 8.0`) is
// one live value instead (`class_variables.rs`), and has no instance field.

/// What the source says of one class, read before any is lowered.
#[derive(Debug, Default)]
struct ClassSketch {
    /// The names of its bases.
    bases: Vec<String>,
    /// The attributes its body gives a value.
    valued: HashSet<String>,
    /// Its own `__init__`.
    initializer: Option<StmtFunctionDef>,
    /// The names of its methods, a property's among them.
    methods: HashSet<String>,
}

impl ClassSketch {
    /// Read `class`.
    fn of(class: &StmtClassDef) -> Self {
        let mut sketch = Self::default();
        for stmt in &class.body {
            match stmt {
                Stmt::AnnAssign(StmtAnnAssign { target, value: Some(_), .. }) => sketch.valued.extend(expr_simple_name(target).map(ToOwned::to_owned)),
                Stmt::Assign(assign) => sketch.valued.extend(assign.targets.iter().filter_map(expr_simple_name).map(ToOwned::to_owned)),
                Stmt::FunctionDef(function) => {
                    if function.name.as_str() == "__init__" {
                        sketch.initializer = Some(function.clone());
                    }
                    sketch.methods.insert(function.name.to_string());
                }
                _ => {}
            }
        }
        sketch
    }
}

/// What building an instance does with one of its attributes before the
/// constructor returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AttributeUse {
    /// Nothing.
    Untouched,
    /// It is stored, always, and not read before.
    Stored,
    /// It may be read before it is stored, or is stored only on some paths.
    Observed,
}

/// Whether some code may look at attribute `name` of the instance `receiver`:
/// it names the attribute, calls a method or reads a property of the instance,
/// or hands the instance to something else.
struct AttributeSearch<'a> {
    /// The instance's name in the code.
    receiver: &'a str,
    /// The attribute.
    name: &'a str,
    /// The method names of the program's classes.
    methods: &'a HashSet<String>,
    /// Whether it may.
    found: bool,
    /// Whether the code returns.
    returns: bool,
}

impl<'a> ruff_python_ast::visitor::Visitor<'a> for AttributeSearch<'_> {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        self.returns |= matches!(stmt, Stmt::Return(_));
        ruff_python_ast::visitor::walk_stmt(self, stmt);
    }

    fn visit_expr(&mut self, expr: &'a Expr) {
        match expr {
            Expr::Attribute(attribute) if expr_simple_name(&attribute.value) == Some(self.receiver) => {
                let member = attribute.attr.as_str();
                self.found |= member == self.name || self.methods.contains(member);
            }
            Expr::Name(name) => self.found |= name.id.as_str() == self.receiver,
            _ => ruff_python_ast::visitor::walk_expr(self, expr),
        }
    }
}

/// Marks the names an earlier line of a class body bound (`k: int = n + 1`)
/// with [`class_value_param`]'s spelling, under which `class_value` binds them.
/// A lambda and a comprehension, its first iterable aside, do not see the class
/// body's names.
struct ClassBodyNames<'a> {
    /// The names bound so far.
    bound: &'a HashSet<String>,
    /// Those the value reads.
    read: std::cell::RefCell<HashSet<String>>,
}

impl ClassBodyNames<'_> {
    /// Rewrite the one part of a comprehension the class body evaluates.
    fn visit_first_iterable(&self, generators: &mut [ruff_python_ast::Comprehension]) {
        if let Some(first) = generators.first_mut() {
            ruff_python_ast::visitor::transformer::Transformer::visit_expr(self, &mut first.iter);
        }
    }
}

impl ruff_python_ast::visitor::transformer::Transformer for ClassBodyNames<'_> {
    fn visit_expr(&self, expr: &mut Expr) {
        match expr {
            Expr::Lambda(_) => {}
            Expr::ListComp(ruff_python_ast::ExprListComp { generators, .. })
            | Expr::SetComp(ruff_python_ast::ExprSetComp { generators, .. })
            | Expr::Generator(ruff_python_ast::ExprGenerator { generators, .. }) => self.visit_first_iterable(generators),
            Expr::DictComp(comprehension) => self.visit_first_iterable(&mut comprehension.generators),
            Expr::Name(name) if self.bound.contains(name.id.as_str()) => {
                self.read.borrow_mut().insert(name.id.to_string());
                name.id = class_value_param(&name.id).into();
            }
            _ => ruff_python_ast::visitor::transformer::walk_expr(self, expr),
        }
    }
}

/// A value the instances of a class are built with.
#[derive(Debug, Clone)]
struct InstanceDefault {
    /// The class attribute.
    value: smelt_hir::StaticField,
    /// The class that gives it.
    owner: Symbol,
}

/// The name of the constructor parameter that takes a subclass's value of
/// attribute `name`.
fn class_value_param(name: &str) -> String {
    format!("{CLASS_VALUE_PARAM}{name}")
}

/// The last name of the class `qualified`: what a base expression and a store
/// are recorded under, whichever class it is nested in.
fn bare_class_name(qualified: &str) -> &str {
    qualified.rsplit('.').next().unwrap_or(qualified)
}

/// What the names of those parameters begin with.
const CLASS_VALUE_PARAM: &str = "__smelt$class$";

impl ModuleBuilder<'_> {
    /// Lower the value `expr` that the body of `class_name` gives `name`, as
    /// the class attribute `field` (its type declared or inherited as
    /// `declared`; with neither, the value's own).
    #[expect(clippy::too_many_arguments, reason = "the attribute, its value and the class body it is read in")]
    fn class_value(
        &mut self,
        class_name: &str,
        name: &str,
        declared: Option<TypeId>,
        expr: &Expr,
        earlier: &[smelt_hir::StaticField],
        span: Span,
    ) -> Result<smelt_hir::StaticField, SmeltError> {
        let bound = earlier.iter().filter_map(|field| self.ctx.krate.symbols.get(field.name).map(ToOwned::to_owned)).collect::<HashSet<_>>();
        let names = ClassBodyNames { bound: &bound, read: std::cell::RefCell::default() };
        let mut value = expr.clone();
        ruff_python_ast::visitor::transformer::Transformer::visit_expr(&names, &mut value);
        let read = names.read.into_inner();
        let mut init = Body::new(None, span);
        let lowered = self.with_fn_scope(FnKind::Sync, |this| {
            for field in earlier {
                let field_name = this.ctx.krate.symbols.get(field.name).unwrap_or_default().to_owned();
                if !read.contains(&field_name) {
                    continue;
                }
                let Some(current) = Self::class_variable_read(field, span, &mut init) else {
                    continue;
                };
                let local = init.push_local(LocalDecl { name: Some(field.name), ty: field.ty, mutable: false, span });
                let pat = init.push_pattern(HirPattern::Binding(local));
                init.push_stmt(HirStmt::Let { pat, ty: field.ty, value: Some(current) });
                this.scope.locals.insert(class_value_param(&field_name), local);
            }
            this.expression_with_hint(&value, &mut init, declared)
        })?;
        let own_ty = Self::expr_ty(&init, lowered);
        let ty = declared.unwrap_or(own_ty);
        if matches!(self.ctx.krate.types.get(ty), Some(Type::Function { .. })) || self.is_descriptor(own_ty) {
            return Err(SmeltError::unsupported(
                self.span(expr.range()),
                format!("class '{class_name}': reading `{name}` through an instance binds this value to it, which is not supported"),
            ));
        }
        let literal = usize::try_from(lowered.0).ok().and_then(|index| init.exprs.get(index)).and_then(|found| match &found.kind {
            ExprKind::Literal(literal) if own_ty == ty || matches!(literal, Literal::None) => Some(literal.clone()),
            _ => None,
        });
        let storage = match literal {
            Some(_) => None,
            None => Some(self.shared_value(name, ty, (init, lowered), expr.range())),
        };
        Ok(smelt_hir::StaticField {
            name: self.intern_name(name),
            ty,
            visibility: Visibility::Public,
            value: literal,
            mutable: false,
            storage,
            span,
            inherited: None,
        })
    }

    /// Whether a value of type `ty` in a class body answers reads through an
    /// instance itself (`__get__`).
    fn is_descriptor(&self, ty: TypeId) -> bool {
        let Some(&Type::Class { name, .. }) = self.ctx.krate.types.get(ty) else {
            return false;
        };
        self.class_mro(name).into_iter().any(|class| self.own_method_named(class, "__get__").is_some())
    }

    /// The values the instances of `class` are built with: for each attribute
    /// with an instance field, that of the nearest class of its MRO giving one.
    fn instance_defaults(&self, class: Symbol) -> Vec<InstanceDefault> {
        let mro = self.class_mro(class);
        let mut found: Vec<InstanceDefault> = Vec::new();
        for owner in &mro {
            let Some(item) = self.class_item_named(*owner) else {
                continue;
            };
            for value in &item.static_fields {
                if !found.iter().any(|known| known.value.name == value.name) {
                    found.push(InstanceDefault { value: value.clone(), owner: *owner });
                }
            }
        }
        found.retain(|default| !default.value.mutable && mro.iter().any(|owner| self.declares_instance_field(*owner, default.value.name)));
        found
    }

    /// Whether `class` itself declares the instance field `name`.
    fn declares_instance_field(&self, class: Symbol, name: Symbol) -> bool {
        self.ctx.krate.symbols.get(class).is_some_and(|text| self.declares_field_of(text, name))
            || self.class_item_named(class).is_some_and(|item| item.fields.iter().any(|field| field.name == name))
    }

    /// Whether a class of the program below `class` gives `name` another value.
    fn is_given_below(&self, class: &str, name: &str) -> bool {
        let written = bare_class_name(class);
        let mut above = HashSet::from([written]);
        let mut pending = vec![written];
        while let Some(parent) = pending.pop() {
            let below = self.program_classes.sketches.iter().filter(|(_, sketch)| sketch.bases.iter().any(|base| base == parent));
            for (sub, sketch) in below {
                if sketch.valued.contains(name) {
                    return true;
                }
                let sub_name = bare_class_name(sub);
                if above.insert(sub_name) {
                    pending.push(sub_name);
                }
            }
        }
        false
    }

    /// Whether the program stores `name` through something that is not one of
    /// its classes, which may be an instance.
    fn is_stored_on_an_instance(&self, name: &str) -> bool {
        self.program_classes.stores.iter().any(|(receiver, attribute)| attribute == name && !self.program_classes.sketches.keys().any(|class| bare_class_name(class) == receiver))
    }

    /// What building an instance of `class` does with attribute `name`.
    fn construction_use(&self, class: Symbol, name: Symbol) -> AttributeUse {
        let (Some(class_name), Some(attribute)) = (self.ctx.krate.symbols.get(class), self.ctx.krate.symbols.get(name)) else {
            return AttributeUse::Untouched;
        };
        let base = self.class_item_named(class).and_then(|item| item.base);
        let base_use = || base.map_or(AttributeUse::Untouched, |parent| self.construction_use(parent, name));
        let Some(sketch) = self.program_classes.sketches.get(class_name) else {
            return AttributeUse::Untouched;
        };
        if self.class_item_named(class).is_some_and(|item| matches!(item.kind, ClassKind::DataclassLike { .. })) && self.declares_instance_field(class, name) {
            return AttributeUse::Stored;
        }
        let Some(initializer) = &sketch.initializer else {
            return base_use();
        };
        let Some(receiver) = initializer.parameters.iter_non_variadic_params().next() else {
            return AttributeUse::Untouched;
        };
        let methods = self.program_classes.sketches.values().flat_map(|found| found.methods.iter().cloned()).collect::<HashSet<_>>();
        self.initializer_use(initializer, receiver.parameter.name.as_str(), attribute, &methods, &base_use)
    }

    /// What the statements of `initializer`, whose instance is `receiver`, do
    /// with attribute `name`; `base_use` is what `super().__init__(..)` does.
    #[expect(clippy::too_many_arguments, reason = "one initializer and what is asked of it")]
    #[expect(clippy::unused_self, reason = "one of the questions the constructor lowering asks")]
    fn initializer_use(
        &self,
        initializer: &StmtFunctionDef,
        receiver: &str,
        name: &str,
        methods: &HashSet<String>,
        base_use: &dyn Fn() -> AttributeUse,
    ) -> AttributeUse {
        let search = |visit: &dyn Fn(&mut AttributeSearch<'_>)| {
            let mut found = AttributeSearch { receiver, name, methods, found: false, returns: false };
            visit(&mut found);
            found
        };
        let is_the_attribute = |target: &Expr| matches!(target, Expr::Attribute(attribute) if attribute.attr.as_str() == name && expr_simple_name(&attribute.value) == Some(receiver));
        let mut may_have_returned = false;
        for stmt in &initializer.body {
            let stored = match stmt {
                Stmt::Assign(assign) if matches!(assign.targets.as_slice(), [target] if is_the_attribute(target)) => Some(assign.value.as_ref()),
                Stmt::AnnAssign(assign) if is_the_attribute(&assign.target) => assign.value.as_deref(),
                _ => None,
            };
            let base_call = match stmt {
                Stmt::Expr(expression) => match expression.value.as_ref() {
                    Expr::Call(call) if Self::super_receiver_method(call) == Some("__init__") => Some(call),
                    _ => None,
                },
                _ => None,
            };
            let seen = search(&|found| match (stored, base_call) {
                (Some(value), _) => ruff_python_ast::visitor::Visitor::visit_expr(found, value),
                (None, Some(call)) => ruff_python_ast::visitor::Visitor::visit_arguments(found, &call.arguments),
                (None, None) => ruff_python_ast::visitor::Visitor::visit_stmt(found, stmt),
            });
            may_have_returned |= seen.returns;
            let step = match (seen.found, stored, base_call) {
                (true, ..) => AttributeUse::Observed,
                (false, Some(_), _) => AttributeUse::Stored,
                (false, None, Some(_)) => base_use(),
                (false, None, None) => AttributeUse::Untouched,
            };
            match step {
                AttributeUse::Untouched => {}
                AttributeUse::Stored if may_have_returned => return AttributeUse::Observed,
                AttributeUse::Stored | AttributeUse::Observed => return step,
            }
        }
        AttributeUse::Untouched
    }

    /// The values the constructor of `class` takes from a subclass's: those a
    /// class below gives anew and that building an instance looks at.
    fn class_value_params(&self, class: Symbol) -> Vec<InstanceDefault> {
        let Some(class_name) = self.ctx.krate.symbols.get(class) else {
            return Vec::new();
        };
        let mut defaults = self.instance_defaults(class);
        defaults.retain(|default| {
            self.ctx.krate.symbols.get(default.value.name).is_some_and(|name| self.is_given_below(class_name, name))
                && self.construction_use(class, default.value.name) == AttributeUse::Observed
        });
        defaults
    }

    /// Declare those parameters of `class`'s constructor in `body`, whose scope
    /// is the current one, each with the class's own value where it is left out.
    fn declare_class_value_params(&mut self, class: Symbol, params: &mut Vec<Param>, body: &mut Body) -> Result<(), SmeltError> {
        for default in self.class_value_params(class) {
            let span = default.value.span;
            let name = self.ctx.krate.symbols.get(default.value.name).unwrap_or_default().to_owned();
            let param_name = class_value_param(&name);
            let param_sym = self.intern_synthesized_name(&param_name);
            let passed_ty = self.passed_class_value_type(default.value.ty);
            let optional_ty = self.intern_type(Type::Optional(passed_ty, smelt_hir::Absence::Undefined));
            let param = body.push_local(LocalDecl { name: Some(param_sym), ty: optional_ty, mutable: false, span });
            body.params.push(param);
            params.push(Param { name: param_sym, local: param, ty: optional_ty, span });
            let optional = body.push_expr(HirExpr { kind: ExprKind::Local(param), ty: optional_ty, span });
            let Some(fallback) = Self::class_variable_read(&default.value, span, body) else {
                continue;
            };
            let own = self.passed_class_value(fallback, passed_ty, body);
            let value = body.push_expr(HirExpr { kind: ExprKind::OptionalCoalesce { optional, fallback: own }, ty: passed_ty, span });
            let given = body.push_local(LocalDecl { name: Some(param_sym), ty: default.value.ty, mutable: false, span });
            let binding = body.push_pattern(HirPattern::Binding(given));
            let pat = if passed_ty == default.value.ty { binding } else { body.push_pattern(HirPattern::Tuple(vec![binding])) };
            body.push_stmt(HirStmt::Let { pat, ty: passed_ty, value: Some(value) });
            self.scope.locals.insert(param_name, given);
        }
        Ok(())
    }

    /// The type a value of type `ty` is passed to such a parameter as: itself,
    /// or where it may be None, which there means no value, a tuple of it.
    fn passed_class_value_type(&mut self, ty: TypeId) -> TypeId {
        if self.type_admits_none(ty) { self.intern_type(Type::Tuple(vec![ty])) } else { ty }
    }

    /// `value` as such a parameter of type `passed_ty` takes it.
    fn passed_class_value(&self, value: smelt_hir::ExprId, passed_ty: TypeId, body: &mut Body) -> smelt_hir::ExprId {
        let is_wrapped = Self::expr_ty(body, value) != passed_ty
            && matches!(self.ctx.krate.types.get(passed_ty), Some(Type::Tuple(items)) if matches!(items.as_slice(), [item] if self.type_admits_none(*item)));
        if !is_wrapped {
            return value;
        }
        let span = Self::expr_span(body, value);
        body.push_expr(HirExpr { kind: ExprKind::TupleLit(vec![value]), ty: passed_ty, span })
    }

    /// The value `default` of the class whose constructor is being lowered: the
    /// one a subclass passed, else the class's.
    fn instance_default_value(&self, default: &InstanceDefault, body: &mut Body) -> Option<smelt_hir::ExprId> {
        let name = self.ctx.krate.symbols.get(default.value.name)?;
        match self.scope.locals.get(&class_value_param(name)) {
            Some(&local) => {
                let ty = Self::local_ty(body, local);
                Some(body.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span: default.value.span }))
            }
            None => Self::class_variable_read(&default.value, default.value.span, body),
        }
    }

    /// Store `defaults` in the fields of the instance `self`.
    fn store_instance_defaults(&mut self, defaults: &[InstanceDefault], body: &mut Body) -> Result<(), SmeltError> {
        let Some(&self_local) = self.scope.locals.get("self") else {
            return Ok(());
        };
        let class_ty = Self::local_ty(body, self_local);
        for default in defaults {
            let span = default.value.span;
            let Some(given) = self.instance_default_value(default, body) else {
                continue;
            };
            let field_ty = self.field_type(class_ty, default.value.name)?;
            let value = self.at_dynamic_slot(given, field_ty, body)?;
            let receiver = body.push_expr(HirExpr { kind: ExprKind::Local(self_local), ty: class_ty, span });
            let target = body.push_expr(HirExpr { kind: ExprKind::Field { receiver, field: default.value.name }, ty: field_ty, span });
            body.push_stmt(HirStmt::Assign { target, value });
        }
        Ok(())
    }

    /// The values a constructor of `class` with the initializer `init` stores
    /// before running it: all but those `init` replaces unread, and those the
    /// base instance of a leading `super().__init__(..)` brings.
    fn defaults_before(&self, class: Symbol, init: &StmtFunctionDef) -> Vec<InstanceDefault> {
        let starts_with_super = init.body.iter().find(|stmt| !matches!(stmt, Stmt::Expr(text) if text.value.is_string_literal_expr())).is_some_and(|stmt| {
            matches!(stmt, Stmt::Expr(first) if matches!(first.value.as_ref(), Expr::Call(call) if Self::super_receiver_method(call) == Some("__init__")))
        });
        let base = self.class_item_named(class).and_then(|item| item.base);
        let mut defaults = self.instance_defaults(class);
        defaults.retain(|default| {
            let brought = starts_with_super && default.owner != class && base.is_some_and(|parent| self.constructor_of(parent).is_some());
            match self.construction_use(class, default.value.name) {
                AttributeUse::Stored => false,
                AttributeUse::Untouched => !brought,
                AttributeUse::Observed => true,
            }
        });
        defaults
    }

    /// The fields a constructor of `class` keeps its own value of when it
    /// copies those of a `base` instance.
    fn fields_kept_from_base(&self, class: Symbol, base: Symbol) -> HashSet<Symbol> {
        self.instance_defaults(class)
            .into_iter()
            .filter(|default| default.owner == class && self.construction_use(base, default.value.name) == AttributeUse::Untouched)
            .map(|default| default.value.name)
            .collect()
    }

    /// Complete the arguments `args` of the constructor of `base`, called to
    /// build an instance of `class`, with `class`'s values.
    #[expect(clippy::too_many_arguments, reason = "the call, the two classes and the lowering position")]
    fn pass_class_values(
        &mut self,
        class: Symbol,
        base: Symbol,
        args: &mut Vec<smelt_hir::ExprId>,
        span: Span,
        body: &mut Body,
    ) -> Result<(), SmeltError> {
        let params = match self.constructor_of(base).map(|item| self.item_ref(item)) {
            Some(Item::Function(function)) => function.params.clone(),
            _ => return Ok(()),
        };
        let none_ty = self.intern_type(Type::UNDEFINED);
        for default in self.instance_defaults(class) {
            let name = self.ctx.krate.symbols.get(default.value.name).unwrap_or_default().to_owned();
            let wanted = class_value_param(&name);
            let found = params.iter().enumerate().find(|(_, param)| self.ctx.krate.symbols.get(param.name) == Some(wanted.as_str()));
            let Some((position, param)) = found else {
                continue;
            };
            let Some(&Type::Optional(passed_ty, _)) = self.ctx.krate.types.get(param.ty) else {
                continue;
            };
            while args.len() < position {
                args.push(body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty: none_ty, span }));
            }
            if let Some(value) = self.instance_default_value(&default, body) {
                args.push(self.passed_class_value(value, passed_ty, body));
            }
        }
        Ok(())
    }

    /// Whether the instances of `class` are built with a value of `name`.
    fn declares_default(&self, class: Symbol, name: Symbol) -> bool {
        self.instance_defaults(class).iter().any(|default| default.value.name == name)
    }
}
