//! Which temporaries only name a field for the operation after them.
//!
//! `this.items.push(x)` lowers to a read of the field into a temporary and a
//! push through it:
//!
//! ```text
//! %2 = copy %0.items
//! %3 = list_push move %2, x
//! ```
//!
//! A hand port writes `self.items.push(x)`: it names the field, it does not
//! make a second handle on the array first. This module says for which
//! temporaries that is the same program, so that codegen writes the field
//! wherever the temporary is read, and no statement for the temporary.
//!
//! # The rule
//!
//! Moving the read of the field to the place of its use changes nothing when
//! the field still holds the same value there, and codegen holds a borrow of
//! the object's cell for the whole statement that uses it, so nothing in that
//! statement may write the object either. Both hold when
//!
//! - the temporary is assigned once and read once, later in the same block;
//! - no statement from the read to the use stores into a field or an element,
//!   changes a value in place, or runs source code, and none assigns or moves
//!   the local the field is read from;
//! - the statement that uses it runs no source code, and writes nothing but
//!   the list the temporary names. A list has a cell of its own, so writing it
//!   under a borrow of the object is no conflict. A record does not have to:
//!   it may be a view of the very object.
//!
//! Source code runs where a function is called, but also where a value is
//! converted (`toString`, `valueOf`) and where a member is a getter. So a
//! statement is [quiet](Names::is_quiet) only if it is one of a few plain
//! operations on values that have none of these. Everything else keeps the
//! temporary, which is always correct: the handle it holds is what keeps the
//! array the program read alive when the field is given another.
//!
//! A field of a field (`this.other.items.push(x)`) needs no rule of its own:
//! the statement that uses the first temporary is the read into the second,
//! and the ranges of the two meet there. Only the local at the root has to
//! stay the same through both.

use std::collections::HashMap;

use smelt_hir::{Symbol, Type, TypeId};

use crate::int_bools::operand_ty;
use crate::program_code::ProgramCode;
use crate::{
    BodyOwner, LocalId, Mir, MirBody, Operand, Place, Read, Rvalue, Statement, Terminator,
};

/// The field a temporary names: the local it is read from, and the member.
pub type NamedField = (LocalId, Symbol);

/// The temporaries of one body that only name a field, each with the field.
pub type BodyNames = HashMap<LocalId, NamedField>;

/// The temporaries of a program that only name a field; see the module docs.
#[derive(Debug, Clone, Default)]
pub struct FieldNames {
    /// Per body, each such temporary with its field.
    names: HashMap<BodyOwner, BodyNames>,
}

impl FieldNames {
    /// Find them in every function and closure of `mir`.
    #[must_use]
    pub fn compute(mir: &Mir) -> Self {
        let code = ProgramCode::of(mir);
        let names = mir
            .bodies()
            .filter_map(|body| {
                let found = Names {
                    mir,
                    body,
                    code: &code,
                }
                .collect();
                (!found.is_empty()).then_some((body.owner, found))
            })
            .collect();
        Self { names }
    }

    /// The temporaries of `body` that only name a field, each with the field.
    #[must_use]
    pub fn of(&self, body: BodyOwner) -> Option<&BodyNames> {
        self.names.get(&body)
    }
}

/// What a statement does with the value a temporary holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Use {
    /// Looks at it, or through it.
    Reads,
    /// Changes the list it is, in place.
    WritesList,
}

/// The analysis of one body.
struct Names<'a> {
    /// The program.
    mir: &'a Mir,
    /// The body.
    body: MirBody<'a>,
    /// What an operation can run without naming it.
    code: &'a ProgramCode,
}

impl Names<'_> {
    /// Every temporary of the body that only names a field.
    fn collect(&self) -> BodyNames {
        let view = self.body.view();
        let single_use = view.single_use_temps();
        let mut found = BodyNames::new();
        for block in self.body.blocks {
            for (position, statement) in block.statements.iter().enumerate() {
                let Some((temp, field)) = field_read(statement) else {
                    continue;
                };
                if !single_use.contains(&temp) || self.reads_a_getter(statement) {
                    continue;
                }
                // The temporary it is read from may itself name a field.
                let mut root = field.0;
                while let Some((outer, _)) = found.get(&root) {
                    root = *outer;
                }
                let later = block.statements.iter().skip(position.saturating_add(1));
                if self.only_named(temp, root, later, block.terminator.as_ref()) {
                    found.insert(temp, field);
                }
            }
        }
        found
    }

    /// Whether the one use of `temp`, read from a field reached from `root`, is
    /// among `later` or in `end`, may name the field instead, and nothing
    /// before it changes what the field holds.
    fn only_named<'b>(
        &self,
        temp: LocalId,
        root: LocalId,
        later: impl Iterator<Item = &'b Statement>,
        end: Option<&Terminator>,
    ) -> bool {
        for statement in later {
            if statement.defs() == Some(root) || moves(statement, root) {
                return false;
            }
            if statement.reads_local(temp) {
                return self.names_in(temp, statement);
            }
            if !self.is_quiet(statement) {
                return false;
            }
        }
        // The condition of a branch is read before the branch is taken, and a
        // function's result before its locals go. A closure may end in the
        // result itself, whose borrows would outlive them.
        let last = match (end, self.body.owner) {
            (Some(Terminator::Switch { cond, .. }), _) => cond,
            (Some(Terminator::Return(result)), BodyOwner::Function(_)) => result,
            _ => return false,
        };
        reads_through(last, temp) && self.is_plain(last)
    }

    /// Whether `statement`, which reads `temp`, may name the field instead.
    fn names_in(&self, temp: LocalId, statement: &Statement) -> bool {
        let used = match statement {
            // `this.items[i] = x`.
            Statement::AssignPlace {
                place: Place::Index { base, index, .. },
                value: Rvalue::Use(stored),
            } if *base == temp => {
                let item = self.item_of(temp);
                return item.is_some_and(|item_ty| self.fits(stored, item_ty))
                    && self.operand_is_quiet(stored)
                    && self.is_plain(index);
            }
            Statement::Assign { dest, value } => self.use_in(temp, *dest, value),
            Statement::AssignPlace { .. }
            | Statement::DictEntryUpdate { .. }
            | Statement::StorageLive(_) => None,
        };
        match used {
            Some(Use::Reads) => true,
            Some(Use::WritesList) => self.item_of(temp).is_some(),
            None => false,
        }
    }

    /// What `value`, which reads `temp` and goes to `dest`, does with it, or
    /// `None` where the temporary has to stay.
    fn use_in(&self, temp: LocalId, dest: LocalId, value: &Rvalue) -> Option<Use> {
        let is_temp = |operand: &Operand| operand.local() == Some(temp);
        // The operation runs no code whatever the collection holds.
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "an operation not named here keeps the temporary, which is always correct"
        )]
        let (receiver, used) = match value {
            Rvalue::Len { operand } => (operand, Use::Reads),
            Rvalue::ListSlice { list, start, end } => {
                if !start.iter().chain(end).all(|bound| self.is_plain(bound)) {
                    return None;
                }
                (list, Use::Reads)
            }
            Rvalue::ListCopy { list } => (list, Use::Reads),
            Rvalue::ListPop { list, .. } | Rvalue::ListShift { list } => (list, Use::WritesList),
            Rvalue::ListPush { list, item } => {
                let item_ty = self.item_of(temp)?;
                if !self.fits(item, item_ty) || !self.operand_is_quiet(item) {
                    return None;
                }
                (list, Use::WritesList)
            }
            // These compare: a value that is not plain may bring its own
            // comparison (`__eq__`, `__hash__`).
            Rvalue::ListContains { list, item } => {
                if !self.is_plain(item) || !self.item_of(temp).is_some_and(|ty| self.plain(ty)) {
                    return None;
                }
                (list, Use::Reads)
            }
            Rvalue::StringJoin { items, separator } => {
                if !self.is_plain(separator) || !self.item_of(temp).is_some_and(|ty| self.plain(ty))
                {
                    return None;
                }
                (items, Use::Reads)
            }
            Rvalue::SetContains { set, item } => {
                if !self.is_plain(item) {
                    return None;
                }
                (set, Use::Reads)
            }
            Rvalue::DictContainsKey { dict, key, .. }
            | Rvalue::DictGet {
                dict,
                key,
                default: None,
            } => {
                if !self.is_plain(key) || self.is_erased_record(temp) {
                    return None;
                }
                (dict, Use::Reads)
            }
            // A read through it: `this.other.count`, `this.items[i]`.
            _ => {
                let mut through = true;
                value.reads(|operand| {
                    if operand.reads_local(temp) {
                        through &= reads_through(operand, temp);
                    }
                });
                return (through && self.value_is_quiet(dest, value)).then_some(Use::Reads);
            }
        };
        is_temp(receiver).then_some(used)
    }

    /// Whether `statement` only computes a value: it runs no source code and
    /// changes nothing but the local it assigns.
    fn is_quiet(&self, statement: &Statement) -> bool {
        match statement {
            Statement::Assign { dest, value } => self.value_is_quiet(*dest, value),
            Statement::AssignPlace { .. }
            | Statement::DictEntryUpdate { .. }
            | Statement::StorageLive(_) => false,
        }
    }

    /// [`Self::is_quiet`] of a value that goes to `dest`: a read that converts
    /// nothing, or an operator on plain values.
    fn value_is_quiet(&self, dest: LocalId, value: &Rvalue) -> bool {
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "an operation not named here counts as one that may write"
        )]
        match value {
            Rvalue::Use(operand) => {
                self.operand_is_quiet(operand)
                    && self
                        .body
                        .local_decl(dest)
                        .is_some_and(|slot| self.fits(operand, slot.ty))
            }
            Rvalue::Binary { lhs, rhs, .. } => self.is_plain(lhs) && self.is_plain(rhs),
            Rvalue::Unary { operand, .. } => self.is_plain(operand),
            Rvalue::Len { operand } => self.operand_is_quiet(operand),
            _ => false,
        }
    }

    /// Whether reading `operand` runs no code, and reads a field where it reads a
    /// property: what a getter answers has no name of its own.
    fn operand_is_quiet(&self, operand: &Operand) -> bool {
        let scope = self.body.scope(&self.mir.types);
        operand.place().is_none_or(|place| {
            !self.code.key_runs_code(scope, place)
                && !self.code.getter_may_answer(scope, place)
                && match place {
                    Place::Index { index, .. } => self.is_plain(index),
                    Place::Local(_) | Place::Field { .. } | Place::Global { .. } => true,
                }
        })
    }

    /// Whether `operand` is read quietly and holds a plain value, which an
    /// operator converts and compares without source code.
    fn is_plain(&self, operand: &Operand) -> bool {
        self.operand_is_quiet(operand)
            && (matches!(operand, Operand::Const(_))
                || operand_ty(self.mir, self.body, operand).is_some_and(|ty| self.plain(ty)))
    }

    /// Whether `operand` goes into a slot of type `slot` as it is, or is plain:
    /// no conversion of it can read a member.
    fn fits(&self, operand: &Operand, slot: TypeId) -> bool {
        self.is_plain(operand) || operand_ty(self.mir, self.body, operand) == Some(slot)
    }

    /// Whether every value of type `ty` is a number, a string or a boolean, or
    /// absent.
    fn plain(&self, ty: TypeId) -> bool {
        let held = smelt_hir::type_normalize::peel_optional(&self.mir.types, ty).0;
        matches!(
            self.mir.types.get(held),
            Some(
                Type::Bool
                    | Type::Int
                    | Type::PyInt
                    | Type::Float
                    | Type::FixedInt(_)
                    | Type::BigInt
                    | Type::String
                    | Type::Variants(_)
                    | Type::PyStr
                    | Type::None(_)
            )
        )
    }

    /// The type of the elements of the list `local` holds.
    fn item_of(&self, local: LocalId) -> Option<TypeId> {
        match self.mir.types.get(self.body.local_decl(local)?.ty) {
            Some(Type::List(item)) => Some(*item),
            _ => None,
        }
    }

    /// Whether `local` holds a record of erased values, a member of which may
    /// be a getter.
    fn is_erased_record(&self, local: LocalId) -> bool {
        self.body.local_decl(local).is_none_or(|decl| {
            matches!(self.mir.types.get(decl.ty), Some(Type::Dict(_, value))
                if matches!(self.mir.types.get(*value), Some(Type::Unknown)))
        })
    }

    /// Whether `statement` reads a member that is a getter.
    fn reads_a_getter(&self, statement: &Statement) -> bool {
        let mut getter = false;
        statement.reads(|read| {
            if let Read::Operand(operand) = read {
                getter |= !self.operand_is_quiet(operand);
            }
        });
        getter
    }
}

/// The local and the field of `local = base.field`.
fn field_read(statement: &Statement) -> Option<(LocalId, NamedField)> {
    let Statement::Assign {
        dest,
        value: Rvalue::Use(operand),
    } = statement
    else {
        return None;
    };
    match operand.place()? {
        Place::Field { base, field } => Some((*dest, (*base, *field))),
        Place::Local(_) | Place::Index { .. } | Place::Global { .. } => None,
    }
}

/// Whether `statement` gives `local` away: after a move nothing can be read
/// through it.
fn moves(statement: &Statement, local: LocalId) -> bool {
    /// Whether `operand` is a move of `local`, or its index is.
    fn gives_away(operand: &Operand, local: LocalId) -> bool {
        match operand {
            Operand::Move(Place::Local(moved)) => *moved == local,
            Operand::Copy(Place::Index { index, .. })
            | Operand::Move(Place::Index { index, .. }) => gives_away(index, local),
            Operand::Copy(_) | Operand::Move(_) | Operand::Const(_) => false,
        }
    }
    let mut moved = false;
    statement.reads(|read| {
        if let Read::Operand(operand) = read {
            moved |= gives_away(operand, local);
        }
    });
    moved
}

/// Whether `operand` is a member or an element of what `local` holds.
fn reads_through(operand: &Operand, local: LocalId) -> bool {
    matches!(
        operand.place(),
        Some(Place::Field { base, .. } | Place::Index { base, .. }) if *base == local
    )
}

#[cfg(test)]
mod tests;
