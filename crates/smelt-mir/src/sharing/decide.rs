//! The cheapest answer for a whole program.
//!
//! It starts from the answer without a copy and looks for clashes. Each rules
//! some choices out ([`super::clauses`]), the cheapest choices that are left are
//! found ([`super::search`]), and the functions they change are looked at again,
//! until none has a clash. Clauses only add up, so the last answer costs no more
//! than any that is right: it is the cheapest for a part of what a right answer
//! has to satisfy, and it is right.
//!
//! Choices that no clause has in common do not depend on each other. Each such
//! group is solved on its own, so a change of the program leaves the answers of
//! the groups it does not touch.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::check::settled_to;
use super::clauses::{Choice, Clause, Judged};
use super::search::{Cost, Found, Method, Problem, Reach, cheapest};
use super::translate::{Kind, Model};
use super::{Answer, Step};

/// How the answer is looked for.
#[derive(Clone, Copy, Debug)]
pub(super) struct Search<'a> {
    /// The method.
    pub method: Method,
    /// How many partial answers it may look at in one group, over all rounds.
    pub most: usize,
    /// Whether to look for what shows the costs to be the least.
    pub certify: bool,
    /// What a copy costs, by site.
    pub weight: &'a [Cost],
    /// How many fields into a cell it is said exactly where a reference points.
    pub exact: usize,
}

/// Choices that depend on each other, and what was found for them.
#[derive(Clone, Debug)]
pub(super) struct Group {
    /// The choices, sites first.
    pub choices: Vec<Choice>,
    /// The answer.
    pub found: Found,
}

/// What is decided, and how surely.
#[derive(Debug)]
pub(super) struct Decision {
    /// The answer, one that [`settled`] accepts.
    pub answer: Answer,
    /// The groups of choices some clause names.
    pub groups: Vec<Group>,
    /// How often every changed function was looked at again.
    pub rounds: usize,
}

impl Decision {
    /// Whether the names of each kind own.
    pub(super) fn owned_kinds(&self, model: &Model) -> Vec<bool> {
        let mut owns = vec![false; model.settled.len()];
        for kind in self.owned(model) {
            if let Some(known) = owns.get_mut(kind) {
                *known = true;
            }
        }
        owns
    }

    /// The kinds that own.
    pub(super) fn owned(&self, model: &Model) -> Vec<Kind> {
        let names = model.kind.iter().flatten();
        let owns = self.answer.owns.iter().flatten();
        names
            .zip(owns)
            .filter(|(_, is_owner)| **is_owner)
            .map(|(kind, _)| *kind)
            .collect()
    }
}

/// The choices as they stand.
struct Standing<'a> {
    /// The program.
    model: &'a Model,
    /// Whether the names of a kind own.
    owns: Vec<bool>,
    /// Whether a site copies.
    copies: Vec<bool>,
    /// The functions that see how the names of each kind are.
    named: Vec<BTreeSet<usize>>,
    /// The function of each site.
    home: Vec<usize>,
    /// Whether the names of a kind are only ever handed whole variables that nothing
    /// needs again.
    is_handed: Vec<bool>,
    /// How many fields into a cell it is said exactly where a reference points.
    exact: usize,
}

impl<'a> Standing<'a> {
    /// No copy, and the usual choice of owner or reference.
    fn new(model: &'a Model, exact: usize) -> Self {
        let mut named = vec![BTreeSet::new(); model.settled.len()];
        for (function, kinds) in model.kind.iter().enumerate() {
            for kind in kinds {
                if let Some(functions) = named.get_mut(*kind) {
                    functions.insert(function);
                }
            }
        }
        let mut home = vec![0; model.sites.len()];
        let mut is_handed: Vec<bool> = (0..model.settled.len())
            .map(|kind| kind >= model.parameters)
            .collect();
        for (function, body) in model.program.iter().enumerate() {
            for step in body.blocks.iter().flat_map(|block| &block.steps) {
                if let Some(known) = step
                    .fills()
                    .and_then(|name| model.kind.get(function)?.get(name))
                    .and_then(|kind| is_handed.get_mut(*kind))
                {
                    *known &= model.hands_over(step);
                }
                let site = step.hands().map(|(site, ..)| site);
                if let Some(known) = site.and_then(|number| home.get_mut(number)) {
                    *known = function;
                }
                // How a callee takes its arguments matters to the caller.
                if let Step::Call {
                    function: callee, ..
                } = step
                {
                    for kind in model.kind.get(*callee).into_iter().flatten() {
                        if let Some(functions) = named.get_mut(*kind) {
                            functions.insert(function);
                        }
                    }
                }
            }
        }
        let mut standing = Self {
            model,
            owns: Vec::new(),
            copies: vec![false; model.sites.len()],
            named,
            home,
            is_handed,
            exact,
        };
        standing.owns = (0..model.settled.len())
            .map(|kind| standing.usual(Choice::Owns(kind)))
            .collect();
        standing
    }

    /// The value of a choice that nothing decides, and the one taken where two
    /// answers cost the same: no copy, and a reference. A copy is then made where
    /// a value is kept and not where it is read, so a way that keeps nothing makes
    /// none.
    ///
    /// A name that is only handed whole variables nothing needs again owns them: the
    /// move is free, and the value stays for as long as the name does. A reference
    /// would need the other variable to stay.
    fn usual(&self, choice: Choice) -> bool {
        match choice {
            Choice::Copies(_) => false,
            Choice::Owns(kind) => {
                let settled = self.model.settled.get(kind).copied().flatten();
                settled.unwrap_or_else(|| self.is_handed.get(kind).is_some_and(|it| *it))
            }
        }
    }

    /// The clauses of the clashes of one function.
    fn clauses(&self, function: usize) -> Vec<Clause> {
        let (Some(body), Some(uses), Some(kind)) = (
            self.model.program.get(function),
            self.model.uses().get(function),
            self.model.kind.get(function),
        ) else {
            return Vec::new();
        };
        let judged = Judged {
            kind,
            owns: &self.owns,
            copies: &self.copies,
            kinds: &self.model.kind,
            exact: self.exact,
        };
        let is_open = |(choice, _): &(Choice, bool)| match choice {
            Choice::Owns(names) => self.model.settled.get(*names).is_some_and(Option::is_none),
            Choice::Copies(_) => true,
        };
        let clauses = judged.clauses(body, uses).into_iter();
        clauses
            .map(|clause| clause.into_iter().filter(is_open).collect())
            .collect()
    }

    /// Makes a choice. The functions that see another program for it.
    fn choose(&mut self, choice: Choice, value: bool) -> Vec<usize> {
        let slot = match choice {
            Choice::Owns(kind) => self.owns.get_mut(kind),
            Choice::Copies(site) => self.copies.get_mut(site),
        };
        match slot {
            Some(known) if *known != value => *known = value,
            _ => return Vec::new(),
        }
        match choice {
            Choice::Owns(kind) => {
                let functions = self.named.get(kind).into_iter().flatten();
                functions.copied().collect()
            }
            Choice::Copies(site) => self.home.get(site).copied().into_iter().collect(),
        }
    }

    /// The answer that the choices are.
    fn answer(&self) -> Answer {
        let owns = |kind: &Kind| self.owns.get(*kind).is_some_and(|owns| *owns);
        Answer {
            owns: self
                .model
                .kind
                .iter()
                .map(|kinds| kinds.iter().map(owns).collect())
                .collect(),
            copies: self.copies.clone(),
        }
    }
}

/// The clauses found so far, in groups that have no choice in common.
#[derive(Default)]
struct Groups {
    /// The clauses of each group, by its number.
    clauses: BTreeMap<usize, Vec<Clause>>,
    /// The group of each choice.
    group: BTreeMap<Choice, usize>,
    /// How many partial answers were looked at in each group, and in those it was
    /// joined from.
    looked: BTreeMap<usize, usize>,
    /// Every clause.
    known: HashSet<Clause>,
    /// How many groups were made.
    made: usize,
}

impl Groups {
    /// Adds a clause. The group it is in, if it is new.
    fn add(&mut self, clause: Clause) -> Option<usize> {
        if !self.known.insert(clause.clone()) {
            return None;
        }
        let near: BTreeSet<usize> = clause
            .iter()
            .filter_map(|(choice, _)| self.group.get(choice).copied())
            .collect();
        let group = near.first().copied().unwrap_or(self.made);
        self.made = self.made.saturating_add(1);
        let mut joined = vec![clause];
        let mut looked = 0_usize;
        for other in near {
            joined.extend(self.clauses.remove(&other).unwrap_or_default());
            looked = looked.saturating_add(self.looked.remove(&other).unwrap_or(0));
        }
        self.looked.insert(group, looked);
        for (choice, _) in joined.iter().flatten() {
            self.group.insert(*choice, group);
        }
        self.clauses.insert(group, joined);
        Some(group)
    }
}

/// The cheapest answer for `model`. A group of choices that takes too long keeps
/// the best answer found for it ([`Found::is_cut`]), and the others are not touched.
/// `None` if no answer is right: then every site copies, as the source says.
pub(super) fn decide(model: &Model, search: Search<'_>) -> Option<Decision> {
    let mut standing = Standing::new(model, search.exact);
    let mut groups = Groups::default();
    let mut solved: BTreeMap<usize, Group> = BTreeMap::new();
    let mut open: BTreeSet<usize> = (0..model.program.len()).collect();
    let mut rounds = 0_usize;
    while !open.is_empty() {
        rounds = rounds.saturating_add(1);
        let mut touched = BTreeSet::new();
        for function in std::mem::take(&mut open) {
            for clause in standing.clauses(function) {
                touched.extend(groups.add(clause));
            }
        }
        for number in touched {
            let Some(clauses) = groups.clauses.get(&number) else {
                continue;
            };
            let spent = groups.looked.entry(number).or_default();
            let left = Search {
                most: search.most.saturating_sub(*spent),
                ..search
            };
            let mut group = solve(&standing, clauses, left)?;
            *spent = spent.saturating_add(group.found.looked);
            group.found.looked = *spent;
            for (choice, value) in group.choices.iter().zip(&group.found.values) {
                open.extend(standing.choose(*choice, *value));
            }
            solved.insert(number, group);
        }
    }
    solved.retain(|number, _| groups.clauses.contains_key(number));
    let answer = standing.answer();
    settled_to(search.exact, &model.program, &answer, model.uses()).then(|| Decision {
        answer,
        groups: solved.into_values().collect(),
        rounds,
    })
}

/// The cheapest choices that satisfy `clauses`.
fn solve(standing: &Standing<'_>, clauses: &[Clause], search: Search<'_>) -> Option<Group> {
    // Sites first, as they are in the program.
    let mut choices: Vec<Choice> = clauses
        .iter()
        .flatten()
        .map(|(choice, _)| *choice)
        .collect();
    choices.sort_unstable_by_key(|choice| match *choice {
        Choice::Copies(site) => (0_u8, site),
        Choice::Owns(kind) => (1, kind),
    });
    choices.dedup();
    let number: BTreeMap<Choice, usize> = choices.iter().copied().zip(0..).collect();
    let mut sorted = clauses.to_vec();
    sorted.sort();
    let literals = |clause: &Clause| {
        let literals = clause.iter();
        literals
            .filter_map(|(choice, value)| Some((*number.get(choice)?, *value)))
            .collect()
    };
    let price = |choice: &Choice| match *choice {
        Choice::Copies(site) => search.weight.get(site).copied().unwrap_or(1),
        Choice::Owns(_) => 0,
    };
    let problem = Problem {
        cost: choices.iter().map(price).collect(),
        usual: choices
            .iter()
            .map(|choice| standing.usual(*choice))
            .collect(),
        clauses: sorted.iter().map(literals).collect(),
    };
    let reach = Reach {
        most: search.most,
        certify: search.certify,
    };
    let found = cheapest(&problem, search.method, reach)?;
    Some(Group { choices, found })
}
