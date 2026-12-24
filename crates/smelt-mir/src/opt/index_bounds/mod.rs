//! In-bounds list reads: `xs[i]` where the program proves the index in range.
//!
//! A hand port of `for (let i = 0; i < xs.length; i++) s += xs[i]` writes
//! `xs[i]`, not `xs.get(i).cloned().unwrap_or(undefined)`: the loop proves the
//! index in range. This pass makes that proof. It makes the same one for a store
//! `xs[i] = v`, which appends at the length and leaves a gap past it.
//!
//! # Requirements
//!
//! * **Behavioral.** A list read or store is marked [`crate::IndexBounds::ProvenInBounds`]
//!   only when, on every run reaching it, its index is an integer with
//!   `0 <= index <= len(list) - 1`. There `Vec::get(i).cloned().unwrap_or_else(missing)`
//!   and `vec[i].clone()` return the same value (an in-range hole is the hole
//!   value both ways). Codegen keeps Rust's own bounds check (`[]`, never
//!   `get_unchecked`): a wrong fact would panic, never read a wrong value or
//!   cause UB.
//! * **Type preservation.** No type changes: element types, `FixedInt` widths
//!   and every erasure are untouched; only the read's spelling changes.
//!
//! # How a fact is proven
//!
//! 1. Variables ([`transfer`]): `FixedInt` locals (`IntegerRange` proved them
//!    integers in `[-2^53, 2^53]`) and one length per list local.
//! 2. What is known at a point is a set of difference bounds `x - y <= c`
//!    ([`zone`]). Definitions and guards on integer comparisons add bounds; any
//!    step that may run source code or resize a list forgets the lengths it can
//!    reach.
//! 3. A forward dataflow ([`flow`]) carries them along the control-flow graph:
//!    merges keep what every incoming state gives, loop heads what every
//!    iteration keeps.
//! 4. A read or store at `xs[i]` is in bounds where `0 - i <= 0` and `i - len xs <= -1`.
//!
//! The rules of [`zone`], [`shrink`] and [`flow`] are proved in `AnTT` on a model of them
//! (`docs/antt-proofs.md`). Trusted are the translation in [`transfer`], its
//! kill rules, and that this code does what the model does.
//!
//! # What is not handled (left `Total`)
//!
//! Python bodies, generators, string reads, reads and stores with an unproven
//! `number`, lists reached through a field, and any read
//! inside a fused dictionary update.

mod flow;
mod shrink;
mod transfer;
mod zone;

pub(super) use self::transfer::Facts;

#[cfg(test)]
mod cases;
#[cfg(test)]
mod tests;

use std::collections::HashSet;

use self::flow::{Flow, States};
use self::transfer::Vars;
use crate::list_escape::{BodyKey, ListLocalClass, analyze_list_escapes};
use crate::{BasicBlock, BlockId, LocalDecl, LocalId, Mir, Statement};
use smelt_hir::{Language, TypeInterner};

/// The in-bounds pass; see the module documentation.
#[derive(Debug, Clone, Copy, Default)]
pub struct InBoundsReads;

impl InBoundsReads {
    /// Marks every provably in-bounds list read and store of every TypeScript body.
    /// Returns whether there was one.
    pub fn run(self, mir: &mut Mir) -> bool {
        let escapes = analyze_list_escapes(mir);
        let confined_of = |key: BodyKey| -> HashSet<LocalId> {
            escapes
                .iter()
                .find(|body| body.key == key)
                .map_or_default(|body| {
                    body.locals
                        .iter()
                        .filter(|fact| {
                            matches!(
                                fact.class,
                                ListLocalClass::LocalImmutable | ListLocalClass::LocalMutated
                            )
                        })
                        .map(|fact| fact.local)
                        .collect()
                })
        };
        let Mir {
            functions,
            closures,
            types,
            ..
        } = mir;
        let mut marked = false;
        for function in functions.iter_mut() {
            if function.is_generator || function.language != Language::TypeScript {
                continue;
            }
            marked |= mark_body(
                &function.locals,
                &mut function.blocks,
                function.entry,
                types,
                Reach {
                    confined: confined_of(BodyKey::Function(function.id)),
                    captured: HashSet::new(),
                },
            );
        }
        for closure in closures.iter_mut() {
            if closure.is_generator || closure.language != Language::TypeScript {
                continue;
            }
            marked |= mark_body(
                &closure.locals,
                &mut closure.blocks,
                closure.entry,
                types,
                Reach {
                    confined: confined_of(BodyKey::Closure(closure.id)),
                    captured: closure
                        .captures
                        .iter()
                        .filter_map(|capture| capture.target_local)
                        .collect(),
                },
            );
        }
        marked
    }
}

/// What code outside a body can do to its locals.
struct Reach {
    /// Lists only reachable through their own name (`list_escape`).
    confined: HashSet<LocalId>,
    /// Locals a closure shares, so any call may write them.
    captured: HashSet<LocalId>,
}

/// Analyses and marks one body. `reach` holds the captures the body takes from
/// the one that made it; [`Vars::new`] adds those of the closures it makes.
fn mark_body(
    locals: &[LocalDecl],
    blocks: &mut [BasicBlock],
    entry: BlockId,
    types: &TypeInterner,
    reach: Reach,
) -> bool {
    let vars = Vars::new(locals, blocks, types, reach, &HashSet::new());
    if vars.is_empty() {
        return false;
    }
    let states = Flow::new(blocks, &vars).solve(entry);
    flow::mark(blocks, &vars, &states)
}

/// How the integers of a body relate, for [`IntegerRange`](super::IntegerRange):
/// the facts of this pass, about `number`s that are not proven integers yet.
///
/// They hold for as long as those `number`s are exact integers. Whoever asks has
/// to show that no step makes one that is not.
pub(super) struct Relations {
    /// The variables.
    vars: Vars,
    /// The facts on entry to each block that a run reaches.
    states: States,
}

impl Relations {
    /// The facts of a body when `integers` hold integers. The body shares
    /// `captured` with the one that made it. `None` if there is nothing to relate.
    pub(super) fn new(
        locals: &[LocalDecl],
        blocks: &[BasicBlock],
        entry: BlockId,
        types: &TypeInterner,
        captured: HashSet<LocalId>,
        integers: &HashSet<LocalId>,
    ) -> Option<Self> {
        let reach = Reach {
            confined: HashSet::new(),
            captured,
        };
        let vars = Vars::new(locals, blocks, types, reach, integers);
        if vars.is_empty() {
            return None;
        }
        let states = Flow::new(blocks, &vars).solve(entry);
        Some(Self { vars, states })
    }

    /// The facts on entry to `block`.
    pub(super) fn on_entry(&self, block: usize) -> Option<Facts> {
        self.states.get(&block).cloned()
    }

    /// The facts after `statement`, if a run gets there.
    pub(super) fn after(&self, statement: &Statement, mut facts: Facts) -> Option<Facts> {
        let reached = self.vars.apply(statement, &mut facts);
        reached.is_ok().then_some(facts)
    }

    /// `facts`, and that no integer is outside the ends `known` gives it (the
    /// bounds of `-x` and of `x`), nor a list longer than `longest`. `None` where
    /// they contradict each other: no run gets there.
    pub(super) fn confined(
        &self,
        mut facts: Facts,
        longest: i64,
        known: impl Fn(LocalId) -> (zone::Bound, zone::Bound),
    ) -> Option<Facts> {
        let reached = self.vars.confine(&mut facts, longest, known);
        reached.is_ok().then_some(facts)
    }

    /// The bounds of `-local` and of `local`.
    pub(super) fn ends(&self, facts: &Facts, local: LocalId) -> (zone::Bound, zone::Bound) {
        self.vars.ends(facts, local)
    }
}
