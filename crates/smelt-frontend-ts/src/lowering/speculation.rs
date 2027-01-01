//! Lowering that is undone: a probe asks what a subtree would type as, and only
//! the answer survives.
//!
//! Expressions land in the current body and closure bodies in the crate, so a
//! probe that keeps them leaves orphans behind, and MIR lowers every crate body
//! whether an expression refers to it or not. A probe that declared an item
//! (a class expression, a lifted function) keeps its bodies: the item is
//! registered by id in the builder's name tables and owns them.
//!
//! Lowering also LOGS: every erasure decision is appended to
//! `krate.erasures`, and the gated unknown and typedness reports explain
//! avoidable erasure from that log. A discarded probe's records describe
//! values that do not exist, so they are rolled back with the bodies; a
//! probe that declared an item keeps them with it.
//!
//! A body lowered to see whether it settles (`decls/overload_bodies.rs`) is a try of
//! its own ([`ModuleBuilder::begin_try`]): it declares records and names types that
//! the tables of the builder hold from then on, so those stay, and the program has
//! them only where something else names them.
//!
//! Prefer [`ModuleBuilder::speculate`], which rolls back on every exit that
//! does not keep the probe, an early `?` included. The narrowing stack needs
//! no entry here: it is only pushed through `with_narrowing`, which restores
//! it on every exit (`state::local_scope`).

use std::ops::Range;

use smelt_hir::{Body, BodyId, Item, ItemId};

use crate::SmeltError;

use super::ModuleBuilder;
use super::body_arena::BodyArena as _;

/// What a [`ModuleBuilder::roll_back_to`] returns to.
#[derive(Debug, Clone, Copy)]
pub(in crate::lowering) struct SpeculationMark {
    /// Expressions of the current body.
    exprs: usize,
    /// Bodies of the crate.
    bodies: usize,
    /// Items of the crate.
    items: usize,
    /// Erasure records of the crate.
    erasures: usize,
    /// Identity slots created (`HirCtx::identity_slot_log`).
    identity_slots: usize,
}

/// What a [`ModuleBuilder::end_try`] returns to.
#[derive(Debug, Clone, Copy)]
pub(in crate::lowering) struct TryMark {
    /// Items of the crate.
    items: usize,
    /// Bodies of the crate.
    bodies: usize,
    /// `HirCtx::tried_items`.
    tried_items: usize,
    /// `HirCtx::tried_bodies`.
    tried_bodies: usize,
    /// `Crate::accessor_fields`.
    accessor_fields: usize,
    /// `Crate::keyed_record_reads`.
    keyed_record_reads: usize,
    /// `Crate::open_keyed_records`.
    open_keyed_records: usize,
}

/// How many come before `id` that are in none of the ranges `tried`.
fn number_without(tried: &[Range<usize>], id: u32) -> usize {
    let index = usize::try_from(id).unwrap_or(usize::MAX);
    let before = tried.iter().filter(|range| range.start < index);
    index.saturating_sub(before.map(ExactSizeIterator::len).sum())
}

impl ModuleBuilder<'_> {
    /// Begin a try: what is lowered until [`Self::end_try`] may not be in the
    /// program.
    pub(in crate::lowering) fn begin_try(&mut self) -> TryMark {
        let (tried_items, tried_bodies) = (self.ctx.tried_items.len(), self.ctx.tried_bodies.len());
        let krate = &mut self.ctx.krate;
        krate.types.begin_try();
        TryMark {
            bodies: krate.bodies.len(),
            tried_items,
            tried_bodies,
            items: krate.items.len(),
            accessor_fields: krate.accessor_fields.len(),
            keyed_record_reads: krate.keyed_record_reads.len(),
            open_keyed_records: krate.open_keyed_records.len(),
        }
    }

    /// End the try begun at `mark`. What it noted of the program stays only if it
    /// `is_kept`; the records it made are in the program where something names them.
    pub(in crate::lowering) fn end_try(&mut self, mark: TryMark, is_kept: bool) {
        let krate = &mut self.ctx.krate;
        krate.types.end_try(is_kept);
        let made = krate.items.iter().zip(0..).skip(mark.items);
        let records = made.filter(|(item, _)| matches!(item, Item::Interface(_)));
        krate
            .tried_records
            .extend(records.map(|(_, index)| ItemId(index)));
        if !is_kept {
            // Those of the tries inside this one are among them.
            let items = mark.items..krate.items.len();
            let bodies = mark.bodies..krate.bodies.len();
            for (tried, before, made) in [
                (&mut self.ctx.tried_items, mark.tried_items, items),
                (&mut self.ctx.tried_bodies, mark.tried_bodies, bodies),
            ] {
                tried.truncate(before);
                tried.extend(Some(made).filter(|made| !made.is_empty()));
            }
            krate.accessor_fields.truncate(mark.accessor_fields);
            krate.keyed_record_reads.truncate(mark.keyed_record_reads);
            krate.open_keyed_records.truncate(mark.open_keyed_records);
        }
    }

    /// The number of `item` among the items of the crate, without those declared for
    /// bodies that were lowered and not kept: a generated name has it, so that it is the
    /// same without them.
    pub(in crate::lowering) fn item_number(&self, item: ItemId) -> usize {
        number_without(&self.ctx.tried_items, item.0)
    }

    /// The number of `body` among the bodies of the crate, as [`Self::item_number`].
    pub(in crate::lowering) fn body_number(&self, body: BodyId) -> usize {
        number_without(&self.ctx.tried_bodies, body.0)
    }

    /// Mark the lowering state before a probe of `body`.
    pub(in crate::lowering) fn speculation_mark(&self, body: &Body) -> SpeculationMark {
        SpeculationMark {
            exprs: body.exprs.len(),
            bodies: self.ctx.krate.bodies.len(),
            items: self.ctx.krate.items.len(),
            erasures: self.ctx.krate.erasures.len(),
            identity_slots: self.ctx.identity_slot_log.len(),
        }
    }

    /// Whether lowering since `mark` declared an item, which
    /// [`Self::roll_back_to`] keeps with its bodies and erasure records.
    pub(in crate::lowering) fn speculation_declared_items(&self, mark: SpeculationMark) -> bool {
        self.ctx.krate.items.len() != mark.items
    }

    /// Discard what lowering added to `body` and the crate since `mark`; true
    /// when `body` had grown.
    pub(in crate::lowering) fn roll_back_to(
        &mut self,
        mark: SpeculationMark,
        body: &mut Body,
    ) -> bool {
        let grew = body.exprs.len() > mark.exprs;
        body.truncate_exprs(mark.exprs);
        self.discard_kept_receivers_after(mark.exprs);
        self.discard_identity_slots_after(mark);
        if self.ctx.krate.items.len() == mark.items {
            self.ctx.krate.bodies.truncate(mark.bodies);
            self.ctx.krate.erasures.truncate(mark.erasures);
        }
        grew
    }

    /// Remove the identity slots a discarded probe created, when they are the
    /// only items it added: a value read the probe lowered and dropped must
    /// not leave a slot (and its initializer) that nothing reads.
    fn discard_identity_slots_after(&mut self, mark: SpeculationMark) {
        let Some(&(_, first_items)) = self.ctx.identity_slot_log.get(mark.identity_slots) else {
            return;
        };
        // Items the probe declared before its first slot, or between slots,
        // are registered by name and keep everything (see the module docs).
        let only_slots = first_items == mark.items
            && self
                .ctx
                .identity_slot_log
                .get(mark.identity_slots..)
                .unwrap_or_default()
                .windows(2)
                .all(|pair| matches!(pair, [(_, before), (_, after)] if *after == before + 2))
            && self
                .ctx
                .identity_slot_log
                .last()
                .is_some_and(|&(_, last)| self.ctx.krate.items.len() == last + 2);
        if !only_slots {
            return;
        }
        for (key, _) in self.ctx.identity_slot_log.drain(mark.identity_slots..) {
            self.ctx.identity_slots.remove(&key);
        }
        self.ctx.krate.items.truncate(mark.items);
        self.ctx.items_truncated_to(mark.items);
    }

    /// Run `probe`, then discard everything it added to the crate, the items
    /// it declared and their bodies included.
    ///
    /// Only for a probe whose builder is dropped right after, so that no name
    /// table still names a discarded item: the early phase of an import cycle
    /// lowers a function body to learn its return type
    /// (`module_init::import_cycles`), and the module's own lowering lowers
    /// it again.
    pub(in crate::lowering) fn discarding_everything<T>(
        &mut self,
        probe: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let items = self.ctx.krate.items.len();
        let bodies = self.ctx.krate.bodies.len();
        let erasures = self.ctx.krate.erasures.len();
        let identity_slots = self.ctx.identity_slot_log.len();
        let result = probe(self);
        for (key, _) in self.ctx.identity_slot_log.drain(identity_slots..) {
            self.ctx.identity_slots.remove(&key);
        }
        self.ctx.krate.items.truncate(items);
        self.ctx.items_discarded_from(items);
        self.ctx.krate.bodies.truncate(bodies);
        self.ctx.krate.erasures.truncate(erasures);
        result
    }

    /// Run `probe` and keep what it lowered only when it returns `Ok(Some(_))`.
    ///
    /// `Ok(None)` (the probe declined) and `Err` (it failed, through any
    /// early `?`) both roll everything it added back to the state before it
    /// ran, so no exit path can leave a half-lowered probe behind.
    pub(in crate::lowering) fn speculate<T>(
        &mut self,
        body: &mut Body,
        probe: impl FnOnce(&mut Self, &mut Body) -> Result<Option<T>, SmeltError>,
    ) -> Result<Option<T>, SmeltError> {
        let mark = self.speculation_mark(body);
        let result = probe(self, body);
        if !matches!(result, Ok(Some(_))) {
            self.roll_back_to(mark, body);
        }
        result
    }

    /// [`Self::speculate`] for a probe that may push statements or updates of
    /// its own (`xs[i++]`): they reach the current block only when the probe
    /// is kept.
    pub(in crate::lowering) fn speculate_statements<T>(
        &mut self,
        span: smelt_hir::Span,
        body: &mut Body,
        probe: impl FnOnce(&mut Self, &mut Body) -> Result<Option<T>, SmeltError>,
    ) -> Result<Option<T>, SmeltError> {
        let block = body.push_block(span);
        let updates = self.deferred_update_count();
        let result = self.with_stmt_block(block, |this| this.speculate(body, probe));
        if matches!(result, Ok(Some(_))) {
            let kept = body
                .block_at_mut(block)
                .map_or_default(|entry| std::mem::take(&mut entry.stmts));
            let sink = self.stmt_sink_block(body);
            if let Some(entry) = body.block_at_mut(sink) {
                entry.stmts.extend(kept);
            }
        } else {
            self.forget_deferred_updates_after(updates);
        }
        result
    }
}
