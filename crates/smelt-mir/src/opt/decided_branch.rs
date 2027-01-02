//! Removes a branch whose test has one possible answer, or whose answers do the
//! same.
//!
//! ```ts
//! function first(xs: string[]): string[] {
//!   if (!xs) return [];                // an array is never falsy
//!   if (xs.length == null) return [];  // a length is never absent
//!   return xs.slice(0, 1);
//! }
//! ```
//!
//! A hand-written port has neither test: `xs` is a list, which has no missing
//! case. Lowering already settles a branch on a literal
//! ([`crate::reachability::settle_literal_branches`]); this pass settles the ones
//! whose answer follows from the value tested.
//!
//! # What decides a test
//!
//! [`Tests::truth`] answers from two facts and nothing else:
//!
//! * **The value's Rust type holds only objects** ([`is_object`]): a list, a
//!   map, a function, a class instance. JavaScript has no falsy object, and the
//!   emitter answers `true` for the same types (`emitter::truthiness`), so the
//!   branch removed is one the program never took.
//! * **The value was just made** ([`Tests::is_present`]): a length, or an object
//!   erased to `unknown`. It is neither `null` nor `undefined`.
//!
//! What does *not* decide a test, though the static type suggests it:
//!
//! * a `number` compared with `undefined`: it can be the hole an array read past
//!   its end gives, a NaN, so only a length is known present;
//! * a value read from a list, a field or an assertion, compared with `null` or
//!   `undefined`: the type is a claim about it, not a check;
//! * a tag test on an optional: `unknown_is Null` is `is_none()`, which holds for
//!   `undefined` too, so nothing here answers it.
//!
//! Python bodies ask these tests: an empty list, and an instance with `__bool__`,
//! can be false there.
//!
//! # What makes a test pointless
//!
//! Both arms reach the same block through blocks that do nothing
//! ([`Tests::is_pointless`]): `if (c) { n = 1 } else { n = 2 }` once nothing
//! reads `n`. Asking whether a JavaScript value is truthy runs no source code;
//! in Python only a `bool` is sure not to.
//!
//! The temporaries that computed a settled test have no other reader;
//! [`super::MoveOnLastUse`] drops the ones whose computation does nothing else.

use std::collections::{HashMap, HashSet};

use smelt_hir::{
    BinOp, Language, PrimitiveCastOp, Type, TypeId, TypeInterner, UnaryOp, UnknownKind,
};

use super::Pass;
use crate::definite_assignment::yield_edges;
use crate::reachability::settle_body;
use crate::{
    BlockId, Body, Constant, LocalId, LocalInit, Mir, MirBodyMut, Operand, Rvalue, Statement,
    Terminator,
};

/// See the module docs.
#[derive(Debug, Default)]
pub struct DecidedBranch;

impl Pass for DecidedBranch {
    fn run(&self, mir: &mut Mir) -> bool {
        let types = &mir.types;
        let functions = mir
            .functions
            .iter_mut()
            .map(|function| (function.language, function.as_mir_body_mut()));
        let closures = mir
            .closures
            .iter_mut()
            .map(|closure| (closure.language, closure.as_mir_body_mut()));
        let mut changed = false;
        for (language, body) in functions.chain(closures) {
            changed |= run_body(body, types, language);
        }
        changed
    }
}

/// Settles the decided branches of one body. Returns whether there were any.
fn run_body(body: MirBodyMut<'_>, types: &TypeInterner, language: Language) -> bool {
    let MirBodyMut {
        locals,
        blocks,
        entry,
        ..
    } = body;
    let decided: HashMap<BlockId, bool> = {
        let tests = Tests::of(Body { locals, blocks }, types);
        blocks
            .iter()
            .filter_map(|block| match &block.terminator {
                Some(Terminator::Switch {
                    cond,
                    then_block,
                    else_block,
                }) => {
                    let javascript = language == Language::TypeScript;
                    let answer = if tests.is_pointless(cond, [*then_block, *else_block], javascript)
                    {
                        true
                    } else if javascript {
                        tests.truth(cond)?
                    } else {
                        return None;
                    };
                    Some((block.id, answer))
                }
                _ => None,
            })
            .collect()
    };
    !decided.is_empty() && settle_body(blocks, entry, |at, _| decided.get(&at).copied())
}

/// Whether `op` is an equality (`Some(true)`) or an inequality (`Some(false)`)
/// that no operand's own code takes part in.
const fn equality(op: BinOp) -> Option<bool> {
    if matches!(op, BinOp::Eq | BinOp::StrictEq | BinOp::JsStrictEq) {
        Some(true)
    } else if matches!(op, BinOp::NotEq | BinOp::StrictNotEq | BinOp::JsStrictNotEq) {
        Some(false)
    } else {
        None
    }
}

/// Whether every value of type `ty` is a JavaScript object, and so neither
/// falsy nor absent.
fn is_object(types: &TypeInterner, ty: TypeId) -> bool {
    match types.get(ty) {
        Some(Type::Mapped(base)) => is_object(types, *base),
        Some(
            Type::Class { .. }
            | Type::Function(_)
            | Type::List(_)
            | Type::Tuple(_)
            | Type::Dict(_, _)
            | Type::JsMap(_, _)
            | Type::Set(_)
            | Type::Future(_),
        ) => true,
        _ => false,
    }
}

/// How each temporary assigned once gets its value, in one body.
struct Tests<'a> {
    /// The body.
    body: Body<'a>,
    /// The type table.
    types: &'a TypeInterner,
    /// The one assignment of each temporary that has one.
    values: HashMap<LocalId, &'a Rvalue>,
}

impl<'a> Tests<'a> {
    /// Indexes the temporaries of `body`. A temporary is no source binding, so
    /// no closure writes it, and one assigned once has that value wherever it
    /// is read.
    fn of(body: Body<'a>, types: &'a TypeInterner) -> Self {
        let counts = body.assignment_counts();
        // The locals an edge writes: a call's result, a caught error.
        let edge_written: HashSet<LocalId> = body
            .blocks
            .iter()
            .flat_map(|block| {
                let yields = block.statements.iter().flat_map(yield_edges);
                let ends = block.terminator.iter().flat_map(Terminator::edges);
                yields.chain(ends).filter_map(|edge| edge.defines)
            })
            .collect();
        let values = body
            .blocks
            .iter()
            .flat_map(|block| &block.statements)
            .filter_map(|statement| {
                let Statement::Assign { dest, value } = statement else {
                    return None;
                };
                Some((*dest, value))
            })
            .filter(|(dest, _)| {
                body.is_temp(*dest) && counts.get(dest) == Some(&1) && !edge_written.contains(dest)
            })
            .collect();
        Self {
            body,
            types,
            values,
        }
    }

    /// Whether both `arms` of a test of `cond` reach the same block without
    /// doing anything, and asking runs no source code and cannot throw.
    fn is_pointless(&self, cond: &Operand, arms: [BlockId; 2], javascript: bool) -> bool {
        let [then_end, else_end] = arms.map(|arm| self.first_that_does_something(arm));
        let asks_nothing = match cond {
            Operand::Const(_) => true,
            Operand::Copy(_) | Operand::Move(_) => cond
                .local()
                .and_then(|local| self.body.local_decl(local))
                .is_some_and(|decl| {
                    matches!(decl.init, LocalInit::Definite)
                        && (javascript || self.types.get(decl.ty) == Some(&Type::Bool))
                }),
        };
        asks_nothing && then_end == else_end
    }

    /// The block control reaches from `from` past the empty blocks that only
    /// jump on.
    fn first_that_does_something(&self, from: BlockId) -> BlockId {
        let mut at = from;
        for _ in self.body.blocks {
            let next = self.body.blocks.iter().find(|block| block.id == at);
            match next.map(|block| (block.statements.as_slice(), &block.terminator)) {
                Some(([], Some(Terminator::Goto(target)))) => at = *target,
                _ => break,
            }
        }
        at
    }

    /// Whether `operand` is truthy, where that is the same on every run.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "single-shape recogniser: any other form decides nothing"
    )]
    fn truth(&self, operand: &Operand) -> Option<bool> {
        if let Operand::Const(constant) = operand {
            return match constant {
                Constant::Bool(value) => Some(*value),
                Constant::Undefined | Constant::None | Constant::Declined => Some(false),
                _ => None,
            };
        }
        let local = operand.local()?;
        if is_object(self.types, self.body.local_decl(local)?.ty) {
            return Some(true);
        }
        match self.values.get(&local)? {
            Rvalue::Use(source) => self.truth(source),
            Rvalue::Unary {
                op: UnaryOp::Not,
                operand: negated,
            } => self.truth(negated).map(|holds| !holds),
            Rvalue::PrimitiveCast {
                op: PrimitiveCastOp::ToBool,
                operand: tested,
            } => self.truth(tested),
            Rvalue::Binary { op, lhs, rhs } => {
                let equal = equality(*op)?;
                let absent_and_present = |absent: &Operand, present: &Operand| {
                    matches!(
                        absent,
                        Operand::Const(Constant::Undefined | Constant::None | Constant::Declined)
                    ) && self.is_present(present)
                };
                (absent_and_present(lhs, rhs) || absent_and_present(rhs, lhs)).then_some(!equal)
            }
            Rvalue::UnknownIs {
                value,
                kind: UnknownKind::Null | UnknownKind::Undefined,
            } => self.is_present(value).then_some(false),
            _ => None,
        }
    }

    /// Whether `operand` is a value just made that is neither `null` nor
    /// `undefined`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "single-shape recogniser: any other form decides nothing"
    )]
    fn is_present(&self, operand: &Operand) -> bool {
        let Some(local) = operand.local() else {
            return false;
        };
        let Some(value) = self.values.get(&local) else {
            return false;
        };
        match value {
            Rvalue::Len { .. } | Rvalue::Dict(_) | Rvalue::List(_) | Rvalue::Closure { .. } => true,
            Rvalue::Use(source) => self.is_present(source),
            Rvalue::UnknownCast {
                value: erased,
                target,
            } => self.types.get(*target) == Some(&Type::Unknown) && self.is_present(erased),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests;
