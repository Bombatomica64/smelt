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
// A statement reads the names in it. Where it may run a function, it also reads the
// names in every function it can get at: one it names, one that function names, or one
// in a value made from either (`HANDLERS = [limit]`). Only what is bound by then counts.
// A function that is named and not called is still taken to run, which costs a check at
// each read and is never wrong.

/// What the statements so far say of the names of a module.
#[derive(Default)]
struct NamesReached<'a> {
    /// The names that the functions in the value of each name read.
    read_by: HashMap<&'a str, HashSet<&'a str>>,
    /// The names whose values the value of each name may hold.
    made_of: HashMap<&'a str, HashSet<&'a str>>,
    /// The names whose functions may have run.
    run: HashSet<&'a str>,
    /// The names that may have been read.
    read: HashSet<&'a str>,
}

impl<'a> NamesReached<'a> {
    /// Add what the value is made of that `stmt` gives the names it binds.
    fn bind(&mut self, stmt: &'a Stmt) {
        use ruff_python_ast::visitor::Visitor as _;
        let (mut all, mut later) = (FreeNames::default(), HeldNames::default());
        all.visit_stmt(stmt);
        later.visit_stmt(stmt);
        let is_value = matches!(stmt, Stmt::Assign(_) | Stmt::AnnAssign(_) | Stmt::AugAssign(_));
        for name in bound_names(stmt) {
            self.made_of.entry(name).or_default().extend(&all.read);
            let read_by = self.read_by.entry(name).or_default();
            if is_value { read_by.extend(&later.0) } else { read_by.extend(&all.read) }
        }
    }

    /// Run `stmt`, which reads the names `found`.
    fn run(&mut self, stmt: &'a Stmt, mut found: Vec<&'a str>) {
        self.read.extend(&found);
        if matches!(stmt, Stmt::Assign(assign) if is_plain_read(&assign.value)) {
            found.clear();
        }
        // What ran before may have another value now.
        found.extend(bound_names(stmt).into_iter().filter(|name| self.run.remove(name)));
        while let Some(name) = found.pop() {
            if self.run.insert(name) {
                let read = self.read_by.get(name).into_iter().flatten();
                self.read.extend(read.clone());
                found.extend(read.chain(self.made_of.get(name).into_iter().flatten()));
            }
        }
    }
}

/// The names that `body`, the code of a module, may read before a statement binds them.
fn names_read_early(body: &[Stmt]) -> HashSet<&str> {
    let (mut reached, mut bound, mut early) = (NamesReached::default(), HashSet::new(), HashSet::new());
    for stmt in body {
        let mut found = Vec::new();
        names_run(stmt, &mut found);
        reached.bind(stmt);
        reached.run(stmt, found);
        early.extend(bound_names(stmt).into_iter().filter(|name| bound.insert(*name) && reached.read.contains(name)));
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
