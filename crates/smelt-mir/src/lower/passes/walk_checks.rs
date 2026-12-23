//! Size checks of the loops over a Python `dict` or `set`.
//!
//! `CPython` raises `RuntimeError` at the step after the one that changed the
//! size of the collection a loop runs over. Lowering makes every step of such a
//! loop a [`Rvalue::CheckedCollectionNext`], which can throw, so a function with
//! one returns a `Result`. Most loops cannot resize what they walk
//! (`for k, v in d.items(): total += v`), and their check cannot fail: this pass
//! turns it into the plain [`Rvalue::CollectionNext`].
//!
//! # Which checks stay
//!
//! A step keeps its check when the loop around it *may resize* some collection
//! the walked one could be: a statement of the loop changes a `dict` or `set`
//! that is not private to the body ([`private_values`]), runs source code the
//! program does not name (a callback, an `await`, a `yield`), or calls a
//! function that may itself resize one ([`resizing_functions`]). A collection
//! the body has built and handed to nothing is another one than any it did not
//! build; when the loop walks a private collection, only a change through an
//! operand that is private too could be a change of it, so there every change
//! counts.

use std::collections::{HashMap, HashSet};

use smelt_hir::{Symbol, Type, TypeInterner};

use crate::list_escape::{rvalue_mints_fresh_list, rvalue_runs_source_code};
use crate::{
    BasicBlock, BlockId, Callee, FuncId, LocalDecl, LocalId, Mir, Operand, Place, Rvalue,
    Statement, Terminator,
};

use super::private_values::private_values;

/// Drops the size check of every walk whose loop cannot resize a collection it
/// could be walking (see the module docs).
pub(in crate::lower) fn drop_settled_walk_checks(mir: &mut Mir) {
    let has_walk = mir
        .functions
        .iter()
        .map(|function| &function.blocks)
        .chain(mir.closures.iter().map(|closure| &closure.blocks))
        .flatten()
        .any(|block| checked_step(block).is_some());
    if !has_walk {
        return;
    }
    let names: Vec<Symbol> = mir.functions.iter().map(|function| function.name).collect();
    let resizing = resizing_functions(mir, &names);
    let Mir {
        functions,
        closures,
        types,
        ..
    } = mir;
    let bodies = functions
        .iter_mut()
        .map(|function| (&function.locals, &mut function.blocks))
        .chain(
            closures
                .iter_mut()
                .map(|closure| (&closure.locals, &mut closure.blocks)),
        );
    for (locals, blocks) in bodies {
        let settled: Vec<Step> = {
            let body = Resizes::new(types, locals, blocks, &names, &resizing);
            blocks
                .iter()
                .enumerate()
                .filter_map(|(index, block)| Some((index, checked_step(block)?)))
                .filter(|(index, step)| {
                    let walked_private = body.private.contains(&step.collection);
                    !loop_blocks(blocks, *index, step.target)
                        .into_iter()
                        .filter_map(|member| blocks.get(member))
                        .any(|block| body.block(block, walked_private))
                })
                .map(|(_, step)| step)
                .collect()
        };
        for step in &settled {
            drop_check(blocks, step);
        }
    }
}

/// One checked step of a walk.
struct Step {
    /// The collection walked.
    collection: LocalId,
    /// The locals only the check reads: the size at the start and the count.
    counts: [Option<LocalId>; 2],
    /// The block the step continues in.
    target: BlockId,
}

/// The checked step that ends `block`, if one does.
fn checked_step(block: &BasicBlock) -> Option<Step> {
    let Some(Terminator::Call {
        callee: Callee::Op(value, _),
        target,
        ..
    }) = &block.terminator
    else {
        return None;
    };
    let Rvalue::CheckedCollectionNext {
        collection,
        size,
        seen,
        ..
    } = value.as_ref()
    else {
        return None;
    };
    Some(Step {
        collection: collection.local()?,
        counts: [size.local(), seen.local()],
        target: *target,
    })
}

/// The blocks of the loop a step belongs to, by index: those that reach the
/// step's block without passing through the loop's header, and the header. The
/// header is where the block after the step jumps.
fn loop_blocks(blocks: &[BasicBlock], latch: usize, target: BlockId) -> HashSet<usize> {
    let index = |id: BlockId| usize::try_from(id.0).ok();
    let header = index(target)
        .and_then(|at| blocks.get(at))
        .and_then(|block| match block.terminator {
            Some(Terminator::Goto(header)) => index(header),
            _ => None,
        });
    let mut predecessors: HashMap<usize, Vec<usize>> = HashMap::new();
    for (from, block) in blocks.iter().enumerate() {
        for successor in block.terminator.iter().flat_map(Terminator::successors) {
            if let Some(to) = index(successor) {
                predecessors.entry(to).or_default().push(from);
            }
        }
    }
    let mut members: HashSet<usize> = header.into_iter().collect();
    let mut pending = vec![latch];
    while let Some(block) = pending.pop() {
        if members.insert(block) {
            pending.extend(predecessors.get(&block).into_iter().flatten());
        }
    }
    members
}

/// Turns the checked `step` into a plain one, and removes the counts it read.
fn drop_check(blocks: &mut [BasicBlock], step: &Step) {
    for block in blocks {
        block.statements.retain(|statement| {
            let written = match statement {
                Statement::AssignPlace {
                    place: Place::Local(local),
                    ..
                } => Some(*local),
                other => other.defs(),
            };
            written.is_none_or(|local| !step.counts.contains(&Some(local)))
        });
        if checked_step(block).is_none_or(|found| found.counts != step.counts) {
            continue;
        }
        if let Some(Terminator::Call {
            callee: Callee::Op(value, _),
            dest,
            target,
            ..
        }) = block.terminator.take()
            && let Rvalue::CheckedCollectionNext {
                set,
                collection,
                after,
                ..
            } = *value
        {
            block.statements.push(Statement::Assign {
                dest,
                value: Rvalue::CollectionNext {
                    set,
                    collection,
                    after: Some(after),
                },
            });
            block.terminator = Some(Terminator::Goto(target));
        }
    }
}

/// The names of the functions a call of which may resize a `dict` or `set` the
/// caller can reach. By name, so that a method stands for every override of it.
fn resizing_functions(mir: &Mir, names: &[Symbol]) -> HashSet<Symbol> {
    let mut resizing = HashSet::new();
    loop {
        let before = resizing.len();
        for function in &mir.functions {
            if resizing.contains(&function.name) {
                continue;
            }
            let body = Resizes::new(
                &mir.types,
                &function.locals,
                &function.blocks,
                names,
                &resizing,
            );
            if function.blocks.iter().any(|block| body.block(block, false)) {
                resizing.insert(function.name);
            }
        }
        if resizing.len() == before {
            return resizing;
        }
    }
}

/// What one body's statements do to the collections it can reach.
struct Resizes<'a> {
    /// The program's types.
    types: &'a TypeInterner,
    /// The body's locals.
    locals: &'a [LocalDecl],
    /// The collections no other code can write.
    private: HashSet<LocalId>,
    /// The name of every function.
    names: &'a [Symbol],
    /// The functions known to resize one ([`resizing_functions`]).
    resizing: &'a HashSet<Symbol>,
}

impl<'a> Resizes<'a> {
    /// The facts of the body made of `locals` and `blocks`.
    fn new(
        types: &'a TypeInterner,
        locals: &'a [LocalDecl],
        blocks: &[BasicBlock],
        names: &'a [Symbol],
        resizing: &'a HashSet<Symbol>,
    ) -> Self {
        Self {
            types,
            locals,
            private: private_values(locals, blocks, mints_collection, accessed_collection),
            names,
            resizing,
        }
    }

    /// Whether `block` may resize a collection, a private one only when
    /// `private_too`.
    fn block(&self, block: &BasicBlock, private_too: bool) -> bool {
        block
            .statements
            .iter()
            .any(|statement| self.statement(statement, private_too))
            || block
                .terminator
                .as_ref()
                .is_some_and(|terminator| self.terminator(terminator, private_too))
    }

    /// Whether `statement` may resize a collection.
    fn statement(&self, statement: &Statement, private_too: bool) -> bool {
        let stores = match statement {
            Statement::AssignPlace {
                place: Place::Index { base, .. },
                ..
            }
            | Statement::DictEntryUpdate { base, .. } => self.changes(Some(*base), private_too),
            Statement::AssignPlace {
                place: Place::Global { .. },
                ..
            } => true,
            _ => false,
        };
        stores
            || statement
                .value()
                .is_some_and(|value| self.value(value, private_too))
    }

    /// Whether `terminator` may resize a collection.
    fn terminator(&self, terminator: &Terminator, private_too: bool) -> bool {
        match terminator {
            Terminator::Call { callee, .. } => match callee {
                Callee::Static(func, _) | Callee::BaseInit(func) => self.function(*func),
                Callee::Indirect(_) => true,
                Callee::Builtin(_) => false,
                Callee::Op(value, _) => self.value(value, private_too),
            },
            Terminator::Await { .. } => true,
            Terminator::Goto(_)
            | Terminator::Switch { .. }
            | Terminator::Match { .. }
            | Terminator::Return(_)
            | Terminator::Throw(_) => false,
        }
    }

    /// Whether a call of `func` may.
    fn function(&self, func: FuncId) -> bool {
        usize::try_from(func.0)
            .ok()
            .and_then(|index| self.names.get(index))
            .is_none_or(|name| self.resizing.contains(name))
    }

    /// Whether evaluating `value` may.
    fn value(&self, value: &Rvalue, private_too: bool) -> bool {
        rvalue_runs_source_code(value)
            || value
                .mutated_receiver()
                .is_some_and(|receiver| self.changes(receiver.local(), private_too))
    }

    /// Whether a change of the collection in `local` (`None` when no local
    /// holds it) is one to a `dict` or `set` that counts.
    fn changes(&self, local: Option<LocalId>, private_too: bool) -> bool {
        let Some(changed) = local else {
            return true;
        };
        let ty = self
            .locals
            .get(changed.index())
            .and_then(|decl| self.types.get(decl.ty));
        !matches!(ty, Some(Type::List(_))) && (private_too || !self.private.contains(&changed))
    }
}

/// The `dict` or `set` that `value` only reads or changes the entries of.
const fn accessed_collection(value: &Rvalue) -> Option<&Operand> {
    match value {
        Rvalue::SetContains { set: accessed, .. }
        | Rvalue::SetCopy { set: accessed }
        | Rvalue::DictCopy { dict: accessed }
        | Rvalue::SetRemove { set: accessed, .. }
        | Rvalue::SetClear { set: accessed }
        | Rvalue::SetUpdate { set: accessed, .. }
        | Rvalue::SetProjection { set: accessed, .. }
        | Rvalue::DictContainsKey { dict: accessed, .. }
        | Rvalue::DictRemoveKey { dict: accessed, .. }
        | Rvalue::DictGet { dict: accessed, .. }
        | Rvalue::DictSetDefault { dict: accessed, .. }
        | Rvalue::DictClear { dict: accessed }
        | Rvalue::DictPop { dict: accessed, .. }
        | Rvalue::DictPopItem { dict: accessed }
        | Rvalue::DictUpdate { dict: accessed, .. }
        | Rvalue::DictProjection { dict: accessed, .. }
        | Rvalue::CollectionEnd {
            collection: accessed,
            ..
        }
        | Rvalue::CollectionNext {
            collection: accessed,
            ..
        }
        | Rvalue::CheckedCollectionNext {
            collection: accessed,
            ..
        }
        | Rvalue::CollectionAt {
            collection: accessed,
            ..
        } => Some(accessed),
        _ => None,
    }
}

/// Whether `value` builds a collection no one else holds.
const fn mints_collection(value: &Rvalue) -> bool {
    rvalue_mints_fresh_list(value)
        || matches!(
            value,
            Rvalue::Dict(..)
                | Rvalue::Set(..)
                | Rvalue::DictCopy { .. }
                | Rvalue::SetCopy { .. }
                | Rvalue::ListToSet { .. }
                | Rvalue::ListPairsToDict { .. }
        )
}
