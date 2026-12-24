//! The loops over a Python `dict` or `set` whose code may write the collection
//! they walk.
//!
//! `CPython` raises at the step after the one that changed the size of the
//! collection, so lowering checks the size on every step. A loop whose code
//! writes no collection the walked one could be never fails that check.

use std::collections::HashSet;

use super::{Analysis, Effect, Frame, LocalTarget, Written};
use crate::{BodyKey, LocalId, Mir};

/// One checked step of a loop over a collection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionStep {
    /// The body holding the loop.
    pub body: BodyKey,
    /// The collection walked: a local the loop does not assign.
    pub collection: LocalId,
    /// The blocks of the loop, by index.
    pub blocks: HashSet<usize>,
}

/// For each of `steps`, whether the code of its loop may write the collection
/// walked, or may not be proven to leave it alone.
pub fn collection_walks_that_write(mir: &Mir, steps: &[&CollectionStep]) -> Vec<bool> {
    loops_that_write(mir, steps, Written::Collections)
}

/// For each of `steps`, whether the code of its loop may take a property away
/// from the object walked, or may not be proven not to. The same question,
/// about fewer writes.
pub fn enumerations_that_delete(mir: &Mir, steps: &[&CollectionStep]) -> Vec<bool> {
    loops_that_write(mir, steps, Written::Removals)
}

/// For each of `steps`, whether the code of its loop may make one of the
/// `written` writes to the collection walked.
fn loops_that_write(mir: &Mir, steps: &[&CollectionStep], written: Written) -> Vec<bool> {
    let mut analysis = Analysis::of(mir, written);
    analysis.solve_effects();
    // Per step, the requirements on the body's callers under which its loop
    // leaves the collection alone; `None` where nothing rules a write out.
    let resting: Vec<_> = steps
        .iter()
        .map(|step| {
            let body = analysis
                .bodies
                .iter()
                .find(|facts| facts.key == step.body)?;
            let mut effect = Effect::default();
            super::for_each_site(body.blocks, |(block, _), statement, terminator| {
                if usize::try_from(block).is_ok_and(|index| step.blocks.contains(&index)) {
                    effect.merge(analysis.site_effect(Frame::root(body), statement, terminator));
                }
            });
            Analysis::interpret(body, &effect, LocalTarget::Local(step.collection)).ok()
        })
        .collect();
    let solved = analysis.solve_requirements(resting.iter().flatten().flatten().copied());
    resting
        .into_iter()
        .map(|requirements| {
            requirements.is_none_or(|rests_on| {
                rests_on
                    .iter()
                    .any(|requirement| !matches!(solved.get(requirement), Some(Ok(_))))
            })
        })
        .collect()
}
