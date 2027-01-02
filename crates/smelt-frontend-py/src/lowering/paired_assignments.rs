// `A, B = 1, 2` of a module or a class, as `A = 1` and `B = 2`, and any other
// unpacking of a class, `A, B = f()`, as one assignment for each name. A `range` of
// numbers is the pairs it counts.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// Python evaluates every value before it stores the first one. One after the other
// is the same where no value can see an earlier store: it does not read a name
// stored before it, and runs no code of this module, which could.
//
// A class variable has a value of its own, so for the other unpackings a class holds
// the parts first: `__smelt_parts = [(A, B,) for A, B in [f()]][0]`, whose loop takes
// the value apart as the assignment does, then `A = __smelt_parts[0]`.

/// `module` with such assignments in pairs, or `None` when it has none.
fn with_paired_assignments_split(module: &ModModule) -> Option<ModModule> {
    use ruff_python_ast::visitor::transformer::Transformer as _;
    /// Whether `stmt` is such an assignment, or a class with one.
    fn has_pairs(stmt: &Stmt) -> bool {
        assigned_pairs(stmt).is_some() || matches!(stmt, Stmt::ClassDef(class) if class.body.iter().any(|member| unpacked_names(member).is_some() || has_pairs(member)))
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

/// The unpacking `stmt` of one value, and the names it binds.
fn unpacked_names(stmt: &Stmt) -> Option<(&StmtAssign, Vec<&str>)> {
    let Stmt::Assign(assign) = stmt else {
        return None;
    };
    let [target] = assign.targets.as_slice() else {
        return None;
    };
    display_parts(target)?;
    let mut names = Vec::new();
    take_names(target, &mut names).then_some((assign, names))
}

/// Add the names of `target` to `names`, unless it stores to anything else.
fn take_names<'a>(target: &'a Expr, names: &mut Vec<&'a str>) -> bool {
    match target {
        Expr::Name(name) => {
            names.push(name.id.as_str());
            true
        }
        Expr::Starred(starred) => take_names(&starred.value, names),
        _ => display_parts(target).is_some_and(|parts| parts.iter().all(|part| take_names(part, names))),
    }
}

/// The assignments that the unpacking `stmt` of a class is.
fn held_parts(stmt: &Stmt) -> Option<Vec<Stmt>> {
    let (assign, names) = unpacked_names(stmt)?;
    let held = format!("__smelt_parts_{}", assign.range.start().to_u32());
    let listed = names.join(", ");
    let parts = names.iter().enumerate().map(|(position, name)| format!("{name} = {held}[{position}]")).collect::<Vec<_>>().join("\n");
    let source = format!("{held} = [({listed},) for __smelt_part in [__smelt_whole]][0]\n{parts}");
    let mut written = synthesized_statements(&source, assign.range);
    if let Some(Stmt::Assign(taking)) = written.first_mut()
        && let Expr::Subscript(first) = taking.value.as_mut()
        && let Expr::ListComp(taken) = first.value.as_mut()
        && let [only] = taken.generators.as_mut_slice()
        && let Expr::List(whole) = &mut only.iter
    {
        only.target = assign.targets.first()?.clone();
        whole.elts = vec![Expr::clone(&assign.value)];
        return Some(written);
    }
    None
}

/// Writes each such assignment as one for each name.
struct PairSplitter {
    /// The names that the module binds other than by an import.
    bound: HashSet<String>,
}

impl PairSplitter {
    /// Write the numbers of the `range` that `stmt` takes apart: `RED, GREEN = range(2)`
    /// is `RED, GREEN = 0, 1`, which gives the members of an `Enum` their values.
    fn write_range(&self, stmt: &mut Stmt) {
        let Some(count) = unpacked_names(stmt).map(|(_, names)| names.len()) else { return };
        if let Stmt::Assign(assign) = stmt
            && let Expr::Call(call) = assign.value.as_ref()
            && matches!(call.func.as_ref(), Expr::Name(name) if name.id.as_str() == "range" && !self.bound.contains("range"))
            && call.arguments.keywords.is_empty()
            && let Some(written) = call.arguments.args.iter().map(int_literal).collect::<Option<Vec<_>>>()
        {
            let (first, end, step) = match *written.as_slice() {
                [end] => (0, end, 1),
                [first, end] => (first, end, 1),
                [first, end, step] => (first, end, step),
                _ => return,
            };
            let counted = std::iter::successors(Some(first), |number| number.checked_add(step)).take(count.saturating_add(1)).take_while(|number| if step > 0 { *number < end } else { *number > end });
            let items = counted.map(|number| format!("{number},")).collect::<Vec<_>>();
            if step != 0 && items.len() == count && let Some(numbers) = synthesized_expression(&format!("({})", items.concat()), call.range()) {
                *assign.value = numbers;
            }
        }
    }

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
        Expr::Dict(dict) => dict.items.iter().all(|item| item.key.as_ref().is_some_and(Expr::is_literal_expr) && is_plain_read(&item.value)),
        Expr::Lambda(_) => true,
        _ => expr.is_name_expr() || expr.is_literal_expr(),
    }
}

impl ruff_python_ast::visitor::transformer::Transformer for PairSplitter {
    fn visit_stmt(&self, stmt: &mut Stmt) {
        if let Stmt::ClassDef(class) = stmt {
            class.body.iter_mut().for_each(|member| self.write_range(member));
            self.split_body(&mut class.body);
            if class.body.iter().any(|member| unpacked_names(member).is_some()) {
                class.body = class.body.iter().flat_map(|member| held_parts(member).unwrap_or_else(|| vec![member.clone()])).collect::<Vec<_>>().into();
            }
            self.visit_body(&mut class.body);
        }
    }
}
