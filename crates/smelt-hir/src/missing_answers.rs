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
//! A call's answer is there only where that is known: every function the call
//! may reach is known, and none of them returns a value that may be a missing
//! element. Such a value is one read out of a list or a dictionary, one that is
//! optional in the body and that no test found there, a variable no path
//! assigned, or what another such call answers. A value of a kind that is not known
//! to be there counts as missing. Any other call is reported, one of
//! a parameter or of a method included: the answer costs a body its types and is
//! never a wrong one. A read that a loop's own condition proves counts as one
//! that may miss too.
//!
//! What a parameter holds is there, and so is what a field or a tuple of it does:
//! whoever gave it stood where the type asks for a value. A record or a tuple the
//! program made on the way (`{ got: items[at] }`) may have a missing one in it.
//!
//! The same element handed to a function that puts it in a list
//! ([`puts_missing_element`]) is as little one of the list's type.

#![expect(
    clippy::wildcard_enum_match_arm,
    reason = "each catch-all is what no other expression kind changes: a value that is no \
              function known here, and one that may be missing"
)]

use std::collections::{HashMap, HashSet};

use crate::own_params::listed;
use crate::static_calls::{closures_of, returned_values, stored_values};
use crate::{
    BinOp, Body, BodyId, ClosureExpr, Crate, ExprId, ExprKind, FunctionType, Item, Literal,
    LocalId, Span, Step, Stmt, Type, TypeId,
};

/// Whether a call in `body`, or in a closure it makes, may answer a missing
/// element where the program `asks` for it: where the call is, and the type of
/// its answer.
#[must_use]
pub fn asks_a_missing_answer(
    krate: &Crate,
    body: BodyId,
    asks: impl Fn(Span, TypeId) -> bool,
) -> bool {
    let mut answers = Answers::of(krate);
    answers.enter(body).into_iter().any(|id| {
        body_of(krate, id).is_some_and(|made| {
            made.exprs.iter().any(|node| {
                // What an awaited call answers is of the type the `await` gives.
                let call = match &node.kind {
                    ExprKind::Await(value) => made.exprs.get(value.0 as usize),
                    _ => Some(node),
                };
                call.is_some_and(|call| {
                    is_call(&call.kind)
                        && asks(call.span, node.ty)
                        && answers.call_misses(id, &call.kind)
                })
            })
        })
    })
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
    let mut answers = Answers::of(krate);
    answers.enter(body).into_iter().any(|id| {
        body_of(krate, id).is_some_and(|made| {
            made.exprs.iter().any(|node| {
                put_in_a_container(krate, made, &node.kind)
                    .into_iter()
                    .any(|value| answers.value_misses(id, value))
            })
        })
    })
}

/// The arguments of the call `expr` of `body` that its function may put in a
/// container given with them.
fn put_in_a_container(krate: &Crate, body: &Body, expr: &ExprKind) -> Vec<ExprId> {
    let (ExprKind::Call { callee, args } | ExprKind::ClosureCall { callee, args }) = expr else {
        return Vec::new();
    };
    let Some(signature) = declared_signature(krate, body, *callee) else {
        return Vec::new();
    };
    let is_put = |own: TypeId| {
        matches!(krate.types.get(own), Some(Type::TypeParam { name })
            if signature.type_params.contains(name))
            && signature
                .params
                .iter()
                .any(|slot| *slot != own && holds(krate, *slot, own))
    };
    let given = signature.params.iter().zip(args);
    given
        .filter(|(slot, _)| is_put(**slot))
        .map(|(_, value)| *value)
        .collect()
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
    krate.types.search(ty, |part, kind| {
        if part == item && part != ty {
            Step::Found
        } else if matches!(kind, Type::Function(_)) {
            Step::Past
        } else {
            Step::Into
        }
    })
}

/// The body `id`.
fn body_of(krate: &Crate, id: BodyId) -> Option<&Body> {
    krate.bodies.get(id.0 as usize)
}

/// What the expression `expr` of `body` is.
fn kind(body: &Body, expr: ExprId) -> Option<&ExprKind> {
    body.exprs.get(expr.0 as usize).map(|node| &node.kind)
}

/// Whether `expr` runs code of the program that answers it.
const fn is_call(expr: &ExprKind) -> bool {
    matches!(
        expr,
        ExprKind::Call { .. } | ExprKind::ClosureCall { .. } | ExprKind::Method { .. }
    )
}

/// The closure that `inner` is the body of, among those `body` makes.
fn closure_in(body: &Body, inner: BodyId) -> Option<&ClosureExpr> {
    body.exprs.iter().find_map(|node| match &node.kind {
        ExprKind::Closure(closure) if closure.body == inner => Some(closure),
        _ => None,
    })
}

/// Whether a closure that `body` makes, however deep, assigns its variable
/// `local`.
fn is_assigned_by_closures(krate: &Crate, body: &Body, local: LocalId) -> bool {
    body.exprs.iter().any(|node| {
        let ExprKind::Closure(closure) = &node.kind else {
            return false;
        };
        let taken = closure
            .captures
            .iter()
            .filter(|capture| capture.source_local == local);
        body_of(krate, closure.body).is_none_or(|inner| {
            taken.filter_map(|capture| capture.body_local).any(|own| {
                stored_values(inner)
                    .iter()
                    .any(|(target, _)| *target == own)
                    || is_assigned_by_closures(krate, inner, own)
            })
        })
    })
}

/// Whether `body`, or a closure it makes, assigns a part of a value: a field, an
/// item of a tuple or a list.
fn stores_part(krate: &Crate, body: &Body) -> bool {
    let assigns = body.stmts.iter().any(|stmt| {
        matches!(stmt, Stmt::Assign { target, .. }
            if !matches!(kind(body, *target), Some(ExprKind::Local(_))))
    });
    assigns
        || body.exprs.iter().any(|node| {
            matches!(&node.kind, ExprKind::Closure(closure)
                if body_of(krate, closure.body).is_none_or(|inner| stores_part(krate, inner)))
        })
}

/// The values a variable may hold, each with the body that stores it; `None`
/// where something else may be in it.
type Stored = Option<Vec<(BodyId, ExprId)>>;

/// The functions a value may be; `None` where one of them is not known.
type Functions = Option<Vec<BodyId>>;

/// What a value a function returns says of its answer.
enum Returned {
    /// It may be a missing element.
    Missing,
    /// It is what one of these functions answers; a value that is there is none.
    AnswerOf(Vec<BodyId>),
}

impl Returned {
    /// What a value says that is this one or `other`.
    fn or(self, other: Self) -> Self {
        match (self, other) {
            (Self::AnswerOf(mut functions), Self::AnswerOf(more)) => {
                functions.extend(more);
                Self::AnswerOf(functions)
            }
            (Self::Missing, _) | (_, Self::Missing) => Self::Missing,
        }
    }
}

/// What the calls of a program answer.
struct Answers<'a> {
    /// The program.
    krate: &'a Crate,
    /// The body that makes each closure met.
    makers: HashMap<BodyId, BodyId>,
}

impl<'a> Answers<'a> {
    /// Those of `krate`, of which no closure is met yet.
    fn of(krate: &'a Crate) -> Self {
        Self {
            krate,
            makers: HashMap::new(),
        }
    }

    /// `body` and every closure made in it, however deep, each of which is met
    /// from now on.
    fn enter(&mut self, body: BodyId) -> Vec<BodyId> {
        let mut entered = vec![body];
        let mut next = 0;
        while let Some(maker) = entered.get(next).copied() {
            next += 1;
            for inner in closures_of(self.krate, maker) {
                if self.makers.insert(inner, maker).is_none() {
                    entered.push(inner);
                }
            }
        }
        entered
    }

    /// The variable of the enclosing function that `local` of `body` is, when it
    /// is captured.
    fn captured(&self, body: BodyId, local: LocalId) -> Option<(BodyId, LocalId)> {
        let maker = *self.makers.get(&body)?;
        closure_in(body_of(self.krate, maker)?, body)?
            .captures
            .iter()
            .find(|capture| capture.body_local == Some(local))
            .map(|capture| (maker, capture.source_local))
    }

    /// Every value stored in the variable `local` of `body`, with the body that
    /// stores it; `None` where something else may be in it: a parameter, or a
    /// variable that a closure assigns.
    fn stored(&self, body: BodyId, local: LocalId) -> Stored {
        let (owner, own) = self.owner_of(body, local);
        let held = body_of(self.krate, owner)?;
        if is_assigned_by_closures(self.krate, held, own) || held.params.contains(&own) {
            return None;
        }
        let values: Vec<_> = stored_values(held)
            .into_iter()
            .filter(|(target, _)| *target == own)
            .map(|(_, value)| (owner, value))
            .collect();
        (!values.is_empty()).then_some(values)
    }

    /// The functions that `expr` of `body` may be, met on the way `through`.
    fn functions(
        &self,
        (body, expr): (BodyId, ExprId),
        through: &mut HashSet<(BodyId, ExprId)>,
    ) -> Functions {
        if !through.insert((body, expr)) {
            return Some(Vec::new());
        }
        let held = body_of(self.krate, body)?;
        let parts = match kind(held, expr)? {
            ExprKind::Closure(closure) => return Some(vec![closure.body]),
            ExprKind::Item(item, _) => {
                return match self.krate.items.get(item.0 as usize)? {
                    Item::Function(function) => Some(vec![function.body?]),
                    _ => None,
                };
            }
            ExprKind::TypeAssert { value } => vec![(body, *value)],
            ExprKind::Conditional {
                then_expr,
                else_expr,
                ..
            } => vec![(body, *then_expr), (body, *else_expr)],
            ExprKind::Local(local) => self.stored(body, *local)?,
            _ => return None,
        };
        let mut found = Vec::new();
        for part in parts {
            found.extend(self.functions(part, through)?);
        }
        Some(found)
    }

    /// Whether the call `expr` of `body` may answer a missing element: one is
    /// returned by a function that the call reaches, straight or through what
    /// another one returns.
    fn call_misses(&mut self, body: BodyId, expr: &ExprKind) -> bool {
        self.called(body, expr)
            .is_none_or(|functions| self.one_misses(functions))
    }

    /// Whether `value` of `body`, handed on as it is, may be a missing element that
    /// its own type does not say is absent.
    fn value_misses(&mut self, body: BodyId, value: ExprId) -> bool {
        let given = body_of(self.krate, body).and_then(|held| held.exprs.get(value.0 as usize));
        let is_told = given
            .is_some_and(|node| matches!(self.krate.types.get(node.ty), Some(Type::Optional(..))));
        !is_told
            && match self.returned(body, value, &mut HashSet::new()) {
                Returned::Missing => true,
                Returned::AnswerOf(functions) => self.one_misses(functions),
            }
    }

    /// Whether one of the functions `reached`, or one whose answer it returns, may
    /// return a missing element.
    fn one_misses(&mut self, mut reached: Vec<BodyId>) -> bool {
        let mut seen = HashSet::new();
        while let Some(function) = reached.pop() {
            if !seen.insert(function) {
                continue;
            }
            self.enter(function);
            for value in returned_values(self.krate, function) {
                match self.returned(function, value, &mut HashSet::new()) {
                    Returned::Missing => return true,
                    Returned::AnswerOf(functions) => reached.extend(functions),
                }
            }
        }
        false
    }

    /// The functions that the call `expr` of `body` may run.
    fn called(&self, body: BodyId, expr: &ExprKind) -> Functions {
        let (ExprKind::Call { callee, .. } | ExprKind::ClosureCall { callee, .. }) = expr else {
            return None;
        };
        self.functions((body, *callee), &mut HashSet::new())
    }

    /// What `value`, returned by `id` or held by a variable it returns, says.
    /// `through` holds the variables met on the way.
    fn returned(
        &self,
        id: BodyId,
        value: ExprId,
        through: &mut HashSet<(BodyId, LocalId)>,
    ) -> Returned {
        let Some(body) = body_of(self.krate, id) else {
            return Returned::Missing;
        };
        let Some(node) = body.exprs.get(value.0 as usize) else {
            return Returned::Missing;
        };
        let says = |misses| {
            if misses {
                Returned::Missing
            } else {
                Returned::AnswerOf(Vec::new())
            }
        };
        // The absence its own type spells is one the result's type may not.
        if matches!(self.krate.types.get(node.ty), Some(Type::Optional(..))) {
            return Returned::Missing;
        }
        match &node.kind {
            ExprKind::Index { receiver, .. } if self.reads_past(body, *receiver) => says(true),
            ExprKind::Index { receiver, .. } | ExprKind::Field { receiver, .. } => {
                says(!self.is_part_given(id, *receiver))
            }
            // A test before this read found the value there.
            ExprKind::Local(local) if self.is_optional(body, *local) => says(false),
            ExprKind::TypeAssert { .. } if body.flow_narrowed(value).is_some() => says(false),
            ExprKind::TypeAssert { value: asserted } => self.returned(id, *asserted, through),
            ExprKind::Local(local) => self.variable(id, *local, through),
            ExprKind::Literal(literal) => says(matches!(literal, Literal::Undefined)),
            ExprKind::OptionalCoalesce { fallback, .. }
            | ExprKind::OptionalDefault { fallback, .. } => self.returned(id, *fallback, through),
            call if is_call(call) => self
                .called(id, call)
                .map_or(Returned::Missing, Returned::AnswerOf),
            ExprKind::Await(answered) => self.returned(id, *answered, through),
            ExprKind::BinOp {
                op: BinOp::And | BinOp::Or,
                lhs,
                rhs,
            } => {
                let (left, right) = (
                    self.returned(id, *lhs, through),
                    self.returned(id, *rhs, through),
                );
                left.or(right)
            }
            ExprKind::Conditional {
                then_expr,
                else_expr,
                ..
            } => {
                let taken = self.returned(id, *then_expr, through);
                taken.or(self.returned(id, *else_expr, through))
            }
            // Each makes a value of its own, or throws where there is none (`xs.pop()!`).
            ExprKind::PresentValue { .. }
            | ExprKind::Item(..)
            | ExprKind::Closure(_)
            | ExprKind::ListLit(_)
            | ExprKind::SetLit(_)
            | ExprKind::DictLit(_)
            | ExprKind::TupleLit(_)
            | ExprKind::New { .. }
            | ExprKind::BinOp { .. }
            | ExprKind::UnaryOp { .. } => says(false),
            _ => says(true),
        }
    }

    /// Whether `holder` of the body `id` is a parameter no one assigns, or a part of
    /// one, none of whose parts the function that has it assigns.
    fn is_part_given(&self, id: BodyId, holder: ExprId) -> bool {
        let Some(body) = body_of(self.krate, id) else {
            return false;
        };
        match kind(body, holder) {
            Some(ExprKind::Field { receiver, .. } | ExprKind::Index { receiver, .. }) => {
                self.is_part_given(id, *receiver)
            }
            Some(ExprKind::TypeAssert { value }) => self.is_part_given(id, *value),
            Some(ExprKind::Local(local)) => {
                let (owner, own) = self.owner_of(id, *local);
                body_of(self.krate, owner).is_some_and(|held| {
                    held.params.contains(&own)
                        && !stored_values(held).iter().any(|(target, _)| *target == own)
                        && !is_assigned_by_closures(self.krate, held, own)
                        && !stores_part(self.krate, held)
                })
            }
            _ => false,
        }
    }

    /// The variable that `local` of `body` is, in the function that declares it.
    fn owner_of(&self, body: BodyId, local: LocalId) -> (BodyId, LocalId) {
        let (mut owner, mut own) = (body, local);
        while let Some(outer) = self.captured(owner, own) {
            (owner, own) = outer;
        }
        (owner, own)
    }

    /// Whether the variable `local` of `body` spells an absence in its type.
    fn is_optional(&self, body: &Body, local: LocalId) -> bool {
        body.locals
            .get(local.0 as usize)
            .and_then(|decl| self.krate.types.get(decl.ty))
            .is_some_and(|ty| matches!(ty, Type::Optional(..)))
    }

    /// Whether a read out of `receiver` is one of an element that may not be
    /// there.
    fn reads_past(&self, body: &Body, receiver: ExprId) -> bool {
        let holder = body.exprs.get(receiver.0 as usize).map(|list| list.ty);
        matches!(
            holder.and_then(|held| self.krate.types.get(held)),
            Some(Type::List(_) | Type::Dict(..) | Type::JsMap(..))
        )
    }

    /// What the variable `local` of `body` says when it is returned: what the
    /// values stored in it do. `through` holds the variables met on the way.
    fn variable(
        &self,
        body: BodyId,
        local: LocalId,
        through: &mut HashSet<(BodyId, LocalId)>,
    ) -> Returned {
        let (owner, own) = self.owner_of(body, local);
        if !through.insert((owner, own)) {
            return Returned::AnswerOf(Vec::new());
        }
        let Some(held) = body_of(self.krate, owner) else {
            return Returned::Missing;
        };
        if held.unassigned_lets.contains(&own) || is_assigned_by_closures(self.krate, held, own) {
            return Returned::Missing;
        }
        let mut reached = Vec::new();
        for (target, value) in stored_values(held) {
            if target != own {
                continue;
            }
            match self.returned(owner, value, through) {
                Returned::Missing => return Returned::Missing,
                Returned::AnswerOf(functions) => reached.extend(functions),
            }
        }
        Returned::AnswerOf(reached)
    }
}
