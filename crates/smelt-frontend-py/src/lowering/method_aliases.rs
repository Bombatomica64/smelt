// A method under a second name: `__radd__ = __add__`, `__str__ = __repr__`.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// The class has the function twice, so each name is a method of its own, which a
// class below overrides alone. Rust says it with a second method.

/// `module` with a method for each second name of one, and the orders that
/// `@total_ordering` and `@dataclass(order=True)` make (`total_ordering.rs`), the
/// classes of other modules declaring `fields`. `None` when it has neither.
fn with_methods_written(module: &ModModule, fields: &DataclassFields) -> Option<ModModule> {
    use ruff_python_ast::visitor::transformer::Transformer as _;
    let mut finder = MissingMethods(false);
    ruff_python_ast::visitor::Visitor::visit_body(&mut finder, &module.body);
    if !finder.0 {
        return None;
    }
    let mut written = module.clone();
    let mut known = fields.clone();
    ruff_python_ast::visitor::Visitor::visit_body(&mut known, &module.body);
    WrittenMethods(known).visit_body(&mut written.body);
    Some(written)
}

/// The two names of `new = old`, a statement of a class body.
fn aliased_method<'s>(stmt: &'s Stmt, before: &[Stmt]) -> Option<(&'s Expr, &'s str)> {
    let Stmt::Assign(assign) = stmt else {
        return None;
    };
    let ([target @ Expr::Name(_)], Expr::Name(old)) = (assign.targets.as_slice(), assign.value.as_ref()) else {
        return None;
    };
    let is_method = |earlier: &Stmt| matches!(earlier, Stmt::FunctionDef(function) if function.name.as_str() == old.id.as_str());
    before.iter().any(is_method).then_some((target, old.id.as_str()))
}

/// Finds a class with a second name for a method, or with orders to make.
struct MissingMethods(bool);

impl<'a> ruff_python_ast::visitor::Visitor<'a> for MissingMethods {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        if let Stmt::ClassDef(class) = stmt {
            self.0 |= class.body.iter().enumerate().any(|(index, member)| aliased_method(member, class.body.get(..index).unwrap_or_default()).is_some()) || is_decorated_with(&class.decorator_list, "total_ordering") || generates_orders(class);
        }
        ruff_python_ast::visitor::walk_stmt(self, stmt);
    }
}

/// Writes each second name of a method as a method, and the orders to make.
struct WrittenMethods(DataclassFields);

impl ruff_python_ast::visitor::transformer::Transformer for WrittenMethods {
    fn visit_stmt(&self, stmt: &mut Stmt) {
        if let Stmt::ClassDef(class) = stmt {
            let mut body: Vec<Stmt> = Vec::new();
            for member in &class.body {
                let Some((Expr::Name(new), old)) = aliased_method(member, &body) else {
                    body.push(member.clone());
                    continue;
                };
                let copies: Vec<Stmt> = body.iter().filter_map(|earlier| named_again(earlier, old, new.id.as_str())).collect();
                body.extend(copies);
            }
            class.body = body.into();
            write_total_order(class);
            write_dataclass_orders(class, &self.0);
        }
        ruff_python_ast::visitor::transformer::walk_stmt(self, stmt);
    }
}

/// The function `stmt` under the name `new`, when it is called `old`. The parts
/// of a property and of an overloaded function name it in their decorators.
fn named_again(stmt: &Stmt, old: &str, new: &str) -> Option<Stmt> {
    let Stmt::FunctionDef(function) = stmt else {
        return None;
    };
    if function.name.as_str() != old {
        return None;
    }
    let mut copy = function.clone();
    copy.name.id = new.into();
    for decorator in &mut copy.decorator_list {
        if let Expr::Attribute(part) = &mut decorator.expression
            && let Expr::Name(owner) = part.value.as_mut()
            && owner.id.as_str() == old
        {
            owner.id = new.into();
        }
    }
    Some(Stmt::FunctionDef(copy))
}
