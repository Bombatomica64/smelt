// Generic functions declared inside functions, moved to the module.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// A closure has no type parameters in Rust, and one value of it has one type.
// A generic `def` inside a function, or one that takes a `Sequence`, is therefore written as a function of the
// module, which each call makes concrete:
//
//     def outer(n: int, tag: str) -> str:
//         def wrap[T](v: T) -> list[T]:
//             print(tag)
//             return [v]
//         return str(wrap(n)) + str(wrap("a"))
//
// becomes a function `wrap__smelt_of_outer[T](tag: str, v: T)`, called with
// the `tag` of `outer`. This holds for a parameter of the outer function that
// nothing stores to again. A function that reads any other local, or that is
// passed on as a value while it reads one, stays where it is.

/// The functions moved out of one function of the module.
struct NestedGenerics<'a> {
    /// The names of the module's `TypeVar`s.
    type_vars: &'a HashSet<String>,
    /// The names of the abstract collections the module imports.
    collections: &'a HashSet<String>,
    /// The type parameters of the class and the functions around.
    around: Vec<ruff_python_ast::TypeParam>,
    /// The functions moved, to stand before the statement they come from.
    moved: Vec<StmtFunctionDef>,
}

/// How the calls of one moved function are written.
struct MovedCall<'a> {
    /// Its name inside the function.
    name: &'a str,
    /// Its name in the module.
    moved: String,
    /// The locals it reads, which each call passes first.
    captured: Vec<String>,
}

impl ruff_python_ast::visitor::transformer::Transformer for MovedCall<'_> {
    fn visit_expr(&self, expr: &mut Expr) {
        ruff_python_ast::visitor::transformer::walk_expr(self, expr);
        match expr {
            Expr::Name(name) if name.id.as_str() == self.name => name.id = self.moved.as_str().into(),
            Expr::Call(call) if matches!(call.func.as_ref(), Expr::Name(name) if name.id.as_str() == self.moved) => {
                let range = call.arguments.range;
                let given = std::mem::take(&mut call.arguments.args);
                call.arguments.args = self.captured.iter().map(|name| name_expr(name, range)).chain(given).collect();
            }
            _ => {}
        }
    }
}

/// Whether `stmts` name `name` other than to call it.
fn is_read_as_value(name: &str, stmts: &[Stmt]) -> bool {
    /// Counts the reads and the calls of a name.
    struct Reads<'a>(&'a str, usize, usize);
    impl<'a> ruff_python_ast::visitor::Visitor<'a> for Reads<'_> {
        fn visit_expr(&mut self, expr: &'a Expr) {
            let is_it = |found: &Expr| matches!(found, Expr::Name(read) if read.id.as_str() == self.0);
            self.1 = self.1.saturating_add(usize::from(is_it(expr)));
            self.2 = self.2.saturating_add(usize::from(matches!(expr, Expr::Call(call) if is_it(&call.func))));
            ruff_python_ast::visitor::walk_expr(self, expr);
        }
    }
    let mut reads = Reads(name, 0, 0);
    ruff_python_ast::visitor::Visitor::visit_body(&mut reads, stmts);
    reads.1 != reads.2
}

/// Gives a type parameter of a function another name.
struct RenamedParam<'a> {
    /// Its name.
    name: &'a str,
    /// The name it gets.
    free: String,
}

impl ruff_python_ast::visitor::transformer::Transformer for RenamedParam<'_> {
    fn visit_stmt(&self, stmt: &mut Stmt) {
        let declares_it = matches!(stmt, Stmt::FunctionDef(inner) if own_param_names(inner).any(|own| own == self.name));
        if !declares_it {
            ruff_python_ast::visitor::transformer::walk_stmt(self, stmt);
        }
    }

    fn visit_expr(&self, expr: &mut Expr) {
        ruff_python_ast::visitor::transformer::walk_expr(self, expr);
        if let Expr::Name(name) = expr && name.id.as_str() == self.name {
            name.id = self.free.as_str().into();
        }
    }
}

/// The names of the type parameters `function` declares.
fn own_param_names(function: &StmtFunctionDef) -> impl Iterator<Item = &str> {
    function.type_params.iter().flat_map(|own| own.iter()).map(|own| own.name().as_str())
}

/// Writes the type parameter `name` that `function` declares itself under a
/// free name, as `around` holds another of that name:
///
/// ```python
/// def twin[T](item: T) -> str:
///     def shown[T](held: T) -> str:
///         return f"{held}/{item}"
/// ```
///
/// becomes `shown__smelt_of_twin[T, T2](item: T, held: T2)`.
fn rename_own_param(function: &mut StmtFunctionDef, name: &str, around: &[ruff_python_ast::TypeParam]) {
    use ruff_python_ast::visitor::transformer::Transformer as _;
    if !own_param_names(function).any(|own| own == name) {
        return;
    }
    let is_taken = |free: &str| {
        own_param_names(function).chain(around.iter().map(|param| param.name().as_str())).any(|taken| taken == free)
            || FreeNames::of(&function.parameters, &function.body).into_iter().any(|read| read == free)
    };
    let Some(free) = (2..=u32::MAX).map(|number| format!("{name}{number}")).find(|free| !is_taken(free)) else {
        return;
    };
    let renamed = RenamedParam { name, free };
    for own in function.type_params.iter_mut().flat_map(|own| own.type_params.iter_mut()) {
        let declared = match own {
            ruff_python_ast::TypeParam::TypeVar(param) => &mut param.name,
            ruff_python_ast::TypeParam::TypeVarTuple(param) => &mut param.name,
            ruff_python_ast::TypeParam::ParamSpec(param) => &mut param.name,
        };
        if declared.as_str() == name {
            declared.id = renamed.free.as_str().into();
        }
        renamed.visit_type_param(own);
    }
    renamed.visit_parameters(&mut function.parameters);
    if let Some(returns) = &mut function.returns {
        renamed.visit_annotation(returns);
    }
    renamed.visit_body(&mut function.body);
}

impl NestedGenerics<'_> {
    /// Move the generic functions out of the body of `function`.
    fn move_out_of(&mut self, function: &mut StmtFunctionDef, path: &str) {
        let known = self.around.len();
        self.around.extend(function.type_params.iter().flat_map(|params| params.iter()).cloned());
        let nested = function.body.iter().filter_map(|stmt| match stmt {
            Stmt::FunctionDef(inner) => Some(inner.name.to_string()),
            _ => None,
        });
        for name in nested.collect::<Vec<_>>() {
            if let Some((captured, params)) = self.can_move(function, &name) {
                self.move_one(function, &name, (captured, params), path);
            }
        }
        for stmt in &mut function.body {
            if let Stmt::FunctionDef(inner) = stmt {
                let inner_path = format!("{}_{path}", inner.name);
                self.move_out_of(inner, &inner_path);
            }
        }
        self.around.truncate(known);
    }

    /// The parameters of `outer` that its nested function `name` reads, and
    /// the type parameters around it that its signature names, when it is
    /// generic and can stand in the module.
    fn can_move(&self, outer: &StmtFunctionDef, name: &str) -> Option<(Vec<ruff_python_ast::Parameter>, Vec<ruff_python_ast::TypeParam>)> {
        let inner = nested_named(outer, name)?;
        let signature = || inner.parameters.iter().filter_map(|param| param.annotation()).chain(inner.returns.as_deref());
        let of_outer = outer.parameters.iter().filter_map(|param| param.annotation()).chain(outer.returns.as_deref()).collect::<Vec<_>>();
        let own_vars = self.type_vars.iter().map(String::as_str).filter(|var| !of_outer.iter().any(|annotation| mentions_one_of(annotation, [*var])));
        let is_generic = inner.type_params.is_some() || signature().any(|annotation| mentions_one_of(annotation, own_vars.clone()));
        // Or takes several Rust types, as a function with a `Sequence` does.
        let is_open = inner.parameters.iter().filter_map(|param| param.annotation()).any(|annotation| mentions_one_of(annotation, self.collections.iter().map(String::as_str)));
        let has_plain_defaults = inner.parameters.iter_non_variadic_params().filter_map(|param| param.default.as_deref()).all(Expr::is_literal_expr);
        if !(is_generic || is_open) || !has_plain_defaults || !inner.decorator_list.is_empty() {
            return None;
        }
        let (stores, _) = ModuleBuilder::name_stores_in(&outer.body, true);
        if stores.get(name).copied() != Some(1) || outer.parameters.includes(name) {
            return None;
        }
        let (own_stores, _) = ModuleBuilder::own_name_stores(&outer.body);
        let mut captured = Vec::new();
        for read in FreeNames::of(&inner.parameters, &inner.body) {
            if read == name {
                continue;
            }
            if own_stores.contains_key(read) {
                return None;
            }
            if let Some(param) = outer.parameters.iter_non_variadic_params().find(|param| param.name().as_str() == read) {
                param.parameter.annotation.as_ref().filter(|_| !stores.contains_key(read))?;
                captured.push(param.parameter.clone());
            } else if outer.parameters.includes(read) {
                return None;
            }
        }
        if !captured.is_empty() && is_read_as_value(name, &outer.body) {
            return None;
        }
        let annotations = signature().chain(captured.iter().filter_map(|param| param.annotation.as_deref())).collect::<Vec<_>>();
        let own_params = own_param_names(inner).collect::<HashSet<_>>();
        let of_captured = captured.iter().filter_map(|param| param.annotation.as_deref()).collect::<Vec<_>>();
        let mut params = Vec::new();
        for (depth, param) in self.around.iter().enumerate() {
            let param_name = param.name().as_str();
            // A name means the innermost parameter that has it.
            if self.around.iter().skip(depth.saturating_add(1)).any(|closer| closer.name().as_str() == param_name) {
                continue;
            }
            // What the function names so is its own, which `move_one` renames where a captured local names this one.
            if own_params.contains(param_name) {
                if of_captured.iter().any(|annotation| mentions_one_of(annotation, [param_name])) {
                    params.push(param.clone());
                }
                continue;
            }
            if annotations.iter().any(|annotation| mentions_one_of(annotation, [param_name])) {
                params.push(param.clone());
            } else if ruff_python_ast::helpers::any_over_body(&inner.body, |expr| matches!(expr, Expr::Name(read) if read.id.as_str() == param_name)) {
                return None;
            }
        }
        Some((captured, params))
    }

    /// Move the nested function `name` of `outer` to the module.
    fn move_one(&mut self, outer: &mut StmtFunctionDef, name: &str, (captured, params): (Vec<ruff_python_ast::Parameter>, Vec<ruff_python_ast::TypeParam>), path: &str) {
        use ruff_python_ast::visitor::transformer::Transformer as _;
        let calls = MovedCall { name, moved: format!("{name}{METHOD_OF}{path}"), captured: captured.iter().map(|param| param.name.to_string()).collect() };
        for stmt in &mut outer.body {
            calls.visit_stmt(stmt);
        }
        let Some(position) = outer.body.iter().position(|stmt| matches!(stmt, Stmt::FunctionDef(inner) if inner.name.as_str() == name)) else {
            return;
        };
        let pass = synthesized_statements("pass", outer.range).pop();
        let Some(Stmt::FunctionDef(mut inner)) = pass.map(|stmt| std::mem::replace(&mut outer.body[position], stmt)) else {
            return;
        };
        inner.name.id = calls.moved.as_str().into();
        for param in &params {
            rename_own_param(&mut inner, param.name().as_str(), &params);
        }
        let list = if inner.parameters.posonlyargs.is_empty() { &mut inner.parameters.args } else { &mut inner.parameters.posonlyargs };
        let leading = captured.into_iter().map(|parameter| ruff_python_ast::ParameterWithDefault { range: parameter.range, node_index: ruff_python_ast::AtomicNodeIndex::NONE, parameter, default: None });
        *list = leading.chain(std::mem::take(list)).collect();
        if !params.is_empty() {
            let own = inner.type_params.take().map_or_else(Vec::new, |own| own.type_params.into_iter().collect());
            let type_params = params.into_iter().chain(own).collect();
            inner.type_params = Some(Box::new(ruff_python_ast::TypeParams { range: inner.range, node_index: ruff_python_ast::AtomicNodeIndex::NONE, type_params }));
        }
        self.move_out_of(&mut inner, path);
        self.moved.push(inner);
    }
}

/// What `module` calls the abstract collections it imports by name.
fn abstract_collection_names(module: &ModModule) -> HashSet<String> {
    let imports = import_statements(&module.body).into_iter().flat_map(|stmt| imported_names(stmt, "", false));
    imports.filter(|(source, member, _)| member.as_ref().is_some_and(|name| AbstractCollection::from_qualified(&format!("{source}.{name}")).is_some())).map(|(_, _, local)| local).collect()
}

/// The function `name` declared directly in the body of `outer`.
fn nested_named<'a>(outer: &'a StmtFunctionDef, name: &str) -> Option<&'a StmtFunctionDef> {
    outer.body.iter().find_map(|stmt| match stmt {
        Stmt::FunctionDef(inner) if inner.name.as_str() == name => Some(inner),
        _ => None,
    })
}

/// `module` with its nested generic functions moved to it, or `None` when it
/// has none to move.
fn with_nested_generics_moved(module: &ModModule) -> Option<ModModule> {
    let type_vars = module.body.iter().filter_map(type_param_declaration_name).map(str::to_owned).collect::<HashSet<_>>();
    let collections = abstract_collection_names(module);
    let mut rewritten = module.clone();
    let mut body = Vec::with_capacity(module.body.len());
    let mut is_changed = false;
    for mut stmt in std::mem::take(&mut rewritten.body) {
        let mut nested = NestedGenerics { type_vars: &type_vars, collections: &collections, around: Vec::new(), moved: Vec::new() };
        match &mut stmt {
            Stmt::FunctionDef(function) => {
                let path = function.name.to_string();
                nested.move_out_of(function, &path);
            }
            Stmt::ClassDef(class) => {
                nested.around.extend(class.type_params.iter().flat_map(|params| params.iter()).cloned());
                for member in &mut class.body {
                    if let Stmt::FunctionDef(method) = member {
                        let path = format!("{}_{}", method.name, class.name);
                        nested.move_out_of(method, &path);
                    }
                }
            }
            _ => {}
        }
        is_changed |= !nested.moved.is_empty();
        body.extend(nested.moved.into_iter().map(Stmt::FunctionDef));
        body.push(stmt);
    }
    rewritten.body = body.into_iter().collect();
    is_changed.then_some(rewritten)
}
