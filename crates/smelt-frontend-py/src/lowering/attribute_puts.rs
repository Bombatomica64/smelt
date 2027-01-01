// What a program puts in the containers that are attributes: `self.rows[name] = row`
// in a method, `table.rows[name] = row` anywhere else, in any module.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// Read once for the whole program, before a module is lowered: the type of an
// attribute given only `None`s is chosen when its class is, and a class below it, a
// function that is given an instance, or another module may store the rest
// (`empty_containers.rs` does the same for the names of one scope).

/// What is put in the attributes of a program, by the attribute's name.
#[derive(Debug, Default)]
struct AttributePuts {
    /// Each put, in the order the program writes them.
    found: HashMap<String, Vec<AttributePut>>,
}

/// One [`Put`] in an attribute.
#[derive(Debug)]
struct AttributePut {
    /// The names in the type of the object, by their last part. `None` where it is
    /// not known, and the object may be of any class.
    owners: Option<Vec<String>>,
    /// The module that writes it, by its place in the program.
    module: usize,
    /// What is put.
    put: Put,
}

/// An attribute a name stands for: `rows` after `rows = table.rows`.
#[derive(Debug, Clone)]
struct AttributePlace {
    /// The attribute.
    name: String,
    /// As in [`AttributePut`].
    owners: Option<Vec<String>>,
}

/// Collects the puts of one module.
struct AttributePutCollector<'a> {
    /// Where they go.
    puts: &'a mut AttributePuts,
    /// The module, by its place in the program.
    module: usize,
    /// The types of its expressions.
    types: &'a crate::ty_resolve::ResolvedTypes,
    /// The classes around the statement.
    classes: Vec<String>,
    /// The name each method around the statement has for its instance, with its class.
    receivers: Vec<(String, String)>,
    /// Whether the statement is one of a class body.
    is_class_body: bool,
    /// The names that stand for an attribute here.
    others: HashMap<String, AttributePlace>,
}

impl AttributePuts {
    /// Add what `module`, the one at `place` in the program, puts.
    fn read(&mut self, place: usize, module: &ModModule, types: &crate::ty_resolve::ResolvedTypes) {
        let mut collector = AttributePutCollector { puts: self, module: place, types, classes: Vec::new(), receivers: Vec::new(), is_class_body: false, others: HashMap::new() };
        ruff_python_ast::visitor::Visitor::visit_body(&mut collector, &module.body);
    }
}

impl AttributePutCollector<'_> {
    /// The attribute `place` reads.
    fn attribute(&self, place: &Expr) -> Option<AttributePlace> {
        match place {
            Expr::Name(name) => self.others.get(name.id.as_str()).cloned(),
            Expr::Attribute(attribute) => {
                let own = expr_simple_name(&attribute.value).and_then(|name| self.receivers.iter().rev().find(|(receiver, _)| receiver == name));
                let owners = match own {
                    Some((_, class)) => Some(vec![bare_class_name(class).to_owned()]),
                    None => self.types.attribute_owner_type_at(attribute.attr.start()).map(|spelling| {
                        let names = spelling.split(|letter: char| !(letter.is_alphanumeric() || matches!(letter, '_' | '.')));
                        names.filter(|name| !name.is_empty()).map(|name| bare_class_name(name).to_owned()).collect()
                    }),
                };
                Some(AttributePlace { name: attribute.attr.to_string(), owners })
            }
            _ => None,
        }
    }
}

impl PutSink for AttributePutCollector<'_> {
    fn put(&mut self, place: &Expr, put: Put) {
        if let Some(AttributePlace { name, owners }) = self.attribute(place) {
            self.puts.found.entry(name).or_default().push(AttributePut { owners, module: self.module, put });
        }
    }
}

impl<'ast> ruff_python_ast::visitor::Visitor<'ast> for AttributePutCollector<'_> {
    fn visit_stmt(&mut self, stmt: &'ast Stmt) {
        let is_method = std::mem::replace(&mut self.is_class_body, stmt.is_class_def_stmt());
        match stmt {
            Stmt::ClassDef(class) => {
                self.classes.push(class.name.to_string());
                ruff_python_ast::visitor::walk_stmt(self, stmt);
                self.classes.pop();
            }
            Stmt::FunctionDef(function) => {
                let first = function.parameters.iter_non_variadic_params().next().filter(|_| is_method && !is_decorated_with(&function.decorator_list, "staticmethod"));
                let receiver = first.zip(self.classes.last()).map(|(param, class)| (param.parameter.name.to_string(), class.clone()));
                let is_given = receiver.is_some();
                self.receivers.extend(receiver);
                let others = self.others.clone();
                ruff_python_ast::visitor::walk_stmt(self, stmt);
                self.others = others;
                if is_given {
                    self.receivers.pop();
                }
            }
            _ => {
                put_by_statement(self, stmt);
                if let Stmt::Assign(assign) = stmt
                    && let Some(place) = self.attribute(&assign.value)
                {
                    let names = assign.targets.iter().filter_map(Expr::as_name_expr);
                    self.others.extend(names.map(|name| (name.id.to_string(), place.clone())));
                }
                ruff_python_ast::visitor::walk_stmt(self, stmt);
            }
        }
        self.is_class_body = is_method;
    }

    fn visit_expr(&mut self, expr: &'ast Expr) {
        put_by_expression(self, expr);
        ruff_python_ast::visitor::walk_expr(self, expr);
    }
}

impl ModuleBuilder<'_> {
    /// The type of `value`, a container with items `ty` has no type for, which the
    /// attribute `name` of `class` is given: that of its items and of all that the
    /// program puts in it.
    fn attribute_container_type(&mut self, class: &str, name: &str, value: &Expr) -> Option<TypeId> {
        let program = std::rc::Rc::clone(&self.program_classes);
        let hierarchy = program.hierarchy();
        // An instance of a class above may be one of this class too.
        let may_hold = |owner: &String| {
            let is_related = hierarchy.mro(class).iter().chain(hierarchy.below(class)).any(|related| bare_class_name(related) == owner);
            is_related || bare_class_name(class) == owner
        };
        let is_class = |owner: &String| program.sketches.keys().any(|known| bare_class_name(known) == owner);
        let mut own = Vec::new();
        let mut elsewhere: std::collections::BTreeMap<usize, Vec<Put>> = std::collections::BTreeMap::new();
        for found in program.attribute_puts.found.get(name).into_iter().flatten() {
            let is_others = found.owners.as_ref().is_some_and(|owners| owners.iter().any(is_class) && !owners.iter().any(may_hold));
            if is_others {
                continue;
            }
            if program.types.get(found.module).is_some_and(|(path, ..)| *path == self.path) {
                own.push(found.put.clone());
            } else {
                elsewhere.entry(found.module).or_default().push(found.put.clone());
            }
        }
        let others = elsewhere.into_iter().filter_map(|(module, puts)| Some((program.types.get(module)?.2.clone(), puts))).collect::<Vec<_>>();
        let span = self.span(value.range());
        self.refilled_type(value, &own, &others).or_else(|| self.repeated_type(value, &own, span))
    }
}
