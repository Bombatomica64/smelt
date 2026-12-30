//! `sys.exit(status)` as the `raise SystemExit(status)` it is.
//!
//! `CPython` implements the function that way, and what follows it never runs. Read as
//! the `raise` before anything else reads the module, every analysis of which code can
//! follow, and of what a function returns, sees that.
//!
//! ```python
//! sys.exit(2)       # raise SystemExit(2)
//! sys.exit("text")  # raise SystemExit("text")
//! ```
//!
//! A name the program gives another value anywhere keeps its call.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the crate reads the module before it lowers it"
)]

use ruff_python_ast::{
    AtomicNodeIndex, Expr, ExprContext, ExprName, Stmt, StmtRaise, Suite,
    name::Name,
    visitor::{Visitor, walk_expr, walk_parameter, walk_stmt},
};
use std::collections::HashSet;

/// What the names of a module that lead to `sys.exit` are.
#[derive(Default)]
struct Names {
    /// Bound to the module `sys`.
    modules: HashSet<Name>,
    /// Bound to `sys.exit`.
    functions: HashSet<Name>,
    /// Given some other value.
    others: HashSet<Name>,
}

impl<'a> Visitor<'a> for Names {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        match stmt {
            Stmt::Import(import) => {
                for alias in &import.names {
                    let name = alias.asname.as_ref().unwrap_or(&alias.name);
                    let kind = if alias.name.as_str() == "sys" {
                        &mut self.modules
                    } else {
                        &mut self.others
                    };
                    kind.insert(name.id.clone());
                }
            }
            Stmt::ImportFrom(import) => {
                let is_sys = import.level == 0
                    && import
                        .module
                        .as_ref()
                        .is_some_and(|module| module.as_str() == "sys");
                for alias in &import.names {
                    let name = alias.asname.as_ref().unwrap_or(&alias.name);
                    let kind = if is_sys && alias.name.as_str() == "exit" {
                        &mut self.functions
                    } else {
                        &mut self.others
                    };
                    kind.insert(name.id.clone());
                }
            }
            Stmt::FunctionDef(function) => {
                self.others.insert(function.name.id.clone());
            }
            Stmt::ClassDef(class) => {
                self.others.insert(class.name.id.clone());
            }
            _ => {}
        }
        walk_stmt(self, stmt);
    }

    fn visit_parameter(&mut self, parameter: &'a ruff_python_ast::Parameter) {
        self.others.insert(parameter.name.id.clone());
        walk_parameter(self, parameter);
    }

    fn visit_expr(&mut self, expr: &'a Expr) {
        if let Expr::Name(name) = expr
            && !name.ctx.is_load()
        {
            self.others.insert(name.id.clone());
        }
        walk_expr(self, expr);
    }
}

impl Names {
    /// Whether `callee` is `sys.exit`.
    fn exits(&self, callee: &Expr) -> bool {
        let is = |names: &HashSet<Name>, name: &Name| {
            names.contains(name) && !self.others.contains(name)
        };
        match callee {
            Expr::Name(name) => is(&self.functions, &name.id),
            Expr::Attribute(attribute) if attribute.attr.as_str() == "exit" => {
                matches!(attribute.value.as_ref(), Expr::Name(module) if is(&self.modules, &module.id))
            }
            _ => false,
        }
    }

    /// Rewrite the statements of `body` and the blocks in it.
    fn raise_in(&self, body: &mut Suite) {
        for stmt in body {
            for block in crate::chained_assignment::blocks_of(stmt) {
                self.raise_in(block);
            }
            let Stmt::Expr(statement) = stmt else {
                continue;
            };
            let Expr::Call(call) = statement.value.as_mut() else {
                continue;
            };
            if !self.exits(&call.func) || !call.arguments.keywords.is_empty() {
                continue;
            }
            // `sys.exit(None)` raises with no argument.
            if matches!(&*call.arguments.args, [Expr::NoneLiteral(_)]) {
                call.arguments.args.clear();
            }
            *call.func = Expr::Name(ExprName {
                node_index: AtomicNodeIndex::default(),
                range: ruff_text_size::Ranged::range(call.func.as_ref()),
                id: Name::new_static("SystemExit"),
                ctx: ExprContext::Load,
            });
            *stmt = Stmt::Raise(StmtRaise {
                node_index: AtomicNodeIndex::default(),
                range: statement.range,
                exc: Some(statement.value.clone()),
                cause: None,
            });
        }
    }
}

/// Rewrite each statement of `body` that calls `sys.exit`.
pub(crate) fn raise(body: &mut Suite) {
    let mut names = Names::default();
    names.visit_body(body);
    if !names.others.contains("SystemExit") {
        names.raise_in(body);
    }
}
