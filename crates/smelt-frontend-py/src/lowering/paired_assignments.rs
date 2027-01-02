// `A, B = 1, 2` of a module or a class, as `A = 1` and `B = 2`.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// Python evaluates every value before it stores the first one. One after the other
// is the same where no value can see an earlier store: it does not read a name
// stored before it, and runs no code of this module, which could.

/// `module` with such assignments in pairs, or `None` when it has none.
fn with_paired_assignments_split(module: &ModModule) -> Option<ModModule> {
    use ruff_python_ast::visitor::transformer::Transformer as _;
    /// Whether `stmt` is such an assignment, or a class with one.
    fn has_pairs(stmt: &Stmt) -> bool {
        assigned_pairs(stmt).is_some() || matches!(stmt, Stmt::ClassDef(class) if class.body.iter().any(has_pairs))
    }
    if !module.body.iter().any(has_pairs) {
        return None;
    }
    let mut stores = ModuleStores::default();
    ruff_python_ast::visitor::Visitor::visit_body(&mut stores, &module.body);
    let defined = module.body.iter().filter_map(|stmt| match stmt {
        Stmt::FunctionDef(function) => Some(function.name.as_str()),
        Stmt::ClassDef(class) => Some(class.name.as_str()),
        _ => None,
    });
    let bound = stores.all.iter().copied().chain(defined).map(str::to_owned).collect();
    let mut written = module.clone();
    let splitter = PairSplitter { bound };
    splitter.split_body(&mut written.body);
    splitter.visit_body(&mut written.body);
    Some(written)
}

/// The parts of a tuple or a list.
fn display_parts(expr: &Expr) -> Option<&[Expr]> {
    match expr {
        Expr::Tuple(tuple) => Some(&tuple.elts),
        Expr::List(list) => Some(&list.elts),
        _ => None,
    }
}

/// The targets and the values of `A, B = 1, 2`, as many of each.
fn assigned_pairs(stmt: &Stmt) -> Option<(&StmtAssign, &[Expr], &[Expr])> {
    let Stmt::Assign(assign) = stmt else {
        return None;
    };
    let [target] = assign.targets.as_slice() else {
        return None;
    };
    let (targets, values) = (display_parts(target)?, display_parts(&assign.value)?);
    let is_paired = targets.len() == values.len() && targets.iter().all(Expr::is_name_expr) && !values.iter().any(Expr::is_starred_expr);
    is_paired.then_some((assign, targets, values))
}

/// Writes each such assignment as one for each name.
struct PairSplitter {
    /// The names that the module binds other than by an import.
    bound: HashSet<String>,
}

impl PairSplitter {
    /// Split the assignments among the statements `body`.
    fn split_body(&self, body: &mut ruff_python_ast::Suite) {
        if body.iter().any(|stmt| assigned_pairs(stmt).is_some()) {
            *body = body.iter().flat_map(|stmt| self.split(stmt).unwrap_or_else(|| vec![stmt.clone()])).collect::<Vec<_>>().into();
        }
    }

    /// The assignments that `stmt` is.
    fn split(&self, stmt: &Stmt) -> Option<Vec<Stmt>> {
        let (assign, targets, values) = assigned_pairs(stmt)?;
        let mut stored = HashSet::new();
        for (target, value) in targets.iter().zip(values) {
            let mut read = NamesRead::default();
            ruff_python_ast::visitor::Visitor::visit_expr(&mut read, value);
            let sees_store = read.names.iter().any(|name| stored.contains(name));
            if sees_store || !stored.is_empty() && !is_plain_read(value) && read.names.iter().any(|name| self.bound.contains(*name)) {
                return None;
            }
            stored.insert(target.as_name_expr()?.id.as_str());
        }
        let single = |(target, value): (&Expr, &Expr)| {
            let mut single = assign.clone();
            single.range = TextRange::new(target.start(), value.end());
            single.targets = vec![target.clone()];
            *single.value = value.clone();
            Stmt::Assign(single)
        };
        Some(targets.iter().zip(values).map(single).collect())
    }
}

/// Whether evaluating `expr` runs no code: it is a name, a literal or a display of them.
fn is_plain_read(expr: &Expr) -> bool {
    match expr {
        Expr::Tuple(tuple) => tuple.elts.iter().all(is_plain_read),
        Expr::List(list) => list.elts.iter().all(is_plain_read),
        Expr::Lambda(_) => true,
        _ => expr.is_name_expr() || expr.is_literal_expr(),
    }
}

impl ruff_python_ast::visitor::transformer::Transformer for PairSplitter {
    fn visit_stmt(&self, stmt: &mut Stmt) {
        if let Stmt::ClassDef(class) = stmt {
            self.split_body(&mut class.body);
            self.visit_body(&mut class.body);
        }
    }
}
