//! The circles against the links they stand for: [`links_back`] stores every one of them.

use std::collections::HashSet;

use smelt_hir::Symbol;
use smelt_mir::{BodyOwner, FuncId, LocalId};

use super::{LeftBy, MissingFlow, Through, Variable};
use crate::stored_params::Kind;

/// The variables of a small program.
const VARIABLES: u32 = 9;

/// The variable with this number.
const fn variable(number: u32) -> Variable {
    (BodyOwner::Function(FuncId::SYNTHETIC), LocalId(number))
}

/// Numbers that look random, the same for each seed.
struct Numbers(u64);

impl Numbers {
    /// One below `limit`.
    fn below(&mut self, limit: u32) -> u32 {
        // Knuth's multiplier; the high bits are the good ones.
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        let found = (self.0 >> 33).checked_rem(u64::from(limit));
        found.and_then(|own| u32::try_from(own).ok()).unwrap_or(0)
    }

    /// Any variable.
    fn variable(&mut self) -> Variable {
        variable(self.below(VARIABLES))
    }

    /// The kind of an erased value, or of one of two type parameters.
    fn kind(&mut self) -> Kind {
        self.below(3).checked_sub(1).map(Symbol)
    }
}

/// What the operations of a program made of `numbers` pass.
fn program(numbers: &mut Numbers) -> MissingFlow {
    let mut flow = MissingFlow::default();
    for number in 0..VARIABLES {
        if numbers.below(4) > 0 {
            flow.calling.insert(variable(number));
        }
        if numbers.below(3) > 0 {
            let kinds = HashSet::from([numbers.kind(), numbers.kind()]);
            flow.storing.insert(variable(number), kinds);
        }
        if numbers.below(4) == 0 {
            flow.operated.insert(variable(number));
        }
    }
    for _ in 0..numbers.below(12) {
        let (from, to) = (numbers.variable(), numbers.variable());
        flow.pass(from, to);
        if numbers.below(3) == 0 {
            flow.pass(to, from);
            flow.lent.insert((from, to));
        }
    }
    for _ in 0..numbers.below(3) {
        let (made, list) = (numbers.variable(), numbers.variable());
        flow.take(Some(made), Some(list), Symbol(numbers.below(2)));
    }
    for _ in 0..numbers.below(2) {
        let (from, to) = (numbers.kind(), numbers.kind());
        flow.ways.entry(from).or_default().insert(to);
    }
    for _ in 0..numbers.below(5) {
        flow.made.push(numbers.variable());
    }
    for _ in 0..numbers.below(3) {
        flow.answered.push((numbers.variable(), numbers.variable()));
    }
    flow
}

/// Record that a function is in `first`, with a link back from each variable it is in.
/// Answers those.
fn links_back(flow: &mut MissingFlow, first: Variable) -> HashSet<Variable> {
    let mut pending = vec![first];
    let mut held_by = HashSet::new();
    while let Some(next) = pending.pop() {
        if flow.calling.contains(&next) && held_by.insert(next) {
            pending.extend(flow.passed_to(&next, LeftBy::Program));
        }
    }
    for holder in &held_by {
        flow.pass(*holder, first);
        flow.own_functions.insert(*holder);
    }
    held_by
}

/// [`MissingFlow::settle`] with [`links_back`].
fn settle_with_links(flow: &mut MissingFlow) {
    flow.close_ways();
    for made in std::mem::take(&mut flow.made) {
        let held_by = links_back(flow, made);
        if !held_by.is_disjoint(&flow.operated) {
            flow.lent.retain(|(_, held)| *held != made);
        }
    }
    for (held, container) in std::mem::take(&mut flow.answered) {
        flow.pass(held, container);
    }
}

/// [`MissingFlow::receive`] with [`links_back`].
fn receive_with_links(flow: &mut MissingFlow, given: Variable) -> bool {
    let is_news = flow.calling.contains(&given) && flow.received.insert(given);
    if is_news {
        links_back(flow, given);
    }
    is_news
}

/// Has both answer every question alike.
fn answer_alike(circles: &MissingFlow, links: &MissingFlow, seed: u64) {
    assert_eq!(circles.own_functions, links.own_functions, "seed {seed}");
    assert_eq!(circles.lent, links.lent, "seed {seed}");
    let singles = (0..VARIABLES).map(|number| vec![variable(number)]);
    let all = (0..VARIABLES).map(variable).collect();
    for sources in singles.chain([all]) {
        for by in [LeftBy::Program, LeftBy::Given] {
            for through in [Through::Holding, Through::All] {
                let of = |flow: &MissingFlow| flow.reached_from(sources.clone(), by, through);
                assert_eq!(
                    of(circles),
                    of(links),
                    "seed {seed}: from {sources:?} by {by:?} through {through:?}"
                );
            }
        }
    }
}

/// Requirement: a circle stands for a link back from each variable a function is in, in
/// any order of what is found later: functions received, ways a value is converted.
#[test]
fn circles_reach_what_the_links_back_do() {
    for seed in 1..=500 {
        let mut circles = program(&mut Numbers(seed));
        let mut links = program(&mut Numbers(seed));
        circles.settle();
        settle_with_links(&mut links);
        answer_alike(&circles, &links, seed);
        let mut later = Numbers(seed.wrapping_mul(31));
        for _ in 0..later.below(4) {
            if later.below(3) == 0 {
                let steps = vec![(later.kind(), later.kind())];
                assert_eq!(circles.add_ways(steps.clone()), links.add_ways(steps));
            } else {
                let given = later.variable();
                let is_news = circles.receive(given);
                assert_eq!(is_news, receive_with_links(&mut links, given));
            }
            answer_alike(&circles, &links, seed);
        }
    }
}

/// The links followed for `count` callbacks that are put in one list, each called with a
/// container, and then for a missing value in the list.
fn links_followed(count: u32) -> usize {
    let mut flow = MissingFlow::default();
    let list = variable(0);
    let kinds = HashSet::from([Some(Symbol(0))]);
    for number in 0..=count.saturating_mul(2) {
        flow.calling.insert(variable(number));
        flow.storing.insert(variable(number), kinds.clone());
    }
    for number in 1..=count {
        let (made, given) = (variable(number), variable(count.saturating_add(number)));
        flow.pass(made, list);
        flow.pass(made, given);
        flow.pass(given, made);
        flow.lent.insert((given, made));
        flow.made.push(made);
    }
    flow.settle();
    for by in [LeftBy::Program, LeftBy::Given] {
        for through in [Through::Holding, Through::All] {
            let reached = flow.reached_from([list], by, through);
            assert_eq!(reached.len(), flow.calling.len());
        }
    }
    flow.followed.get()
}

/// Requirement: what many callbacks in one place cost grows with their number, not with
/// its square. Counted in links, so that no machine and no load changes it.
#[test]
fn many_callbacks_in_one_place_follow_few_links() {
    let (few, many) = (links_followed(100), links_followed(1_600));
    assert!(
        many <= few.saturating_mul(17),
        "{few} links for 100 callbacks, {many} for 1,600"
    );
}
