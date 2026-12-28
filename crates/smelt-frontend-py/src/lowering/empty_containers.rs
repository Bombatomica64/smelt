// The element type of a container made empty and filled later.
//
// `names = []` says nothing of what the list holds; `names.append(line)` after it
// does. A person who reads the two writes `Vec<String>`, and so does this: the
// statements of the scope are read for what they put in each name, and the type of
// an unannotated empty container is made of the types `ty` gave those values. A
// value `ty` has no type for makes it a container of any values.
//
// What is put in a container inside another counts for the inner one:
// `groups[key].append(line)` says that the values of `groups` are lists of `line`.

/// One thing that a scope puts in a container.
#[derive(Debug, Clone)]
enum Put {
    /// An item: `names.append(line)`.
    Item(Expr),
    /// Every item of an iterable: `names.extend(lines)`.
    Items(Expr),
    /// A value under a key: `sizes[name] = size`.
    Entry(Expr, Expr),
    /// Something in the container that is under a key: `groups[key].append(line)`.
    Inside(Expr, Box<Self>),
}

/// The puts of a scope, by the name of the container.
type Puts = HashMap<String, Vec<Put>>;

/// The kind of a container that is made empty.
#[derive(Debug, Clone)]
enum EmptyContainer {
    /// `[]` or `list()`.
    List,
    /// `set()`.
    Set,
    /// `{}` or `dict()`.
    Dict,
    /// One of `collections`, with the factory of a `defaultdict`.
    Collection(PyCollectionClass, Option<Expr>),
}

/// Collects the [`Puts`] of a scope and of the functions in it that see its names.
#[derive(Default)]
struct PutCollector {
    /// What was found.
    found: Puts,
    /// The names that each function around the statement binds itself.
    own: Vec<HashSet<String>>,
    /// Each name that is given the value of another, with that other.
    others: Vec<(String, String)>,
}

impl PutCollector {
    /// Record `put` of the container that `place` reads.
    fn record(&mut self, place: &Expr, put: Put) {
        match place {
            Expr::Name(name) if !self.own.iter().any(|names| names.contains(name.id.as_str())) => {
                self.found.entry(name.id.to_string()).or_default().push(put);
            }
            Expr::Subscript(sub) if !sub.slice.is_slice_expr() => self.record(&sub.value, Put::Inside(sub.slice.as_ref().clone(), Box::new(put))),
            // `groups.setdefault(key, []).append(line)`
            Expr::Call(call) => {
                if let (Expr::Attribute(method), [key, ..]) = (call.func.as_ref(), call.arguments.args.as_ref())
                    && method.attr.as_str() == "setdefault"
                {
                    self.record(&method.value, Put::Inside(key.clone(), Box::new(put)));
                }
            }
            _ => {}
        }
    }
}

impl<'ast> ruff_python_ast::visitor::Visitor<'ast> for PutCollector {
    fn visit_stmt(&mut self, stmt: &'ast Stmt) {
        match stmt {
            Stmt::FunctionDef(function) => {
                let (stored, declared) = ModuleBuilder::own_name_stores(&function.body);
                let bound = stored.into_keys().filter(|name| !declared.contains(name));
                let params = function.parameters.iter().map(|param| param.name().as_str());
                self.own.push(bound.chain(params).map(str::to_owned).collect());
                ruff_python_ast::visitor::walk_stmt(self, stmt);
                self.own.pop();
                return;
            }
            Stmt::Assign(assign) => {
                if let ([Expr::Name(other)], Expr::Name(name), true) = (assign.targets.as_slice(), assign.value.as_ref(), self.own.is_empty()) {
                    self.others.push((name.id.to_string(), other.id.to_string()));
                }
                for target in &assign.targets {
                    if let Expr::Subscript(sub) = target
                        && !sub.slice.is_slice_expr()
                    {
                        self.record(&sub.value, Put::Entry(sub.slice.as_ref().clone(), assign.value.as_ref().clone()));
                    }
                }
            }
            Stmt::AugAssign(aug) => match aug.target.as_ref() {
                Expr::Subscript(sub) if !sub.slice.is_slice_expr() => {
                    self.record(&sub.value, Put::Entry(sub.slice.as_ref().clone(), aug.value.as_ref().clone()));
                }
                place if matches!(aug.op, Operator::Add | Operator::BitOr) => self.record(place, Put::Items(aug.value.as_ref().clone())),
                _ => {}
            },
            _ => {}
        }
        ruff_python_ast::visitor::walk_stmt(self, stmt);
    }

    fn visit_expr(&mut self, expr: &'ast Expr) {
        if let Expr::Call(call) = expr
            && let Expr::Attribute(method) = call.func.as_ref()
        {
            let put = match (method.attr.as_str(), call.arguments.args.as_ref()) {
                ("append" | "appendleft" | "add", [item]) | ("insert", [_, item]) => Some(Put::Item(item.clone())),
                ("extend" | "extendleft" | "update", [items]) => Some(Put::Items(items.clone())),
                ("setdefault", [key, value]) => Some(Put::Entry(key.clone(), value.clone())),
                _ => None,
            };
            if let Some(found) = put {
                self.record(&method.value, found);
            }
        }
        ruff_python_ast::visitor::walk_expr(self, expr);
    }
}

/// What `stmts` put in each name.
fn puts_of(stmts: &[Stmt]) -> Puts {
    let mut collector = PutCollector::default();
    for stmt in stmts {
        ruff_python_ast::visitor::Visitor::visit_stmt(&mut collector, stmt);
    }
    // What is put in a container through another name of it, one that is only ever
    // this container's.
    let (counts, _) = ModuleBuilder::own_name_stores(stmts);
    for (name, other) in collector.others.into_iter().rev() {
        if counts.get(other.as_str()) == Some(&1)
            && let Some(puts) = collector.found.get(&other).cloned()
        {
            collector.found.entry(name).or_default().extend(puts);
        }
    }
    collector.found
}

impl ModuleBuilder<'_> {
    /// The type of `value`, a container that is made empty and given to a name
    /// without an annotation, from what `puts` say of the name. `None` for any
    /// other value, and for one that nothing says anything of.
    fn empty_container_type(&mut self, value: &Expr, puts: Option<&Vec<Put>>) -> Option<TypeId> {
        let kind = self.empty_container(value)?;
        let all = puts?.iter().collect::<Vec<_>>();
        self.filled_type(&kind, &all, self.span(value.range()))
    }

    /// The kind of container that `value` makes empty.
    fn empty_container(&self, value: &Expr) -> Option<EmptyContainer> {
        match value {
            Expr::List(list) if list.elts.is_empty() => return Some(EmptyContainer::List),
            Expr::Dict(dict) if dict.items.is_empty() => return Some(EmptyContainer::Dict),
            _ => {}
        }
        let Expr::Call(call) = value else {
            return None;
        };
        let args = call.arguments.args.as_ref();
        if let Some(class) = self.py_collection_class_of(&call.func) {
            let factory = match (class, args) {
                (PyCollectionClass::DefaultDict, [factory]) => Some(factory.clone()),
                (PyCollectionClass::DefaultDict, _) => return None,
                (_, []) => None,
                _ => return None,
            };
            return Some(EmptyContainer::Collection(class, factory));
        }
        let Expr::Name(name) = call.func.as_ref() else {
            return None;
        };
        if !args.is_empty() || !call.arguments.keywords.is_empty() || self.program_binds_name(name.id.as_str()) {
            return None;
        }
        self.empty_of_class(&call.func)
    }

    /// The kind of container that calling `class` without an argument makes.
    fn empty_of_class(&self, class: &Expr) -> Option<EmptyContainer> {
        if let Some(collection) = self.py_collection_class_of(class) {
            return (collection != PyCollectionClass::DefaultDict).then_some(EmptyContainer::Collection(collection, None));
        }
        match class {
            Expr::Name(name) if !self.program_binds_name(name.id.as_str()) => match name.id.as_str() {
                "list" => Some(EmptyContainer::List),
                "set" => Some(EmptyContainer::Set),
                "dict" => Some(EmptyContainer::Dict),
                _ => None,
            },
            _ => None,
        }
    }

    /// The type of a container of kind `kind` that `puts` fill.
    fn filled_type(&mut self, kind: &EmptyContainer, puts: &[&Put], span: Span) -> Option<TypeId> {
        let (mut items, mut keys, mut values, mut inside) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut made = None;
        for put in puts {
            match put {
                Put::Item(item) => items.push(self.put_type(item, span)),
                Put::Items(all) => match kind {
                    EmptyContainer::Dict | EmptyContainer::Collection(PyCollectionClass::DefaultDict | PyCollectionClass::OrderedDict, _) => {
                        let (key, value) = self.put_entries(all, span);
                        keys.push(key);
                        values.push(value);
                    }
                    _ => items.push(self.put_items(all, span)),
                },
                Put::Entry(key, value) => {
                    keys.push(self.put_type(key, span));
                    match self.empty_container(value) {
                        Some(empty) => made = Some(empty),
                        None => values.push(self.put_type(value, span)),
                    }
                }
                Put::Inside(key, inner) => {
                    keys.push(self.put_type(key, span));
                    inside.push(inner.as_ref());
                }
            }
        }
        let ty = match kind {
            EmptyContainer::List => {
                // `rows[0] = row` and `rows[0].append(line)`: the key is a position.
                items.extend(values);
                items.extend(self.inner_type(made, &inside, span));
                Type::List(self.put_union(items, span)?)
            }
            EmptyContainer::Set => Type::Set(self.put_union(items, span)?),
            EmptyContainer::Dict => {
                values.extend(self.inner_type(made, &inside, span));
                Type::Dict(self.put_union(keys, span)?, self.put_union(values, span)?)
            }
            EmptyContainer::Collection(class, factory) => {
                let args = match class {
                    PyCollectionClass::Deque => {
                        items.extend(values);
                        vec![self.put_union(items, span)?]
                    }
                    PyCollectionClass::Counter => {
                        items.extend(keys);
                        vec![self.put_union(items, span)?]
                    }
                    PyCollectionClass::OrderedDict => {
                        values.extend(self.inner_type(made, &inside, span));
                        vec![self.put_union(keys, span)?, self.put_union(values, span)?]
                    }
                    PyCollectionClass::DefaultDict => {
                        let maker = factory.as_ref()?;
                        let value = match self.empty_of_class(maker) {
                            Some(empty) => self.inner_type(Some(empty), &inside, span).or_else(|| values.first().copied()),
                            None => self.factory_type(maker, span),
                        };
                        vec![self.put_union(keys, span)?, value?]
                    }
                };
                return Some(self.py_collection_type(*class, args));
            }
        };
        Some(self.intern_type(ty))
    }

    /// The type of the containers in another: of the kind `made`, filled by `inside`.
    /// Without a kind the puts say it: `d[k].append(v)` is of a list.
    fn inner_type(&mut self, made: Option<EmptyContainer>, inside: &[&Put], span: Span) -> Option<TypeId> {
        self.filled_type(&made?, inside, span)
    }

    /// What a `defaultdict` makes with `factory`, which makes no container.
    fn factory_type(&mut self, factory: &Expr, span: Span) -> Option<TypeId> {
        match factory {
            Expr::Lambda(lambda) => Some(self.put_type(&lambda.body, span)),
            Expr::Name(name) => {
                let ty = self.annotation_to_hir(factory).ok()?;
                let is_builtin = !self.program_binds_name(name.id.as_str()) && matches!(name.id.as_str(), "int" | "float" | "str" | "bool");
                let is_class = matches!(self.items.get(name.id.as_str()).map(|item| self.item_ref(*item)), Some(Item::Class(_)));
                (is_builtin || is_class).then_some(ty)
            }
            _ => None,
        }
    }

    /// The type of a value that is put in a container, `Any` for one that `ty` has
    /// no type for.
    fn put_type(&mut self, value: &Expr, span: Span) -> TypeId {
        self.display_item_type(value).unwrap_or_else(|| self.put_unknown(span))
    }

    /// The type of the items of `all`, an iterable whose items are put in a container.
    fn put_items(&mut self, all: &Expr, span: Span) -> TypeId {
        let item = match all {
            Expr::Generator(generator) => self.display_item_type(&generator.elt),
            _ => self.display_item_type(all).and_then(|ty| self.iter_item_type(ty, span).ok().flatten()),
        };
        item.unwrap_or_else(|| self.put_unknown(span))
    }

    /// The types of the keys and of the values of `all`, a mapping whose entries are
    /// put in another.
    fn put_entries(&mut self, all: &Expr, span: Span) -> (TypeId, TypeId) {
        let given = self.display_item_type(all);
        let entries = given.and_then(|ty| match self.ctx.krate.types.get(ty) {
            Some(&Type::Dict(key, value)) => Some((key, value)),
            _ => self.py_collection_of(ty).map(|held| (held.first, held.value)),
        });
        entries.unwrap_or_else(|| {
            let any = self.put_unknown(span);
            (any, any)
        })
    }

    /// The type of what `ty` knows nothing of.
    fn put_unknown(&mut self, span: Span) -> TypeId {
        self.python_value(smelt_hir::ErasureReason::UnfilledGeneric, span, "an item of no known type")
    }

    /// The type that holds a value of each of `types`; `None` for none.
    fn put_union(&mut self, types: Vec<TypeId>, span: Span) -> Option<TypeId> {
        if let Some(&any) = types.iter().find(|&&ty| self.is_python_value(ty)) {
            return Some(any);
        }
        if types.is_empty() { None } else { self.union_from_types(types, span).ok() }
    }
}
