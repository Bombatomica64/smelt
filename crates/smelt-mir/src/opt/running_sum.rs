//! Add the values of a sum as they come, and not once they are all in a list.
//!
//! ```text
//! %2 = []                         %2 = 0
//! loop: %8 = list_push %2, %7     loop: %2 = %2 + %7
//! %9 = list_sum move %2           %9 = move %2
//! ```
//!
//! Python's `sum(x * 2 for x in xs)` and `sum([x * 2 for x in xs])` both make this: a
//! sink that drains a generator at once is lowered as the list comprehension. A hand
//! port has one loop and no list.
//!
//! Adding two integers of Python answers and does nothing else: it cannot overflow or
//! throw. So nobody can tell when it happens, and the values the loop makes, with all
//! their effects, stay where they are. The list must be seen by nobody: it is given the
//! empty list, and read by pushes and by one sum.
//!
//! Integers alone. The sum of floats in `CPython` keeps what each addition rounds off
//! beside the total.

use std::collections::HashMap;

use smelt_hir::{BinOp, Type, TypeInterner};

use super::Pass;
use crate::{Constant, LocalId, Mir, MirBody, Operand, Place, Rvalue, Statement};

/// See the module docs.
#[derive(Debug, Default)]
pub struct RunningSum;

impl Pass for RunningSum {
    fn run(&self, mir: &mut Mir) -> bool {
        let found: Vec<Vec<LocalId>> = mir
            .bodies()
            .map(|body| only_summed(&mir.types, body))
            .collect();
        if found.iter().all(Vec::is_empty) {
            return false;
        }
        let integer = mir.types.intern(Type::PyInt);
        for (body, sums) in mir.bodies_mut().zip(found) {
            for sum in &sums {
                let index = usize::try_from(sum.0).unwrap_or(usize::MAX);
                if let Some(decl) = body.locals.get_mut(index) {
                    decl.ty = integer;
                }
            }
            for block in body.blocks.iter_mut() {
                for statement in &mut block.statements {
                    add_up(statement, &sums);
                }
            }
        }
        true
    }
}

/// The lists of `body` that are only filled, and summed once.
fn only_summed(types: &TypeInterner, body: MirBody<'_>) -> Vec<LocalId> {
    let type_of = |local: LocalId| types.get(body.local_decl(local)?.ty);
    let is_integer = |operand: &Operand| match operand {
        Operand::Const(constant) => matches!(constant, Constant::PyInt(_)),
        Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => {
            matches!(type_of(*local), Some(Type::PyInt))
        }
        Operand::Copy(_) | Operand::Move(_) => false,
    };
    let values = body.blocks.iter().flat_map(|block| &block.statements);
    // By list, how many pushes and sums there are.
    let mut uses: HashMap<LocalId, (usize, usize)> = HashMap::new();
    for statement in values.clone() {
        let Some((list, used)) = statement.value().and_then(|value| match value {
            Rvalue::ListPush { list, item } if is_integer(item) => Some((list.local()?, (1, 0))),
            Rvalue::ListSum { list } => Some((list.local()?, (0, 1))),
            _ => None,
        }) else {
            continue;
        };
        let count = uses.entry(list).or_default();
        *count = (
            count.0.saturating_add(used.0),
            count.1.saturating_add(used.1),
        );
    }
    let (reads, writes) = (body.view().read_counts(), body.view().assignment_counts());
    let starts_empty = |list: LocalId| {
        values.clone().any(|statement| {
            statement.defs() == Some(list)
                && matches!(statement.value(), Some(Rvalue::List(items)) if items.is_empty())
        })
    };
    let holds_integers = |list: LocalId| matches!(type_of(list), Some(Type::List(item)) if types.get(*item) == Some(&Type::PyInt));
    let mut found: Vec<LocalId> = uses
        .into_iter()
        .filter(|(list, (pushes, sums))| {
            *sums == 1
                && reads.get(list) == Some(&pushes.saturating_add(1))
                && writes.get(list) == Some(&1)
                && holds_integers(*list)
                && starts_empty(*list)
        })
        .map(|(list, _)| list)
        .collect();
    found.sort_by_key(|list| list.0);
    found
}

/// Makes `statement`, if it is about one of `sums`, one about the total so far.
fn add_up(statement: &mut Statement, sums: &[LocalId]) {
    let total = |local: LocalId| Operand::Copy(Place::Local(local));
    let of_list = |list: &Operand| list.local().filter(|local| sums.contains(local));
    if let Some(list) = statement.defs().filter(|local| sums.contains(local)) {
        *statement = Statement::Assign {
            dest: list,
            value: Rvalue::Use(Operand::Const(Constant::PyInt("0".to_owned()))),
        };
        return;
    }
    let Statement::Assign { dest, value } = statement else {
        return;
    };
    let (into, value) = match value {
        Rvalue::ListPush { list, item } => {
            let Some(list) = of_list(list) else { return };
            let sum = Rvalue::Binary {
                op: BinOp::Add,
                lhs: total(list),
                rhs: item.clone(),
            };
            (list, sum)
        }
        Rvalue::ListSum { list } => {
            let Some(list) = of_list(list) else { return };
            (*dest, Rvalue::Use(total(list)))
        }
        _ => return,
    };
    *statement = Statement::Assign { dest: into, value };
}
