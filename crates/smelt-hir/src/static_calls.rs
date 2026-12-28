//! Calls whose callee decides a branch from what the call site already knows.
//!
//! A small helper that dispatches on the SHAPE of its arguments, written over
//! erased types, is a run-time decision only because its parameters are
//! erased:
//!
//! ```ts
//! function purry(fn: StrictFunction, args: readonly unknown[]): unknown {
//!   const diff = fn.length - args.length;
//!   if (diff === 0) return fn(...args);
//!   if (diff === 1) return lazyDataLastImpl(fn, args);
//!   throw new Error("Wrong number of arguments");
//! }
//! ```
//!
//! At a call `purry(addImplementation, args)` whose `args` is a fixed-width
//! tuple (an overload body's, see `decls/overload_bodies.rs` in the TypeScript
//! frontend) both lengths are constants: a function's `length` is its count of
//! required parameters, a tuple's is its arity. With them the branch is
//! decided, and the call is the surviving branch's value: `fn(...args)` with
//! `fn` the known item and `args` the tuple is the direct call
//! `addImplementation(value, addend)`, typed as that item returns. A hand port
//! writes exactly that, so this pass does the same, as a general partial
//! evaluation of the callee at the call site:
//!
//! - **Constant folding.** `x.length` of a known function, a fixed tuple or a
//!   list literal is a constant; `+`, `-` and the equality operators fold over
//!   constants; an `if` or `?:` whose condition folds takes its branch.
//! - **Inlining.** The callee body is evaluated over the call's arguments as
//!   values, symbolically: a `const` binds its value, a `return` ends with its
//!   value, a call of another such helper is evaluated the same way (up to
//!   [`MAX_DEPTH`] deep), a call through a known function becomes a direct
//!   call of its item with the spread list expanded element by element, and a
//!   closure literal is re-lowered with its captures substituted.
//! - **Return demand.** A closure the call returns, where the caller returns
//!   the call's value from a function declaring a function type, takes that
//!   type's parameter types for the parameters it declares `unknown`: the
//!   closure is only ever called at the declared type, so a parameter accepting
//!   anything receives exactly those values (contravariance), and its uses in
//!   the body are typed. `(data: unknown) => fn(data, ...args)` returned as
//!   `(value: number) => number` is `move |data: f64| add(data, addend)`.
//! - **Instances at the demanded return.** A direct call of a generic function
//!   whose arguments leave a type parameter unbound (the `S` of
//!   `partitionImplementation<T, S extends T>(data: T[], predicate: (value: T)
//!   => value is S): [S[], T[]]`), where the caller returns the call's value,
//!   binds the rest from the caller's declared return, as the checker infers a
//!   type parameter from the type a call's value is asked for. Rust cannot
//!   infer that parameter, and the generic definition is erased there, so the
//!   call reaches the function's instance at the binding
//!   ([`crate::instances`]); one that is not lowered yet is reported to the
//!   caller, which lowers it and evaluates again.
//!   The binding must be closed: no type parameter and no erased part.
//!
//! # When a call is rewritten
//!
//! Only when the whole evaluation succeeds AND decides something (a length
//! or a branch); anything the evaluator does not model leaves the call as it
//! is. The callee is a synchronous, non-generic module function of a
//! TypeScript module with a short straight-line body (no loops, no statements
//! for effect, no `throw` on the path taken); every argument is a value that
//! can be read any number of times without effect (a literal, an immutable
//! local, a read of a module slot that holds one value for the whole program
//! (see `Evaluator::is_constant_slot`), a function item, a list literal of
//! such); and every direct call the
//! result makes passes each argument at exactly its parameter's type (or to a
//! parameter declared `unknown`). The result is built only from the call's own
//! arguments, so no argument is evaluated at a different time than before
//! except that the unread ones are not read, which a pure value cannot tell.
//!
//! # Requirements
//!
//! - **Behaviour.** The rewritten call computes what the callee computes on
//!   these arguments: every fold is the JavaScript operation's value on the
//!   constants, every decided branch is the one the run would take, and the
//!   direct call runs the same function on the same arguments in the same
//!   order.
//! - **Types.** The result is typed by the items it calls, never wider than
//!   the call it replaces was, and never erased where an argument was not.
//!   An instance reached at the demanded return is the generic function
//!   lowered at that binding, so the call's value has exactly the demanded
//!   type.

#![expect(
    clippy::wildcard_enum_match_arm,
    reason = "a partial evaluator: each catch-all is \"not modelled\", answered by bailing out \
              (the call stays) or by the walk every other shape takes; listing the ~100 \
              expression and statement kinds would not change a decision"
)]

use std::collections::HashMap;

use crate::instances::{InstanceKey, Outcome};
use crate::type_tests;
use crate::{
    AsyncOp, BinOp, Block, BlockId, Body, BodyId, CaptureMode, ClosureCapture, ClosureExpr, Crate,
    Expr, ExprId, ExprKind, FileId, FunctionLength, FunctionType, Item, ItemId, Language, Literal,
    LocalDecl, LocalId, MutableGlobalInit, Param, Pattern, Span, Stmt, Symbol, Type, TypeArgument,
    TypeArgumentValue, TypeArguments, TypeId, UnresolvedTypeArgument,
};

/// How many nested helper calls one rewritten call may evaluate through.
pub const MAX_DEPTH: usize = 4;

/// The most statements (in every block) a callee body may hold.
const MAX_CALLEE_STMTS: usize = 16;

/// Rewrite every call of a TypeScript module function whose callee settles
/// statically at the call site (see the module docs). Returns how many calls
/// were rewritten.
pub fn specialize_static_calls(krate: &mut Crate) -> usize {
    let files = typescript_files(krate, None);
    let mut callers = krate
        .modules
        .iter()
        .filter(|module| module.source.language == Language::TypeScript)
        .flat_map(|module| module.items.iter())
        .filter_map(|item| match krate.items.get(item.0 as usize) {
            Some(Item::Function(function)) => function.body.map(|body| (body, function.return_ty)),
            _ => None,
        })
        .collect::<Vec<_>>();
    callers.sort_by_key(|(body, _)| body.0);
    callers.dedup_by_key(|(body, _)| body.0);
    let mut rewritten = 0;
    for (body, return_ty) in callers {
        rewritten += specialize_body(krate, &files, body, return_ty).0;
    }
    rewritten
}

/// Rewrite the settling calls of one function body; returns how many.
///
/// `return_ty` is the body's declared return. `current` is the file of a
/// TypeScript module still being lowered, whose functions count as TypeScript
/// module functions too.
///
/// Returns how many calls were rewritten, and the instances of generic
/// functions the body's returned calls would reach had they existed.
pub fn specialize_calls_in(
    krate: &mut Crate,
    body: BodyId,
    return_ty: TypeId,
    current: Option<FileId>,
) -> (usize, Vec<InstanceKey>) {
    let files = typescript_files(krate, current);
    let mut settled = vec![body];
    while let Some(body) = settled.pop() {
        settle_branches(krate, &files, body);
        settled.extend(closures_of(krate, body));
    }
    specialize_body(krate, &files, body, return_ty)
}

/// The bodies of the closures the statements of `body` make.
pub(crate) fn closures_of(krate: &Crate, body: BodyId) -> Vec<BodyId> {
    let Some(body) = krate.bodies.get(body.0 as usize) else {
        return Vec::new();
    };
    let reached = Reached::of(body).map_or_else(Vec::new, |reached| reached.exprs);
    reached
        .into_iter()
        .filter_map(|expr| match &body.exprs.get(expr.0 as usize)?.kind {
            ExprKind::Closure(closure) => Some(closure.body),
            _ => None,
        })
        .collect()
}

/// Keep only the branch a constant condition takes (`if (args.length === 2)`
/// in the body of a two-argument overload), or a test whose answer the types
/// of the body give ([`type_tests`]), and nothing after a `return`.
fn settle_branches(krate: &mut Crate, typescript_files: &[FileId], id: BodyId) {
    let Some(slot) = krate.bodies.get_mut(id.0 as usize) else {
        return;
    };
    let mut body = std::mem::replace(slot, Body::new(None, Span::new(FileId(0), 0, 0)));
    assert_once(krate, &mut body);
    let source = body.clone();
    let mut evaluator = Evaluator {
        krate,
        typescript_files,
        caller: &source,
        decided: 0,
        demand: None,
        demand_call: None,
        wanted: Vec::new(),
    };
    let env = source
        .locals
        .iter()
        .zip(0_u32..)
        .filter(|(local, _)| !local.mutable)
        .map(|(local, id)| (LocalId(id), Value::CallerLocal(LocalId(id), local.ty)))
        .collect::<HashMap<_, _>>();
    let mut constant = |expr: ExprId| match evaluator.expr(&source, expr, &env, MAX_DEPTH) {
        Some(Value::Const(Literal::Bool(taken), _)) => Some(taken),
        _ => type_tests::decide(evaluator.krate, &source, expr),
    };
    for node in &mut body.exprs {
        while let ExprKind::Conditional {
            cond,
            then_expr,
            else_expr,
        } = node.kind
            && let Some(taken) = constant(cond)
            && let Some(branch) = source
                .exprs
                .get((if taken { then_expr } else { else_expr }).0 as usize)
        {
            *node = branch.clone();
        }
    }
    for index in 0..body.blocks.len() {
        let mut pending = source.blocks[index].stmts.clone();
        pending.reverse();
        let mut kept = Vec::new();
        while let Some(id) = pending.pop() {
            let stmt = source.stmts.get(id.0 as usize);
            if let Some(Stmt::If {
                cond,
                then_block,
                else_block,
            }) = stmt
                && let Some(taken) = constant(*cond)
            {
                let branch = if taken {
                    Some(*then_block)
                } else {
                    *else_block
                };
                let stmts = branch
                    .and_then(|block| source.blocks.get(block.0 as usize))
                    .map_or(&[][..], |block| &block.stmts);
                pending.extend(stmts.iter().rev());
                continue;
            }
            kept.push(id);
            if matches!(stmt, Some(Stmt::Return(_))) {
                break;
            }
        }
        body.blocks[index].stmts = kept;
    }
    if let Some(slot) = krate.bodies.get_mut(id.0 as usize) {
        *slot = body;
    }
}

/// Assert `x as unknown as V` about `x` itself. An assertion does nothing at
/// run time, and the way through `unknown` is what TypeScript asks for where
/// the two types are not related.
fn assert_once(krate: &Crate, body: &mut Body) {
    let operands: Vec<_> = body
        .exprs
        .iter()
        .map(|node| (node.kind.clone(), node.ty))
        .collect();
    let operand_of = |expr: ExprId| match operands.get(expr.0 as usize) {
        Some((ExprKind::TypeAssert { value }, ty))
            if krate.types.get(*ty) == Some(&Type::Unknown) =>
        {
            Some(*value)
        }
        _ => None,
    };
    for node in &mut body.exprs {
        let (ExprKind::TypeAssert { value } | ExprKind::UnknownCast { value, .. }) = node.kind
        else {
            continue;
        };
        let mut asserted = value;
        while let Some(operand) = operand_of(asserted) {
            asserted = operand;
        }
        if asserted != value {
            node.kind = ExprKind::TypeAssert { value: asserted };
        }
    }
}

/// The files of the crate's TypeScript modules, with `current`.
fn typescript_files(krate: &Crate, current: Option<FileId>) -> Vec<FileId> {
    let mut files = krate
        .modules
        .iter()
        .filter(|module| module.source.language == Language::TypeScript)
        .map(|module| module.source.file)
        .chain(current)
        .collect::<Vec<_>>();
    files.sort_by_key(|file| file.0);
    files.dedup_by_key(|file| file.0);
    files
}

/// Whether a value in `body` is or holds an erased part.
///
/// Counted are the expressions and locals of the statements the body runs,
/// and the same in a closure it creates. Expressions no statement reaches any
/// more (the arguments of a call this pass rewrote) are not counted.
///
/// Nor are the parameters of a function declared elsewhere that the body calls:
/// what it takes as `any` is typed here. Nor what a `yield` gives that nothing
/// reads.
///
/// Neither is what a `catch` binds or a rejection handler is given, nor the type
/// `admitted`, which holds that: anything can be thrown, so its type is not
/// lost, it has none.
#[must_use]
pub fn body_mentions_erased(krate: &Crate, body: BodyId, admitted: Option<TypeId>) -> bool {
    mentions_erased(krate, body, admitted, false)
}

/// [`body_mentions_erased`]; `is_handler` says whether `body` is run with what
/// rejected a promise.
fn mentions_erased(
    krate: &Crate,
    body: BodyId,
    admitted: Option<TypeId>,
    is_handler: bool,
) -> bool {
    let Some(body) = krate.bodies.get(body.0 as usize) else {
        return true;
    };
    let caught = caught_locals(body, is_handler);
    let handlers = rejection_handlers(body);
    if body.locals.iter().zip(0_u32..).any(|(local, id)| {
        !caught.contains(&LocalId(id)) && mentions_unknown_beside(krate, local.ty, admitted)
    }) {
        return true;
    }
    let Some(reached) = Reached::of(body) else {
        return true;
    };
    if reached
        .let_types
        .iter()
        .any(|ty| mentions_unknown_beside(krate, *ty, admitted))
    {
        return true;
    }
    let callees = declared_callees(body, &reached.exprs);
    let discarded = discarded_yields(body);
    reached
        .exprs
        .iter()
        .filter(|expr| !discarded.contains(expr))
        .any(|expr| {
            let Some(node) = body.exprs.get(expr.0 as usize) else {
                return true;
            };
            let ty = match krate.types.get(node.ty) {
                Some(Type::Function(callee))
                    if callees.contains(expr) || handlers.contains(expr) =>
                {
                    callee.return_ty
                }
                _ => node.ty,
            };
            !is_caught(body, *expr, &caught) && mentions_unknown_beside(krate, ty, admitted)
                || match &node.kind {
                    ExprKind::Closure(closure) => {
                        mentions_erased(krate, closure.body, admitted, handlers.contains(expr))
                    }
                    ExprKind::Lambda { .. } => true,
                    _ => false,
                }
        })
}

/// The `yield`s of `body` whose value nothing reads.
fn discarded_yields(body: &Body) -> Vec<ExprId> {
    body.stmts
        .iter()
        .filter_map(|stmt| match stmt {
            Stmt::Expr(expr) => Some(*expr),
            _ => None,
        })
        .filter(|expr| {
            matches!(
                body.exprs.get(expr.0 as usize).map(|node| &node.kind),
                Some(ExprKind::GeneratorYield { .. })
            )
        })
        .collect()
}

/// The values `body` yields where it can be reached.
#[must_use]
pub fn yielded_values(krate: &Crate, body: BodyId) -> Vec<ExprId> {
    let Some(body) = krate.bodies.get(body.0 as usize) else {
        return Vec::new();
    };
    let reached = Reached::of(body).map_or_else(Vec::new, |reached| reached.exprs);
    reached
        .into_iter()
        .filter_map(|expr| match body.exprs.get(expr.0 as usize)?.kind {
            ExprKind::GeneratorYield { value }
            | ExprKind::GeneratorYieldDelegated { value, .. } => Some(value),
            _ => None,
        })
        .collect()
}

/// The type assertions `body` and the closures it makes run: the type of what
/// each is about, and the type it asserts.
#[must_use]
pub fn assertions_of(krate: &Crate, body: BodyId) -> Vec<(TypeId, TypeId)> {
    let mut found = Vec::new();
    let mut pending = vec![body];
    while let Some(id) = pending.pop() {
        pending.extend(closures_of(krate, id));
        let Some(body) = krate.bodies.get(id.0 as usize) else {
            continue;
        };
        let reached = Reached::of(body).map_or_else(Vec::new, |reached| reached.exprs);
        found.extend(reached.into_iter().filter_map(|expr| {
            let node = body.exprs.get(expr.0 as usize)?;
            let ExprKind::TypeAssert { value } = node.kind else {
                return None;
            };
            Some((body.exprs.get(value.0 as usize)?.ty, node.ty))
        }));
    }
    found
}

/// Those of `exprs` that name a function declared elsewhere, where another
/// calls it.
fn declared_callees(body: &Body, exprs: &[ExprId]) -> Vec<ExprId> {
    exprs
        .iter()
        .filter_map(|expr| match &body.exprs.get(expr.0 as usize)?.kind {
            ExprKind::Call { callee, .. } | ExprKind::ClosureCall { callee, .. } => Some(*callee),
            _ => None,
        })
        .filter(|callee| {
            matches!(
                body.exprs.get(callee.0 as usize).map(|node| &node.kind),
                Some(ExprKind::Item(..) | ExprKind::GlobalGet { .. })
            )
        })
        .collect()
}

/// The closures of `body` that a promise calls with what rejected it.
fn rejection_handlers(body: &Body) -> Vec<ExprId> {
    body.exprs
        .iter()
        .filter_map(|node| match &node.kind {
            ExprKind::AsyncOp { op, args } => match (op, args.as_slice()) {
                (AsyncOp::Catch, [_, handler]) | (AsyncOp::Then, [_, _, handler]) => Some(*handler),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// The locals of `body` that hold what was thrown: those its `catch` clauses
/// bind, and the parameters of a rejection handler.
fn caught_locals(body: &Body, is_handler: bool) -> Vec<LocalId> {
    let given = body.params.iter().copied().filter(|_| is_handler);
    body.stmts
        .iter()
        .filter_map(|stmt| match stmt {
            Stmt::TryCatch { catch_binding, .. } => *catch_binding,
            _ => None,
        })
        .chain(given)
        .collect()
}

/// Whether `expr` of `body` is one of the values `caught`, as it was thrown.
fn is_caught(body: &Body, expr: ExprId, caught: &[LocalId]) -> bool {
    match body.exprs.get(expr.0 as usize).map(|node| &node.kind) {
        Some(ExprKind::Local(local)) => caught.contains(local),
        Some(ExprKind::TypeAssert { value }) => is_caught(body, *value, caught),
        _ => false,
    }
}

/// Whether `expr` of `body` is a caught value, an array or tuple of such and of
/// typed values, or a promise that settles with those.
#[must_use]
pub fn erased_only_as_caught(krate: &Crate, body: BodyId, expr: ExprId) -> bool {
    let mut pending = vec![(body, expr, false)];
    while let Some((id, expr, is_handler)) = pending.pop() {
        let Some(body) = krate.bodies.get(id.0 as usize) else {
            return false;
        };
        let Some(node) = body.exprs.get(expr.0 as usize) else {
            return false;
        };
        let caught = caught_locals(body, is_handler);
        match &node.kind {
            ExprKind::ListLit(items) | ExprKind::TupleLit(items) => {
                pending.extend(items.iter().map(|item| (id, *item, is_handler)));
            }
            _ if is_caught(body, expr, &caught) => {}
            _ if mentions_unknown(krate, node.ty) => match settled_values(krate, body, expr) {
                Some(parts) => pending.extend(
                    parts
                        .into_iter()
                        .map(|(part, value, handles)| (part.unwrap_or(id), value, handles)),
                ),
                None => return false,
            },
            _ => {}
        }
    }
    true
}

/// A value a promise settles with: the body it is an expression of, `None` for
/// the promise's own, the expression, and whether that body is a rejection
/// handler.
pub type SettledValue = (Option<BodyId>, ExprId, bool);

/// The values that `promise`, a `then` or a `catch` of closures in `body`,
/// settles with; the promise itself stands for what another one gives. `None`
/// for any other expression.
#[must_use]
pub fn settled_values(krate: &Crate, body: &Body, promise: ExprId) -> Option<Vec<SettledValue>> {
    let kind = |expr: ExprId| body.exprs.get(expr.0 as usize).map(|node| &node.kind);
    let ExprKind::AsyncOp { op, args } = kind(promise)? else {
        return None;
    };
    let given_by = |closure: ExprId, handles: bool| {
        let ExprKind::Closure(closure) = kind(closure)? else {
            return None;
        };
        let values = produced_values(krate, closure.body).into_iter();
        Some(values.map(move |value| (Some(closure.body), value, handles)))
    };
    Some(match (op, args.as_slice()) {
        (AsyncOp::Then, [_, fulfilled]) => given_by(*fulfilled, false)?.collect(),
        (AsyncOp::Then, [_, fulfilled, rejected]) => given_by(*fulfilled, false)?
            .chain(given_by(*rejected, true)?)
            .collect(),
        (AsyncOp::Catch, [receiver, rejected]) => {
            let receiver = settled_values(krate, body, *receiver)
                .unwrap_or_else(|| vec![(None, *receiver, false)]);
            receiver
                .into_iter()
                .chain(given_by(*rejected, true)?)
                .collect()
        }
        _ => return None,
    })
}

/// What the statements of a body reach: the expressions they evaluate and
/// the types their `let`s declare. An expression no statement reaches any more
/// (an argument of a call this pass rewrote) is not among them.
struct Reached {
    /// The reachable expressions, each once.
    exprs: Vec<ExprId>,
    /// The declared types of the reachable `let`s.
    let_types: Vec<TypeId>,
    /// The values of the reachable `return`s.
    returns: Vec<ExprId>,
}

impl Reached {
    /// Walk `body` from its root block; `None` when an id is dangling.
    fn of(body: &Body) -> Option<Self> {
        let mut stack = Vec::new();
        let mut let_types = Vec::new();
        let mut returns = Vec::new();
        let mut exprs = Vec::new();
        let mut blocks = vec![body.root];
        while !blocks.is_empty() {
            Self::statements_of(body, &mut blocks, &mut stack, &mut let_types, &mut returns)?;
            while let Some(expr) = stack.pop() {
                let node = body.exprs.get(expr.0 as usize)?;
                exprs.push(expr);
                if let ExprKind::Block(block) = node.kind {
                    blocks.push(block);
                }
                stack.extend(node.kind.child_exprs());
            }
        }
        Some(Self {
            exprs,
            let_types,
            returns,
        })
    }

    /// Drain `blocks`, and the blocks their statements run, into what the
    /// statements evaluate, declare and return.
    fn statements_of(
        body: &Body,
        blocks: &mut Vec<BlockId>,
        stack: &mut Vec<ExprId>,
        let_types: &mut Vec<TypeId>,
        returns: &mut Vec<ExprId>,
    ) -> Option<()> {
        while let Some(block) = blocks.pop() {
            let block = body.blocks.get(block.0 as usize)?;
            stack.extend(block.tail);
            for stmt in &block.stmts {
                match body.stmts.get(stmt.0 as usize)? {
                    Stmt::Let { value, ty, .. } => {
                        let_types.push(*ty);
                        stack.extend(*value);
                    }
                    Stmt::Assign { target, value } => stack.extend([*target, *value]),
                    Stmt::Expr(expr) | Stmt::Throw(expr) => stack.push(*expr),
                    Stmt::Return(value) => {
                        returns.extend(*value);
                        stack.extend(*value);
                    }
                    Stmt::If {
                        cond,
                        then_block,
                        else_block,
                    } => {
                        stack.push(*cond);
                        blocks.push(*then_block);
                        blocks.extend(*else_block);
                    }
                    Stmt::While { cond, body } => {
                        stack.push(*cond);
                        blocks.push(*body);
                    }
                    Stmt::WhileUpdate {
                        cond,
                        body,
                        update_target,
                        update_value,
                    } => {
                        stack.extend([*cond, *update_target, *update_value]);
                        blocks.push(*body);
                    }
                    Stmt::WhileUpdateBlock { cond, body, update } => {
                        stack.push(*cond);
                        blocks.extend([*body, *update]);
                    }
                    Stmt::For { iter, body, .. } => {
                        stack.push(*iter);
                        blocks.push(*body);
                    }
                    Stmt::Match {
                        scrutinee,
                        arms,
                        default,
                    } => {
                        stack.push(*scrutinee);
                        blocks.extend(arms.iter().map(|arm| arm.body));
                        blocks.extend(*default);
                    }
                    Stmt::TryCatch {
                        body,
                        catch_body,
                        finally_body,
                        ..
                    } => {
                        blocks.push(*body);
                        blocks.extend(*catch_body);
                        blocks.extend(*finally_body);
                    }
                    Stmt::Managed {
                        body,
                        catch_body,
                        leave_body,
                        ..
                    } => blocks.extend([*body, *catch_body, *leave_body]),
                    Stmt::Break
                    | Stmt::Continue
                    | Stmt::LabelStart { .. }
                    | Stmt::LabelEnd(_)
                    | Stmt::BreakLabel(_)
                    | Stmt::ContinueLabel(_) => {}
                }
            }
        }
        Some(())
    }
}

/// Drop the root-block `let`s of `body` that bind a tuple literal of locals
/// (the rest tuple `let args = (a, b)` of `lowering::tuple_rest`) which
/// nothing reads once its calls were specialized. Building the tuple has no
/// effect, so the body behaves the same without it.
fn drop_unread_tuple_lets(body: &mut Body) {
    let Some(reached) = Reached::of(body) else {
        return;
    };
    let mut read = std::collections::HashSet::new();
    for expr in &reached.exprs {
        match body.exprs.get(expr.0 as usize).map(|node| &node.kind) {
            Some(ExprKind::Local(local)) => {
                read.insert(*local);
            }
            Some(ExprKind::Closure(closure)) => {
                read.extend(closure.captures.iter().map(|capture| capture.source_local));
            }
            _ => {}
        }
    }
    let Some(root) = body.blocks.get(body.root.0 as usize) else {
        return;
    };
    let kept = root
        .stmts
        .iter()
        .copied()
        .filter(|stmt| {
            let Some(Stmt::Let {
                pat,
                value: Some(value),
                ..
            }) = body.stmts.get(stmt.0 as usize)
            else {
                return true;
            };
            let Some(Pattern::Binding(local)) = body.patterns.get(pat.0 as usize) else {
                return true;
            };
            let Some(ExprKind::TupleLit(items)) =
                body.exprs.get(value.0 as usize).map(|node| &node.kind)
            else {
                return true;
            };
            let pure = items.iter().all(|item| {
                matches!(
                    body.exprs.get(item.0 as usize).map(|node| &node.kind),
                    Some(ExprKind::Local(_))
                )
            });
            read.contains(local) || !pure
        })
        .collect::<Vec<_>>();
    if let Some(root) = body.blocks.get_mut(body.root.0 as usize) {
        root.stmts = kept;
    }
}

/// Whether `ty` mentions `unknown`.
fn mentions_unknown(krate: &Crate, ty: TypeId) -> bool {
    mentions_unknown_beside(krate, ty, None)
}

/// Whether `ty`, more than a bare `unknown`, is the type `admitted` or one it
/// is made of: a function that keeps `Promise<[any, undefined] | [undefined,
/// V]>` makes the pair, the union of both and the promise.
#[must_use]
pub fn is_part_of(krate: &Crate, ty: TypeId, admitted: TypeId) -> bool {
    !matches!(krate.types.get(ty), Some(Type::Unknown))
        && (ty == admitted
            || krate
                .types
                .get(admitted)
                .is_some_and(|whole| whole.children().any(|part| is_part_of(krate, ty, part))))
}

/// Whether `ty` mentions `unknown` anywhere but in the type `admitted`.
#[must_use]
fn mentions_unknown_beside(krate: &Crate, ty: TypeId, admitted: Option<TypeId>) -> bool {
    if admitted.is_some_and(|admitted| is_part_of(krate, ty, admitted)) {
        return false;
    }
    match krate.types.get(ty) {
        Some(Type::Unknown) | None => true,
        // What `next(..)` is given, the caller has typed.
        Some(Type::Generator {
            yield_ty,
            return_ty,
            ..
        }) => [*yield_ty, *return_ty]
            .into_iter()
            .any(|part| mentions_unknown_beside(krate, part, admitted)),
        Some(other) => other
            .children()
            .any(|child| mentions_unknown_beside(krate, child, admitted)),
    }
}

/// Rewrite the settling calls of one caller body, returning how many, and
/// the instances its returned calls want.
fn specialize_body(
    krate: &mut Crate,
    typescript_files: &[FileId],
    body_id: BodyId,
    return_ty: TypeId,
) -> (usize, Vec<InstanceKey>) {
    let Some(slot) = krate.bodies.get_mut(body_id.0 as usize) else {
        return (0, Vec::new());
    };
    let span = slot
        .blocks
        .first()
        .map_or(Span::new(FileId(0), 0, 0), |block| block.span);
    let mut caller = std::mem::replace(slot, Body::new(None, span));
    caller.id = body_id;
    let returned = returned_exprs(&caller);
    let mut rewritten = 0;
    let mut wanted = Vec::new();
    for index in 0..caller.exprs.len() {
        let call = ExprId(u32::try_from(index).unwrap_or(u32::MAX));
        let ExprKind::Call { callee, args } = caller.exprs[index].kind.clone() else {
            continue;
        };
        let Some(ExprKind::Item(item, _)) =
            caller.exprs.get(callee.0 as usize).map(|e| e.kind.clone())
        else {
            continue;
        };
        let demand = returned.contains(&call).then_some(return_ty);
        let mut evaluator = Evaluator {
            krate,
            typescript_files,
            caller: &caller,
            decided: 0,
            demand,
            demand_call: None,
            wanted: Vec::new(),
        };
        let Some(args) = args
            .iter()
            .map(|arg| evaluator.caller_value(*arg))
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        let value = evaluator.call(item, args, 0);
        for want in std::mem::take(&mut evaluator.wanted) {
            if !wanted.contains(&want) {
                wanted.push(want);
            }
        }
        let Some(value) = value else {
            continue;
        };
        if evaluator.decided == 0 || !value.materializable(false) {
            continue;
        }
        // A call bound by the demand is that call's value only.
        if let Some(instance) = evaluator.demand_call
            && !matches!(value, Value::Call { item, .. } if item == instance)
        {
            continue;
        }
        // The call's parent was lowered against the call's type (an `await`
        // over `T | Promise<T>` unwraps the union it was given), so the value
        // replaces the call only at that type; a `return` value is adapted to
        // the declared return instead, which is how an overload body's erased
        // dispatcher call takes the overload's type.
        if demand.is_none() && value.ty() != Some(caller.exprs[index].ty) {
            continue;
        }
        let caller_locals = CallerLocals::of(&caller);
        let mut builder = Builder {
            krate,
            caller: &mut caller,
            caller_locals,
            new_bodies: Vec::new(),
        };
        let Some(replacement) = builder.materialize_in_caller(&value, demand) else {
            continue;
        };
        let new_bodies = std::mem::take(&mut builder.new_bodies);
        let replacement = caller.exprs[replacement.0 as usize].clone();
        caller.exprs[index] = Expr {
            span: caller.exprs[index].span,
            ..replacement
        };
        for body in new_bodies {
            krate.push_body(body);
        }
        rewritten += 1;
    }
    if rewritten > 0 {
        drop_unread_tuple_lets(&mut caller);
    }
    krate.bodies[body_id.0 as usize] = caller;
    (rewritten, wanted)
}

/// The expressions a body returns directly (`return <expr>`).
fn returned_exprs(body: &Body) -> Vec<ExprId> {
    body.stmts
        .iter()
        .filter_map(|stmt| match stmt {
            Stmt::Return(Some(value)) => Some(*value),
            _ => None,
        })
        .collect()
}

/// The values `body` produces where it can be reached.
///
/// What its `return`s and its root block's tail evaluate to, through what only
/// forwards a value: both branches of a conditional, a block's tail, and each value stored into
/// a local (a conditional and a local are typed at what they were asked for,
/// so only the branches and the stored values say what is produced). A local
/// nothing stores into (a parameter) is produced itself. Empty for an unknown
/// body.
#[must_use]
pub fn produced_values(krate: &Crate, body: BodyId) -> Vec<ExprId> {
    let Some(body) = krate.bodies.get(body.0 as usize) else {
        return Vec::new();
    };
    let Some(reached) = Reached::of(body) else {
        return Vec::new();
    };
    let stored = stored_values(body);
    let tail = body
        .blocks
        .get(body.root.0 as usize)
        .and_then(|block| block.tail);
    let mut pending: Vec<ExprId> = reached.returns.into_iter().chain(tail).collect();
    let mut seen: Vec<LocalId> = Vec::new();
    let mut produced = Vec::new();
    while let Some(expr) = pending.pop() {
        let local = match body.exprs.get(expr.0 as usize).map(|expr| &expr.kind) {
            Some(ExprKind::Local(local)) => *local,
            Some(ExprKind::Conditional {
                then_expr,
                else_expr,
                ..
            }) => {
                pending.extend([*then_expr, *else_expr]);
                continue;
            }
            Some(ExprKind::Block(block)) => {
                match body
                    .blocks
                    .get(block.0 as usize)
                    .and_then(|block| block.tail)
                {
                    Some(tail) => pending.push(tail),
                    None => produced.push(expr),
                }
                continue;
            }
            _ => {
                produced.push(expr);
                continue;
            }
        };
        let values: Vec<ExprId> = stored
            .iter()
            .filter(|(target, _)| *target == local)
            .map(|(_, value)| *value)
            .collect();
        if values.is_empty() {
            produced.push(expr);
        } else if !seen.contains(&local) {
            seen.push(local);
            pending.extend(values);
        }
    }
    produced
}

/// Each local of `body` a `let` or an assignment stores into, with the value
/// stored.
#[must_use]
pub fn stored_values(body: &Body) -> Vec<(LocalId, ExprId)> {
    let mut stored = Vec::new();
    for stmt in &body.stmts {
        match stmt {
            Stmt::Let {
                pat,
                value: Some(value),
                ..
            } => {
                if let Some(Pattern::Binding(local)) = body.patterns.get(pat.0 as usize) {
                    stored.push((*local, *value));
                }
            }
            Stmt::Assign { target, value } => {
                if let Some(ExprKind::Local(local)) =
                    body.exprs.get(target.0 as usize).map(|expr| &expr.kind)
                {
                    stored.push((*local, *value));
                }
            }
            _ => {}
        }
    }
    stored
}

/// Each place of `body` a `let` or an assignment stores into, by its type, with
/// the value stored: a local, an element of a list, a field.
#[must_use]
pub fn stored_places(body: &Body) -> Vec<(TypeId, ExprId)> {
    let locals = stored_values(body)
        .into_iter()
        .filter_map(|(local, value)| {
            let place = body.locals.get(local.0 as usize)?;
            Some((place.ty, value))
        });
    let parts = body.stmts.iter().filter_map(|stmt| match stmt {
        Stmt::Assign { target, value } => {
            let place = body.exprs.get(target.0 as usize)?;
            let is_part = !matches!(place.kind, ExprKind::Local(_));
            is_part.then_some((place.ty, *value))
        }
        _ => None,
    });
    locals.chain(parts).collect()
}

/// The types of the values `body` returns where it can be reached; none for an
/// unknown body.
#[must_use]
pub fn returned_types(krate: &Crate, body: BodyId) -> Vec<TypeId> {
    let Some((body, reached)) = krate
        .bodies
        .get(body.0 as usize)
        .and_then(|body| Some((body, Reached::of(body)?)))
    else {
        return Vec::new();
    };
    reached
        .returns
        .into_iter()
        .filter_map(|expr| Some(body.exprs.get(expr.0 as usize)?.ty))
        .collect()
}

/// A value the evaluator knows: built only from the call's arguments.
#[derive(Debug, Clone)]
enum Value {
    /// A constant.
    Const(Literal, TypeId),
    /// An immutable local of the caller.
    CallerLocal(LocalId, TypeId),
    /// A read in the caller of a module slot that is never reassigned. Opaque
    /// like a caller local: what its list holds may have been changed through
    /// it, so nothing is folded from its initializer.
    CallerSlot(ItemId, TypeId),
    /// A module function item, as a value; `length` is its JavaScript
    /// `Function.length`.
    Function {
        /// The item.
        item: ItemId,
        /// Its `length`.
        length: usize,
        /// Its function type.
        ty: TypeId,
    },
    /// A list literal of known elements.
    List(Vec<Self>, TypeId),
    /// One element of a fixed-width tuple value.
    TupleField(Box<Self>, usize, TypeId),
    /// A direct call of a module function item.
    Call {
        /// The called item.
        item: ItemId,
        /// What the arguments (or the demanded return) bind its type parameters
        /// to.
        type_args: TypeArguments,
        /// The arguments, at the item's parameter types.
        args: Vec<Self>,
        /// The item's return type.
        ty: TypeId,
    },
    /// A closure literal of a callee, not yet re-lowered.
    Closure(Box<PendingClosure>),
    /// Parameter `index` of the closure being re-lowered.
    Param(usize, TypeId),
}

/// A callee's closure literal with the values its captures stand for.
#[derive(Debug, Clone)]
struct PendingClosure {
    /// The closure as the callee wrote it.
    closure: ClosureExpr,
    /// The callee's locals the closure may capture, by value.
    env: HashMap<LocalId, Value>,
}

impl Value {
    /// The value's type.
    const fn ty(&self) -> Option<TypeId> {
        match self {
            Self::Const(_, ty)
            | Self::CallerLocal(_, ty)
            | Self::CallerSlot(_, ty)
            | Self::Function { ty, .. }
            | Self::List(_, ty)
            | Self::TupleField(_, _, ty)
            | Self::Call { ty, .. }
            | Self::Param(_, ty) => Some(*ty),
            Self::Closure(_) => None,
        }
    }

    /// Whether the value can be written as an expression of the caller (or, in
    /// a re-lowered closure, of its body): a function item or a list literal
    /// is only ever an intermediate, and a closure only the whole result.
    fn materializable(&self, in_closure: bool) -> bool {
        match self {
            Self::Const(..) | Self::CallerLocal(..) => true,
            Self::Param(..) => in_closure,
            Self::TupleField(base, ..) => base.materializable(in_closure),
            Self::Call { args, .. } => args.iter().all(|arg| arg.materializable(in_closure)),
            // A slot is read where the call reads it, not when a closure runs.
            Self::CallerSlot(..) | Self::Closure(_) => !in_closure,
            Self::Function { .. } | Self::List(..) => false,
        }
    }
}

/// Symbolic evaluation of callee bodies over argument values.
struct Evaluator<'a> {
    /// The crate (read only while evaluating).
    krate: &'a Crate,
    /// The files of the crate's TypeScript modules.
    typescript_files: &'a [FileId],
    /// The caller body the arguments come from.
    caller: &'a Body,
    /// How many lengths and branches the evaluation decided.
    decided: usize,
    /// The type the evaluated call's value is asked for, when it is returned
    /// from a function declaring it: what binds a type parameter of a direct
    /// call that no argument binds (see [`Self::direct_call`]).
    demand: Option<TypeId>,
    /// The instance a direct call reached through [`Self::demand`]: the
    /// evaluated call must be that call, whose value the demand describes.
    demand_call: Option<ItemId>,
    /// Generic functions a direct call would reach at a binding of their type
    /// parameters no instance exists for yet.
    wanted: Vec<InstanceKey>,
}

/// How a block of a callee ends.
enum Flow {
    /// It falls through to the next statement.
    Next,
    /// It returns this value.
    Return(Value),
}

impl Evaluator<'_> {
    /// The value of a caller's argument expression, when it is pure.
    fn caller_value(&self, expr: ExprId) -> Option<Value> {
        let node = self.caller.exprs.get(expr.0 as usize)?;
        match &node.kind {
            ExprKind::Literal(literal) => Some(Value::Const(literal.clone(), node.ty)),
            ExprKind::Local(local) => {
                let decl = self.caller.locals.get(local.0 as usize)?;
                (!decl.mutable).then_some(Value::CallerLocal(*local, decl.ty))
            }
            ExprKind::GlobalGet { item } => self
                .is_constant_slot(*item)
                .then_some(Value::CallerSlot(*item, node.ty)),
            ExprKind::Item(item, _) => self.function_value(*item, None, node.ty),
            ExprKind::Closure(closure) if closure.captures.is_empty() => {
                let item = closure.function_item?;
                self.function_value(item, Some(closure), node.ty)
            }
            ExprKind::ListLit(items) => Some(Value::List(
                items
                    .iter()
                    .map(|item| self.caller_value(*item))
                    .collect::<Option<Vec<_>>>()?,
                node.ty,
            )),
            _ => None,
        }
    }

    /// Whether every read of the module slot `slot`, at any time, gives the one
    /// value its initializer makes. Three things prove it:
    ///
    /// - The whole program is lowered. While a module still is
    ///   ([`specialize_calls_in`]), a write may be yet to come, and no slot
    ///   counts.
    /// - No body writes it. Every source form of a write (`=`, a compound
    ///   assignment, `++`, a destructuring target, a Python
    ///   `global` or `module.name` store) lowers to [`ExprKind::GlobalSet`] or
    ///   to a [`Stmt::Assign`] of the slot's own read, in the body that runs
    ///   it; a closure's is a body of the crate as well.
    /// - Its initializer has no effect and reads no slot. A slot is initialized
    ///   at its first read and nothing records whether a call can run before
    ///   the declaration does, so only a value that does not depend on when it
    ///   is made counts.
    fn is_constant_slot(&self, slot: ItemId) -> bool {
        let Some(Item::MutableGlobal(global)) = self.krate.items.get(slot.0 as usize) else {
            return false;
        };
        let timeless = match global.init {
            MutableGlobalInit::Literal(_) => true,
            MutableGlobalInit::Initializer(item) => self.makes_timeless_value(item),
            MutableGlobalInit::Pending => false,
        };
        let is_lowered = |file: &FileId| {
            self.krate
                .modules
                .iter()
                .any(|module| module.source.file == *file)
        };
        let reads_slot = |body: &Body, mut expr: ExprId| loop {
            match body.exprs.get(expr.0 as usize).map(|node| &node.kind) {
                // A type assertion does not change the place it is written at.
                Some(ExprKind::TypeAssert { value } | ExprKind::UnknownCast { value, .. }) => {
                    expr = *value;
                }
                Some(ExprKind::GlobalGet { item }) => return *item == slot,
                _ => return false,
            }
        };
        let writes_slot = |body: &Body| {
            body.exprs
                .iter()
                .any(|node| matches!(node.kind, ExprKind::GlobalSet { item, .. } if item == slot))
                || body.stmts.iter().any(
                    |stmt| matches!(stmt, Stmt::Assign { target, .. } if reads_slot(body, *target)),
                )
        };
        timeless
            && self.typescript_files.iter().all(is_lowered)
            // The caller is out of the crate while its calls are evaluated.
            && !writes_slot(self.caller)
            && !self.krate.bodies.iter().any(writes_slot)
    }

    /// Whether the initializer function `item` only returns literals, function
    /// items, closures that capture nothing, and lists and tuples of those.
    fn makes_timeless_value(&self, item: ItemId) -> bool {
        let Some(Item::Function(function)) = self.krate.items.get(item.0 as usize) else {
            return false;
        };
        let Some(body) = function
            .body
            .and_then(|body| self.krate.bodies.get(body.0 as usize))
        else {
            return false;
        };
        let [Stmt::Return(Some(value))] = body.stmts.as_slice() else {
            return false;
        };
        let mut pending = vec![*value];
        while let Some(expr) = pending.pop() {
            match body.exprs.get(expr.0 as usize).map(|node| &node.kind) {
                Some(ExprKind::Literal(_)) => {}
                Some(ExprKind::Item(item, _))
                    if matches!(
                        self.krate.items.get(item.0 as usize),
                        Some(Item::Function(_))
                    ) => {}
                Some(ExprKind::Closure(closure)) if closure.captures.is_empty() => {}
                Some(ExprKind::ListLit(items) | ExprKind::TupleLit(items)) => {
                    pending.extend(items);
                }
                _ => return false,
            }
        }
        true
    }

    /// A function item as a value, its `length` read off the wrapper closure
    /// when the call site holds one.
    fn function_value(
        &self,
        item: ItemId,
        wrapper: Option<&ClosureExpr>,
        ty: TypeId,
    ) -> Option<Value> {
        let Some(Item::Function(function)) = self.krate.items.get(item.0 as usize) else {
            return None;
        };
        let length = match wrapper {
            None => function
                .required_params
                .or(function.rest)
                .unwrap_or(function.params.len()),
            Some(closure) => match closure.length {
                Some(FunctionLength::Declared(length)) => length,
                // Not a wrapper of the item: its length is its target's to say.
                Some(FunctionLength::Bound { .. }) => return None,
                None => closure
                    .required_params
                    .or(closure.rest)
                    .unwrap_or(closure.params.len()),
            },
        };
        Some(Value::Function { item, length, ty })
    }

    /// Evaluate a call of `item` on `args`: through its body when it is a
    /// helper this pass evaluates, else as a direct call.
    fn call(&mut self, item: ItemId, args: Vec<Value>, depth: usize) -> Option<Value> {
        if depth < MAX_DEPTH && self.is_evaluated_helper(item) {
            let decided = self.decided;
            if let Some(value) = self.inline(item, &args, depth) {
                return Some(value);
            }
            // A body the evaluator does not model stays a call.
            self.decided = decided;
        }
        self.direct_call(item, args)
    }

    /// Whether `item` is a helper whose body this pass evaluates.
    fn is_evaluated_helper(&self, item: ItemId) -> bool {
        let Some(Item::Function(function)) = self.krate.items.get(item.0 as usize) else {
            return false;
        };
        let Some(body) = function
            .body
            .and_then(|body| self.krate.bodies.get(body.0 as usize))
        else {
            return false;
        };
        self.typescript_files.contains(&function.span.file)
            && function.type_params.is_empty()
            && !function.is_async
            && matches!(function.owner, crate::FunctionOwner::Module)
            && !body.is_generator()
            && body.async_state_machine().is_none()
            && body.unassigned_lets.is_empty()
            && body.stmts.len() <= MAX_CALLEE_STMTS
    }

    /// Evaluate `item`'s body over `args`.
    fn inline(&mut self, item: ItemId, args: &[Value], depth: usize) -> Option<Value> {
        let Some(Item::Function(function)) = self.krate.items.get(item.0 as usize) else {
            return None;
        };
        let body = self.krate.bodies.get(function.body?.0 as usize)?;
        if args.len() > function.params.len() {
            return None;
        }
        let mut env = HashMap::new();
        for (index, param) in function.params.iter().enumerate() {
            // An omitted argument is `undefined`.
            let value = args
                .get(index)
                .map_or_else(|| Value::Const(Literal::Undefined, param.ty), Clone::clone);
            env.insert(param.local, value);
        }
        match self.block(body, body.root, &mut env, depth)? {
            Flow::Return(value) => Some(value),
            Flow::Next => None,
        }
    }

    /// Run the statements of `block`.
    fn block(
        &mut self,
        body: &Body,
        block: BlockId,
        env: &mut HashMap<LocalId, Value>,
        depth: usize,
    ) -> Option<Flow> {
        let Block { stmts, tail, .. } = body.blocks.get(block.0 as usize)?;
        if tail.is_some() {
            return None;
        }
        for stmt in stmts {
            match body.stmts.get(stmt.0 as usize)? {
                Stmt::Let {
                    pat,
                    value: Some(value),
                    ..
                } => {
                    let Pattern::Binding(local) = body.patterns.get(pat.0 as usize)? else {
                        return None;
                    };
                    let value = self.expr(body, *value, env, depth)?;
                    env.insert(*local, value);
                }
                Stmt::Return(Some(value)) => {
                    return Some(Flow::Return(self.expr(body, *value, env, depth)?));
                }
                Stmt::If {
                    cond,
                    then_block,
                    else_block,
                } => {
                    let taken = match self.expr(body, *cond, env, depth)? {
                        Value::Const(Literal::Bool(true), _) => Some(*then_block),
                        Value::Const(Literal::Bool(false), _) => *else_block,
                        _ => return None,
                    };
                    self.decided += 1;
                    if let Some(taken) = taken
                        && let Flow::Return(value) = self.block(body, taken, env, depth)?
                    {
                        return Some(Flow::Return(value));
                    }
                }
                _ => return None,
            }
        }
        Some(Flow::Next)
    }

    /// The value of the callee expression `expr`.
    fn expr(
        &mut self,
        body: &Body,
        expr: ExprId,
        env: &HashMap<LocalId, Value>,
        depth: usize,
    ) -> Option<Value> {
        let node = body.exprs.get(expr.0 as usize)?;
        match &node.kind {
            ExprKind::Literal(literal) => Some(Value::Const(literal.clone(), node.ty)),
            ExprKind::Local(local) => env.get(local).cloned(),
            ExprKind::Item(item, _) => self.function_value(*item, None, node.ty),
            ExprKind::Len { operand } => {
                let operand = self.expr(body, *operand, env, depth)?;
                let length = self.length(&operand)?;
                self.decided += 1;
                Some(Value::Const(
                    Literal::Float(f64::from(u32::try_from(length).ok()?)),
                    node.ty,
                ))
            }
            ExprKind::BinOp { op, lhs, rhs } => {
                let lhs = self.expr(body, *lhs, env, depth)?;
                let rhs = self.expr(body, *rhs, env, depth)?;
                fold_binary(*op, &lhs, &rhs, node.ty)
            }
            ExprKind::Conditional {
                cond,
                then_expr,
                else_expr,
            } => {
                let taken = match self.expr(body, *cond, env, depth)? {
                    Value::Const(Literal::Bool(true), _) => *then_expr,
                    Value::Const(Literal::Bool(false), _) => *else_expr,
                    _ => return None,
                };
                self.decided += 1;
                self.expr(body, taken, env, depth)
            }
            ExprKind::Closure(closure) => match closure.function_item {
                Some(item) if closure.captures.is_empty() => {
                    self.function_value(item, Some(closure), node.ty)
                }
                Some(_) => None,
                None => Some(Value::Closure(Box::new(PendingClosure {
                    closure: closure.clone(),
                    env: env.clone(),
                }))),
            },
            ExprKind::Call { callee, args } => {
                let ExprKind::Item(item, _) = body.exprs.get(callee.0 as usize)?.kind else {
                    return None;
                };
                let args = args
                    .iter()
                    .map(|arg| self.expr(body, *arg, env, depth))
                    .collect::<Option<Vec<_>>>()?;
                self.call(item, args, depth + 1)
            }
            ExprKind::ClosureCall { callee, args } => {
                let Value::Function { item, .. } = self.expr(body, *callee, env, depth)? else {
                    return None;
                };
                let rest = match self.krate.types.get(body.exprs.get(callee.0 as usize)?.ty) {
                    Some(Type::Function(function)) => function.rest,
                    _ => return None,
                };
                let mut values = Vec::new();
                for (index, arg) in args.iter().enumerate() {
                    if Some(index) == rest {
                        values.extend(self.spread(body, *arg, env, depth)?);
                    } else {
                        values.push(self.expr(body, *arg, env, depth)?);
                    }
                }
                self.call(item, values, depth + 1)
            }
            _ => None,
        }
    }

    /// The elements of a rest list argument, expanded one value each.
    fn spread(
        &mut self,
        body: &Body,
        expr: ExprId,
        env: &HashMap<LocalId, Value>,
        depth: usize,
    ) -> Option<Vec<Value>> {
        let node = body.exprs.get(expr.0 as usize)?;
        match &node.kind {
            ExprKind::ListLit(items) => items
                .iter()
                .map(|item| self.expr(body, *item, env, depth))
                .collect(),
            ExprKind::ListConcat { left, right } => {
                let mut values = self.spread(body, *left, env, depth)?;
                values.extend(self.spread(body, *right, env, depth)?);
                Some(values)
            }
            // A type assertion does not change the list it reads.
            ExprKind::TypeAssert { value } => self.spread(body, *value, env, depth),
            _ => {
                let value = self.expr(body, expr, env, depth)?;
                self.elements(&value)
            }
        }
    }

    /// The elements of a list or fixed-width tuple value.
    fn elements(&self, value: &Value) -> Option<Vec<Value>> {
        if let Value::List(items, _) = value {
            return Some(items.clone());
        }
        let items = self.fixed_tuple(value.ty()?)?;
        Some(
            items
                .into_iter()
                .enumerate()
                .map(|(index, ty)| Value::TupleField(Box::new(value.clone()), index, ty))
                .collect(),
        )
    }

    /// The element types of a tuple type whose length is fixed: one with no
    /// optional element (an optional one may be absent from the arguments).
    fn fixed_tuple(&self, ty: TypeId) -> Option<Vec<TypeId>> {
        let Some(Type::Tuple(items)) = self.krate.types.get(ty) else {
            return None;
        };
        items
            .iter()
            .all(|item| !matches!(self.krate.types.get(*item), Some(Type::Optional(..))))
            .then(|| items.clone())
    }

    /// The JavaScript `length` of a value, when it is static.
    fn length(&self, value: &Value) -> Option<usize> {
        match value {
            Value::Function { length, .. } => Some(*length),
            Value::List(items, _) => Some(items.len()),
            other => self.fixed_tuple(other.ty()?).map(|items| items.len()),
        }
    }

    /// A direct call of `item` with `args` at its parameters' types: exactly
    /// (an erased argument only to an erased parameter), or with the callee's
    /// type parameters bound by the argument types, the return type
    /// instantiated with the same binding.
    fn direct_call(&mut self, item: ItemId, args: Vec<Value>) -> Option<Value> {
        let Some(Item::Function(function)) = self.krate.items.get(item.0 as usize) else {
            return None;
        };
        if function.rest.is_some() || args.len() != function.params.len() {
            return None;
        }
        let type_params = function
            .type_params
            .iter()
            .map(|param| param.name)
            .collect::<Vec<_>>();
        let mut binding = HashMap::new();
        for (arg, param) in args.iter().zip(&function.params) {
            // An erased parameter would take a typed argument through its
            // adapter: the erasure a specialized call exists to remove (and
            // a type parameter passed there is erased with it).
            let ty = arg.ty()?;
            if !self.unify(param.ty, ty, &type_params, &mut binding)
                || self.unpinned_at_bare_type_param(param.ty, ty, &function.type_params)
            {
                return None;
            }
        }
        // Every type parameter the signature mentions is bound: a call leaves
        // none to infer. One it does not mention (the `T extends string` of a
        // `data: T` lowered as a string) has nothing to bind.
        let return_ty = function.return_ty;
        let unbound = type_params.iter().any(|name| {
            !binding.contains_key(name)
                && (self.mentions_type_param(return_ty, *name)
                    || function
                        .params
                        .iter()
                        .any(|param| self.mentions_type_param(param.ty, *name)))
        });
        if unbound {
            return self.call_at_demand(item, args, binding);
        }
        let ty = self.instantiate(return_ty, &binding)?;
        let type_args = TypeArguments::Each(
            type_params
                .iter()
                .map(|&param| TypeArgument {
                    param,
                    value: binding.get(&param).map_or(
                        TypeArgumentValue::Unresolved(UnresolvedTypeArgument::SynthesizedUse),
                        |&ty| TypeArgumentValue::Resolved(ty),
                    ),
                })
                .collect(),
        );
        Some(Value::Call {
            item,
            type_args,
            args,
            ty,
        })
    }

    /// A direct call of the generic `item` that its arguments leave a type
    /// parameter of unbound (the `S` of `partition<T, S extends T>(data: T[],
    /// predicate: (value: T) => value is S): [S[], T[]]`), whose value the
    /// evaluated call returns at [`Self::demand`]: the demand binds the rest,
    /// as the checker infers a type parameter from the type a call's value is
    /// asked for. The call reaches the instance of `item` at that binding; one
    /// that does not exist yet is [wanted](Self::wanted), and the call stays.
    ///
    /// Rust cannot infer such a parameter at the generic definition, which is
    /// erased there, so the binding must be closed: no type parameter and no
    /// erased part.
    fn call_at_demand(
        &mut self,
        item: ItemId,
        args: Vec<Value>,
        mut binding: HashMap<Symbol, TypeId>,
    ) -> Option<Value> {
        let Some(Item::Function(function)) = self.krate.items.get(item.0 as usize) else {
            return None;
        };
        let demand = self.demand.filter(|_| self.demand_call.is_none())?;
        let type_params = function
            .type_params
            .iter()
            .map(|param| param.name)
            .collect::<Vec<_>>();
        if !self.unify(function.return_ty, demand, &type_params, &mut binding)
            || type_params.iter().any(|name| !binding.contains_key(name))
            || binding.values().any(|ty| !self.closed(*ty))
        {
            return None;
        }
        let binding = binding.into_iter().collect::<Vec<_>>();
        let instances = &self.krate.instances;
        let key = instances.key_at(&self.krate.types, item, &binding)?;
        let instance = match instances.find(&key).and_then(|id| instances.outcome(id)) {
            Some(Outcome::Body(instance)) => instance,
            Some(Outcome::Unresolved(_)) => return None,
            Some(Outcome::Pending) | None => {
                if !self.wanted.contains(&key) {
                    self.wanted.push(key);
                }
                return None;
            }
        };
        self.demand_call = Some(instance);
        self.direct_call(instance, args)
    }

    /// Whether `ty` holds no type parameter and no erased part.
    fn closed(&self, ty: TypeId) -> bool {
        self.krate.types.get(ty).is_some_and(|shape| {
            !matches!(shape, Type::TypeParam { .. } | Type::Unknown | Type::Never)
                && shape.children().all(|child| self.closed(child))
        })
    }

    /// Whether an argument of type `arg` at a parameter typed as the bare type
    /// parameter `param` would not pin it in the emitted Rust: an erased value,
    /// or a union or a type parameter of the caller at a bounded one, which has
    /// no `impl` of the bound's trait. The emitter makes such a call at the
    /// erased value, which is what a specialized call exists to avoid.
    fn unpinned_at_bare_type_param(
        &self,
        param: TypeId,
        arg: TypeId,
        type_params: &[crate::TypeParamDef],
    ) -> bool {
        let Some(Type::TypeParam { name }) = self.krate.types.get(param) else {
            return false;
        };
        let Some(declared) = type_params.iter().find(|declared| declared.name == *name) else {
            return false;
        };
        match self.krate.types.get(arg) {
            Some(Type::Unknown | Type::Never) | None => true,
            Some(Type::Union(_) | Type::TypeParam { .. }) => declared.constraint.is_some(),
            Some(_) => false,
        }
    }

    /// Whether the parameter type `param` takes an argument of type `arg`,
    /// binding the callee's `type_params` it mentions: the same type once the
    /// binding is substituted.
    fn unify(
        &self,
        param: TypeId,
        arg: TypeId,
        type_params: &[Symbol],
        binding: &mut HashMap<Symbol, TypeId>,
    ) -> bool {
        let (Some(param_ty), Some(arg_ty)) =
            (self.krate.types.get(param), self.krate.types.get(arg))
        else {
            return false;
        };
        if let Type::TypeParam { name } = param_ty
            && type_params.contains(name)
        {
            return *binding.entry(*name).or_insert(arg) == arg;
        }
        if param == arg {
            return true;
        }
        // The same constructor with the same non-type parts: compare the two
        // with every child type blanked out.
        let blank = |ty: &Type| ty.try_map_children(|_| Some(TypeId(0)));
        if blank(param_ty) != blank(arg_ty) {
            return false;
        }
        let params = param_ty.children().collect::<Vec<_>>();
        let args = arg_ty.children().collect::<Vec<_>>();
        params.len() == args.len()
            && params
                .into_iter()
                .zip(args)
                .all(|(param, arg)| self.unify(param, arg, type_params, binding))
    }

    /// Whether `ty` mentions the type parameter `name`.
    fn mentions_type_param(&self, ty: TypeId, name: Symbol) -> bool {
        self.krate.types.get(ty).is_some_and(|shape| {
            matches!(shape, Type::TypeParam { name: found } if *found == name)
                || shape
                    .children()
                    .any(|child| self.mentions_type_param(child, name))
        })
    }

    /// `ty` with the type parameters of `binding` replaced by their types.
    fn instantiate(&self, ty: TypeId, binding: &HashMap<Symbol, TypeId>) -> Option<TypeId> {
        if binding.is_empty() {
            return Some(ty);
        }
        let shape = self.krate.types.get(ty)?;
        if let Type::TypeParam { name } = shape
            && let Some(bound) = binding.get(name)
        {
            return Some(*bound);
        }
        let rewritten = shape.try_map_children(|child| self.instantiate(child, binding))?;
        Some(self.krate.types.intern_late(rewritten))
    }
}

/// Fold `lhs op rhs` over constants.
fn fold_binary(op: BinOp, lhs: &Value, rhs: &Value, ty: TypeId) -> Option<Value> {
    let (Value::Const(lhs, _), Value::Const(rhs, _)) = (lhs, rhs) else {
        return None;
    };
    let literal = match (op, lhs, rhs) {
        (BinOp::Add, Literal::Float(left), Literal::Float(right)) => Literal::Float(left + right),
        (BinOp::Sub, Literal::Float(left), Literal::Float(right)) => Literal::Float(left - right),
        (BinOp::JsStrictEq | BinOp::StrictEq, left, right) => {
            Literal::Bool(strict_equal(left, right)?)
        }
        (BinOp::JsStrictNotEq | BinOp::StrictNotEq, left, right) => {
            Literal::Bool(!strict_equal(left, right)?)
        }
        _ => return None,
    };
    Some(Value::Const(literal, ty))
}

/// JavaScript `===` over two constants, when both are primitives it decides.
#[expect(clippy::float_cmp, reason = "`===` on numbers is IEEE equality")]
fn strict_equal(lhs: &Literal, rhs: &Literal) -> Option<bool> {
    Some(match (lhs, rhs) {
        (Literal::Float(left), Literal::Float(right)) => left == right,
        (Literal::Bool(left), Literal::Bool(right)) => left == right,
        (Literal::String(left), Literal::String(right)) => left == right,
        (Literal::Undefined, Literal::Undefined) | (Literal::None, Literal::None) => true,
        // `undefined` and `null` differ from each other and from every other
        // primitive.
        (
            Literal::Undefined | Literal::None,
            Literal::Undefined
            | Literal::None
            | Literal::Float(_)
            | Literal::Bool(_)
            | Literal::String(_),
        )
        | (
            Literal::Float(_) | Literal::Bool(_) | Literal::String(_),
            Literal::Undefined | Literal::None,
        ) => false,
        _ => return None,
    })
}

/// Writes evaluated values back as HIR expressions.
struct Builder<'a> {
    /// The crate (types and items).
    krate: &'a mut Crate,
    /// The caller body the result replaces a call of.
    caller: &'a mut Body,
    /// What the caller binds.
    caller_locals: CallerLocals,
    /// Closure bodies the result creates, numbered after the crate's bodies.
    new_bodies: Vec<Body>,
}

/// The body an expression is written into.
struct Target<'b> {
    /// The body.
    body: &'b mut Body,
    /// For a closure body, its parameters and captures.
    closure: Option<ClosureScope>,
    /// What the caller knows about its locals.
    caller: &'b CallerLocals,
}

/// The locals a re-lowered closure body reads its values through.
struct ClosureScope {
    /// The closure's parameters' locals.
    params: Vec<LocalId>,
    /// The caller locals it captures, each with the local it is read through.
    captures: Vec<ClosureCapture>,
}

/// The caller's locals as a written value reads them.
#[derive(Default)]
struct CallerLocals {
    /// Each local's name.
    names: HashMap<LocalId, Option<Symbol>>,
    /// The immutable locals bound to a tuple literal of immutable locals
    /// (`let args = (value, addend)`, an overload body's rest tuple): a read
    /// of element `i` is a read of the `i`th of them.
    tuples: HashMap<LocalId, Vec<LocalId>>,
}

impl CallerLocals {
    /// Collect what `caller` binds.
    fn of(caller: &Body) -> Self {
        let mut locals = Self::default();
        for (index, decl) in caller.locals.iter().enumerate() {
            locals
                .names
                .insert(LocalId(u32::try_from(index).unwrap_or(u32::MAX)), decl.name);
        }
        let immutable = |local: LocalId| {
            caller
                .locals
                .get(local.0 as usize)
                .is_some_and(|decl| !decl.mutable)
        };
        for stmt in &caller.stmts {
            let Stmt::Let {
                pat,
                value: Some(value),
                ..
            } = stmt
            else {
                continue;
            };
            let Some(Pattern::Binding(local)) = caller.patterns.get(pat.0 as usize) else {
                continue;
            };
            let Some(ExprKind::TupleLit(items)) =
                caller.exprs.get(value.0 as usize).map(|expr| &expr.kind)
            else {
                continue;
            };
            let elements = items
                .iter()
                .map(
                    |item| match caller.exprs.get(item.0 as usize).map(|expr| &expr.kind) {
                        Some(ExprKind::Local(element)) if immutable(*element) => Some(*element),
                        _ => None,
                    },
                )
                .collect::<Option<Vec<_>>>();
            if let Some(elements) = elements
                && immutable(*local)
            {
                locals.tuples.insert(*local, elements);
            }
        }
        locals
    }
}

impl Builder<'_> {
    /// Write `value`, the whole result of a call, into the caller; `demand`
    /// is the type the caller returns it at, if it does.
    fn materialize_in_caller(&mut self, value: &Value, demand: Option<TypeId>) -> Option<ExprId> {
        if let Value::Closure(pending) = value {
            return self.closure(pending, demand);
        }
        let caller = &mut *self.caller;
        let mut target = Target {
            body: caller,
            closure: None,
            caller: &self.caller_locals,
        };
        write(&mut *self.krate, &mut target, value)
    }

    /// Re-lower a callee's closure literal with its captures substituted, its
    /// `unknown` parameters at `demand`'s parameter types.
    fn closure(&mut self, pending: &PendingClosure, demand: Option<TypeId>) -> Option<ExprId> {
        let closure = &pending.closure;
        if closure.rest.is_some() {
            return None;
        }
        let demanded = demand.and_then(|demand| match self.krate.types.get(demand) {
            Some(Type::Function(function))
                if function.rest.is_none() && function.params.len() == closure.params.len() =>
            {
                Some(function.params.clone())
            }
            _ => None,
        });
        let param_types = closure
            .params
            .iter()
            .enumerate()
            .map(
                |(index, param)| match (self.krate.types.get(param.ty), demanded.as_ref()) {
                    (Some(Type::Unknown), Some(demanded)) => demanded[index],
                    _ => param.ty,
                },
            )
            .collect::<Vec<_>>();
        let mut env = HashMap::new();
        for capture in &closure.captures {
            let inner = capture.body_local?;
            env.insert(inner, pending.env.get(&capture.source_local)?.clone());
        }
        for (index, param) in closure.params.iter().enumerate() {
            env.insert(param.local, Value::Param(index, param_types[index]));
        }
        let source = self.krate.bodies.get(closure.body.0 as usize)?.clone();
        let mut evaluator = Evaluator {
            krate: &*self.krate,
            typescript_files: &[],
            caller: &*self.caller,
            decided: 0,
            demand: None,
            demand_call: None,
            wanted: Vec::new(),
        };
        let Flow::Return(result) = evaluator.block(&source, source.root, &mut env, 0)? else {
            return None;
        };
        if !result.materializable(true) {
            return None;
        }
        let mut body = Body::new(None, source.blocks.first()?.span);
        let mut params = Vec::with_capacity(closure.params.len());
        let mut locals = Vec::with_capacity(closure.params.len());
        for (param, ty) in closure.params.iter().zip(&param_types) {
            let local = body.push_local(LocalDecl {
                name: Some(param.name),
                ty: *ty,
                mutable: false,
                span: param.span,
            });
            body.params.push(local);
            locals.push(local);
            params.push(Param {
                name: param.name,
                local,
                ty: *ty,
                span: param.span,
            });
        }
        let mut target = Target {
            body: &mut body,
            closure: Some(ClosureScope {
                params: locals,
                captures: Vec::new(),
            }),
            caller: &self.caller_locals,
        };
        let returned = write(&mut *self.krate, &mut target, &result)?;
        let captures = target.closure.take().map(|scope| scope.captures)?;
        let root = body.root;
        body.push_stmt_to_block(root, Stmt::Return(Some(returned)));
        let return_ty = result.ty()?;
        let body_id = BodyId(u32::try_from(self.krate.bodies.len() + self.new_bodies.len()).ok()?);
        body.id = body_id;
        self.new_bodies.push(body);
        let ty = self.krate.types.intern(Type::Function(FunctionType {
            params: param_types,
            rest: None,
            required_params: closure.required_params,
            mutable_params: Vec::new(),
            return_ty,
            is_async: false,
            may_throw: false,
        }));
        Some(self.caller.push_expr(Expr {
            kind: ExprKind::Closure(ClosureExpr {
                params,
                rest: None,
                required_params: closure.required_params,
                return_ty,
                captures,
                body: body_id,
                function_item: None,
                name: closure.name,
                length: closure.length,
                this_binding: closure.this_binding,
                span: closure.span,
            }),
            ty,
            span: closure.span,
        }))
    }
}

/// Write `value` as an expression of `target`.
fn write(krate: &mut Crate, target: &mut Target<'_>, value: &Value) -> Option<ExprId> {
    let span = target
        .body
        .blocks
        .first()
        .map_or(Span::new(FileId(0), 0, 0), |block| block.span);
    let (kind, ty) = match value {
        Value::Const(literal, ty) => (ExprKind::Literal(literal.clone()), *ty),
        Value::CallerLocal(local, ty) => (
            ExprKind::Local(read_caller_local(target, *local, *ty)?),
            *ty,
        ),
        Value::CallerSlot(item, ty) => {
            if target.closure.is_some() {
                return None;
            }
            (ExprKind::GlobalGet { item: *item }, *ty)
        }
        Value::Param(index, ty) => {
            let params = &target.closure.as_ref()?.params;
            (ExprKind::Local(*params.get(*index)?), *ty)
        }
        Value::TupleField(base, index, ty) => {
            // An element of a tuple literal of locals is that local.
            if let Value::CallerLocal(tuple, _) = base.as_ref()
                && let Some(element) = target
                    .caller
                    .tuples
                    .get(tuple)
                    .and_then(|elements| elements.get(*index))
            {
                return write(krate, target, &Value::CallerLocal(*element, *ty));
            }
            let tuple = write(krate, target, base)?;
            (
                ExprKind::TupleIndex {
                    tuple,
                    index: *index,
                },
                *ty,
            )
        }
        Value::Call {
            item,
            type_args,
            args,
            ty,
        } => {
            let Some(Item::Function(function)) = krate.items.get(item.0 as usize) else {
                return None;
            };
            let function_ty = Type::Function(FunctionType {
                params: function.params.iter().map(|param| param.ty).collect(),
                rest: None,
                required_params: function.required_params,
                mutable_params: Vec::new(),
                return_ty: function.return_ty,
                is_async: function.is_async,
                may_throw: false,
            });
            let function_ty = krate.types.intern(function_ty);
            let args = args
                .iter()
                .map(|arg| write(krate, target, arg))
                .collect::<Option<Vec<_>>>()?;
            let callee = target.body.push_expr(Expr {
                kind: ExprKind::Item(*item, type_args.clone()),
                ty: function_ty,
                span,
            });
            (ExprKind::Call { callee, args }, *ty)
        }
        Value::Function { .. } | Value::List(..) | Value::Closure(_) => return None,
    };
    Some(target.body.push_expr(Expr { kind, ty, span }))
}

/// The local a caller local is read through in `target`: itself in the
/// caller, a capture of it in a closure body.
fn read_caller_local(target: &mut Target<'_>, local: LocalId, ty: TypeId) -> Option<LocalId> {
    let name = target.caller.names.get(&local).copied().flatten();
    let Some(ClosureScope { captures, .. }) = target.closure.as_mut() else {
        return Some(local);
    };
    if let Some(capture) = captures
        .iter()
        .find(|capture| capture.source_local == local)
    {
        return capture.body_local;
    }
    let inner = target.body.push_local(LocalDecl {
        name,
        ty,
        mutable: false,
        span: Span::new(FileId(0), 0, 0),
    });
    captures.push(ClosureCapture {
        source_local: local,
        body_local: Some(inner),
        symbol: name?,
        ty,
        mode: CaptureMode::ByRef,
    });
    Some(inner)
}
