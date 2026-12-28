//! Which variables of a body hold a value of the type they are declared at.
//!
//! ```ts
//! function firstOr<R>(items: R[], at: number, other: R) {
//!   const found = items[at];
//!   if (!found) return [other, "missing"];
//! ```
//!
//! `found` is declared an `R`, and at `R = number[]` every `R` is truthy. Past
//! the end of the list `found` is `undefined`, which is no `number[]`. A test of
//! a variable is therefore decided by its type ([`crate::type_tests`]) only when
//! each value the variable takes is known to be there:
//!
//! - a parameter, which the caller gave a value of its type;
//! - a value the expression makes: a literal, a list, a closure, a new object,
//!   the result of an operator;
//! - what a function given as a parameter answers: a body made for the types of
//!   one call is given one of those types, and what it answers is a value of them
//!   by the time it is handed over;
//! - another such variable.
//!
//! Any other value may be missing: an element or a key that is read, what is
//! taken out of a list (`items.pop() as R`), an item a loop visits, for one may
//! have been put in the list, what a function of the program answers,
//! for it may have read one, and a variable read before it is assigned. An expression this module does not name counts as one that may. A
//! variable a closure captures is one of another body, so nothing is known of it
//! there, and one that is assigned more than once is not known here either: the
//! closure may be what assigns it.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the answer is for the tests in `type_tests`"
)]

use std::collections::HashSet;

use crate::{BinOp, Body, ExprId, ExprKind, Literal, LocalId, Pattern, PatternId, Stmt};

/// The variables of `body` that hold a value of their type wherever they are
/// read.
#[must_use]
pub(crate) fn typed_locals(body: &Body) -> HashSet<LocalId> {
    let definitions = Definitions::of(body);
    let mut typed: HashSet<LocalId> = body
        .params
        .iter()
        .chain(definitions.assigned.iter().map(|(local, _)| local))
        .filter(|local| !definitions.open.contains(local))
        .copied()
        .collect();
    // Each round takes a variable out, or is the last.
    loop {
        let known = typed.len();
        for (local, value) in &definitions.assigned {
            if !gives_typed(body, *value, &typed) {
                typed.remove(local);
            }
        }
        if typed.len() == known {
            return typed;
        }
    }
}

/// How the variables of one body get their values.
#[derive(Default)]
struct Definitions {
    /// Each assignment of a whole value.
    assigned: Vec<(LocalId, ExprId)>,
    /// The variables that are declared without a value, take a part of one or an
    /// item of a list, or
    /// may be assigned by a closure.
    open: HashSet<LocalId>,
}

impl Definitions {
    /// Those of `body`.
    fn of(body: &Body) -> Self {
        let mut found = Self::default();
        for stmt in &body.stmts {
            found.add(body, stmt);
        }
        for node in &body.exprs {
            if let ExprKind::Closure(closure) = &node.kind {
                let captured = closure.captures.iter().map(|capture| capture.source_local);
                found.open.extend(captured.filter(|local| {
                    body.locals
                        .get(local.0 as usize)
                        .is_none_or(|decl| decl.mutable)
                }));
            }
        }
        found
    }

    /// Add what `stmt` defines.
    fn add(&mut self, body: &Body, stmt: &Stmt) {
        match stmt {
            Stmt::Let { pat, value, .. } => match (body.patterns.get(pat.0 as usize), value) {
                (Some(Pattern::Binding(local)), Some(value)) => {
                    self.assigned.push((*local, *value));
                }
                _ => self.open.extend(bound(body, *pat)),
            },
            Stmt::Assign { target, value }
            | Stmt::WhileUpdate {
                update_target: target,
                update_value: value,
                ..
            } => {
                if let Some(ExprKind::Local(local)) = kind(body, *target) {
                    self.assigned.push((*local, *value));
                }
            }
            Stmt::For { pat, .. } => self.open.extend(bound(body, *pat)),
            Stmt::Expr(_)
            | Stmt::Return(_)
            | Stmt::If { .. }
            | Stmt::While { .. }
            | Stmt::WhileUpdateBlock { .. }
            | Stmt::Match { .. }
            | Stmt::Throw(_)
            | Stmt::TryCatch { .. }
            | Stmt::Managed { .. }
            | Stmt::Break
            | Stmt::Continue
            | Stmt::BreakLabel(_)
            | Stmt::ContinueLabel(_)
            | Stmt::LabelStart { .. }
            | Stmt::LabelEnd(_) => {}
        }
    }
}

/// The variables the pattern `pat` binds.
fn bound(body: &Body, pat: PatternId) -> Vec<LocalId> {
    match body.patterns.get(pat.0 as usize) {
        Some(Pattern::Binding(local)) => vec![*local],
        Some(Pattern::Tuple(parts)) => parts.iter().flat_map(|part| bound(body, *part)).collect(),
        None => Vec::new(),
    }
}

/// What the expression `expr` of `body` is.
fn kind(body: &Body, expr: ExprId) -> Option<&ExprKind> {
    body.exprs.get(expr.0 as usize).map(|node| &node.kind)
}

/// Whether `expr` gives a value of its type while the variables `typed` hold one
/// of theirs.
fn gives_typed(body: &Body, expr: ExprId, typed: &HashSet<LocalId>) -> bool {
    let given = |part: ExprId| gives_typed(body, part, typed);
    match kind(body, expr) {
        Some(ExprKind::Local(local)) => typed.contains(local),
        Some(ExprKind::TypeAssert { value } | ExprKind::Await(value)) => given(*value),
        Some(ExprKind::Conditional {
            then_expr,
            else_expr,
            ..
        }) => given(*then_expr) && given(*else_expr),
        Some(ExprKind::BinOp {
            op: BinOp::And | BinOp::Or,
            lhs,
            rhs,
        }) => given(*lhs) && given(*rhs),
        Some(ExprKind::Call { callee, .. } | ExprKind::ClosureCall { callee, .. }) => {
            matches!(kind(body, *callee), Some(ExprKind::Local(local)) if body.params.contains(local))
        }
        Some(ExprKind::Literal(literal)) => !matches!(literal, Literal::Undefined),
        Some(
            ExprKind::Item(..)
            | ExprKind::Closure(_)
            | ExprKind::ListLit(_)
            | ExprKind::SetLit(_)
            | ExprKind::DictLit(_)
            | ExprKind::TupleLit(_)
            | ExprKind::New { .. }
            | ExprKind::BinOp { .. }
            | ExprKind::UnaryOp { .. },
        ) => true,
        _ => false,
    }
}
