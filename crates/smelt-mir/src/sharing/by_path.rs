//! Measurement for #992, not for merging: whether only some of the ways on from a copy
//! need it. Every doubt is answered with yes.
#![allow(warnings, clippy::all, clippy::pedantic, clippy::nursery, clippy::restriction)]
use std::collections::HashSet;
use super::translate::{Model, Spot};
use super::{Answer, Name, Step};

pub(super) struct Ways<'a> { pub model: &'a Model, pub answer: &'a Answer }
type At = (usize, usize);

impl Ways<'_> {
    fn is_local(&self, row: usize, n: Name) -> bool { self.model.names[row].values().any(|it| *it == n) }
    /// Whether some way from `at` to an end never gives `n` to an owner.
    fn avoids(&self, row: usize, at: At, n: Name, deep: usize) -> bool {
        self.way(row, at, &mut |here, step| match step {
            Step::Site { to, from, .. } if *from == n && *to != n => {
                if !self.answer.owns(row, *to) { return On::Next }
                let is_arg = self.calls_with(row, here, *to);
                if (self.is_local(row, *to) || is_arg) && deep < 6 && self.avoids(row, here, *to, deep + 1) { On::End } else { On::Stop }
            }
            Step::Call { function, args } => match args.iter().position(|a| *a == n) {
                Some(k) if self.model.program.get(*function).is_some_and(|b| !b.blocks.is_empty()) => {
                    if deep < 6 && self.answer.owns(*function, k) && self.avoids(*function, (0, usize::MAX), k, deep + 1) { On::End } else { On::Stop }
                }
                Some(_) => On::Stop, None => On::Next },
            step if step.fills() == Some(n) => On::End,
            _ => On::Next,
        })
    }
    /// Whether some way from `at` gives `n` to an owner.
    fn takes(&self, row: usize, at: At, n: Name, deep: usize) -> bool {
        let mut found = false;
        self.walk(row, at, &mut |here, step| match step {
            Step::Site { to, from, .. } if *from == n && *to != n && self.answer.owns(row, *to) => {
                let is_arg = self.calls_with(row, here, *to);
                if !(self.is_local(row, *to) || is_arg) || deep > 5 || self.takes(row, here, *to, deep + 1) { found = true; }
                On::Next
            }
            Step::Call { function, args } if let Some(k) = args.iter().position(|a| *a == n) => {
                if deep > 5 || self.takes(*function, (0, usize::MAX), k, deep + 1) { found = true; }
                On::Next
            }
            step if step.fills() == Some(n) => On::Stop,
            _ => On::Next,
        }, true);
        found
    }
    /// Whether the place at `at` may run again before the function ends.
    fn repeats(&self, row: usize, at: At) -> bool {
        let mut found = false;
        self.walk(row, at, &mut |here, _| { if here == at { found = true; } On::Next }, true);
        found
    }
    fn calls_with(&self, row: usize, at: At, n: Name) -> bool {
        self.model.program[row].blocks[at.0].steps.iter().any(|s| matches!(s, Step::Call { args, .. } if args.contains(&n)))
    }
    /// Whether some way from `at` never needs `n` again.
    fn forgets(&self, row: usize, at: At, n: Name) -> bool {
        self.way(row, at, &mut |_, step| match step {
            Step::Look(m, _) | Step::Change(m, _) if *m == n => On::Stop,
            Step::Site { from, .. } | Step::Part { from, .. } if *from == n => On::Stop,
            Step::Call { args, .. } if args.contains(&n) => On::Stop,
            Step::Store(m, p) if *m == n => if p.is_empty() { On::End } else { On::Stop },
            step if step.fills() == Some(n) => On::End,
            _ => On::Next,
        })
    }
    fn way(&self, row: usize, at: At, ask: &mut dyn FnMut(At, &Step) -> On) -> bool {
        self.walk(row, at, ask, false)
    }
    fn walk(&self, row: usize, at: At, ask: &mut dyn FnMut(At, &Step) -> On, all: bool) -> bool {
        let blocks = &self.model.program[row].blocks;
        let mut seen = HashSet::new();
        let mut open = vec![(at.0, at.1.wrapping_add(1))];
        'next: while let Some((b, from)) = open.pop() {
            let Some(block) = blocks.get(b) else { return true };
            for (i, step) in block.steps.iter().enumerate().skip(from) {
                match ask((b, i), step) { On::Next => {} On::End => return true, On::Stop => continue 'next }
            }
            if block.next.is_empty() { if all { continue } return true }
            for n in &block.next { if seen.insert(*n) { open.push((*n, 0)); } }
        }
        false
    }
    /// Why only some ways need the copy at `spot`: the taker, or the giver.
    pub(super) fn of(&self, row: usize, site: Option<usize>, spot: &Spot) -> Option<&'static str> {
        let blocks = &self.model.program[row].blocks;
        for (b, block) in blocks.iter().enumerate() { for (i, step) in block.steps.iter().enumerate() {
            let found = match (site, step) {
                (Some(s), Step::Site { site, to, from, .. }) if *site == s => Some((*to, Some(*from))),
                (Some(s), Step::Part { site, to, .. }) if *site == s => Some((*to, None)),
                (None, Step::Fresh { name, .. }) if self.model.places[row].get(b).and_then(|p| p.get(i)).is_some_and(|p| p.block == spot.block && p.statement == spot.statement && spot.statement.is_some()) => Some((*name, None)),
                _ => None };
            let Some((to, from)) = found else { continue };
            let is_named = self.is_local(row, to) || self.calls_with(row, (b, i), to);
            if is_named && self.takes(row, (b, i), to, 0) && self.avoids(row, (b, i), to, 0) { return Some("taker") }
            if let Some(from) = from && self.answer.owns(row, from) && self.forgets(row, (b, i), from) { return Some(if self.repeats(row, (b, i)) { "last round" } else { "giver" }) }
            return None;
        } }
        None
    }
}
enum On { Next, End, Stop }
