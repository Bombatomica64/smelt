// The type parameters of a class, and what a value's type says about them.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// `class Box(Generic[T])` is one class with a parameter: its `self` is a
// `Box[T]`, `Box(3)` is a `Box[int]`, and `b.value` of a `Box[int]` is an
// `int`. A class seen through a subclass keeps what the subclass said of it:
// `class IntBox(Box[int])` has an `int` in `value`.

impl ModuleBuilder<'_> {
    /// Record the type parameters of every class statement of `module`, before
    /// any annotation is lowered: one may name a class defined further down.
    fn collect_class_type_params(&mut self, module: &ModModule) {
        for (stmt, name) in module.body.iter().filter_map(|stmt| type_param_declaration_name(stmt).map(|name| (stmt, name))) {
            self.record_type_var(name, TypeParamFacts::of_type_var(stmt));
        }
        for stmt in &module.body {
            if let Stmt::ClassDef(class) = stmt {
                self.record_class_type_params(class, class.name.as_str());
            }
        }
    }

    /// Record the module's `TypeVar` `name`.
    fn record_type_var(&mut self, name: &str, facts: TypeParamFacts) {
        self.type_var_facts.insert(name.to_owned(), facts);
        if !self.type_param_names.iter().any(|known| known == name) {
            self.type_param_names.push(name.to_owned());
        }
    }

    /// [`Self::collect_class_type_params`] for `class`, called `name`, and the
    /// classes nested in it.
    fn record_class_type_params(&mut self, class: &StmtClassDef, name: &str) {
        let params = self.class_type_param_names(class);
        if !params.is_empty() {
            let symbols = params.iter().map(|param| self.intern_name(param)).collect();
            let class_symbol = self.intern_name(name);
            self.class_type_params.insert(class_symbol, symbols);
            let facts = self.type_param_facts(&params, class.type_params.as_deref());
            self.class_param_facts.insert(class_symbol, facts);
        }
        for stmt in &class.body {
            if let Stmt::ClassDef(inner) = stmt {
                self.record_class_type_params(inner, &format!("{name}.{}", inner.name));
            }
        }
    }

    /// The type parameters a class statement declares, in the order a use of it
    /// gives them: its PEP 695 list, else the arguments of `Generic[..]` or
    /// `Protocol[..]`, else every `TypeVar` its bases are given.
    fn class_type_param_names(&self, class: &StmtClassDef) -> Vec<String> {
        let mut names = Self::declared_type_param_names(class.type_params.as_deref());
        if !names.is_empty() {
            return names;
        }
        let subscripted = || {
            class.arguments.iter().flat_map(|arguments| &arguments.args).filter_map(|base| match base {
                Expr::Subscript(subscript) => Some(subscript),
                _ => None,
            })
        };
        let marker = subscripted().find(|base| matches!(expr_type_name(&base.value), Some("Generic" | "Protocol")));
        for base in subscripted().filter(|base| marker.is_none_or(|found| found.range == base.range)) {
            self.collect_alias_params(&base.slice, &mut names);
        }
        names
    }

    /// The type parameters of the class named `class`, of this module or an
    /// imported one.
    fn class_params(&self, class: Symbol) -> Vec<Symbol> {
        self.class_type_params.get(&class).cloned().unwrap_or_else(|| {
            self.ctx.krate.items.iter().find_map(|item| match item {
                Item::Class(found) if found.name == class => Some(&found.type_params),
                Item::Interface(found) if found.name == class => Some(&found.type_params),
                _ => None,
            }).map_or_default(|params| params.iter().map(|param| param.name).collect())
        })
    }

    /// The type of `self` in the body of `class`: the class at its own
    /// parameters.
    fn own_class_type(&mut self, class: Symbol) -> TypeId {
        let params = self.class_params(class);
        let args = params.into_iter().map(|name| self.intern_type(Type::TypeParam { name })).collect();
        self.intern_type(Type::Class { name: class, args })
    }

    /// What a value of type `receiver` says about the parameters of `owner`,
    /// its class or a base of it.
    fn seen_from(&mut self, receiver: TypeId, owner: Symbol) -> Instantiation {
        let Some(Type::Class { name, args }) = self.ctx.krate.types.get(receiver).cloned() else {
            return Instantiation::default();
        };
        let mut pending = vec![(name, args)];
        let mut seen = HashSet::new();
        while let Some((class, class_args)) = pending.pop() {
            let mut known = Instantiation::new(self.class_params(class));
            known.bound = known.params.iter().copied().zip(class_args).collect();
            if class == owner {
                return known;
            }
            if !seen.insert(class) {
                continue;
            }
            for (base, given) in self.bases_as_written(class) {
                let base_args = given.into_iter().map(|arg| self.instantiate(arg, &known)).collect();
                pending.push((base, base_args));
            }
        }
        Instantiation::default()
    }

    /// The type arguments a value of type `value` gives `class`, its class or a
    /// base of it; `None` when it is no instance of `class`.
    fn arguments_at(&mut self, value: TypeId, class: Symbol) -> Option<Vec<TypeId>> {
        let Some(Type::Class { name, args }) = self.ctx.krate.types.get(value) else {
            return None;
        };
        // Its own, which is all a container of the library has (`OrderedDict[K, V]`).
        if *name == class {
            return Some(args.clone());
        }
        if !self.class_extends(*name, class) {
            return None;
        }
        let seen = self.seen_from(value, class);
        Some(self.class_params(class).into_iter().filter_map(|param| seen.binding(param)).collect())
    }

    /// The class `leaf` as the type of a value of type `base` found to be one:
    /// a `Leaf[int]` where a `Base[int]` is a `Leaf`.
    fn leaf_type(&mut self, base: TypeId, leaf: Symbol, span: Span) -> TypeId {
        let mut solved = Instantiation::new(self.class_params(leaf));
        let own = self.own_class_type(leaf);
        for member in self.flattened_members(base) {
            if let Some(&Type::Class { name, .. }) = self.ctx.krate.types.get(member)
                && let Some(args) = self.arguments_at(own, name)
            {
                let declared = self.intern_type(Type::Class { name, args });
                self.collect_type_evidence(declared, member, EvidencePosition::Exact, &mut solved);
            } else if self.is_protocol_value(member) {
                self.collect_member_evidence((member, own), Sought::Class, &mut solved);
            }
        }
        self.solve_type_evidence(&mut solved);
        self.solved_class_type(leaf, solved, span)
    }

    /// The type of `Class(..)` assigned to an instance field, read before any
    /// body is lowered: at the type arguments written (`Box[int]()`), else at
    /// those of the arguments `param_types` and literals say.
    fn unlowered_construction_type(&mut self, call: &ruff_python_ast::ExprCall, param_types: &HashMap<&str, TypeId>) -> Option<TypeId> {
        let callee = match call.func.as_ref() {
            Expr::Subscript(subscript) => subscript.value.as_ref(),
            callee => callee,
        };
        let Expr::Name(name) = callee else {
            return None;
        };
        let Item::Class(found) = self.item_ref(*self.items.get(name.id.as_str())?) else {
            return None;
        };
        let class = found.name;
        if call.func.is_subscript_expr() {
            return self.annotation_to_hir(&call.func).ok();
        }
        let mut solved = Instantiation::new(self.class_params(class));
        if !solved.params.is_empty()
            && let Some(Item::Function(constructor)) = self.constructor_of(class).map(|item| self.item_ref(item))
        {
            let params = constructor.params.iter().map(|param| (param.name, param.ty)).collect::<Vec<_>>();
            let positional = call.arguments.args.iter().zip(&params).map(|(value, (_, declared))| (value, *declared));
            let mut given = positional.collect::<Vec<_>>();
            for keyword in &call.arguments.keywords {
                let written = keyword.arg.as_ref().map(|keyword_name| self.intern_name(keyword_name.as_str()));
                given.extend(params.iter().filter(|(param, _)| Some(*param) == written).map(|(_, declared)| (&keyword.value, *declared)));
            }
            for (value, declared) in given {
                if let Some(supplied) = self.constructor_value_type(value, param_types) {
                    self.collect_type_evidence(declared, supplied, EvidencePosition::Lower, &mut solved);
                }
            }
            self.solve_type_evidence(&mut solved);
        }
        Some(self.solved_class_type(class, solved, self.span(call.range())))
    }

    /// The bases of a class, or the protocols a protocol extends, each with
    /// the type arguments given to it, the first one last.
    fn bases_as_written(&self, class: Symbol) -> Vec<(Symbol, Vec<TypeId>)> {
        let found = self.ctx.krate.items.iter().find_map(|item| match item {
            Item::Class(found) if found.name == class => {
                let others = found.extra_bases.iter().map(|other| (*other, Vec::new()));
                Some(others.chain(found.base.map(|base| (base, found.base_args.clone()))).collect())
            }
            Item::Interface(found) if found.name == class => {
                Some(found.extends.iter().rev().map(|parent| (parent.parent, parent.args.clone())).collect())
            }
            _ => None,
        });
        found.unwrap_or_default()
    }

    /// `ty`, written in the class `owner`, as a value of type `receiver` has it.
    fn member_type(&mut self, receiver: TypeId, owner: Symbol, ty: TypeId) -> TypeId {
        let known = self.seen_from(receiver, owner);
        self.instantiate(ty, &known)
    }

    /// The type arguments of a use of `class` that gives none (`b: Box`): each
    /// one is its default, else of no static type. A protocol is matched by its
    /// members.
    fn unfilled_arguments(&mut self, class: Symbol, span: Span) -> Vec<TypeId> {
        let name = self.ctx.krate.symbols.get(class).unwrap_or_default().to_owned();
        if self.items.get(&name).is_some_and(|item| matches!(self.item_ref(*item), Item::Interface(_))) {
            return Vec::new();
        }
        self.completed_arguments(class, Vec::new(), span)
    }

    /// `class` at what `solved` binds its parameters to; one nothing binds
    /// (`Stack()`) is its default, else of no static type.
    fn solved_class_type(&mut self, class: Symbol, mut solved: Instantiation, span: Span) -> TypeId {
        let name = self.ctx.krate.symbols.get(class).unwrap_or_default().to_owned();
        for (index, param) in self.class_params(class).into_iter().enumerate() {
            if solved.binding(param).is_none() {
                let default = self.default_argument(class, index, &solved);
                let filled = default.unwrap_or_else(|| self.python_value(smelt_hir::ErasureReason::UnfilledGeneric, span, &name));
                solved.bound.insert(param, filled);
            }
        }
        let own = self.own_class_type(class);
        self.instantiate(own, &solved)
    }

    /// The type of the instances of `class` itself that a slot of type `slot`
    /// takes, when it says their type arguments.
    fn slot_of_class(&self, slot: TypeId, class: Symbol) -> Option<TypeId> {
        match self.ctx.krate.types.get(slot)? {
            Type::Class { name, args } => (*name == class && !args.is_empty() && !self.holds_free_type_param(slot)).then_some(slot),
            Type::Optional(inner, _) => self.slot_of_class(*inner, class),
            Type::Union(arms) => {
                let mut taking = arms.iter().filter_map(|arm| self.slot_of_class(*arm, class));
                taking.next().filter(|_| taking.next().is_none())
            }
            _ => None,
        }
    }

    /// Whether `ty` is or holds a type parameter or a class given type
    /// arguments.
    fn names_type_arguments(&self, ty: TypeId) -> bool {
        self.ctx.krate.types.get(ty).is_some_and(|kind| {
            matches!(kind, Type::TypeParam { .. })
                || matches!(kind, Type::Class { args, .. } if !args.is_empty())
                || kind.children().any(|child| self.names_type_arguments(child))
        })
    }
}
