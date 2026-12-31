//! Which calls of a body may answer an element that is not there.
//!
//! ```ts
//! const get = (at: number): T => items[at];
//! const row = get(9);
//! if (!row) return "none";
//! ```
//!
//! TypeScript types `items[9]` as a `T`, and so what `get` answers. In the
//! function lowered at `T = number[]` the answer is a list and the test is
//! decided, while the program finds `undefined`. The function that reads the
//! element in place keeps the absence in the variable it tests; one that is
//! handed it by another function has no type to keep it in.
//!
//! A function answers a missing element where a value it may return is one read
//! out of a list or a dictionary at a type without an absence, or what another
//! such function answers. A read that a loop's own condition proves counts as
//! one too: the answer costs a body its types and is never a wrong one.
//!
//! The same element handed to a function that puts it in a list
//! ([`puts_missing_element`]) is as little one of the list's type.

use std::collections::{HashMap, HashSet};

use crate::own_params::listed;
use crate::static_calls::{closures_of, produced_values, stored_values};
use crate::{
    Body, BodyId, Crate, ExprId, ExprKind, FunctionType, Item, LocalId, Span, Type, TypeId,
};

/// The closures the variables of a body hold.
type Closures = HashMap<LocalId, BodyId>;

/// The calls in `body`, and in the closures it makes, that may answer a missing
/// element: where each is, and the type of its answer.
#[must_use]
pub fn missing_answers(krate: &Crate, body: BodyId) -> Vec<(Span, TypeId)> {
    let mut found = Vec::new();
    each_body(krate, body, &mut |id, body, closures| {
        let calls = body.exprs.iter().filter(|node| {
            called(krate, body, &node.kind, closures)
                .is_some_and(|callee| answers_missing(krate, callee, closures, &mut vec![id]))
        });
        found.extend(calls.map(|node| (node.span, node.ty)));
    });
    found
}

/// Whether `body`, or a closure it makes, calls a function with an element that
/// may be missing and a container the function may put it in.
///
/// ```ts
/// const put = <V>(into: V[], value: V): void => { into.push(value); };
/// put(found, items[at]);
/// ```
///
/// The signature says so by its own type parameter: what is given for a `V` can
/// go where the other argument holds one. `put` finds `undefined` there, which
/// the list the caller has does not hold at `T = number[]`.
#[must_use]
pub fn puts_missing_element(krate: &Crate, body: BodyId) -> bool {
    let mut found = false;
    each_body(krate, body, &mut |id, body, closures| {
        found |= body.exprs.iter().any(|node| {
            let (ExprKind::Call { callee, args } | ExprKind::ClosureCall { callee, args }) =
                &node.kind
            else {
                return false;
            };
            let Some(signature) = declared_signature(krate, body, *callee) else {
                return false;
            };
            let is_held = |own: TypeId| {
                let mut slots = signature.params.iter();
                slots.any(|slot| *slot != own && holds(krate, *slot, own))
            };
            signature.params.iter().zip(args).any(|(slot, value)| {
                matches!(krate.types.get(*slot), Some(Type::TypeParam { name })
                    if signature.type_params.contains(name))
                    && is_held(*slot)
                    && is_missing(krate, (body, *value), closures, &mut vec![id])
            })
        });
    });
    found
}

/// The signature the function `callee` of `body` is declared with: a call of a
/// function item types its callee at the arguments given.
fn declared_signature(krate: &Crate, body: &Body, callee: ExprId) -> Option<FunctionType> {
    let node = body.exprs.get(callee.0 as usize)?;
    if let ExprKind::Item(item, _) = &node.kind {
        let Item::Function(function) = krate.items.get(item.0 as usize)? else {
            return None;
        };
        return Some(FunctionType {
            type_params: listed(&function.type_params),
            ..function.function_type()
        });
    }
    let Type::Function(signature) = krate.types.get(node.ty)? else {
        return None;
    };
    Some(signature.clone())
}

/// Whether a container of type `ty` holds an `item`.
fn holds(krate: &Crate, ty: TypeId, item: TypeId) -> bool {
    let kind = krate.types.get(ty);
    kind.is_some_and(|kind| {
        !matches!(kind, Type::Function(_))
            && kind
                .children()
                .any(|part| part == item || holds(krate, part, item))
    })
}

/// What is told of each body, with the closures its variables hold.
type Visit<'a> = dyn FnMut(BodyId, &Body, &Closures) + 'a;

/// Visit `body` and the closures it makes, each with the closures its variables
/// hold.
fn each_body(krate: &Crate, body: BodyId, visit: &mut Visit<'_>) {
    let mut pending = vec![(body, Closures::new())];
    let mut seen = HashSet::new();
    while let Some((id, captured)) = pending.pop() {
        let Some(body) = body_of(krate, id).filter(|_| seen.insert(id)) else {
            continue;
        };
        let closures = closures_held(body, captured);
        visit(id, body, &closures);
        pending.extend(
            closures_of(krate, id)
                .into_iter()
                .map(|inner| (inner, captured_by(body, inner, &closures))),
        );
    }
}

/// The body `id`.
fn body_of(krate: &Crate, id: BodyId) -> Option<&Body> {
    krate.bodies.get(id.0 as usize)
}

/// What the expression `expr` of `body` is.
fn kind(body: &Body, expr: ExprId) -> Option<&ExprKind> {
    body.exprs.get(expr.0 as usize).map(|node| &node.kind)
}

/// The closures the variables of `body` hold, those it `captured` included.
fn closures_held(body: &Body, captured: Closures) -> Closures {
    let mut held = captured;
    for (local, value) in stored_values(body) {
        if let Some(ExprKind::Closure(closure)) = kind(body, value) {
            held.insert(local, closure.body);
        }
    }
    held
}

/// Those of `closures`, held by `body`, that the closure `inner` made in it
/// captures, by its own variables.
fn captured_by(body: &Body, inner: BodyId, closures: &Closures) -> Closures {
    let made = body.exprs.iter().filter_map(|node| {
        let ExprKind::Closure(closure) = &node.kind else {
            return None;
        };
        (closure.body == inner).then_some(&closure.captures)
    });
    made.flatten()
        .filter_map(|capture| Some((capture.body_local?, *closures.get(&capture.source_local)?)))
        .collect()
}

/// The body that `expr` calls, when it is known.
fn called(krate: &Crate, body: &Body, expr: &ExprKind, closures: &Closures) -> Option<BodyId> {
    let (ExprKind::Call { callee, .. } | ExprKind::ClosureCall { callee, .. }) = expr else {
        return None;
    };
    let named = kind(body, *callee)?;
    if let ExprKind::Local(local) = named {
        return closures.get(local).copied();
    }
    if let ExprKind::Item(item, _) = named
        && let Item::Function(function) = krate.items.get(item.0 as usize)?
    {
        return function.body;
    }
    None
}

/// Whether the function whose body is `id`, called from the bodies `within`,
/// may answer a missing element.
fn answers_missing(
    krate: &Crate,
    id: BodyId,
    captured: &Closures,
    within: &mut Vec<BodyId>,
) -> bool {
    let Some(body) = body_of(krate, id).filter(|_| !within.contains(&id)) else {
        return false;
    };
    within.push(id);
    let closures = closures_held(body, captured.clone());
    let missing = produced_values(krate, id)
        .into_iter()
        .any(|value| is_missing(krate, (body, value), &closures, within));
    within.pop();
    missing
}

/// Whether `value` of `body` may be a missing element.
fn is_missing(
    krate: &Crate,
    (body, value): (&Body, ExprId),
    closures: &Closures,
    within: &mut Vec<BodyId>,
) -> bool {
    let of = |ty: TypeId| krate.types.get(ty);
    let Some(node) = body.exprs.get(value.0 as usize) else {
        return false;
    };
    if let ExprKind::Index { receiver, .. } = &node.kind {
        let holder = body.exprs.get(receiver.0 as usize).map(|list| list.ty);
        return !matches!(of(node.ty), Some(Type::Optional(..)))
            && matches!(
                holder.and_then(of),
                Some(Type::List(_) | Type::Dict(..) | Type::JsMap(..))
            );
    }
    if let ExprKind::TypeAssert { value: asserted } = &node.kind {
        return is_missing(krate, (body, *asserted), closures, within);
    }
    called(krate, body, &node.kind, closures)
        .is_some_and(|callee| answers_missing(krate, callee, closures, within))
}
