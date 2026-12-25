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
// An attribute the program stores through a class (`Square.side = 8.0`) is
// looked up when it is read instead (`live_class_attributes.rs`).

/// The comparison methods `@dataclass` writes for a class.
#[derive(Debug, Default)]
struct GeneratedMethods {
    /// Whether that is an `__eq__`.
    equality: bool,
    /// Whether that is a `__hash__`.
    hash: bool,
}

/// What the source says of one class, read before any is lowered.
#[derive(Debug, Default)]
struct ClassSketch {
    /// The names of its bases.
    bases: Vec<String>,
    /// The attributes its body gives a value.
    valued: HashSet<String>,
    /// Those it declares without one: `side: float`.
    declared: HashSet<String>,
    /// Those its `__init__` stores somewhere.
    initialized: HashSet<String>,
    /// The attributes a dataclass annotates, and whether its constructor stores
    /// them: not a `ClassVar[T]`, nor `area: int = field(init=False)`.
    fields: HashMap<String, bool>,
    /// The same, in order, each with whether `==` compares it.
    dataclass_fields: Vec<ComparedField>,
    /// The methods `@dataclass` writes for it.
    generated: GeneratedMethods,
    /// How its instances hash, when it says so itself.
    hash: Option<OwnHash>,
    /// Its functions, a property's among them.
    functions: Vec<StmtFunctionDef>,
    /// Whether `@dataclass` writes its constructor.
    is_dataclass: bool,
    /// Whether a decorator other than `@dataclass`, or a metaclass, may change
    /// what it is.
    is_rebuilt: bool,
}

impl ClassSketch {
    /// Read `class`.
    fn of(class: &StmtClassDef) -> Self {
        let has_metaclass = class.keywords().iter().any(|keyword| keyword.arg.as_deref() == Some("metaclass") && last_name(&keyword.value) != Some("ABCMeta"));
        let mut sketch = Self {
            is_dataclass: is_decorated_with(&class.decorator_list, "dataclass"),
            generated: GeneratedMethods {
                hash: generates_hash(class),
                equality: is_decorated_with(&class.decorator_list, "dataclass") && generates_equality(class),
            },
            dataclass_fields: if is_decorated_with(&class.decorator_list, "dataclass") { declared_compared_fields(class) } else { Vec::new() },
            is_rebuilt: has_metaclass || class.decorator_list.iter().any(|decorator| !is_decorated_with(std::slice::from_ref(decorator), "dataclass")),
            ..Self::default()
        };
        for stmt in &class.body {
            if let Stmt::AnnAssign(StmtAnnAssign { target, annotation, value, .. }) = stmt
                && sketch.is_dataclass
                && let Some(name) = expr_simple_name(target)
            {
                let is_left_out = value.as_deref().and_then(field_call_without_value).is_some_and(|call| is_keyword_false(call, "init"));
                sketch.fields.insert(name.to_owned(), !is_left_out && !is_class_only(annotation));
            }
            match stmt {
                // A value for the constructor alone is no attribute.
                Stmt::AnnAssign(StmtAnnAssign { annotation, .. }) if sketch.is_dataclass && is_init_only(annotation) => {}
                // Nor is what the constructor `@dataclass` writes would make.
                Stmt::AnnAssign(StmtAnnAssign { target, value: Some(value), .. })
                    if sketch.is_dataclass && (field_call_without_value(value).is_some() || writes_init(class) && field_factory(value).is_some()) =>
                {
                    let name = expr_simple_name(target).map(ToOwned::to_owned);
                    sketch.declared.extend(name);
                }
                Stmt::AnnAssign(StmtAnnAssign { target, value, .. }) => {
                    let names = if value.is_some() { &mut sketch.valued } else { &mut sketch.declared };
                    names.extend(expr_simple_name(target).map(ToOwned::to_owned));
                }
                Stmt::Assign(assign) => sketch.valued.extend(assign.targets.iter().filter_map(expr_simple_name).map(ToOwned::to_owned)),
                Stmt::FunctionDef(function) => sketch.functions.push(function.clone()),
                _ => {}
            }
        }
        let finisher = sketch.functions.iter().filter(|function| sketch.is_dataclass && function.name.as_str() == "__post_init__");
        sketch.hash = OwnHash::of(class, &sketch.generated);
        sketch.initialized = sketch.initializer().into_iter().chain(finisher).flat_map(Self::initialized_by).collect();
        sketch
    }

    /// The attributes `initializer` stores somewhere on its instance.
    fn initialized_by(initializer: &StmtFunctionDef) -> HashSet<String> {
        let receiver = initializer.parameters.iter_non_variadic_params().next().map(|param| param.parameter.name.as_str());
        let stores = ModuleBuilder::assigned_attribute_paths(&initializer.body);
        stores.into_iter().filter(|(owner, _)| Some(owner.as_str()) == receiver).map(|(_, name)| name).collect()
    }

    /// Its own `__init__`.
    fn initializer(&self) -> Option<&StmtFunctionDef> {
        self.functions.iter().rev().find(|function| function.name.as_str() == "__init__")
    }

    /// Whether it defines the function `name`.
    fn has_function(&self, name: &str) -> bool {
        self.functions.iter().any(|function| function.name.as_str() == name)
    }

    /// Whether its instances have an attribute `name` by what it says itself.
    fn has_attribute(&self, name: &str) -> bool {
        self.declared.contains(name) || self.valued.contains(name) || self.initialized.contains(name)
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
        let mut properties = HashSet::new();
        for owner in &mro {
            let Some(item) = self.class_item_named(*owner) else {
                continue;
            };
            for value in &item.static_fields {
                if !found.iter().any(|known| known.value.name == value.name) && self.ctx.krate.symbols.get(value.name).is_none_or(|name| !properties.contains(name)) {
                    found.push(InstanceDefault { value: value.clone(), owner: *owner });
                }
            }
            // An instance has what a property gives, not a value of a class
            // above it.
            properties.extend(self.own_properties(*owner));
        }
        found.retain(|default| !self.is_live_attribute(class, default.value.name) && mro.iter().any(|owner| self.declares_instance_field(*owner, default.value.name)));
        found
    }

    /// The names of the properties `class` itself has.
    fn own_properties(&self, class: Symbol) -> impl Iterator<Item = &str> {
        let sketch = self.ctx.krate.symbols.get(class).and_then(|name| self.program_classes.sketches.get(name));
        let functions = sketch.into_iter().flat_map(|found| &found.functions);
        functions.filter(|function| is_property_accessor(function, false)).map(|function| function.name.as_str())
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

    /// What building an instance of `class` does with attribute `name`.
    fn construction_use(&self, class: Symbol, name: Symbol) -> AttributeUse {
        let (Some(class_name), Some(attribute)) = (self.ctx.krate.symbols.get(class), self.ctx.krate.symbols.get(name)) else {
            return AttributeUse::Untouched;
        };
        self.program_classes.construction_use(class_name, attribute)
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
            let passed_ty = self.beside_absence(default.value.ty);
            let optional_ty = self.intern_type(Type::Optional(passed_ty, smelt_hir::Absence::Undefined));
            let param = body.push_local(LocalDecl { name: Some(param_sym), ty: optional_ty, mutable: false, span });
            body.params.push(param);
            params.push(Param { name: param_sym, local: param, ty: optional_ty, span });
            let optional = body.push_expr(HirExpr { kind: ExprKind::Local(param), ty: optional_ty, span });
            let Some(fallback) = Self::class_variable_read(&default.value, span, body) else {
                continue;
            };
            let own = self.beside_absence_value(fallback, passed_ty, body);
            let value = body.push_expr(HirExpr { kind: self.argument_or_default(optional, own, passed_ty), ty: passed_ty, span });
            let given = body.push_local(LocalDecl { name: Some(param_sym), ty: default.value.ty, mutable: false, span });
            let binding = body.push_pattern(HirPattern::Binding(given));
            let pat = if passed_ty == default.value.ty { binding } else { body.push_pattern(HirPattern::Tuple(vec![binding])) };
            body.push_stmt(HirStmt::Let { pat, ty: passed_ty, value: Some(value) });
            self.scope.locals.insert(param_name, given);
        }
        Ok(())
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
            let receiver = body.push_expr(HirExpr { kind: ExprKind::Local(self_local), ty: class_ty, span });
            let target = self.attribute_place(receiver, default.value.name, span, body)?;
            let written = self.at_dynamic_slot(given, self.place_value_type(target, body), body)?;
            let value = self.stored_in(written, target, body);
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

    /// The fields of a `base` instance that a constructor of `class` does not
    /// copy: those `class` has a value of its own for, and those it has a
    /// property for, which no constructor above stores: one that does is a
    /// method (`construction_flow.rs`).
    fn fields_kept_from_base(&self, class: Symbol, base: Symbol) -> HashSet<Symbol> {
        let own = self.instance_defaults(class).into_iter();
        let mut kept = own
            .filter(|default| default.owner == class && self.construction_use(base, default.value.name) == AttributeUse::Untouched)
            .map(|default| default.value.name)
            .collect::<HashSet<_>>();
        let symbols = &self.ctx.krate.symbols;
        if let Some(class_name) = symbols.get(class).filter(|name| !self.program_classes.has_own_constructor_kind(name)) {
            let above = self.class_mro(base).into_iter().filter_map(|owner| self.class_item_named(owner));
            let names = above.flat_map(|item| &item.fields).map(|field| field.name);
            kept.extend(names.filter(|name| symbols.get(*name).is_some_and(|attribute| self.program_classes.has_property(class_name, attribute))));
        }
        kept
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
                args.push(self.beside_absence_value(value, passed_ty, body));
            }
        }
        Ok(())
    }

    /// Whether the instances of `class` are built with a value of `name`.
    fn declares_default(&self, class: Symbol, name: Symbol) -> bool {
        self.instance_defaults(class).iter().any(|default| default.value.name == name)
    }
}
