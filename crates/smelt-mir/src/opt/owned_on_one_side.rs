//! Gives one side of a branch a copy of a list element that the others only look at.
//!
//! ```ts
//! const key = keys[i];
//! if (typeof key === "function") { row.push(key(a)); row.push(key(b)); }
//! else { row.push(a[key]); }
//! ```
//!
//! A hand port borrows the element, `let key = &keys[i];`, and clones it where the
//! list may change while `key` is still needed: `key(a)` may write `keys`, so the
//! first arm starts with `let key = key.clone();`. A name has one storage
//! ([`crate::sharing`]), so with one name for both arms every run would pay for the
//! copy at the read. This pass makes the second name:
//!
//! ```text
//! A: %6 = call %5(a);  %7 = call %5(b)
//! A: %8 = %5;  %6 = call %8(a);  %7 = call %8(b)
//! ```
//!
//! # When
//!
//! * The element is read into a local assigned once that no closure sees.
//! * Its list may be written at a point where the local is needed
//!   ([`ListWrites`]), and all such points are within one side of a branch that the
//!   read comes before. The side nearest to them is taken.
//! * Nothing past that side needs the local, so it is one copy for one read.
//! * No other use holds on to the element. One that does takes a copy for itself, and
//!   then the copy at the read is as good.
//!
//! The copy is a plain assignment: the values are the same whatever is lent later, and
//! the model decides that as for any program. Where it lets the first name own the
//! element after all, the assignment is a move.

use std::collections::HashMap;

use smelt_hir::Type;

use super::Pass;
use super::proven_unwrap::rename_reads;
use crate::flow_graph::liveness::{Liveness, Point, private_locals};
use crate::flow_graph::{Dominators, FlowGraph, successors_with_yields};
use crate::list_borrow::ListWrites;
use crate::sharing::holds;
use crate::{LocalId, LocalInit, Mir, MirBody, Operand, Place, Rvalue, Statement, Terminator};

/// See the module docs.
#[derive(Debug, Default)]
pub struct OwnedOnOneSide;

impl Pass for OwnedOnOneSide {
    fn run(&self, mir: &mut Mir) -> bool {
        let elements: Vec<Vec<Element>> = mir.bodies().map(|body| elements(mir, body)).collect();
        if elements.iter().all(Vec::is_empty) {
            return false;
        }
        let writes = ListWrites::compute(mir);
        let found: Vec<Vec<Side>> = mir
            .bodies()
            .zip(&elements)
            .map(|(body, of_body)| sides(body, of_body, &writes))
            .collect();
        let changed = found.iter().any(|sides| !sides.is_empty());
        for (body, sides) in mir.bodies_mut().zip(found) {
            for side in sides {
                let (Ok(own), Some(declared)) = (
                    u32::try_from(body.locals.len()).map(LocalId),
                    body.locals.get(side.element.index()).cloned(),
                ) else {
                    continue;
                };
                body.locals.push(declared);
                let names = HashMap::from([(side.element, own)]);
                for index in &side.blocks {
                    if let Some(block) = body.blocks.get_mut(*index) {
                        rename_reads(std::slice::from_mut(block), &names);
                    }
                }
                if let Some(first) = body.blocks.get_mut(side.start) {
                    let copy = Statement::Assign {
                        dest: own,
                        value: Rvalue::Use(Operand::Copy(Place::Local(side.element))),
                    };
                    first.statements.insert(0, copy);
                }
            }
        }
        changed
    }
}

/// A local that is only given an element of a list.
#[derive(Clone, Copy)]
struct Element {
    /// The local.
    local: LocalId,
    /// The list.
    list: LocalId,
    /// The position of the block that reads it.
    read: usize,
}

/// The side of a branch that needs an element of its own.
struct Side {
    /// The local with the element.
    element: LocalId,
    /// The position of the block it starts with.
    start: usize,
    /// Those of all its blocks.
    blocks: Vec<usize>,
}

/// The elements of lists that `body` gives a name, past a branch or before one.
fn elements(mir: &Mir, body: MirBody<'_>) -> Vec<Element> {
    let reads = body.blocks.iter().enumerate().flat_map(|(read, block)| {
        let assigned = block.statements.iter().filter_map(move |statement| {
            let (Some(local), Some(Rvalue::Use(value))) = (statement.defs(), statement.value())
            else {
                return None;
            };
            let Some(Place::Index { base: list, .. }) = value.place() else {
                return None;
            };
            Some(Element {
                local,
                list: *list,
                read,
            })
        });
        assigned
    });
    let is_costly = |element: &Element| {
        let declared = body.local_decl(element.local);
        let list = body
            .local_decl(element.list)
            .and_then(|it| mir.types.get(it.ty));
        declared.is_some_and(|it| {
            it.init == LocalInit::Definite
                && *list.unwrap_or(&Type::Never) == Type::List(it.ty)
                && !matches!(
                    mir.types.get(it.ty),
                    Some(Type::Bool | Type::Int | Type::Float | Type::FixedInt(_))
                )
        })
    };
    let mut found: Vec<Element> = reads.filter(is_costly).collect();
    if found.is_empty() {
        return found;
    }
    let assigned = body.view().assignment_counts();
    let captures = body.captures.iter().filter_map(|it| it.target_local);
    let captured: Vec<LocalId> = captures.collect();
    let private = private_locals(body.blocks, body.locals.len(), &captured);
    found.retain(|it| assigned.get(&it.local) == Some(&1) && private.contains(it.local));
    found
}

/// Where the elements of `body` need a copy on one side of a branch only.
fn sides(body: MirBody<'_>, elements: &[Element], writes: &ListWrites) -> Vec<Side> {
    if elements.is_empty() {
        return Vec::new();
    }
    let graph = FlowGraph::with_yields(body.blocks, body.entry.index());
    let flow = Flow {
        body,
        dominators: graph.dominators(),
        before: graph.predecessors(),
        live: Liveness::of(body.blocks, body.locals.len()),
    };
    let written = flow.written(elements, writes);
    let sides = elements.iter().zip(written);
    sides
        .filter_map(|(element, blocks)| flow.side(*element, blocks))
        .collect()
}

/// The blocks of a body.
struct Flow<'a> {
    /// The body.
    body: MirBody<'a>,
    /// Which blocks every way to another passes.
    dominators: Dominators,
    /// The blocks that lead to each.
    before: Vec<Vec<usize>>,
    /// Which locals are needed where.
    live: Liveness,
}

impl Flow<'_> {
    /// For each of `elements`, the blocks where its list may be written while it is
    /// needed.
    fn written(&self, elements: &[Element], writes: &ListWrites) -> Vec<Vec<usize>> {
        let mut found = vec![Vec::new(); elements.len()];
        for (position, block) in self.body.blocks.iter().enumerate() {
            let Ok(row) = u32::try_from(position) else {
                continue;
            };
            self.live.walk_back(&mut block.clone(), |point, live| {
                let (index, statement) = match point {
                    Point::Statement(index, statement) => {
                        (u32::try_from(index).unwrap_or(u32::MAX), Some(&*statement))
                    }
                    Point::Terminator(_) => (u32::MAX, None),
                };
                let lists = writes.at(self.body.owner, (row, index));
                if lists.is_empty() {
                    return;
                }
                for (element, blocks) in elements.iter().zip(&mut found) {
                    let is_read = match (statement, &block.terminator) {
                        (Some(it), _) => it.reads_local(element.local),
                        (None, Some(it)) => it.reads_local(element.local),
                        (None, None) => false,
                    };
                    if lists.contains(&element.list) && (is_read || live.contains(element.local)) {
                        blocks.push(position);
                    }
                }
            });
        }
        found
    }

    /// The side of a branch that all of `written` is in, nearest to it, if `element`
    /// can have a copy there and nowhere else.
    fn side(&self, element: Element, written: Vec<usize>) -> Option<Side> {
        let mut start = self.dominators.closest_common(written)?;
        while !self.is_side(start) || self.leaves(element.local, start) {
            start = self.dominators.immediate(start)?;
        }
        let is_after = start != element.read && self.dominators.dominates(element.read, start);
        if !is_after || self.is_held_outside(element.local, start) {
            return None;
        }
        let blocks = (0..self.body.blocks.len()).filter(|it| self.is_within(start, *it));
        Some(Side {
            element: element.local,
            start,
            blocks: blocks.collect(),
        })
    }

    /// Whether every way to `block` passes `start`.
    fn is_within(&self, start: usize, block: usize) -> bool {
        self.dominators.dominates(start, block)
    }

    /// Whether the block at `start` is only entered as one of the ways of a branch.
    fn is_side(&self, start: usize) -> bool {
        let Some([branch]) = self.before.get(start).map(Vec::as_slice) else {
            return false;
        };
        let ending = self
            .body
            .blocks
            .get(*branch)
            .and_then(|it| it.terminator.as_ref());
        matches!(
            ending,
            Some(Terminator::Switch { .. } | Terminator::Match { .. })
        )
    }

    /// Whether `local` is needed past the side that starts at `start`.
    fn leaves(&self, local: LocalId, start: usize) -> bool {
        let blocks = self.body.blocks.iter().enumerate();
        blocks
            .filter(|(position, _)| self.is_within(start, *position))
            .flat_map(|(_, block)| successors_with_yields(block))
            .any(|next| !self.is_within(start, next.index()) && self.live.at_entry(next, local))
    }

    /// Whether an operation outside the side that starts at `start` holds on to
    /// `local`.
    fn is_held_outside(&self, local: LocalId, start: usize) -> bool {
        let blocks = self.body.blocks.iter().enumerate();
        let mut others = blocks.filter(|(position, _)| !self.is_within(start, *position));
        others.any(|(_, block)| {
            block.values().any(|value| holds(value, local))
                || matches!(
                    &block.terminator,
                    Some(Terminator::Return(given) | Terminator::Throw(given))
                        if given.local() == Some(local)
                )
        })
    }
}

#[cfg(test)]
mod tests;
