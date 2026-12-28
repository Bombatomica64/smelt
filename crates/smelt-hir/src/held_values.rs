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
//!   by the time it is handed over. A closure calls it by the variable that
//!   captures the parameter (`(...args) => { const made = work(...args); .. }`);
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

use crate::{
    BinOp, Body, ClosureExpr, Crate, ExprId, ExprKind, Literal, LocalId, Pattern, PatternId, Stmt,
};

/// The variables of `body` that hold a value of their type wherever they are
/// read.
#[must_use]
pub(crate) fn typed_locals(krate: &Crate, body: &Body) -> HashSet<LocalId> {
    let definitions = Definitions::of(krate, body);
    let functions = given_functions(krate, body);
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
            if !gives_typed(body, *value, &typed, &functions) {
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
    fn of(krate: &Crate, body: &Body) -> Self {
        let mut found = Self::default();
        for stmt in &body.stmts {
            found.add(body, stmt);
        }
        let captured = closures(body).flat_map(|closure| &closure.captures);
        for local in captured.map(|capture| capture.source_local) {
            let may_change = body
                .locals
                .get(local.0 as usize)
                .is_none_or(|decl| decl.mutable);
            if may_change || is_assigned(krate, body, local) {
                found.open.insert(local);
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

/// The closures `body` makes.
fn closures(body: &Body) -> impl Iterator<Item = &ClosureExpr> {
    body.exprs.iter().filter_map(|node| {
        if let ExprKind::Closure(closure) = &node.kind {
            Some(closure)
        } else {
            None
        }
    })
}

/// Whether `body`, or a closure that captures it, assigns `local`: a parameter
/// is not declared as one that is.
fn is_assigned(krate: &Crate, body: &Body, local: LocalId) -> bool {
    let here = body.stmts.iter().any(|stmt| {
        matches!(stmt, Stmt::Assign { target, .. } | Stmt::WhileUpdate { update_target: target, .. }
            if matches!(kind(body, *target), Some(ExprKind::Local(found)) if *found == local))
    });
    here || closures(body).any(|closure| {
        let inside = closure
            .captures
            .iter()
            .filter(|capture| capture.source_local == local)
            .filter_map(|capture| capture.body_local);
        krate
            .bodies
            .get(closure.body.0 as usize)
            .is_some_and(|inner| {
                inside
                    .into_iter()
                    .any(|captured| is_assigned(krate, inner, captured))
            })
    })
}

/// The variable `body` calls a function by in `expr`.
fn called_local(body: &Body, expr: &ExprKind) -> Option<LocalId> {
    let (ExprKind::Call { callee, .. } | ExprKind::ClosureCall { callee, .. }) = expr else {
        return None;
    };
    match kind(body, *callee) {
        Some(ExprKind::Local(local)) => Some(*local),
        _ => None,
    }
}

/// The functions `body` calls that it was given as a parameter, or captures from
/// a body that was.
fn given_functions(krate: &Crate, body: &Body) -> HashSet<LocalId> {
    let called = body
        .exprs
        .iter()
        .filter_map(|node| called_local(body, &node.kind));
    called
        .filter(|local| is_given(krate, body, *local))
        .collect()
}

/// Whether `local` of `body` is a parameter that nothing assigns, or captures one
/// through however many closures.
fn is_given(krate: &Crate, body: &Body, local: LocalId) -> bool {
    if body.params.contains(&local) {
        return !is_assigned(krate, body, local);
    }
    let makers = krate.bodies.iter().flat_map(|outer| {
        closures(outer)
            .filter(|closure| closure.body == body.id)
            .map(move |closure| (outer, closure))
    });
    let mut found = false;
    for (outer, closure) in makers {
        found = true;
        let source = closure
            .captures
            .iter()
            .find(|capture| capture.body_local == Some(local))
            .map(|capture| capture.source_local);
        if !source.is_some_and(|source| is_given(krate, outer, source)) {
            return false;
        }
    }
    found
}

/// Whether `expr` gives a value of its type while the variables `typed` hold one
/// of theirs and `functions` are those the body was given.
fn gives_typed(
    body: &Body,
    expr: ExprId,
    typed: &HashSet<LocalId>,
    functions: &HashSet<LocalId>,
) -> bool {
    let given = |part: ExprId| gives_typed(body, part, typed, functions);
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
        Some(call @ (ExprKind::Call { .. } | ExprKind::ClosureCall { .. })) => {
            called_local(body, call).is_some_and(|local| functions.contains(&local))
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
