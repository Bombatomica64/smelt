//! Removes a branch whose test has one possible answer.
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
//! Python bodies are left alone: an empty list, and an instance with `__bool__`,
//! can be false there.
//!
//! # The test itself
//!
//! The temporaries that computed a settled test have no other reader and go with
//! it: every form `truth` looks through only reads its operands, so dropping it
//! drops no effect. The exit test of an infinite loop stays, with its operands
//! ([`crate::reachability::settle_body`]).

use std::collections::{HashMap, HashSet};

use smelt_hir::{
    BinOp, Language, PrimitiveCastOp, Type, TypeId, TypeInterner, UnaryOp, UnknownKind,
};

use super::Pass;
use crate::definite_assignment::yield_edges;
use crate::reachability::settle_body;
use crate::{Body, Constant, LocalId, Mir, MirBodyMut, Operand, Rvalue, Statement, Terminator};

/// See the module docs.
#[derive(Debug, Default)]
pub struct DecidedBranch;

impl Pass for DecidedBranch {
    fn run(&self, mir: &mut Mir) -> bool {
        let types = &mir.types;
        let functions = mir
            .functions
            .iter_mut()
            .filter(|function| function.language == Language::TypeScript)
            .map(crate::MirFunction::as_mir_body_mut);
        let closures = mir
            .closures
            .iter_mut()
            .filter(|closure| closure.language == Language::TypeScript)
            .map(crate::MirClosure::as_mir_body_mut);
        let mut changed = false;
        for mut body in functions.chain(closures) {
            changed |= run_body(&mut body, types);
        }
        changed
    }
}

/// Settles the decided branches of one body. Returns whether there were any.
fn run_body(body: &mut MirBodyMut<'_>, types: &TypeInterner) -> bool {
    let mut decided = HashMap::new();
    let mut tested = Vec::new();
    {
        let view = Body {
            locals: body.locals,
            blocks: body.blocks,
        };
        let tests = Tests::of(view, types);
        for block in view.blocks {
            if let Some(Terminator::Switch { cond, .. }) = &block.terminator
                && let Some(holds) = tests.truth(cond)
            {
                decided.insert(block.id, holds);
                tested.extend(cond.local().map(|local| (block.id, local)));
            }
        }
    }
    if decided.is_empty()
        || !settle_body(body.blocks, body.entry, |at, _| decided.get(&at).copied())
    {
        return false;
    }
    let mut unread: Vec<LocalId> = tested
        .into_iter()
        .filter(|(at, _)| {
            body.blocks
                .get(at.index())
                .is_some_and(|block| matches!(block.terminator, Some(Terminator::Goto(_))))
        })
        .map(|(_, local)| local)
        .collect();
    while let Some(local) = unread.pop() {
        drop_test(&mut unread, body.locals, body.blocks, local);
    }
    true
}

/// Removes the one assignment of the temporary `local` if it computed part of a
/// test and nothing reads it now, and queues what it read in `unread`.
fn drop_test(
    unread: &mut Vec<LocalId>,
    locals: &[crate::LocalDecl],
    blocks: &mut [crate::BasicBlock],
    local: LocalId,
) {
    let view = Body { locals, blocks };
    if !view.is_temp(local) || view.assignment_count(local) != 1 || view.read_count(local) != 0 {
        return;
    }
    for block in blocks {
        let found = block
            .statements
            .iter()
            .position(|statement| statement.defs() == Some(local));
        let Some(position) = found else { continue };
        let is_test = matches!(
            block.statements.get(position),
            Some(Statement::Assign { value, .. }) if only_tests(value)
        );
        if is_test {
            block
                .statements
                .remove(position)
                .read_locals(|read| unread.push(read));
        }
        return;
    }
}

/// Whether `value` is one of the forms [`Tests::truth`] looks through, on
/// values already read. Each only reads its operands: it cannot throw, allocate
/// or run source code. An operand that reads a field or an element can, when a
/// getter answers it.
fn only_tests(value: &Rvalue) -> bool {
    let mut read_already = true;
    value.reads(|operand| {
        read_already &= matches!(operand, Operand::Const(_)) || operand.local().is_some();
    });
    let looked_through = matches!(
        value,
        Rvalue::Use(_)
            | Rvalue::UnknownIs { .. }
            | Rvalue::Len { .. }
            | Rvalue::Unary {
                op: UnaryOp::Not,
                ..
            }
            | Rvalue::PrimitiveCast {
                op: PrimitiveCastOp::ToBool,
                ..
            }
    ) || matches!(value, Rvalue::Binary { op, .. } if equality(*op).is_some());
    read_already && looked_through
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
                yields
                    .filter_map(|(_, defines)| defines)
                    .chain(ends.filter_map(|edge| edge.defines))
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

    /// Whether `operand` is truthy, where that is the same on every run.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "single-shape recogniser: any other form decides nothing"
    )]
    fn truth(&self, operand: &Operand) -> Option<bool> {
        if let Operand::Const(constant) = operand {
            return match constant {
                Constant::Bool(value) => Some(*value),
                Constant::Undefined | Constant::None => Some(false),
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
                    matches!(absent, Operand::Const(Constant::Undefined | Constant::None))
                        && self.is_present(present)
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
