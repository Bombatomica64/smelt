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
//! cannot overflow or throw, and a count in a float is exact. So nobody can tell when it happens, and the values the loop
//! makes, with all their effects, stay where they are. The list must be seen by nobody:
//! it is given the empty list, and read by pushes and by one sum or length.
//!
//! Only integers are summed. The sum of floats in `CPython` keeps what each addition
//! rounds off beside the total.

use std::collections::{BTreeMap, HashMap};

use smelt_hir::{BinOp, Language, Type, TypeId};

use super::Pass;
use crate::{
    BodyOwner, Constant, IndexBounds, LocalId, LocalInit, Mir, MirBody, Operand, Place, Rvalue,
    Statement,
};

/// See the module docs.
#[derive(Debug, Default)]
pub struct RunningTotal;

/// What is kept in place of a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Total {
    /// The sum of its items.
    Sum,
    /// How many there are, as the integer type that the length is read at.
    Count(TypeId),
    /// How many there are, as a number of JavaScript.
    FloatCount(TypeId),
}

impl Total {
    /// The number `value`, as this total has it.
    fn constant(self, value: u8) -> Operand {
        Operand::Const(match self {
            Self::Sum => Constant::PyInt(value.to_string()),
            Self::Count(_) => Constant::Int(value.into()),
            Self::FloatCount(_) => Constant::Float(value.into()),
        })
    }
}

impl Pass for RunningTotal {
    fn run(&self, mir: &mut Mir) -> bool {
        let found: Vec<BTreeMap<LocalId, Total>> =
            mir.bodies().map(|body| only_totalled(mir, body)).collect();
        if found.iter().all(BTreeMap::is_empty) {
            return false;
        }
        let integer = mir.types.intern(Type::PyInt);
        for (body, totals) in mir.bodies_mut().zip(found) {
            for (list, total) in &totals {
                let index = usize::try_from(list.0).unwrap_or(usize::MAX);
                if let Some(decl) = body.locals.get_mut(index) {
                    decl.ty = match total {
                        Total::Sum => integer,
                        Total::Count(count) | Total::FloatCount(count) => *count,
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
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "an allowlist: any other read sees the list"
)]
fn only_totalled(mir: &Mir, body: MirBody<'_>) -> BTreeMap<LocalId, Total> {
    let types = &mir.types;
    let language = match body.owner {
        BodyOwner::Function(id) => mir.function(id).map(|it| it.language),
        BodyOwner::Closure(id) => mir.closure(id).map(|it| it.language),
    };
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
                if let Some(filled) = list.local() {
                    pushed.entry(filled).or_default().push(item);
                }
            }
            Rvalue::ListSum { list } => {
                wanted.extend(list.local().map(|summed| (summed, Total::Sum)));
            }
            Rvalue::Len { operand } => {
                let total = body
                    .local_decl(*dest)
                    .and_then(|decl| match types.get(decl.ty)? {
                        Type::Int | Type::FixedInt(_) => Some(Total::Count(decl.ty)),
                        Type::Float => Some(Total::FloatCount(decl.ty)),
                        _ => None,
                    });
                wanted.extend(operand.local().zip(total));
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
    let is_bound = |local: LocalId| {
        let found = body.local_decl(local);
        found.is_some_and(|decl| matches!(decl.init, LocalInit::Definite))
    };
    let is_plain = |item: &Operand| match item {
        Operand::Const(_) => true,
        Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => is_bound(*local),
        // JavaScript has an answer for an index past the end.
        Operand::Copy(Place::Index {
            base,
            index,
            bounds,
            ..
        }) => {
            (language == Some(Language::TypeScript) || *bounds == IndexBounds::ProvenInBounds)
                && matches!(type_of(*base), Some(Type::List(_)))
                && is_bound(*base)
                && index.local().is_some_and(is_bound)
        }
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
        Total::Count(_) | Total::FloatCount(_) => {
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

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "nothing else has one of the lists"
)]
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
            let Some((so_far_in, total)) = of_list(list) else {
                return;
            };
            let more = match total {
                Total::Sum => item.clone(),
                Total::Count(_) | Total::FloatCount(_) => total.constant(1),
            };
            *value = Rvalue::Binary {
                op: BinOp::Add,
                lhs: so_far(so_far_in),
                rhs: more,
            };
            *dest = so_far_in;
        }
        Rvalue::ListSum { list } | Rvalue::Len { operand: list } => {
            if let Some((total, _)) = of_list(list) {
                *value = Rvalue::Use(so_far(total));
            }
        }
        _ => {}
    }
}

#[cfg(test)]
#[expect(
    clippy::panic_in_result_fn,
    reason = "a test states what it expects with an assertion"
)]
mod tests {
    use crate::format::format_compact;
    use crate::test_programs::mir_of;

    /// Whether `f` with this body still makes the list `out`.
    fn makes_a_list(body: &str) -> Result<bool, String> {
        let mir = mir_of(&format!(
            "export function f(xs: number[]): number {{ const out: number[] = []; {body} }}"
        ))?;
        Ok(format_compact(&mir).contains("= []"))
    }

    #[test]
    fn a_list_that_is_only_counted_is_a_count() -> Result<(), String> {
        assert!(!makes_a_list(
            "for (const x of xs) { if (x > 2) out.push(x); } return out.length;"
        )?);
        Ok(())
    }

    #[test]
    fn a_list_that_is_seen_stays() -> Result<(), String> {
        for body in [
            // The length is asked for twice, and an item once.
            "for (const x of xs) { out.push(x); if (out.length > 9) break; } return out.length;",
            "for (const x of xs) { out.push(x); } return out.length + out[0];",
            // What `push` answers is the length too.
            "let n = 0; for (const x of xs) { n = out.push(x); } return n + out.length;",
            // Another function may keep it.
            "const more = (x: number) => { out.push(x); }; xs.forEach(more); return out.length;",
        ] {
            assert!(makes_a_list(body)?, "{body}");
        }
        Ok(())
    }
}
