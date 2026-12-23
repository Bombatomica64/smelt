//! List ascending fill: a length allocation every slot of which a counting
//! loop writes, in order, before anything reads it, is built by appending.
//!
//! `Array(n)` / `new Array(n)` / `Array.from({ length: n })` lower to
//! [`Rvalue::ListFromLength`], which materialises `n` holes because a read of
//! an unwritten slot must see one. The common use writes every slot at once:
//!
//! ```text
//! L = list_from_length n
//! i = 0
//! H:     c = i < n;  switch c ? Body : Exit
//! Body:  ..;  L[i] = v;  ..;  i = i + 1;  goto H
//! ```
//!
//! A hand-written port reserves the capacity and pushes. This pass proves the
//! shape and rewrites it to exactly that: `L = list_with_capacity n` and
//! `list_push L, v` in place of the store.
//!
//! # Requirements
//!
//! Behaviour: every element read, and every length read, sees what it would
//! have seen with the holes. That holds because nothing observes `L` between
//! the allocation and the loop's normal exit, and at the exit both forms hold
//! the same elements:
//!
//! * The store runs exactly once per iteration, at index `i`, and `i` counts
//!   the iterations from zero, so the k-th store writes index k of a list of
//!   length k: an append. The proof: `i` is defined only by `i = 0` before the
//!   loop and `i = i + 1` on the single back edge; the store's block dominates
//!   that back edge inside an acyclic body; every edge out of the body goes
//!   back to the header or ends the function.
//! * The loop runs `ceil(n)` times for a positive `n` (`i < n` over integers
//!   from zero) and not at all otherwise (zero, negative, `NaN`), and `n`
//!   cannot change: it is a constant or a local defined once, outside the loop.
//!   The allocation's length is `floor(max(n, 0))`, which is never more than
//!   that, so every hole is overwritten and the final lengths agree.
//! * `L` is read nowhere but the store until the loop exits through its header:
//!   not in the loop (which also keeps the stored value from reading it), not
//!   before the allocation, not by a closure (a capture is a read of the
//!   operand, and `L` must be captured by none). A path from the exit back
//!   into the loop (an enclosing loop) reaches the header only through the
//!   allocation, which starts a fresh list, after the previous one was
//!   completely filled. An exit by
//!   `return` or `throw` out of the function abandons `L` unread; an exit into
//!   a `catch` is an edge out of the body, which the proof refuses.
//! * `i` and `n` are not captured by any closure, so a call in the loop cannot
//!   change them behind the analysis.
//! * The loop does not `yield`: a suspended generator's `finally`, run by
//!   `.return()`, could read `L` through no edge the proof sees.
//!
//! Type preservation: only a store that converts nothing is rewritten (the
//! stored value already has `L`'s element type). `L` keeps its declared list type; the reserved list is
//! the same Rust list type, and the push stores the value the index store
//! stored, at the list's element type. The push's result goes to a new unread
//! temporary typed `None`.

use std::collections::{HashMap, HashSet};

use smelt_hir::Type;

use super::Pass;
use crate::{
    BasicBlock, BlockId, Body, Constant, LocalDecl, LocalId, LocalInit, LocalKind, Mir, Operand,
    Place, Rvalue, Statement, Terminator,
};

/// The list ascending fill pass; see the module docs.
#[derive(Debug, Default)]
pub struct ListAscendingFill;

impl Pass for ListAscendingFill {
    /// Applies the pass to every function and closure body of `mir`, returning
    /// true if it was modified.
    fn run(&self, mir: &mut Mir) -> bool {
        let captured = captured_locals_by_body(mir);
        let function_fills: Vec<Vec<Fill>> = mir
            .functions
            .iter()
            .enumerate()
            .map(|(index, function)| {
                let shut = captured.functions.get(index).cloned().unwrap_or_default();
                find_fills(function.body(), &shut, &mir.types)
            })
            .collect();
        let closure_fills: Vec<Vec<Fill>> = mir
            .closures
            .iter()
            .enumerate()
            .map(|(index, closure)| {
                let mut shut = captured.closures.get(index).cloned().unwrap_or_default();
                // A capture's target local is the enclosing function's binding.
                shut.extend(
                    closure
                        .captures
                        .iter()
                        .filter_map(|capture| capture.target_local),
                );
                let body = Body {
                    locals: &closure.locals,
                    blocks: &closure.blocks,
                };
                find_fills(body, &shut, &mir.types)
            })
            .collect();
        if function_fills
            .iter()
            .chain(&closure_fills)
            .all(Vec::is_empty)
        {
            return false;
        }
        // Interned only when there is a push to type, so a program with no
        // fill keeps its type table unchanged.
        let none_ty = mir.types.intern(Type::UNDEFINED);
        let mut changed = false;
        for (function, fills) in mir.functions.iter_mut().zip(&function_fills) {
            changed |= rewrite(&mut function.locals, &mut function.blocks, fills, none_ty);
        }
        for (closure, fills) in mir.closures.iter_mut().zip(&closure_fills) {
            changed |= rewrite(&mut closure.locals, &mut closure.blocks, fills, none_ty);
        }
        changed
    }
}

/// Per body, the locals some closure created in that body captures.
#[derive(Debug, Default)]
struct CapturedLocals {
    /// Indexed like `mir.functions`.
    functions: Vec<HashSet<LocalId>>,
    /// Indexed like `mir.closures`.
    closures: Vec<HashSet<LocalId>>,
}

/// Collects, for every body, the source locals of the closures it creates.
fn captured_locals_by_body(mir: &Mir) -> CapturedLocals {
    let of_blocks = |blocks: &[BasicBlock]| {
        let mut captured = HashSet::new();
        for statement in blocks.iter().flat_map(|block| &block.statements) {
            if let Some(Rvalue::Closure { id, .. }) = statement_value(statement)
                && let Some(closure) = mir.closure(*id)
            {
                captured.extend(closure.captures.iter().map(|capture| capture.source_local));
            }
        }
        captured
    };
    CapturedLocals {
        functions: mir
            .functions
            .iter()
            .map(|function| of_blocks(&function.blocks))
            .collect(),
        closures: mir
            .closures
            .iter()
            .map(|closure| of_blocks(&closure.blocks))
            .collect(),
    }
}

/// A position in a body: block index, statement index.
type At = (usize, usize);

/// One proven fill: where the allocation and the store are.
#[derive(Debug)]
struct Fill {
    /// The allocation `L = list_from_length n`.
    alloc: At,
    /// The store `L[i] = v`.
    store: At,
    /// The list `L`.
    list: LocalId,
}

/// Rewrites every proven fill in one body; true if any was rewritten.
fn rewrite(
    locals: &mut Vec<LocalDecl>,
    blocks: &mut [BasicBlock],
    fills: &[Fill],
    none_ty: smelt_hir::TypeId,
) -> bool {
    let mut changed = false;
    for fill in fills {
        let Some(span) = locals
            .get(usize::try_from(fill.list.0).unwrap_or(usize::MAX))
            .map(|decl| decl.span)
        else {
            continue;
        };
        let item = match statement_at(blocks, fill.store) {
            Some(Statement::AssignPlace {
                value: Rvalue::Use(stored),
                ..
            }) => stored.clone(),
            _ => continue,
        };
        let Some(Statement::Assign {
            value: alloc @ Rvalue::ListFromLength { .. },
            ..
        }) = statement_at(blocks, fill.alloc)
        else {
            continue;
        };
        let Rvalue::ListFromLength {
            length,
            length_checked,
        } = alloc.clone()
        else {
            continue;
        };
        *alloc = Rvalue::ListWithCapacity {
            capacity: length,
            capacity_checked: length_checked,
        };
        let dest = LocalId(u32::try_from(locals.len()).unwrap_or(u32::MAX));
        locals.push(LocalDecl {
            ty: none_ty,
            kind: LocalKind::Temp,
            span,
            init: LocalInit::Definite,
        });
        if let Some(store) = statement_at(blocks, fill.store) {
            *store = Statement::Assign {
                dest,
                value: Rvalue::ListPush {
                    list: Operand::Copy(Place::Local(fill.list)),
                    item,
                },
            };
        }
        changed = true;
    }
    changed
}

/// The statement at `at`, for rewriting.
fn statement_at(blocks: &mut [BasicBlock], at: At) -> Option<&mut Statement> {
    blocks
        .get_mut(at.0)
        .and_then(|block| block.statements.get_mut(at.1))
}

/// Every allocation in `body` the module docs' proof covers.
fn find_fills(
    body: Body<'_>,
    shut: &HashSet<LocalId>,
    types: &smelt_hir::TypeInterner,
) -> Vec<Fill> {
    let graph = Graph {
        body,
        index_of: body
            .blocks
            .iter()
            .enumerate()
            .map(|(index, block)| (block.id, index))
            .collect(),
        shut,
        types,
    };
    let mut fills = Vec::new();
    for (block_index, block) in body.blocks.iter().enumerate() {
        for (statement_index, statement) in block.statements.iter().enumerate() {
            if let Statement::Assign {
                dest,
                value: Rvalue::ListFromLength { length, .. },
            } = statement
                && let Some(store) = graph.prove((block_index, statement_index), *dest, length)
            {
                fills.push(Fill {
                    alloc: (block_index, statement_index),
                    store,
                    list: *dest,
                });
            }
        }
    }
    fills
}

/// The rvalue a statement evaluates, whatever it stores into.
const fn statement_value(statement: &Statement) -> Option<&Rvalue> {
    match statement {
        Statement::Assign { value, .. }
        | Statement::AssignPlace { value, .. }
        | Statement::DictEntryUpdate { value, .. } => Some(value),
        Statement::StorageLive(_) => None,
    }
}

/// The value a statement stores into a whole local (`x = v`, either form).
const fn whole_local_value(statement: &Statement) -> Option<&Rvalue> {
    match statement {
        Statement::Assign { value, .. }
        | Statement::AssignPlace {
            place: Place::Local(_),
            value,
        } => Some(value),
        Statement::AssignPlace { .. }
        | Statement::DictEntryUpdate { .. }
        | Statement::StorageLive(_) => None,
    }
}

/// The local a plain `copy x` / `move x` operand reads.
const fn plain_local(operand: &Operand) -> Option<LocalId> {
    match operand {
        Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => Some(*local),
        Operand::Copy(_) | Operand::Move(_) | Operand::Const(_) => None,
    }
}

/// Whether `operand` is the constant `value`, spelled as an int or a float.
fn is_number(operand: &Operand, value: i32) -> bool {
    match operand {
        Operand::Const(Constant::Int(int)) => *int == i64::from(value),
        Operand::Const(Constant::Float(float)) => float.to_bits() == f64::from(value).to_bits(),
        Operand::Const(_) | Operand::Copy(_) | Operand::Move(_) => false,
    }
}

/// Whether two operands name the same numeric constant or the same local.
fn same_value(left: &Operand, right: &Operand) -> bool {
    match (left, right) {
        (Operand::Const(Constant::Int(lhs)), Operand::Const(Constant::Int(rhs))) => lhs == rhs,
        (Operand::Const(Constant::Float(lhs)), Operand::Const(Constant::Float(rhs))) => {
            lhs.to_bits() == rhs.to_bits()
        }
        _ => plain_local(left).is_some_and(|local| plain_local(right) == Some(local)),
    }
}

/// Whether a block reads `local` in any statement or its terminator.
fn block_reads(block: &BasicBlock, local: LocalId) -> bool {
    block
        .statements
        .iter()
        .any(|statement| statement.reads_local(local))
        || block
            .terminator
            .as_ref()
            .is_some_and(|terminator| terminator.reads_local(local))
}

/// Whether a block defines `local` in any statement or its terminator.
fn block_defines(block: &BasicBlock, local: LocalId) -> bool {
    block
        .statements
        .iter()
        .any(|statement| statement.defs() == Some(local))
        || block.terminator.as_ref().and_then(Terminator::defs) == Some(local)
}

/// One body's control-flow graph, by block index, with the facts the proof
/// reads.
struct Graph<'a> {
    /// The body.
    body: Body<'a>,
    /// Block id to block index.
    index_of: HashMap<BlockId, usize>,
    /// Locals a closure may read or write behind the analysis.
    shut: &'a HashSet<LocalId>,
    /// The type table.
    types: &'a smelt_hir::TypeInterner,
}

/// The loop the proof found: its blocks by index and its counter.
struct Loop {
    /// The block holding the allocation, ending in `goto header`.
    entry: usize,
    /// The header `c = i < n; switch c ? body : exit`.
    header: usize,
    /// The first block of the loop body.
    first: usize,
    /// The block after the loop.
    exit: usize,
    /// The body's single block jumping back to the header.
    latch: usize,
    /// Every block of the body.
    region: HashSet<usize>,
    /// The counter `i`.
    counter: LocalId,
}

impl Graph<'_> {
    /// The block at `index`.
    fn block(&self, index: usize) -> Option<&BasicBlock> {
        self.body.blocks.get(index)
    }

    /// The successors of block `index`; `None` if one names no block.
    fn successors(&self, index: usize) -> Option<Vec<usize>> {
        self.block(index)?
            .terminator
            .as_ref()?
            .successors()
            .into_iter()
            .map(|id| self.index_of.get(&id).copied())
            .collect()
    }

    /// Blocks reachable from `start` (inclusive) without entering `stop`.
    fn reachable(&self, start: usize, stop: &[usize]) -> Option<HashSet<usize>> {
        let mut seen = HashSet::new();
        let mut work = vec![start];
        while let Some(index) = work.pop() {
            if stop.contains(&index) || !seen.insert(index) {
                continue;
            }
            work.extend(self.successors(index)?);
        }
        Some(seen)
    }

    /// Whether the edges inside `region` form no cycle (Kahn's algorithm).
    fn is_acyclic(&self, region: &HashSet<usize>) -> Option<bool> {
        let mut inside: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut in_degree: HashMap<usize, usize> = region.iter().map(|&index| (index, 0)).collect();
        for &index in region {
            let targets: Vec<usize> = self
                .successors(index)?
                .into_iter()
                .filter(|target| region.contains(target))
                .collect();
            for target in &targets {
                if let Some(degree) = in_degree.get_mut(target) {
                    *degree = degree.saturating_add(1);
                }
            }
            inside.insert(index, targets);
        }
        let mut ready: Vec<usize> = in_degree
            .iter()
            .filter(|(_, degree)| **degree == 0)
            .map(|(index, _)| *index)
            .collect();
        let mut removed = 0_usize;
        while let Some(index) = ready.pop() {
            removed = removed.saturating_add(1);
            for target in inside.get(&index).into_iter().flatten() {
                if let Some(degree) = in_degree.get_mut(target) {
                    *degree = degree.saturating_sub(1);
                    if *degree == 0 {
                        ready.push(*target);
                    }
                }
            }
        }
        Some(removed == region.len())
    }

    /// Proves the module docs' shape for `list = list_from_length length` at
    /// `alloc`; returns the store's position on success.
    fn prove(&self, alloc: At, list: LocalId, length: &Operand) -> Option<At> {
        let decl = self.body.local_decl(list)?;
        if decl.init != LocalInit::Definite
            || self.shut.contains(&list)
            || !matches!(self.types.get(decl.ty), Some(Type::List(_)))
            || self.body.assignment_count(list) != 1
        {
            return None;
        }
        // `n` cannot change: a constant, or a local defined at most once and
        // captured by nothing (where that definition is, is checked below).
        let bound = plain_local(length);
        let stable = bound.map_or_else(
            || {
                matches!(
                    length,
                    Operand::Const(Constant::Int(_) | Constant::Float(_))
                )
            },
            |local| !self.shut.contains(&local) && self.body.assignment_count(local) <= 1,
        );
        if !stable {
            return None;
        }
        let found = self.find_loop(alloc, list, length)?;
        // Nothing in the entry block reads the list except the allocation, and
        // `n` is not redefined after the allocation read it.
        let entry = self.block(found.entry)?;
        let (before, rest) = entry.statements.split_at(alloc.1);
        let after = rest.get(1..)?;
        if before
            .iter()
            .chain(after)
            .any(|statement| statement.reads_local(list))
            || bound.is_some_and(|local| {
                after
                    .iter()
                    .any(|statement| statement.defs() == Some(local))
                    || block_defines(self.block(found.header).unwrap_or(entry), local)
                    || found.region.iter().any(|&index| {
                        self.block(index)
                            .is_some_and(|block| block_defines(block, local))
                    })
            })
        {
            return None;
        }
        let store = self.single_store(&found, list)?;
        self.only_read_after_exit(&found, list)?;
        Some(store)
    }

    /// The counting loop the allocation at `alloc` flows into, if it has the
    /// module docs' shape (everything but the uses of the list itself).
    fn find_loop(&self, alloc: At, list: LocalId, length: &Operand) -> Option<Loop> {
        let entry_index = alloc.0;
        let entry = self.block(entry_index)?;
        let Some(Terminator::Goto(header_id)) = &entry.terminator else {
            return None;
        };
        let header = *self.index_of.get(header_id)?;
        // The header: `c = i < n; switch c ? body : exit`, nothing else.
        let header_block = self.block(header)?;
        let [
            Statement::Assign {
                dest: cond,
                value: Rvalue::Binary { op, lhs, rhs },
            },
        ] = header_block.statements.as_slice()
        else {
            return None;
        };
        let (counter_operand, compared) = if matches!(op, smelt_hir::BinOp::Lt) {
            (lhs, rhs)
        } else if matches!(op, smelt_hir::BinOp::Gt) {
            (rhs, lhs)
        } else {
            return None;
        };
        let counter = plain_local(counter_operand)?;
        if !same_value(compared, length) || counter == list || self.shut.contains(&counter) {
            return None;
        }
        let Some(Terminator::Switch {
            cond: switch_cond,
            then_block,
            else_block,
        }) = &header_block.terminator
        else {
            return None;
        };
        if plain_local(switch_cond) != Some(*cond) || self.body.read_count(*cond) != 1 {
            return None;
        }
        let first = *self.index_of.get(then_block)?;
        let exit = *self.index_of.get(else_block)?;
        // The loop body: what the true branch reaches without re-entering the
        // header. Every edge out of it goes back to the header: a `break` and a
        // throw into a `catch` fail this, a `continue` that skips the store
        // fails the dominance check. `return`/`throw` out of the function have
        // no successors.
        let region = self.reachable(first, &[header])?;
        if region.contains(&entry_index) || region.contains(&exit) || first == header {
            return None;
        }
        let mut latches = Vec::new();
        for &index in &region {
            for successor in self.successors(index)? {
                if successor == header {
                    latches.push(index);
                } else if !region.contains(&successor) {
                    return None;
                }
            }
        }
        // One back edge, and no cycle inside the body (an inner loop could run
        // the store more than once per iteration).
        let &[latch] = latches.as_slice() else {
            return None;
        };
        if !self.is_acyclic(&region)? {
            return None;
        }
        // A `yield` in the loop suspends with `L` half filled, and a
        // generator's `finally` that runs on `.return()` is reached by no CFG
        // edge.
        let yields = |block: &BasicBlock| {
            block.statements.iter().any(|statement| {
                matches!(
                    statement_value(statement),
                    Some(Rvalue::GeneratorYield { .. })
                )
            })
        };
        if region
            .iter()
            .any(|&index| self.block(index).is_none_or(yields))
        {
            return None;
        }
        // The header's predecessors are exactly the entry block and the latch.
        for index in 0..self.body.blocks.len() {
            if index != entry_index && index != latch && self.successors(index)?.contains(&header) {
                return None;
            }
        }
        let found = Loop {
            entry: entry_index,
            header,
            first,
            exit,
            latch,
            region,
            counter,
        };
        self.counts_up_from_zero(&found)?;
        Some(found)
    }

    /// The counter is `i = 0` in the entry block and `i = i + 1` in the latch,
    /// with no other definition anywhere; returns the increment's index.
    fn counts_up_from_zero(&self, found: &Loop) -> Option<usize> {
        let counter = found.counter;
        if self.body.assignment_count(counter) != 2 {
            return None;
        }
        let entry = self.block(found.entry)?;
        let init = entry
            .statements
            .iter()
            .rposition(|statement| statement.defs() == Some(counter))?;
        let Some(Rvalue::Use(zero)) = entry.statements.get(init).and_then(whole_local_value) else {
            return None;
        };
        let latch = self.block(found.latch)?;
        let step_at = latch
            .statements
            .iter()
            .position(|statement| statement.defs() == Some(counter))?;
        let Some(Rvalue::Binary {
            op: smelt_hir::BinOp::Add,
            lhs: step_from,
            rhs: step_by,
        }) = latch.statements.get(step_at).and_then(whole_local_value)
        else {
            return None;
        };
        (is_number(zero, 0) && plain_local(step_from) == Some(counter) && is_number(step_by, 1))
            .then_some(step_at)
    }

    /// The single store `L[i] = v` in the loop, whose value does not read `L`,
    /// with nothing else in the loop or the header reading `L`; it runs on
    /// every iteration (its block dominates the latch, and in the latch itself
    /// it comes before the increment).
    fn single_store(&self, found: &Loop, list: LocalId) -> Option<At> {
        let mut store = None;
        for &index in found.region.iter().chain(std::iter::once(&found.header)) {
            let block = self.block(index)?;
            for (at, statement) in block.statements.iter().enumerate() {
                if !statement.reads_local(list) {
                    continue;
                }
                let Statement::AssignPlace {
                    place:
                        Place::Index {
                            base,
                            index: stored_at,
                            ..
                        },
                    value: Rvalue::Use(item),
                } = statement
                else {
                    return None;
                };
                let index_is_counter = plain_local(stored_at) == Some(found.counter);
                if *base != list
                    || !index_is_counter
                    || item.reads_local(list)
                    || !self.stores_at_element_type(list, item)
                    || store.is_some()
                {
                    return None;
                }
                store = Some((index, at));
            }
            if block
                .terminator
                .as_ref()
                .is_some_and(|terminator| terminator.reads_local(list))
            {
                return None;
            }
        }
        let (store_block, store_at) = store?;
        let step_at = self.counts_up_from_zero(found)?;
        let dominates = if store_block == found.latch {
            store_at < step_at
        } else {
            store_block == found.first
                || !self
                    .reachable(found.first, &[found.header, store_block])?
                    .contains(&found.latch)
        };
        dominates.then_some((store_block, store_at))
    }

    /// Whether `item` already has `list`'s element type, so storing it
    /// converts nothing: a local of that type, an element of a list of that
    /// element type, or a number constant into a number list. A store that
    /// converts (a `T` into an `unknown[]`) is left as it is: the push would
    /// render that conversion through another seam than the store does, and
    /// the generic decision judges the two differently.
    fn stores_at_element_type(&self, list: LocalId, item: &Operand) -> bool {
        let element_of = |local: LocalId| {
            self.body
                .local_decl(local)
                .and_then(|decl| match self.types.get(decl.ty) {
                    Some(Type::List(element)) => Some(*element),
                    _ => None,
                })
        };
        let Some(element) = element_of(list) else {
            return false;
        };
        match item {
            Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => self
                .body
                .local_decl(*local)
                .is_some_and(|decl| decl.ty == element),
            Operand::Copy(Place::Index { base, .. }) | Operand::Move(Place::Index { base, .. }) => {
                element_of(*base) == Some(element)
            }
            Operand::Const(Constant::Float(_)) => {
                matches!(self.types.get(element), Some(Type::Float))
            }
            Operand::Const(Constant::Int(_)) => matches!(self.types.get(element), Some(Type::Int)),
            Operand::Copy(_) | Operand::Move(_) | Operand::Const(_) => false,
        }
    }

    /// No block outside the entry, the header, the loop and what follows the
    /// exit reads `L`. After the exit anything may: a path from there back
    /// into the loop (an enclosing loop) enters the header only through the
    /// entry block, so it runs the allocation again and fills a fresh list;
    /// the old one is complete, and no closure holds `L` (it is not captured).
    fn only_read_after_exit(&self, found: &Loop, list: LocalId) -> Option<()> {
        let after_exit = self.reachable(found.exit, &[found.entry])?;
        let stray = self.body.blocks.iter().enumerate().any(|(index, block)| {
            index != found.entry
                && index != found.header
                && !found.region.contains(&index)
                && !after_exit.contains(&index)
                && block_reads(block, list)
        });
        (!stray).then_some(())
    }
}
