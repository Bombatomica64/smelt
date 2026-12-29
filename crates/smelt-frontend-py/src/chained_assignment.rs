//! `a = b = value` as the assignments it stands for.
//!
//! Python evaluates the value once and stores it in each target from left to right.
//! A person porting it writes one statement for each target, and so does this, before
//! anything reads the module: every analysis of what a name or an attribute is given
//! then sees one target and one value.
//!
//! ```python
//! a = b = make()            # a = make(); b = a
//! self.x = self.y = make()  # one = make(); self.x = one; self.y = one
//! low = high = 0            # low = 0; high = 0
//! ```
//!
//! Each statement keeps the place of the one it comes from.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the crate root and the pass over `dict` slots read this private module"
)]

use ruff_python_ast::{
    AtomicNodeIndex, Expr, ExprContext, ExprName, Stmt, StmtAssign, Suite, name::Name,
};
use ruff_text_size::Ranged;

/// The start of the name of the variable that holds the value where no target can be
/// read back for it. The place of the assignment ends it: two of one scope may hold
/// values of different types.
const SHARED: &str = "__smelt_shared_";

/// Split every assignment to several targets in `body` and the blocks in it.
pub(crate) fn split(body: &mut Suite) {
    for mut stmt in std::mem::take(body) {
        for block in blocks_of(&mut stmt) {
            split(block);
        }
        match stmt {
            Stmt::Assign(assign) if assign.targets.len() > 1 => body.extend(one_by_one(assign)),
            other => body.push(other),
        }
    }
}

/// The statements that give each target of `assign` its value.
fn one_by_one(assign: StmtAssign) -> Vec<Stmt> {
    let StmtAssign {
        targets,
        value,
        range,
        ..
    } = assign;
    let store = |target: Expr, given: Expr| {
        Stmt::Assign(StmtAssign {
            node_index: AtomicNodeIndex::default(),
            range,
            targets: vec![target],
            value: Box::new(given),
        })
    };
    // Which object a number or a text is makes no difference.
    if value.is_literal_expr() {
        return targets
            .into_iter()
            .map(|target| store(target, (*value).clone()))
            .collect();
    }
    let place = value.range();
    let name = |id: Name, ctx: ExprContext| {
        Expr::Name(ExprName {
            node_index: AtomicNodeIndex::default(),
            range: place,
            id,
            ctx,
        })
    };
    let first = targets
        .first()
        .and_then(Expr::as_name_expr)
        .map(|target| target.id.clone());
    let holder = first
        .clone()
        .unwrap_or_else(|| Name::new(format!("{SHARED}{}", range.start().to_u32())));
    let mut stores = Vec::new();
    let mut given = Some(*value);
    if first.is_none() {
        stores.extend(
            given
                .take()
                .map(|written| store(name(holder.clone(), ExprContext::Store), written)),
        );
    }
    for target in targets {
        let written = given
            .take()
            .unwrap_or_else(|| name(holder.clone(), ExprContext::Load));
        stores.push(store(target, written));
    }
    stores
}

/// The blocks of statements in `stmt`.
pub(crate) fn blocks_of(stmt: &mut Stmt) -> Vec<&mut Suite> {
    match stmt {
        Stmt::FunctionDef(function) => vec![&mut function.body],
        Stmt::ClassDef(class) => vec![&mut class.body],
        Stmt::If(branch) => {
            let others = branch
                .elif_else_clauses
                .iter_mut()
                .map(|clause| &mut clause.body);
            std::iter::once(&mut branch.body).chain(others).collect()
        }
        Stmt::For(each) => vec![&mut each.body, &mut each.orelse],
        Stmt::While(repeated) => vec![&mut repeated.body, &mut repeated.orelse],
        Stmt::With(with) => vec![&mut with.body],
        Stmt::Match(tested) => tested.cases.iter_mut().map(|case| &mut case.body).collect(),
        Stmt::Try(guarded) => {
            let handlers = guarded
                .handlers
                .iter_mut()
                .map(|ruff_python_ast::ExceptHandler::ExceptHandler(handler)| &mut handler.body);
            [
                &mut guarded.body,
                &mut guarded.orelse,
                &mut guarded.finalbody,
            ]
            .into_iter()
            .chain(handlers)
            .collect()
        }
        _ => Vec::new(),
    }
}
