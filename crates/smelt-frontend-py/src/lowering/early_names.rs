// The names of a module that its own code may read before it binds them.
// Included into lowering.rs via include!, so this file uses plain comments.
//
//     def limit():
//         return LIMIT
//     print(limit())      # NameError
//     LIMIT = 3
//
// The first value of a module variable is usually made by the initializer of its
// global, which would run at that read. Such a name starts unbound instead, and its
// statement stores the value.
//
// What a statement may read is every name in it, and every name in the functions,
// classes and values those names stand for. It asks for too much at times (a function
// that is named and not called), which costs a check at each read and is never wrong.

/// The names that `body`, the code of a module, may read before a statement binds them.
fn names_read_early(body: &[Stmt]) -> HashSet<&str> {
    use ruff_python_ast::visitor::Visitor as _;
    let mut reads: HashMap<&str, indexmap::IndexSet<&str>> = HashMap::new();
    for stmt in body {
        let mut inner = FreeNames::default();
        inner.visit_stmt(stmt);
        for name in bound_names(stmt) {
            reads.entry(name).or_default().extend(&inner.read);
        }
    }
    let (mut reached, mut bound, mut early) = (HashSet::new(), HashSet::new(), HashSet::new());
    for stmt in body {
        let mut waiting = Vec::new();
        names_run(stmt, &mut waiting);
        while let Some(name) = waiting.pop() {
            if reached.insert(name) {
                waiting.extend(reads.get(name).into_iter().flatten().copied());
            }
        }
        for name in bound_names(stmt) {
            if bound.insert(name) && reached.contains(name) {
                early.insert(name);
            }
        }
    }
    early
}

/// The names that `stmt` binds in a module.
fn bound_names(stmt: &Stmt) -> std::collections::BTreeSet<&str> {
    match stmt {
        Stmt::FunctionDef(function) => [function.name.as_str()].into(),
        Stmt::ClassDef(class) => [class.name.as_str()].into(),
        _ => {
            let mut stores = ModuleStores::default();
            ruff_python_ast::visitor::Visitor::visit_stmt(&mut stores, stmt);
            stores.all.into_iter().collect()
        }
    }
}

/// Add to `found` the names that `stmt` itself reads when it runs.
fn names_run<'a>(stmt: &'a Stmt, found: &mut Vec<&'a str>) {
    use ruff_python_ast::visitor::Visitor as _;
    let mut read = FreeNames::default();
    match stmt {
        Stmt::FunctionDef(function) => {
            let defaults = function.parameters.iter_non_variadic_params().filter_map(|param| param.default.as_deref());
            defaults.chain(function.decorator_list.iter().map(|decorator| &decorator.expression)).for_each(|expr| read.visit_expr(expr));
            // A decorator may call it.
            found.extend((!function.decorator_list.is_empty()).then_some(function.name.as_str()));
        }
        Stmt::ClassDef(class) => {
            class.arguments.iter().for_each(|arguments| read.visit_arguments(arguments));
            class.decorator_list.iter().for_each(|decorator| read.visit_expr(&decorator.expression));
            found.extend((!class.decorator_list.is_empty()).then_some(class.name.as_str()));
            class.body.iter().for_each(|member| names_run(member, found));
        }
        Stmt::Assign(assign) if assign.targets.iter().all(ModuleBuilder::binds_names) => {
            // The name stands for the function, and its reads are the name's.
            if !assign.value.is_lambda_expr() {
                read.visit_expr(&assign.value);
            }
        }
        Stmt::AnnAssign(assign) => assign.value.iter().for_each(|value| read.visit_expr(value)),
        _ => read.visit_stmt(stmt),
    }
    found.extend(read.read);
}
