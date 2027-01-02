// The loops that leave their names what they were when they have no item.
// Included into lowering.rs via include!, so this file uses plain comments.
//
//     for name in names:      # empty
//         ...
//     print(name)             # the value it had before the loop
//
// A loop makes a variable of its own for each of its names, which is the faster way:
// most are read by the loop alone. It stores in the variable that is there already
// where code outside the loops of that name reads it after this one.

/// Collects the loops of one function or module, and where each name is read outside
/// the loops that bind it.
#[derive(Default)]
struct LoopNames<'a> {
    /// The names of the loops around the visit, innermost last.
    bound: Vec<&'a str>,
    /// Where the outermost loop around the visit starts.
    outermost: Option<TextSize>,
    /// The last such read of each name. One in a function may run at any time.
    last_read: HashMap<&'a str, TextSize>,
    /// Each name that a loop binds: where it is written, and where the reads that may
    /// follow the loop start.
    targets: Vec<(&'a str, TextSize, TextSize)>,
}

/// Where each name is written that a loop of `stmts` binds and that code after the loop
/// reads.
fn kept_loop_names(stmts: &[Stmt]) -> HashSet<TextSize> {
    let mut names = LoopNames::default();
    ruff_python_ast::visitor::Visitor::visit_body(&mut names, stmts);
    let LoopNames { last_read, targets, .. } = names;
    targets.into_iter().filter(|(name, _, from)| last_read.get(name).is_some_and(|last| last >= from)).map(|(_, written, _)| written).collect()
}

impl<'a> LoopNames<'a> {
    /// Record that code which may run at any time reads `names`.
    fn read_later(&mut self, names: impl IntoIterator<Item = &'a str>) {
        self.last_read.extend(names.into_iter().map(|name| (name, TextSize::new(u32::MAX))));
    }

    /// Record what the comprehension `expr`, of `generators`, reads and does not bind.
    fn comprehension(&mut self, expr: &'a Expr, generators: &'a [ruff_python_ast::Comprehension]) {
        let around = self.bound.len();
        self.bound.extend(comprehension_names(generators));
        ruff_python_ast::visitor::walk_expr(self, expr);
        self.bound.truncate(around);
        generators.iter().take(1).for_each(|generator| ruff_python_ast::visitor::Visitor::visit_expr(self, &generator.iter));
    }

    /// Record the names of the loop target `target`.
    fn bind(&mut self, target: &'a Expr, from: TextSize) {
        match target {
            Expr::Name(name) => {
                self.bound.push(name.id.as_str());
                self.targets.push((name.id.as_str(), name.start(), from));
            }
            _ => display_parts(target).into_iter().flatten().for_each(|part| self.bind(part, from)),
        }
    }
}

impl<'a> ruff_python_ast::visitor::Visitor<'a> for LoopNames<'a> {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        let outside = self.outermost;
        match stmt {
            Stmt::For(walk) => {
                self.visit_expr(&walk.iter);
                let from = *self.outermost.get_or_insert_with(|| walk.start());
                let around = self.bound.len();
                self.bind(&walk.target, from);
                self.visit_body(&walk.body);
                self.bound.truncate(around);
                self.outermost = outside;
                self.visit_body(&walk.orelse);
            }
            Stmt::While(repeated) => {
                self.outermost.get_or_insert_with(|| repeated.start());
                ruff_python_ast::visitor::walk_stmt(self, stmt);
                self.outermost = outside;
            }
            Stmt::FunctionDef(_) | Stmt::ClassDef(_) => {
                let mut free = FreeNames::default();
                free.visit_stmt(stmt);
                self.read_later(free.read);
            }
            _ => ruff_python_ast::visitor::walk_stmt(self, stmt),
        }
    }

    fn visit_expr(&mut self, expr: &'a Expr) {
        match expr {
            Expr::Lambda(_) => {
                let mut free = FreeNames::default();
                free.visit_expr(expr);
                self.read_later(free.read);
            }
            // A comprehension binds its own names.
            Expr::ListComp(listed) => self.comprehension(expr, &listed.generators),
            Expr::SetComp(made) => self.comprehension(expr, &made.generators),
            Expr::DictComp(made) => self.comprehension(expr, &made.generators),
            Expr::Generator(made) => self.comprehension(expr, &made.generators),
            Expr::Name(name) if name.ctx.is_load() && !self.bound.contains(&name.id.as_str()) => {
                let last = self.last_read.entry(name.id.as_str()).or_default();
                *last = (*last).max(name.start());
            }
            _ => ruff_python_ast::visitor::walk_expr(self, expr),
        }
    }
}
