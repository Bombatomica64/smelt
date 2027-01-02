//! What a test of a value answers for every value of the value's type.
//!
//! ```ts
//! const isPromise = (value: any): value is Promise<any> => {
//!   if (!value) return false;
//!   if (!value.then) return false;
//!   return typeof value.then === "function";
//! };
//! ```
//!
//! Called with a `number` this is `false`: whether the number is truthy is not
//! known, but both ways lead there, as no number has a `then`. The answer comes
//! from running the function's own body on what the type says, never from the
//! `value is Promise<any>` it claims.
//!
//! A type says what every value of it is, and `undefined` is none of them. So the
//! answer is for values that are there: a variable that may hold a missing
//! element starts as one nothing is known of, or as one of its type or missing where
//! it takes the elements of a typed list ([`crate::held_values`]). A constant that holds
//! a test (`const isCallback = typeof key === "function"`) is as the test says.
//!
//! What a type does not say is not known. An object may hold more properties
//! than its type declares, so reading one the type does not declare is not
//! known, and neither is a test that depends on it. Only operations without
//! effects are followed, so a decided test need not run.

use std::collections::HashMap;

use crate::{
    BinOp, BlockId, Body, Crate, ExprId, ExprKind, FunctionOwner, Item, ItemId, Literal, LocalId,
    Pattern, PrimitiveCastOp, Stmt, Symbol, Type, TypeId, UnaryOp, UnknownKind,
    held_values::{Held, HeldValues},
};

/// How many calls deep a test is followed.
const MAX_DEPTH: usize = 4;

/// The properties every object and every primitive but `null` and `undefined`
/// inherits.
const OBJECT_MEMBERS: &[&str] = &[
    "constructor",
    "hasOwnProperty",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toLocaleString",
    "toString",
    "valueOf",
];

/// The methods of a string.
const STRING_MEMBERS: &[&str] = &[
    "anchor",
    "at",
    "big",
    "blink",
    "bold",
    "charAt",
    "charCodeAt",
    "codePointAt",
    "concat",
    "endsWith",
    "fixed",
    "fontcolor",
    "fontsize",
    "includes",
    "indexOf",
    "isWellFormed",
    "italics",
    "lastIndexOf",
    "link",
    "localeCompare",
    "match",
    "matchAll",
    "normalize",
    "padEnd",
    "padStart",
    "repeat",
    "replace",
    "replaceAll",
    "search",
    "slice",
    "small",
    "split",
    "startsWith",
    "strike",
    "sub",
    "substr",
    "substring",
    "sup",
    "toLocaleLowerCase",
    "toLocaleUpperCase",
    "toLowerCase",
    "toString",
    "toUpperCase",
    "toWellFormed",
    "trim",
    "trimEnd",
    "trimLeft",
    "trimRight",
    "trimStart",
    "valueOf",
];

/// What is known of a value.
#[expect(
    variant_size_differences,
    reason = "a type id is one word, and boxing it would cost another"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Known {
    /// It is of this type.
    Of(TypeId),
    /// It is of this type, or `undefined`.
    OrMissing(TypeId),
    /// It is truthy, or falsy.
    Truth(bool),
    /// It is `undefined`.
    Undefined,
    /// It is a function.
    Function,
    /// Nothing.
    Any,
}

/// What a block may come to: the answers it may return, and whether it may go
/// on to what follows it.
#[derive(Clone, Copy, Debug, Default)]
struct Outcome {
    /// It may return a truthy value.
    truthy: bool,
    /// It may return a falsy value.
    falsy: bool,
    /// It may not return.
    goes_on: bool,
}

impl Outcome {
    /// What either of two blocks may come to.
    const fn or(self, other: Self) -> Self {
        Self {
            truthy: self.truthy || other.truthy,
            falsy: self.falsy || other.falsy,
            goes_on: self.goes_on || other.goes_on,
        }
    }
}

/// The truth of the condition `cond` of `body`, when it is the same for every
/// value the types admit. Of a variable that may hold a missing value nothing is
/// known, but for one that takes elements of a typed list ([`HeldValues`]).
#[must_use]
pub fn decide(krate: &Crate, body: &Body, cond: ExprId) -> Option<bool> {
    let values = HeldValues::of(krate, body);
    let mut locals: HashMap<LocalId, Known> = (body.locals.iter().zip((0_u32..).map(LocalId)))
        .map(|(local, id)| {
            let known = match values.held.get(&id) {
                Some(Held::Typed) => Known::Of(local.ty),
                Some(Held::OrMissing) => Known::OrMissing(local.ty),
                None => Known::Any,
            };
            (id, known)
        })
        .collect();
    let tests = Tests { krate };
    // A constant may hold a test of another one: each round settles one more, or is the last.
    let mut waiting = values.constants;
    loop {
        let before = waiting.len();
        waiting.retain(|(local, value)| {
            let truth = (tests.expr(body, *value, &locals, 0)).and_then(|known| tests.truth(known));
            if let Some(truth) = truth {
                locals.insert(*local, Known::Truth(truth));
            }
            truth.is_none()
        });
        if waiting.len() == before {
            break;
        }
    }
    tests.truth(tests.expr(body, cond, &locals, 0)?)
}

/// The truth of what the function `item` gives, called with arguments of the
/// types `args`, when it is the same for every value they admit; `None` in
/// `args` is an argument nothing is known of.
#[must_use]
pub fn decide_call(krate: &Crate, item: ItemId, args: &[Option<TypeId>]) -> Option<bool> {
    let args: Vec<_> = args
        .iter()
        .map(|arg| arg.map_or(Known::Any, Known::Of))
        .collect();
    let tests = Tests { krate };
    tests.truth(tests.call(item, &args, 0)?)
}

/// The tests of a program.
struct Tests<'a> {
    /// The program.
    krate: &'a Crate,
}

impl Tests<'_> {
    /// What `expr` of `body` is known to give; `None` when it does something
    /// else than look at values.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "recogniser: any other expression may do something else than look at values"
    )]
    fn expr(
        &self,
        body: &Body,
        expr: ExprId,
        locals: &HashMap<LocalId, Known>,
        depth: usize,
    ) -> Option<Known> {
        let node = body.exprs.get(expr.0 as usize)?;
        let of = |part: ExprId| self.expr(body, part, locals, depth);
        Some(match &node.kind {
            ExprKind::Literal(Literal::Bool(value)) => Known::Truth(*value),
            ExprKind::Literal(Literal::Undefined) => Known::Undefined,
            ExprKind::Literal(_) => Known::Of(node.ty),
            ExprKind::Local(local) => locals.get(local).copied()?,
            ExprKind::TypeAssert { value } => of(*value)?,
            ExprKind::Field { receiver, field } => self.member(of(*receiver)?, *field)?,
            ExprKind::UnaryOp {
                op: UnaryOp::Not,
                operand,
            } => self
                .truth(of(*operand)?)
                .map_or(Known::Any, |truth| Known::Truth(!truth)),
            ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToBool,
                operand,
            } => self.truth(of(*operand)?).map_or(Known::Any, Known::Truth),
            ExprKind::BinOp {
                op: op @ (BinOp::And | BinOp::Or),
                lhs,
                rhs,
            } => self.either(*op == BinOp::Or, of(*lhs)?, of(*rhs)?),
            ExprKind::UnknownIs { value, kind } => self
                .is_kind(of(*value)?, *kind)
                .map_or(Known::Any, Known::Truth),
            ExprKind::Call { callee, args } => {
                let ExprKind::Item(item, _) = body.exprs.get(callee.0 as usize)?.kind else {
                    return None;
                };
                let args = args
                    .iter()
                    .map(|arg| of(*arg))
                    .collect::<Option<Vec<_>>>()?;
                self.call(item, &args, depth)?
            }
            ExprKind::Conditional {
                cond,
                then_expr,
                else_expr,
            } => self.conditional((body, *cond), [*then_expr, *else_expr], locals, depth)?,
            ExprKind::Block(block) => self.sequence(body, *block, locals, depth)?,
            _ => return None,
        })
    }

    /// `cond ? taken : other`. Where the condition is the truth of a local and a
    /// branch is that local, the branch is as the condition says: so is `value`
    /// in `value ? value.call : value`.
    fn conditional(
        &self,
        (body, cond): (&Body, ExprId),
        branches: [ExprId; 2],
        locals: &HashMap<LocalId, Known>,
        depth: usize,
    ) -> Option<Known> {
        let [taken, other] = branches;
        if let Some(truth) = self.truth(self.expr(body, cond, locals, depth)?) {
            return self.expr(body, if truth { taken } else { other }, locals, depth);
        }
        let tested = truth_tested(body, cond);
        let way = |branch: ExprId, truth: bool| {
            let known = self.expr(body, branch, locals, depth)?;
            let is_tested = tested.is_some() && local_of(body, branch) == tested;
            Some(if is_tested {
                Some(truth)
            } else {
                self.truth(known)
            })
        };
        let (taken, other) = (way(taken, true)?, way(other, false)?);
        Some(match taken {
            Some(truth) if taken == other => Known::Truth(truth),
            _ => Known::Any,
        })
    }

    /// The value of a block that only names values before its last one.
    fn sequence(
        &self,
        body: &Body,
        block: BlockId,
        locals: &HashMap<LocalId, Known>,
        depth: usize,
    ) -> Option<Known> {
        let block = body.blocks.get(block.0 as usize)?;
        let mut locals = locals.clone();
        for stmt in &block.stmts {
            let (local, value) = binding(body, body.stmts.get(stmt.0 as usize)?)?;
            let value = self.expr(body, value, &locals, depth)?;
            locals.insert(local, value);
        }
        self.expr(body, block.tail?, &locals, depth)
    }

    /// `lhs || rhs`, or `lhs && rhs`: one of the two, by the truth of the first.
    fn either(&self, is_or: bool, lhs: Known, rhs: Known) -> Known {
        match self.truth(lhs) {
            Some(truth) if truth == is_or => lhs,
            Some(_) => rhs,
            // The first is taken where it is as the operator asks.
            None if self.truth(rhs) == Some(is_or) => Known::Truth(is_or),
            None => Known::Any,
        }
    }

    /// What a call of the function `item` gives.
    fn call(&self, item: ItemId, args: &[Known], depth: usize) -> Option<Known> {
        let Some(Item::Function(function)) = self.krate.items.get(item.0 as usize) else {
            return None;
        };
        let body = self.krate.bodies.get(function.body?.0 as usize)?;
        let is_plain = matches!(function.owner, FunctionOwner::Module)
            && !function.is_async
            && function.rest.is_none()
            && !body.is_generator()
            && body.async_state_machine().is_none();
        if depth >= MAX_DEPTH || !is_plain || args.len() > function.params.len() {
            return None;
        }
        let given = args
            .iter()
            .copied()
            .chain(std::iter::repeat(Known::Undefined));
        let mut locals = function
            .params
            .iter()
            .map(|param| param.local)
            .zip(given)
            .collect();
        let outcome = self.block(body, body.root, &mut locals, depth + 1)?;
        Some(match (outcome.truthy, outcome.falsy || outcome.goes_on) {
            (true, false) => Known::Truth(true),
            (false, true) => Known::Truth(false),
            _ => Known::Any,
        })
    }

    /// What the statements of `block` may come to.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "recogniser: any other statement may do something else than test values"
    )]
    fn block(
        &self,
        body: &Body,
        block: BlockId,
        locals: &mut HashMap<LocalId, Known>,
        depth: usize,
    ) -> Option<Outcome> {
        let block = body.blocks.get(block.0 as usize)?;
        if block.tail.is_some() {
            return None;
        }
        let mut outcome = Outcome {
            goes_on: true,
            ..Outcome::default()
        };
        for stmt in &block.stmts {
            if !outcome.goes_on {
                break;
            }
            let next = match body.stmts.get(stmt.0 as usize)? {
                stmt @ Stmt::Let { .. } => {
                    let (local, value) = binding(body, stmt)?;
                    let value = self.expr(body, value, locals, depth)?;
                    locals.insert(local, value);
                    continue;
                }
                Stmt::Return(value) => {
                    let value = value.map_or(Some(Known::Undefined), |value| {
                        self.expr(body, value, locals, depth)
                    })?;
                    let truth = self.truth(value);
                    Outcome {
                        truthy: truth != Some(false),
                        falsy: truth != Some(true),
                        goes_on: false,
                    }
                }
                Stmt::If {
                    cond,
                    then_block,
                    else_block,
                } => {
                    let truth = self.truth(self.expr(body, *cond, locals, depth)?);
                    let then = (truth != Some(false)).then_some(Some(*then_block));
                    let otherwise = (truth != Some(true)).then_some(*else_block);
                    let mut either = Outcome::default();
                    for taken in [then, otherwise].into_iter().flatten() {
                        either = either.or(match taken {
                            Some(taken) => self.block(body, taken, &mut locals.clone(), depth)?,
                            None => Outcome {
                                goes_on: true,
                                ..Outcome::default()
                            },
                        });
                    }
                    either
                }
                _ => return None,
            };
            outcome = Outcome {
                goes_on: false,
                ..outcome
            }
            .or(next);
        }
        Some(outcome)
    }

    /// The type behind `ty`.
    fn kind(&self, ty: TypeId) -> Option<&Type> {
        self.krate.types.get(ty)
    }

    /// Whether `value` is truthy.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other type may be falsy, or is not known by its type"
    )]
    fn truth(&self, value: Known) -> Option<bool> {
        match value {
            Known::Truth(truth) => Some(truth),
            Known::Undefined => Some(false),
            Known::Function => Some(true),
            Known::Any => None,
            // `undefined` is falsy.
            Known::OrMissing(ty) => self.truth(Known::Of(ty)).filter(|truth| !truth),
            Known::Of(ty) => match self.kind(ty)? {
                Type::None(_) => Some(false),
                Type::List(_)
                | Type::Tuple(_)
                | Type::Set(_)
                | Type::JsMap(..)
                | Type::Future(_)
                | Type::Function(_)
                | Type::Symbol => Some(true),
                _ => None,
            },
        }
    }

    /// The property `field` of `value`. `None` when reading it may throw or run
    /// code.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other type may run code when it is read, or holds what the program put there"
    )]
    fn member(&self, value: Known, field: Symbol) -> Option<Known> {
        let name = self.krate.symbols.source(field)?;
        let is_inherited = OBJECT_MEMBERS.contains(&name);
        let own: &[&str] = match value {
            Known::Function => return Some(function_member(name)),
            Known::Of(ty) => match self.kind(ty)? {
                Type::Function(_) => return Some(function_member(name)),
                Type::Future(_) => &["then", "catch", "finally"],
                Type::Float => &["toExponential", "toFixed", "toPrecision"],
                Type::Bool => &[],
                Type::String => return Some(Self::string_member(name)),
                _ => return None,
            },
            Known::Truth(_) | Known::Undefined | Known::OrMissing(_) | Known::Any => return None,
        };
        Some(if own.contains(&name) || is_inherited {
            Known::Function
        } else if name.starts_with("__") {
            // `__proto__`, `__defineGetter__` and the like.
            Known::Any
        } else {
            Known::Undefined
        })
    }

    /// The property `name` of a string: its characters and its length differ,
    /// and what it inherits is a function.
    fn string_member(name: &str) -> Known {
        if STRING_MEMBERS.contains(&name) || OBJECT_MEMBERS.contains(&name) {
            Known::Function
        } else if name == "length"
            || name.starts_with("__")
            || name.starts_with(|first: char| first.is_ascii_digit())
        {
            Known::Any
        } else {
            Known::Undefined
        }
    }

    /// Whether the runtime kind of `value` is `kind`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other type has values of more than one runtime kind, or an open one"
    )]
    fn is_kind(&self, value: Known, kind: UnknownKind) -> Option<bool> {
        let found = match value {
            Known::Undefined => UnknownKind::Undefined,
            Known::Function => UnknownKind::Function,
            Known::Truth(_) | Known::Any => return None,
            // `undefined` is of its own kind alone.
            Known::OrMissing(ty) => {
                let is_own = matches!(kind, UnknownKind::Undefined);
                return (self.is_kind(Known::Of(ty), kind)).filter(|found| !found && !is_own);
            }
            Known::Of(ty) => match self.kind(ty)? {
                Type::Float => UnknownKind::Number,
                Type::Bool => UnknownKind::Bool,
                Type::String => UnknownKind::String,
                Type::BigInt => UnknownKind::BigInt,
                Type::Symbol => UnknownKind::Symbol,
                Type::Function(_) => UnknownKind::Function,
                _ => return None,
            },
        };
        Some(found == kind)
    }
}

/// The local `stmt` declares, and the value it takes.
fn binding(body: &Body, stmt: &Stmt) -> Option<(LocalId, ExprId)> {
    let Stmt::Let {
        pat,
        value: Some(value),
        ..
    } = stmt
    else {
        return None;
    };
    match body.patterns.get(pat.0 as usize)? {
        Pattern::Binding(local) => Some((*local, *value)),
        Pattern::Tuple(_) => None,
    }
}

/// The local `expr` reads.
fn local_of(body: &Body, expr: ExprId) -> Option<LocalId> {
    if let ExprKind::Local(local) = body.exprs.get(expr.0 as usize)?.kind {
        Some(local)
    } else {
        None
    }
}

/// The local whose truth the condition `cond` is.
fn truth_tested(body: &Body, cond: ExprId) -> Option<LocalId> {
    if let ExprKind::PrimitiveCast {
        op: PrimitiveCastOp::ToBool,
        operand,
    } = body.exprs.get(cond.0 as usize)?.kind
    {
        local_of(body, operand)
    } else {
        local_of(body, cond)
    }
}

/// The property `name` of a function. One it does not inherit may have been
/// given to it.
fn function_member(name: &str) -> Known {
    if OBJECT_MEMBERS.contains(&name) || matches!(name, "apply" | "bind" | "call") {
        Known::Function
    } else {
        Known::Any
    }
}
