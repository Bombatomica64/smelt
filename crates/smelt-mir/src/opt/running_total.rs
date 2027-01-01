//! Add up a list that is only summed or counted as its values come, and make no list.
//!
//! ```text
//! %2 = []                         %2 = 0
//! loop: %8 = list_push %2, %7     loop: %2 = %2 + %7
//! %9 = list_sum move %2           %9 = move %2
//! ```
//!
//! Python's `sum(x * 2 for x in xs)` and `sum([x * 2 for x in xs])` both make this: a
//! sink that drains a generator at once is lowered as the list comprehension. So does
//! `len([x for x in xs if x > 2])`, where each push adds one. A hand port has one loop
//! and no list.
//!
//! Adding two integers of Python, or one to a count, answers and does nothing else: it
//! cannot overflow or throw. So nobody can tell when it happens, and the values the loop
//! makes, with all their effects, stay where they are. The list must be seen by nobody:
//! it is given the empty list, and read by pushes and by one sum or length.
//!
//! Only integers are summed. The sum of floats in `CPython` keeps what each addition
//! rounds off beside the total.

use std::collections::{BTreeMap, HashMap};

use smelt_hir::{BinOp, IntWidth, Type, TypeInterner};

use super::Pass;
use crate::{Constant, LocalId, LocalInit, Mir, MirBody, Operand, Place, Rvalue, Statement};

/// See the module docs.
#[derive(Debug, Default)]
pub struct RunningTotal;

/// What is kept in place of a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Total {
    /// The sum of its items.
    Sum,
    /// How many there are.
    Count,
}

impl Total {
    /// The number `value`, as this total has it.
    fn constant(self, value: u8) -> Operand {
        Operand::Const(match self {
            Self::Sum => Constant::PyInt(value.to_string()),
            Self::Count => Constant::Int(value.into()),
        })
    }
}

impl Pass for RunningTotal {
    fn run(&self, mir: &mut Mir) -> bool {
        let found: Vec<BTreeMap<LocalId, Total>> = mir
            .bodies()
            .map(|body| only_totalled(&mir.types, body))
            .collect();
        if found.iter().all(BTreeMap::is_empty) {
            return false;
        }
        let integer = mir.types.intern(Type::PyInt);
        let count = mir.types.intern(Type::FixedInt(IntWidth::Usize));
        for (body, totals) in mir.bodies_mut().zip(found) {
            for (list, total) in &totals {
                let index = usize::try_from(list.0).unwrap_or(usize::MAX);
                if let Some(decl) = body.locals.get_mut(index) {
                    decl.ty = match total {
                        Total::Sum => integer,
                        Total::Count => count,
                    };
                }
            }
            for block in body.blocks.iter_mut() {
                for statement in &mut block.statements {
                    add_up(statement, &totals);
                }
            }
        }
        true
    }
}

/// The lists of `body` that are only filled, and summed or measured once.
fn only_totalled(types: &TypeInterner, body: MirBody<'_>) -> BTreeMap<LocalId, Total> {
    let type_of = |local: LocalId| types.get(body.local_decl(local)?.ty);
    let (reads, writes) = (body.view().read_counts(), body.view().assignment_counts());
    let values = body.blocks.iter().flat_map(|block| &block.statements);
    // By list, the pushes, and what reads the list besides.
    let mut pushed: HashMap<LocalId, Vec<&Operand>> = HashMap::new();
    let mut wanted: HashMap<LocalId, Total> = HashMap::new();
    for statement in values.clone() {
        let Statement::Assign { dest, value } = statement else {
            continue;
        };
        match value {
            // The length the push answers is not asked for.
            Rvalue::ListPush { list, item } if !reads.contains_key(dest) => {
                if let Some(list) = list.local() {
                    pushed.entry(list).or_default().push(item);
                }
            }
            Rvalue::ListSum { list } => {
                wanted.extend(list.local().map(|list| (list, Total::Sum)));
            }
            Rvalue::Len { operand } => {
                wanted.extend(operand.local().map(|list| (list, Total::Count)));
            }
            _ => {}
        }
    }
    let starts_empty = |list: LocalId| {
        values.clone().any(|statement| {
            statement.defs() == Some(list)
                && matches!(statement.value(), Some(Rvalue::List(items)) if items.is_empty())
        })
    };
    // A value that is not added is not read either, which must do nothing.
    let is_plain = |item: &Operand| match item {
        Operand::Const(_) => true,
        Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => body
            .local_decl(*local)
            .is_some_and(|decl| matches!(decl.init, LocalInit::Definite)),
        Operand::Copy(_) | Operand::Move(_) => false,
    };
    let is_integer = |item: &Operand| match item {
        Operand::Const(constant) => matches!(constant, Constant::PyInt(_)),
        Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => {
            matches!(type_of(*local), Some(Type::PyInt))
        }
        Operand::Copy(_) | Operand::Move(_) => false,
    };
    let fits = |list: LocalId, total: Total, items: &[&Operand]| match total {
        Total::Sum => {
            matches!(type_of(list), Some(Type::List(item)) if types.get(*item) == Some(&Type::PyInt))
                && items.iter().all(|item| is_integer(item))
        }
        Total::Count => {
            matches!(type_of(list), Some(Type::List(_))) && items.iter().all(|item| is_plain(item))
        }
    };
    wanted
        .into_iter()
        .filter(|(list, total)| {
            let items = pushed.get(list).map_or(&[][..], Vec::as_slice);
            !items.is_empty()
                && reads.get(list) == Some(&items.len().saturating_add(1))
                && writes.get(list) == Some(&1)
                && starts_empty(*list)
                && fits(*list, *total, items)
        })
        .collect()
}

/// Makes `statement`, if it is about one of the lists of `totals`, one about the total
/// so far.
fn add_up(statement: &mut Statement, totals: &BTreeMap<LocalId, Total>) {
    let so_far = |local: LocalId| Operand::Copy(Place::Local(local));
    let of_list = |list: &Operand| {
        let local = list.local()?;
        Some((local, *totals.get(&local)?))
    };
    let Statement::Assign { dest, value } = statement else {
        return;
    };
    if let Some(total) = totals.get(dest) {
        *value = Rvalue::Use(total.constant(0));
        return;
    }
    match value {
        Rvalue::ListPush { list, item } => {
            let Some((list, total)) = of_list(list) else {
                return;
            };
            let more = match total {
                Total::Sum => item.clone(),
                Total::Count => total.constant(1),
            };
            *value = Rvalue::Binary {
                op: BinOp::Add,
                lhs: so_far(list),
                rhs: more,
            };
            *dest = list;
        }
        Rvalue::ListSum { list } | Rvalue::Len { operand: list } => {
            if let Some((list, _)) = of_list(list) {
                *value = Rvalue::Use(so_far(list));
            }
        }
        _ => {}
    }
}
