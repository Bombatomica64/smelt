// Attributes a class gives its instances by storing them, in any method.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// Python has no declaration of an attribute: the first store makes it, in
// `__init__`, in a property's setter or in any other method. Each is a field of
// the class. Its type is what all the stores agree on: `self.last = None` in
// one method and `self.last = n` in another make an `int | None`. An attribute
// `__init__` does not store may be missing when it is read
// (`unset_attributes.rs`).
//
// A store whose type is not known gives a new attribute none: it stays
// undeclared, and reading it is refused.

/// One store of an attribute through a method's own instance.
#[derive(Debug)]
struct AttributeStore<'a> {
    /// The attribute.
    name: &'a str,
    /// Its declared type: `self.x: T = v`.
    annotation: Option<&'a Expr>,
    /// The value, where the statement stores one as it is.
    value: Option<&'a Expr>,
    /// The target.
    target: TextRange,
}

/// Collects the attributes a function stores through `receiver`.
struct AttributeStores<'a> {
    /// The function's name for its instance.
    receiver: &'a str,
    /// The stores, in the order they are written.
    found: Vec<AttributeStore<'a>>,
}

impl<'a> AttributeStores<'a> {
    /// The stores of `function`; a function that is given no instance has none.
    fn of(function: &'a StmtFunctionDef) -> Vec<AttributeStore<'a>> {
        let is_given_none = ["staticmethod", "classmethod"].iter().any(|kind| is_decorated_with(&function.decorator_list, kind));
        let receiver = function.parameters.iter_non_variadic_params().next().filter(|_| !is_given_none && function.name.as_str() != "__new__");
        let Some(first) = receiver else {
            return Vec::new();
        };
        let mut stores = Self { receiver: first.parameter.name.as_str(), found: Vec::new() };
        ruff_python_ast::visitor::Visitor::visit_body(&mut stores, &function.body);
        stores.found
    }

    /// Record `target` when it is an attribute of the instance.
    fn record(&mut self, target: &'a Expr, annotation: Option<&'a Expr>, value: Option<&'a Expr>) -> bool {
        let Expr::Attribute(attribute) = target else {
            return false;
        };
        let is_own = matches!(attribute.ctx, ruff_python_ast::ExprContext::Store) && expr_simple_name(&attribute.value) == Some(self.receiver);
        if is_own {
            self.found.push(AttributeStore { name: attribute.attr.as_str(), annotation, value, target: attribute.range });
        }
        is_own
    }
}

impl<'a> ruff_python_ast::visitor::Visitor<'a> for AttributeStores<'a> {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        match stmt {
            // `self.n += 1` needs an attribute that is there.
            Stmt::FunctionDef(_) | Stmt::ClassDef(_) | Stmt::AugAssign(_) => {}
            Stmt::Assign(assign) => {
                for target in &assign.targets {
                    if !self.record(target, None, Some(&assign.value)) {
                        self.visit_expr(target);
                    }
                }
            }
            Stmt::AnnAssign(assign) => {
                self.record(&assign.target, Some(&assign.annotation), assign.value.as_deref());
            }
            _ => ruff_python_ast::visitor::walk_stmt(self, stmt),
        }
    }

    fn visit_expr(&mut self, expr: &'a Expr) {
        if !self.record(expr, None, None) {
            ruff_python_ast::visitor::walk_expr(self, expr);
        }
    }
}

impl ModuleBuilder<'_> {
    /// The fields of `class_name`: `initial`, which its constructor gives it,
    /// each at the type all stores agree on, and the attributes only other
    /// stores make.
    fn attributes_of_stores(&mut self, class: &StmtClassDef, class_name: &str, initial: Vec<Field>) -> Vec<Field> {
        let functions = class.body.iter().filter_map(|stmt| match stmt {
            Stmt::FunctionDef(function) => Some(function),
            _ => None,
        });
        let puts = puts_of_attributes(class);
        // Each attribute's types, `None` for a store of an unknown one.
        let mut stored: Vec<(&str, TextRange, Vec<Option<TypeId>>)> = Vec::new();
        let mut declared: HashMap<&str, TypeId> = HashMap::new();
        for function in functions {
            let of_function = AttributeStores::of(function);
            if of_function.is_empty() {
                continue;
            }
            let parameters = self.annotated_parameter_types(function);
            for store in of_function {
                let ty = self.store_type(&store, &parameters).or_else(|| {
                    let put = puts.get(store.name).map_or(&[][..], Vec::as_slice);
                    store.value.and_then(|value| self.refilled_display_type(value, Some(put)).or_else(|| self.repeated_type(value, put, self.span(value.range()))))
                });
                if let Some(found) = ty.filter(|_| store.annotation.is_some()) {
                    declared.entry(store.name).or_insert(found);
                }
                match stored.iter_mut().find(|(name, ..)| *name == store.name) {
                    Some((_, _, types)) => types.push(ty),
                    None => stored.push((store.name, store.target, vec![ty])),
                }
            }
        }
        let mut fields = initial;
        for (name, range, types) in stored {
            let symbol = self.intern_name(name);
            let known = fields.iter().position(|field| field.name == symbol);
            if known.is_none() && !self.is_new_attribute(class, class_name, name) {
                continue;
            }
            let current = known.and_then(|index| fields.get(index)).map(|field| field.ty);
            let joined = match (declared.get(name), current) {
                (Some(_), Some(_)) => continue,
                (Some(ty), None) => Some(*ty),
                (None, Some(first)) => Some(types.into_iter().flatten().fold(first, |held, next| self.joined_store(held, next, range))),
                (None, None) => types.into_iter().collect::<Option<Vec<_>>>().and_then(|all| all.into_iter().reduce(|held, ty| self.joined_store(held, ty, range))),
            };
            let Some(found) = joined else {
                continue;
            };
            let ty = self.kept_binding(range, found).unwrap_or(found);
            let optional = matches!(self.ctx.krate.types.get(ty), Some(Type::Optional(..)));
            match known.and_then(|index| fields.get_mut(index)) {
                Some(field) => {
                    field.ty = ty;
                    field.optional = optional;
                }
                None => fields.push(Field { name: symbol, ty, visibility: Visibility::Public, optional, span: self.span(range) }),
            }
        }
        fields
    }

    /// Whether a store of `name` in `class` makes an attribute that neither the
    /// class body nor a class above it gives.
    fn is_new_attribute(&self, class: &StmtClassDef, class_name: &str, name: &str) -> bool {
        let is_declared = class.body.iter().any(|stmt| match stmt {
            Stmt::AnnAssign(assign) => expr_simple_name(&assign.target) == Some(name),
            Stmt::Assign(assign) => assign.targets.iter().any(|target| expr_simple_name(target) == Some(name)),
            _ => false,
        });
        !is_declared && !self.program_classes.has_function(class_name, name) && !self.program_classes.is_inherited_attribute(class_name, name)
    }

    /// The types `function` declares its parameters with.
    fn annotated_parameter_types<'f>(&mut self, function: &'f StmtFunctionDef) -> HashMap<&'f str, TypeId> {
        // Its own type parameters mean nothing to the class.
        if function.type_params.is_some() {
            return HashMap::new();
        }
        let parameters = function.parameters.iter_non_variadic_params().skip(1).map(|param| &param.parameter);
        let mut types = HashMap::new();
        for parameter in parameters {
            let ty = match parameter.annotation.as_deref() {
                Some(annotation) => self.annotation_to_hir(annotation).ok(),
                None => self.resolved_param_ty(parameter),
            };
            types.extend(ty.map(|found| (parameter.name.as_str(), found)));
        }
        types
    }

    /// The type of what `store` stores, when it is known before the method is
    /// lowered.
    fn store_type(&mut self, store: &AttributeStore<'_>, parameters: &HashMap<&str, TypeId>) -> Option<TypeId> {
        if let Some(annotation) = store.annotation {
            return self.annotation_to_hir(annotation).ok();
        }
        let written = store.value.and_then(|value| self.given_value_type(value, store.target, parameters).or_else(|| self.literal_value_type(value)));
        if written.is_some() {
            return written;
        }
        let spelling = self.resolved_types.attribute_store_type_at(store.target.start())?.to_owned();
        // `ty` spells the display `[1, 2.5, x]` as a `list[float]`, whose
        // `float` admits an `int` (see `resolved_binding_type`).
        let is_display = matches!(store.value, Some(Expr::List(_) | Expr::Set(_) | Expr::Dict(_)));
        if is_display && spelling.contains("float") {
            return None;
        }
        self.resolved_spelling_to_hir(&spelling)
    }

    /// The type of `value`, which the attribute at `target` is given, as far as
    /// `parameters` and its own shape say. What a construction leaves open of
    /// its class (`Task(area)`), `ty` may know.
    fn given_value_type(&mut self, value: &Expr, target: TextRange, parameters: &HashMap<&str, TypeId>) -> Option<TypeId> {
        let given = self.constructor_value_type(value, parameters)?;
        if !value.is_call_expr() || !self.holds_python_value(given) {
            return Some(given);
        }
        let spelling = self.resolved_types.attribute_store_type_at(target.start()).map(str::to_owned);
        spelling.and_then(|spelled| self.resolved_spelling_to_hir(&spelled)).or(Some(given))
    }

    /// The type of an attribute that holds a `held` and is given a `stored`.
    fn joined_store(&mut self, held: TypeId, stored: TypeId, range: TextRange) -> TypeId {
        let members = |ty: TypeId| self.ctx.krate.types.get(ty).and_then(|found| self.union_like_members(found)).unwrap_or_else(|| vec![ty]);
        let known = members(held);
        let new = members(stored).into_iter().filter(|ty| !known.iter().any(|member| self.takes_store(*member, *ty))).collect::<Vec<_>>();
        if new.is_empty() {
            return held;
        }
        let span = self.span(range);
        self.union_from_types(std::iter::once(held).chain(new).collect(), span).unwrap_or(held)
    }

    /// Whether an attribute of type `held` keeps a `stored` as it is: the same
    /// type, a class below it, an `int` where a `float` is, or the same
    /// container, whose items the attribute's type then decides.
    fn takes_store(&self, held: TypeId, stored: TypeId) -> bool {
        let types = &self.ctx.krate.types;
        match (types.get(held), types.get(stored)) {
            (Some(Type::Float), Some(Type::PyInt)) => true,
            (Some(&Type::Class { name: above, .. }), Some(&Type::Class { name, .. })) => {
                let symbols = &self.ctx.krate.symbols;
                above == name
                    || symbols.get(name).zip(symbols.get(above)).is_some_and(|(class, base)| self.program_classes.hierarchy().mro(class).iter().any(|found| found == base))
            }
            (Some(Type::Tuple(one)), Some(Type::Tuple(other))) => one.len() == other.len(),
            (Some(one), Some(other)) => std::mem::discriminant(one) == std::mem::discriminant(other),
            _ => held == stored,
        }
    }
}
