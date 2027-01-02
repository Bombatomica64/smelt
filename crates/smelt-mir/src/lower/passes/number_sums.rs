//! Sums of numbers that the program needs as numbers.
//!
//! ```ts
//! counts.set(key, (counts.get(key) ?? 0) + 1);
//! ```
//!
//! An object may hold another value where its type says `number`, and a text makes `+`
//! join. So lowering adds such a read as a value of no type, and what the program does
//! with the sum says whether a text will do ([`super::wide_reads`]). Where it asks for a
//! number, as the map does above, there is no text to keep: the read that finds one
//! throws, and the sum is one of two numbers.

use std::collections::{HashMap, HashSet};

use smelt_hir::{BinOp, PrimitiveCastOp, Type, TypeId, type_normalize::peel_optional};

use crate::int_bools::operand_ty;
use crate::{
    BasicBlock, BodyOwner, Callee, Constant, LocalDecl, LocalId, Mir, MirBody, Operand, Rvalue,
    Statement, Terminator,
};

use super::super::LoweringFacts;
use super::wide_reads::body_mut;

/// What the temporaries of some sums hold once they are numbers.
type Numbers = HashMap<LocalId, Rvalue>;

/// Adds as numbers the sums whose value the program still checks to be one.
pub(in crate::lower) fn add_as_numbers(mir: &mut Mir, facts: &LoweringFacts) {
    let mut found: Vec<(BodyOwner, Numbers, TypeId)> = Vec::new();
    for (owner, reads) in &facts.reads {
        let Some(body) = mir.body(*owner).filter(|_| !reads.narrowed.is_empty()) else {
            continue;
        };
        let Some(number) = mir.types.lookup(&Type::Float) else {
            return;
        };
        let sums = Sums {
            mir,
            body,
            made: made_once(body),
        };
        let mut numbers = Numbers::new();
        for (checked, _) in &reads.narrowed {
            if let Some(Rvalue::ClaimedRead { value, target, .. }) = claim_of(body, *checked)
                && *target == number
                && let Some(added) = sums.as_numbers(value)
            {
                numbers.extend(added);
                numbers.insert(*checked, Rvalue::Use(value.clone()));
            }
        }
        if !numbers.is_empty() {
            found.push((*owner, numbers, number));
        }
    }
    for (owner, numbers, number) in found {
        if let Some((locals, blocks)) = body_mut(mir, owner) {
            write(locals, blocks, &numbers, number);
        }
    }
}

/// What each temporary of `body` that is made by one statement and read once holds.
fn made_once(body: MirBody<'_>) -> HashMap<LocalId, &Rvalue> {
    let single: HashSet<LocalId> = body.view().single_use_temps();
    body.blocks
        .iter()
        .flat_map(|block| &block.statements)
        .filter_map(|statement| statement.assigned_local().zip(statement.value()))
        .filter(|(local, _)| single.contains(local))
        .collect()
}

/// The operation that fills `local`, by a statement or, inside a `try`, by a call.
fn claim_of(body: MirBody<'_>, local: LocalId) -> Option<&Rvalue> {
    body.blocks.iter().find_map(|block| {
        let called = match &block.terminator {
            Some(Terminator::Call {
                callee: Callee::Op(operation, _),
                dest,
                ..
            }) => Some((*dest, &**operation)),
            _ => None,
        };
        block
            .statements
            .iter()
            .filter_map(|statement| statement.assigned_local().zip(statement.value()))
            .chain(called)
            .find_map(|(dest, value)| (dest == local).then_some(value))
    })
}

/// The sums of one body.
struct Sums<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// The body.
    body: MirBody<'mir>,
    /// Its temporaries that are made once and read once.
    made: HashMap<LocalId, &'mir Rvalue>,
}

impl Sums<'_> {
    /// How to make `value`, a sum of numbers held without their type, as a number.
    fn as_numbers(&self, value: &Operand) -> Option<Numbers> {
        let local = value.local()?;
        let (sides, kept) = match self.made.get(&local)? {
            sum @ Rvalue::Binary {
                op: BinOp::Add,
                lhs,
                rhs,
            } => ([Some(lhs), Some(rhs)], (*sum).clone()),
            Rvalue::UnknownCast { value: held, .. } => {
                let ty = operand_ty(self.mir, self.body, held)?;
                if self.is_number(peel_optional(&self.mir.types, ty).0) {
                    return Some(Numbers::from([(local, self.number_of(held, ty))]));
                }
                ([Some(held), None], Rvalue::Use(held.clone()))
            }
            _ => return None,
        };
        let mut numbers = Numbers::from([(local, kept)]);
        let sides = sides.into_iter().flatten();
        for side in sides.filter(|side| !matches!(side, Operand::Const(Constant::Float(_)))) {
            let ty = operand_ty(self.mir, self.body, side)?;
            if !self.is_number(ty) {
                numbers.extend(self.as_numbers(side)?);
            }
        }
        Some(numbers)
    }

    /// Whether `ty` is the type of a number.
    fn is_number(&self, ty: TypeId) -> bool {
        self.mir.types.get(ty) == Some(&Type::Float)
    }

    /// The number that `held`, of the type `ty`, is, or `NaN` where it is absent.
    fn number_of(&self, held: &Operand, ty: TypeId) -> Rvalue {
        if self.is_number(ty) {
            Rvalue::Use(held.clone())
        } else {
            Rvalue::PrimitiveCast {
                op: PrimitiveCastOp::ToJsNumber,
                operand: held.clone(),
            }
        }
    }
}

/// Makes each of `numbers` as it says, as a `number`.
fn write(locals: &mut [LocalDecl], blocks: &mut [BasicBlock], numbers: &Numbers, number: TypeId) {
    for local in numbers.keys() {
        if let Some(decl) = locals.get_mut(local.index()) {
            decl.ty = number;
        }
    }
    for block in blocks {
        for statement in &mut block.statements {
            if let Statement::Assign { dest, value } = statement
                && let Some(made) = numbers.get(dest)
            {
                *value = made.clone();
            }
        }
        // The check of a sum inside a `try` was a call, for its throw.
        if let Some(Terminator::Call { dest, target, .. }) = &block.terminator
            && let Some(made) = numbers.get(dest)
        {
            let next = Terminator::Goto(*target);
            block.statements.push(Statement::Assign {
                dest: *dest,
                value: made.clone(),
            });
            block.terminator = Some(next);
        }
    }
}
