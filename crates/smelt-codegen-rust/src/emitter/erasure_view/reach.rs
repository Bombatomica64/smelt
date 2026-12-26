//! Whether a second loss reaches an erased use.
//!
//! A use names one origin, its first loss. A use can be erased for another
//! reason as well: a second erased part of its type, or another value that
//! flows into it. Giving the first origin its type leaves such a use erased.
//!
//! The places are the graph of [`Walk::expand`]; each is given up to two
//! distinct origins that reach it, which is what tells one reason from more
//! than one, and is linear in the graph.

use std::collections::{HashMap, HashSet, VecDeque};

use super::slot::Slot;
use super::walk::{Expansion, Walk};

/// The origins that reach each place, at most two of them.
#[derive(Default)]
pub(super) struct Reach {
    /// The origins by place.
    origins: HashMap<Slot, Vec<usize>>,
}

/// The places and what they are made from, turned around.
#[derive(Default)]
struct Graph {
    /// The places made from each place.
    made_into: HashMap<Slot, Vec<Slot>>,
    /// The losses at the places themselves.
    lost: VecDeque<(Slot, usize)>,
}

impl Reach {
    /// The origins that reach `starts` and every place behind them.
    pub(super) fn of(walk: &mut Walk<'_>, starts: impl IntoIterator<Item = Slot>) -> Self {
        let mut graph = Graph::of(walk, starts);
        let mut reach = Self::default();
        while let Some((slot, origin)) = graph.lost.pop_front() {
            let known = reach.origins.entry(slot).or_default();
            if known.len() > 1 || known.contains(&origin) {
                continue;
            }
            known.push(origin);
            let onwards = graph.made_into.get(&slot).into_iter().flatten();
            graph.lost.extend(onwards.map(|next| (*next, origin)));
        }
        reach
    }

    /// An origin other than `first` that reaches one of `slots`.
    pub(super) fn beside(&self, slots: &[Slot], first: usize) -> Option<usize> {
        slots
            .iter()
            .filter_map(|slot| self.origins.get(slot))
            .flatten()
            .copied()
            .find(|origin| *origin != first)
    }
}

impl Graph {
    /// The graph behind `starts`.
    fn of(walk: &mut Walk<'_>, starts: impl IntoIterator<Item = Slot>) -> Self {
        let mut graph = Self::default();
        let mut pending: Vec<Slot> = starts.into_iter().collect();
        let mut seen: HashSet<Slot> = pending.iter().copied().collect();
        while let Some(slot) = pending.pop() {
            for expansion in walk.expand_every_part(slot) {
                match expansion {
                    Expansion::Lost(origin) => graph.lost.push_back((slot, origin)),
                    Expansion::From { sources, .. } => {
                        for source in sources.iter() {
                            graph.made_into.entry(*source).or_default().push(slot);
                            if seen.insert(*source) {
                                pending.push(*source);
                            }
                        }
                    }
                }
            }
        }
        graph
    }
}
