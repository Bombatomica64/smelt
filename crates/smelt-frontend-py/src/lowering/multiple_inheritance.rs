// Constructors that run on the instance itself: `__init__` as an ordinary
// method, and method resolution along the C3 MRO
// (`docs/design/python-multiple-inheritance.md`).
//
// Most constructors make a base instance and copy its fields, as a hand-written
// Rust `new` does. That is wrong when a base's `__init__` depends on the object
// it runs on: it calls a method the subclass overrides, hands `self` out, or
// asks for its class. There, with several bases, and where a class names an
// `__init__` to call it (`Base.__init__(self)`), `__init__` is a method.

/// Finds the calls of an `__init__` by its name in a method.
struct NamedInitializerSearch<'a> {
    /// The classes of the program.
    classes: &'a std::collections::BTreeMap<String, ClassSketch>,
    /// The method's name for the instance.
    receiver: Option<&'a str>,
    /// Whether it calls that of a class of the program: `Base.__init__(self)`.
    of_a_class: bool,
    /// Whether it calls that of the instance: `self.__init__()`.
    of_the_instance: bool,
}

impl<'a> ruff_python_ast::visitor::Visitor<'a> for NamedInitializerSearch<'_> {
    fn visit_expr(&mut self, expr: &'a Expr) {
        if let Expr::Attribute(attribute) = expr
            && attribute.attr.as_str() == "__init__"
            && let Some(named) = last_name(&attribute.value)
        {
            let is_instance = self.receiver == Some(named);
            self.of_the_instance |= is_instance;
            self.of_a_class |= !is_instance && self.classes.contains_key(named);
        }
        ruff_python_ast::visitor::walk_expr(self, expr);
    }
}

/// What `method` takes after its instance: whether each may be left out, and its type.
fn listed_arguments(method: &StmtFunctionDef) -> Vec<(bool, Option<ruff_python_ast::comparable::ComparableExpr<'_>>)> {
    let params = method.parameters.iter_non_variadic_params().skip(1);
    params.map(|param| (param.default.is_some(), param.parameter.annotation.as_deref().map(Into::into))).collect()
}

/// Whether `below`, the `__init__` of a subclass, takes what `above` does.
fn takes_the_arguments_of(below: &StmtFunctionDef, above: &StmtFunctionDef) -> bool {
    let (taken, given) = (listed_arguments(below), listed_arguments(above));
    taken.len() >= given.len()
        && taken.iter().zip(&given).all(|((_, one), (_, other))| one == other)
        && taken.iter().skip(given.len()).all(|(is_optional, _)| *is_optional)
}

impl ProgramClasses {
    /// The classes whose `__init__` is a method: those related to a class with
    /// several bases, to one that inherits or calls an `__init__` that needs the
    /// instance itself, or to one that calls an `__init__` by its name. Related classes agree, because a base's constructor
    /// is lowered before the subclass that decides.
    ///
    /// A class with a `__new__`, a metaclass or a decorator that rebuilds it has
    /// a constructor of its own kind, so the classes related to one keep theirs,
    /// several bases aside: those are checked where they are lowered.
    fn method_init_classes(&self) -> &HashSet<String> {
        self.method_init.get_or_init(|| {
            let mut classes = HashSet::new();
            for class in self.sketches.keys() {
                let related = || self.related_classes(class);
                let is_asked = || self.needs_instance(class) || self.names_an_initializer(class);
                if self.has_several_bases(class) || (is_asked() && !related().iter().any(|other| self.has_own_constructor_kind(other))) {
                    classes.extend(related());
                }
            }
            classes
        })
    }

    /// Whether `class` lists two or more of the program's classes as bases.
    fn has_several_bases(&self, class: &str) -> bool {
        let written = &self.hierarchy().written;
        self.sketches.get(class).is_some_and(|sketch| sketch.bases.iter().filter(|base| written.contains_key(*base)).count() > 1)
    }

    /// Whether an `__init__` of a class above `class` needs the instance.
    fn needs_instance(&self, class: &str) -> bool {
        if self.hierarchy().mro(class).len() < 2 {
            return false;
        }
        let mut construction = Construction::new(self, class, "");
        construction.initialize(0, Presence::Unset);
        construction.needs_instance
    }

    /// Whether a method of `class` calls an `__init__` by its name. That of the
    /// instance may be one of a class below, which has to take the same arguments.
    fn names_an_initializer(&self, class: &str) -> bool {
        let Some(sketch) = self.sketches.get(class) else {
            return false;
        };
        let calls = |wanted: fn(&NamedInitializerSearch<'_>) -> bool| {
            sketch.functions.iter().any(|function| {
                let receiver = function.parameters.iter_non_variadic_params().next().map(|param| param.parameter.name.as_str());
                let mut search = NamedInitializerSearch { classes: &self.sketches, receiver, of_a_class: false, of_the_instance: false };
                ruff_python_ast::visitor::Visitor::visit_body(&mut search, &function.body);
                wanted(&search)
            })
        };
        let is_answered_below = || {
            let own = self.hierarchy().mro(class).iter().find_map(|above| self.sketches.get(above)?.initializer());
            let mut below = self.hierarchy().below(class).iter().filter_map(|name| self.sketches.get(name)?.initializer());
            own.is_none_or(|taken| below.all(|initializer| takes_the_arguments_of(initializer, taken)))
        };
        calls(|search| search.of_a_class) || calls(|search| search.of_the_instance) && is_answered_below()
    }

    /// Whether the constructor of `class` is not the usual one.
    fn has_own_constructor_kind(&self, class: &str) -> bool {
        self.sketches.get(class).is_some_and(|sketch| sketch.is_rebuilt || sketch.has_function("__new__"))
    }

    /// `class` and every class connected to it by base edges.
    fn related_classes(&self, class: &str) -> Vec<String> {
        let hierarchy = self.hierarchy();
        let mut related = vec![class.to_owned()];
        let mut next = 0;
        while let Some(current) = related.get(next).cloned() {
            next = next.saturating_add(1);
            for other in hierarchy.mro(&current).iter().chain(hierarchy.below(&current)) {
                if !related.contains(other) {
                    related.push(other.clone());
                }
            }
        }
        related
    }
}

impl ModuleBuilder<'_> {
    /// Whether `__init__` is a method of the class named `class_name` (its
    /// qualified name, or its last segment for a nested class).
    fn has_method_init(&self, class_name: &str) -> bool {
        let classes = self.program_classes.method_init_classes();
        classes.contains(class_name)
            || matches!(self.program_classes.hierarchy().written.get(class_name), Some(Some(class)) if classes.contains(class))
    }

    /// The method resolution order of the lowered class `class_sym`: itself,
    /// then its program ancestors in C3 order. A class whose bases cannot be
    /// linearized was refused when it was declared; it answers itself alone.
    fn class_mro(&self, class_sym: Symbol) -> Vec<Symbol> {
        // A chain of single bases is its own MRO; only a class with several
        // bases needs the C3 merge.
        let mut chain = vec![class_sym];
        let mut current = self.class_item_named(class_sym);
        while let Some(found) = current {
            if !found.extra_bases.is_empty() {
                chain.clear();
                break;
            }
            match found.base {
                Some(base) if !chain.contains(&base) => {
                    chain.push(base);
                    current = self.class_item_named(base);
                }
                _ => break,
            }
        }
        if !chain.is_empty() {
            return chain;
        }
        let bases_of = |class: Symbol| {
            self.class_item_named(class)
                .map_or_default(Class::program_bases)
        };
        smelt_hir::mro::linearize(class_sym, &bases_of).unwrap_or_else(|_| vec![class_sym])
    }

    /// The instance method named `method` that class `class_sym` itself
    /// declares (inherited and alias methods excluded).
    fn own_method_named(&self, class_sym: Symbol, method: &str) -> Option<ItemId> {
        let class = self.class_item_named(class_sym)?;
        class.methods.iter().chain(&class.static_methods).copied().find(|id| {
            matches!(
                self.item_ref(*id),
                Item::Function(function)
                    if self.ctx.krate.symbols.source(function.name) == Some(method)
            )
        })
    }

    /// The `method` the class after `definer` in `instance_class`'s MRO runs:
    /// the first class following `definer` in that order that declares it.
    /// `None` when no later class does (for `__init__`, that is
    /// `object.__init__`).
    fn method_after_in_mro(
        &self,
        instance_class: Symbol,
        definer: Symbol,
        method: &str,
    ) -> Option<ItemId> {
        let mro = self.class_mro(instance_class);
        let position = mro.iter().position(|class| *class == definer)?;
        mro.iter()
            .skip(position.saturating_add(1))
            .find_map(|class| self.own_method_named(*class, method))
    }

    /// Check the program bases of class `class_name` (first base first): each
    /// must be a lowered program class, none generic, an exception class or a
    /// modeled builtin, and together they must have a C3 linearization.
    fn validate_multiple_bases(
        &self,
        class_name: &str,
        own: Symbol,
        bases: &[Symbol],
        span: Span,
    ) -> Result<(), SmeltError> {
        let refuse =
            |reason: String| Err(SmeltError::no_multiple_inheritance(span, class_name, &reason));
        for base in bases {
            let base_name = self.ctx.krate.symbols.source(*base).unwrap_or_default();
            let Some(class) = self.class_item_named(*base) else {
                return refuse(format!(
                    "needs every base to be a class of this module; '{base_name}' is not"
                ));
            };
            if !class.type_params.is_empty() {
                return refuse(format!("from the generic class '{base_name}' is not supported"));
            }
            if self.exception_classes.contains_key(base_name) {
                return refuse(format!(
                    "from the exception class '{base_name}' is not supported"
                ));
            }
        }
        if self.exception_classes.contains_key(class_name) {
            return refuse("of an exception class is not supported".to_owned());
        }
        let bases_of = |class: Symbol| {
            if class == own {
                return bases.to_vec();
            }
            self.class_item_named(class)
                .map_or_default(Class::program_bases)
        };
        match smelt_hir::mro::linearize(own, &bases_of) {
            Err(smelt_hir::mro::MroError::Inconsistent(_)) => refuse(
                "with these bases has no consistent method resolution order (CPython raises TypeError)"
                    .to_owned(),
            ),
            Err(smelt_hir::mro::MroError::Cycle(_)) => {
                refuse("forms a cycle among the bases".to_owned())
            }
            Ok(_) => Ok(()),
        }
    }

    /// The constructor of class `class_sym`, whose `__init__` is an ordinary
    /// method (`init`, the one the class's MRO resolves): the instance is allocated with every field at
    /// the value its class gives it (as every constructor does), then `self.__init__(..)` runs
    /// with the constructor's own arguments, which are `init`'s.
    fn synthesize_method_init_constructor(
        &mut self,
        class_sym: Symbol,
        class_ty: TypeId,
        init: ItemId,
        span: Span,
    ) -> Result<ItemId, SmeltError> {
        let Item::Function(init_fn) = self.item_ref(init).clone() else {
            return Err(SmeltError::unsupported(span, "an `__init__` method is not a function"));
        };
        let init_sym = self.intern_name("__init__");
        let none_ty = self.intern_type(Type::UNDEFINED);
        let defaults = self.instance_defaults(class_sym);
        let (body, params) = self.with_fn_scope(FnKind::Sync, |this| {
            let mut body = Body::new(None, span);
            let self_local = body.push_local(LocalDecl {
                name: Some(this.intern_name("self")),
                ty: class_ty,
                mutable: false,
                span,
            });
            this.scope.locals.insert("self".to_owned(), self_local);
            let mut params = Vec::new();
            let mut args = Vec::new();
            // The method's first parameter is its receiver.
            for declared in init_fn.params.iter().skip(1) {
                // What the class says of the type parameters of the writer.
                let ty = match init_fn.owner {
                    FunctionOwner::ClassMethod { class, .. } => this.member_type(class_ty, class, declared.ty),
                    _ => declared.ty,
                };
                let inherited = &Param { ty, ..declared.clone() };
                let local = body.push_local(LocalDecl {
                    name: Some(inherited.name),
                    ty: inherited.ty,
                    mutable: false,
                    span: inherited.span,
                });
                body.params.push(local);
                params.push(Param {
                    local,
                    ..inherited.clone()
                });
                args.push(body.push_expr(HirExpr {
                    kind: ExprKind::Local(local),
                    ty: inherited.ty,
                    span: inherited.span,
                }));
            }
            this.store_instance_defaults(&defaults, &mut body)?;
            let receiver = body.push_expr(HirExpr {
                kind: ExprKind::Local(self_local),
                ty: class_ty,
                span,
            });
            let call = body.push_expr(HirExpr {
                kind: ExprKind::Method {
                    receiver,
                    method: init_sym,
                    args, type_args: smelt_hir::TypeArguments::NOT_ASKED },
                ty: none_ty,
                span,
            });
            let root = body.root;
            body.push_stmt_to_block(root, HirStmt::Expr(call));
            let result = body.push_expr(HirExpr {
                kind: ExprKind::Local(self_local),
                ty: class_ty,
                span,
            });
            body.blocks[usize::try_from(root.0).unwrap_or(0)].tail = Some(result);
            Ok::<_, SmeltError>((body, params))
        })?;
        let body_id = self.ctx.krate.push_body(body);
        let constructor = self.ctx.krate.push_item(Item::Function(Function {
            name: init_sym,
            span,
            type_params: Vec::new(),
            params,
            rest: None,
            required_params: init_fn.required_params.map(|required| required.saturating_sub(1)),
            length: None,
            return_ty: class_ty,
            is_async: false,
            is_test: false,
            body: Some(body_id),
            owner: FunctionOwner::Constructor { class: class_sym },
        }));
        // The method lists its receiver, the constructor does not.
        self.inherit_call_shape(constructor, init, 1);
        Ok(constructor)
    }

    /// The `__init__` alias of a class whose MRO has no `__init__` after the
    /// definer: `object.__init__()`, which takes no argument and does nothing.
    fn synthesize_object_init_alias(
        &mut self,
        class_sym: Symbol,
        class_ty: TypeId,
        alias_sym: Symbol,
        span: Span,
    ) -> ItemId {
        let none_ty = self.intern_type(Type::UNDEFINED);
        let (body, self_param) = self.with_fn_scope(FnKind::Sync, |this| {
            let mut body = Body::new(None, span);
            let self_sym = this.intern_name("self");
            let self_local = body.push_local(LocalDecl {
                name: Some(self_sym),
                ty: class_ty,
                mutable: false,
                span,
            });
            body.params.push(self_local);
            (
                body,
                Param {
                    name: self_sym,
                    local: self_local,
                    ty: class_ty,
                    span,
                },
            )
        });
        let body_id = self.ctx.krate.push_body(body);
        self.ctx.krate.push_item(Item::Function(Function {
            name: alias_sym,
            span,
            type_params: Vec::new(),
            params: vec![self_param],
            rest: None,
            required_params: None,
            length: None,
            return_ty: none_ty,
            is_async: false,
            is_test: false,
            body: Some(body_id),
            owner: FunctionOwner::ClassMethod {
                class: class_sym,
                method: alias_sym,
            },
        }))
    }
}
