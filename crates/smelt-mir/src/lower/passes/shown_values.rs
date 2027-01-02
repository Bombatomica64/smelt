//! Items read off a Python container that may hold one of another type, used
//! where any value will do.
//!
//! ```py
//! numbers = [1, 2]
//! anything: Any = numbers
//! anything.append("three")
//! for number in numbers:
//!     print(number)
//! ```
//!
//! `number` is an `int` by its type, and `"three"` is none, so a read at that
//! type raises. `print` never needed an `int`, though: `CPython` prints `three`.
//! So a variable that is only given such items, and whose every use takes any
//! value ([`super::wide_reads`] says which do), holds a dynamic value instead.
//! One use that needs the `int` keeps the type, and the read raises where a
//! `try` around it can catch it.
//!
//! Only in a program that can put a value of another type in a typed container
//! ([`crate::seen_at`]), and only off a container other code can reach.

use std::collections::{HashMap, HashSet};

use smelt_hir::{DictProjectionOp, Type, TypeId, TypeInterner};

use crate::{
    BasicBlock, BodyOwner, Callee, LocalDecl, LocalId, Mir, MirBody, Operand, Place, Rvalue,
    Statement, Terminator,
};

use super::list_checks::{RecordFields, private_lists, record_fields};
use super::wide_reads::{KeptValues, Records, accepted_reads, body_mut};

/// Gives the type of a dynamic value to each variable that only shows what it
/// read off a container.
pub(in crate::lower) fn keep_strays(mir: &mut Mir) {
    if !crate::seen_at::stores_through_a_wider_name(mir) {
        return;
    }
    let dynamic = mir.types.intern(Type::PyValue);
    let owners: Vec<BodyOwner> = mir
        .functions
        .iter()
        .map(|function| BodyOwner::Function(function.id))
        .chain(
            mir.closures
                .iter()
                .map(|closure| BodyOwner::Closure(closure.id)),
        )
        .collect();
    let fields = record_fields(mir);
    for owner in owners {
        if let Some((_, blocks)) = body_mut(mir, owner) {
            split_entries(blocks);
        }
        let Some(body) = mir.body(owner) else {
            continue;
        };
        let reads = item_reads(body, &mir.types, &fields, dynamic);
        let kept = accepted_reads(mir, &Records::of(mir), owner, reads, KeptValues::NONE);
        if let Some((locals, _)) = body_mut(mir, owner) {
            for local in kept.keys() {
                if let Some(decl) = locals.get_mut(local.index()) {
                    decl.ty = dynamic;
                }
            }
        }
    }
}

/// Reads the key and the value of a dictionary's entry each on its own, where
/// `for key, value in d.items()` reads the pair and takes it apart.
fn split_entries(blocks: &mut [BasicBlock]) {
    let mut reads: HashMap<LocalId, usize> = HashMap::new();
    for block in &*blocks {
        let mut tally = |local| {
            let count = reads.entry(local).or_default();
            *count = count.saturating_add(1);
        };
        for statement in &block.statements {
            statement.read_locals(&mut tally);
        }
        if let Some(terminator) = &block.terminator {
            terminator.read_locals(&mut tally);
        }
    }
    for block in blocks {
        for at in 0..block.statements.len() {
            let Some([entry, key, value]) = block.statements.get_mut(at..at.saturating_add(3))
            else {
                break;
            };
            let Statement::Assign {
                dest: pair,
                value:
                    Rvalue::CollectionAt {
                        op: DictProjectionOp::Entries,
                        set: false,
                        collection,
                        index,
                        unwritten,
                    },
            } = &*entry
            else {
                continue;
            };
            let half = |op| Rvalue::CollectionAt {
                op,
                set: false,
                collection: collection.clone(),
                index: index.clone(),
                unwritten: *unwritten,
            };
            let (Some(first), Some(second)) = (part_of(key, *pair, 0), part_of(value, *pair, 1))
            else {
                continue;
            };
            if reads.get(pair) != Some(&2) {
                continue;
            }
            let halves = [
                (first, half(DictProjectionOp::Keys)),
                (second, half(DictProjectionOp::Values)),
            ];
            // The positions of the statements are recorded, so the pair keeps
            // its place.
            *entry = Statement::StorageLive(*pair);
            for (statement, (dest, read)) in [key, value].into_iter().zip(halves) {
                *statement = Statement::Assign { dest, value: read };
            }
        }
    }
}

/// The local `statement` gives part `at` of `pair` to, when that is all it does.
fn part_of(statement: &Statement, pair: LocalId, at: usize) -> Option<LocalId> {
    let Statement::Assign {
        dest,
        value: Rvalue::TupleIndex { tuple, index },
    } = statement
    else {
        return None;
    };
    (tuple.local() == Some(pair) && *index == at).then_some(*dest)
}

/// The locals of `body` that hold nothing but items of typed containers other
/// code can reach, each with the type `dynamic`.
fn item_reads(
    body: MirBody<'_>,
    types: &TypeInterner,
    fields: &RecordFields,
    dynamic: TypeId,
) -> HashMap<LocalId, TypeId> {
    let private = private_lists(body.locals, body.blocks);
    let containers = Containers {
        locals: body.locals,
        types,
        fields,
        private: &private,
    };
    let mut found = HashSet::new();
    let mut other = HashSet::new();
    let mut define = |dest: LocalId, value: Option<&Rvalue>| {
        if value.is_some_and(|read| containers.is_item_read(read)) {
            found.insert(dest);
        } else {
            other.insert(dest);
        }
    };
    for block in body.blocks {
        for statement in &block.statements {
            match statement {
                Statement::Assign { dest, value } => define(*dest, Some(value)),
                Statement::StorageLive(_) => {}
                Statement::AssignPlace { .. } | Statement::DictEntryUpdate { .. } => {
                    if let Some(dest) = statement.defs() {
                        define(dest, None);
                    }
                }
            }
        }
        match &block.terminator {
            Some(Terminator::Call {
                callee: Callee::Op(value, None),
                dest,
                ..
            }) => define(*dest, Some(value)),
            Some(Terminator::Call { dest, .. } | Terminator::Await { dest, .. }) => {
                define(*dest, None);
            }
            _ => {}
        }
    }
    found
        .into_iter()
        .filter(|local| !other.contains(local))
        .map(|local| (local, dynamic))
        .collect()
}

/// The containers of one body.
struct Containers<'body> {
    /// The body's locals.
    locals: &'body [LocalDecl],
    /// The program's types.
    types: &'body TypeInterner,
    /// The type of each property of a record or class.
    fields: &'body RecordFields,
    /// The lists no other code can write.
    private: &'body HashSet<LocalId>,
}

impl Containers<'_> {
    /// Whether `value` reads one item, or takes it out, of a container that may
    /// hold one of another type.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a table of the reads of one item; nothing else is one"
    )]
    fn is_item_read(&self, value: &Rvalue) -> bool {
        match value {
            Rvalue::Use(Operand::Copy(Place::Index { base, .. })) => self.is_list(*base),
            Rvalue::PythonListRead { list, .. }
            | Rvalue::PythonSequenceRead { sequence: list, .. }
            | Rvalue::ListPop { list, .. }
            | Rvalue::PyListPopAt { list, .. } => self.holds_typed(list),
            Rvalue::PythonDictRead { dict, .. }
            | Rvalue::DictGet { dict, .. }
            | Rvalue::DictPop {
                dict,
                default: None,
                ..
            }
            | Rvalue::CollectionAt {
                op: DictProjectionOp::Keys | DictProjectionOp::Values,
                collection: dict,
                ..
            } => self.holds_typed(dict),
            _ => false,
        }
    }

    /// Whether `local` is a list of a type of its own that other code can reach.
    fn is_list(&self, local: LocalId) -> bool {
        !self.private.contains(&local)
            && self.locals.get(local.index()).is_some_and(|decl| {
                matches!(self.types.get(decl.ty), Some(Type::List(_))) && self.is_typed(decl.ty)
            })
    }

    /// Whether `operand` is a container of a type of its own that other code can
    /// reach.
    fn holds_typed(&self, operand: &Operand) -> bool {
        let held = |local: LocalId| Some(self.locals.get(local.index())?.ty);
        let ty = match operand.place() {
            Some(Place::Local(local)) if !self.private.contains(local) => held(*local),
            Some(Place::Field { base, field }) => held(*base).and_then(|record| {
                let Some(Type::Class { name, .. }) = self.types.get(record) else {
                    return None;
                };
                self.fields.get(name)?.get(field).copied()
            }),
            _ => None,
        };
        ty.is_some_and(|container| self.is_typed(container))
    }

    /// Whether `ty` is a container whose entries have a type.
    fn is_typed(&self, ty: TypeId) -> bool {
        let typed = |entry: &TypeId| !matches!(self.types.get(*entry), Some(Type::PyValue));
        match self.types.get(ty) {
            Some(Type::List(item) | Type::Set(item)) => typed(item),
            Some(Type::Dict(key, value)) => typed(key) || typed(value),
            _ => false,
        }
    }
}
