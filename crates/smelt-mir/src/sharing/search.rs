//! The cheapest choices that satisfy a set of clauses.
//!
//! Weighted satisfiability: a choice costs its weight when it is true, every
//! clause needs one of its literals. Two methods find the same least cost,
//! [`Method::BranchAndBound`] and, in the tests, `Method::AStar`. They share how a problem is
//! simplified (a clause with one open literal settles it), how it is split into
//! two, and the bound: assuming that nothing open costs anything, a clause that
//! cannot hold names the choices of which one has to be paid for, and such sets
//! that have no choice in common add up.
//!
//! The answer depends on the problem alone. Of answers that cost the same the
//! first is taken, in an order where every choice is tried at its `usual` value
//! first.

#[cfg(test)]
use std::cmp::Reverse;
#[cfg(test)]
use std::collections::BinaryHeap;

/// What copies cost: an integer that orders answers by several numbers at once
/// ([`super::runs::Prices`]), wide enough for their sum over a program.
pub(super) type Cost = u128;

/// Choices of which one has to be as said here, by number.
pub(super) type Literals = Vec<(usize, bool)>;

/// What has to hold and what it costs.
#[derive(Clone, Debug, Default)]
pub(super) struct Problem {
    /// What each choice costs when it is true.
    pub cost: Vec<Cost>,
    /// The value of each choice that nothing settles. `false` where it costs.
    pub usual: Vec<bool>,
    /// The clauses.
    pub clauses: Vec<Literals>,
}

/// How to look for the answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Method {
    /// Depth first, giving up where the bound reaches the best answer so far.
    BranchAndBound,
    /// The least bound first: a second opinion for the tests.
    #[cfg(test)]
    AStar,
}

/// A cheapest answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Found {
    /// The value of each choice.
    pub values: Vec<bool>,
    /// What they cost.
    pub cost: Cost,
    /// What no answer costs less than, by sets of choices with none in common of
    /// which one has to be paid for.
    pub bound: Cost,
    /// How many partial answers were looked at.
    pub looked: usize,
    /// The most partial answers held at once.
    pub held: usize,
    /// Whether looking stopped before every answer was compared. This one is right,
    /// and another may cost less.
    pub is_cut: bool,
}

/// How far to look.
#[derive(Clone, Copy, Debug)]
pub(super) struct Reach {
    /// How many partial answers may be looked at once there is a whole one.
    pub most: usize,
    /// Whether to look for the conflicts that show the cost to be the least, where
    /// the bound of the search does not. Only a report reads them.
    pub certify: bool,
}

/// What is known of a partial answer.
enum Look {
    /// No answer has these values.
    Never,
    /// Every clause holds.
    Done,
    /// No answer with these values costs less than `bound` more. The choice to
    /// try next, with its first value.
    Open {
        /// The bound.
        bound: Cost,
        /// The choice.
        next: (usize, bool),
    },
}

/// A partial answer.
struct State<'a> {
    /// The problem.
    problem: &'a Problem,
    /// The clauses each choice is in.
    within: Vec<Vec<usize>>,
    /// The values so far.
    values: Vec<Option<bool>>,
    /// The clause that settled each choice.
    reasons: Vec<Option<usize>>,
    /// The choices in the order they were settled.
    trail: Vec<usize>,
    /// What the values cost.
    cost: Cost,
}

impl<'a> State<'a> {
    /// The answer that says nothing.
    fn new(problem: &'a Problem) -> Self {
        let count = problem.cost.len();
        let mut within = vec![Vec::new(); count];
        for (index, clause) in problem.clauses.iter().enumerate() {
            for (choice, _) in clause {
                if let Some(clauses) = within.get_mut(*choice) {
                    clauses.push(index);
                }
            }
        }
        Self {
            problem,
            within,
            values: vec![None; count],
            reasons: vec![None; count],
            trail: Vec::new(),
            cost: 0,
        }
    }

    /// The value of `choice`.
    fn value(&self, choice: usize) -> Option<bool> {
        self.values.get(choice).copied().flatten()
    }

    /// Gives `choice` a value.
    fn set(&mut self, choice: usize, value: bool, reason: Option<usize>) {
        if let (Some(slot), Some(why)) = (self.values.get_mut(choice), self.reasons.get_mut(choice))
        {
            *slot = Some(value);
            *why = reason;
            self.trail.push(choice);
            if value {
                self.cost = self.cost.saturating_add(self.price(choice));
            }
        }
    }

    /// What `choice` costs.
    fn price(&self, choice: usize) -> Cost {
        self.problem.cost.get(choice).copied().unwrap_or_default()
    }

    /// Takes back what was settled after the first `length` choices.
    fn undo(&mut self, length: usize) {
        while self.trail.len() > length {
            let Some(choice) = self.trail.pop() else {
                return;
            };
            if self.value(choice) == Some(true) {
                self.cost = self.cost.saturating_sub(self.price(choice));
            }
            if let Some(slot) = self.values.get_mut(choice) {
                *slot = None;
            }
        }
    }

    /// Settles what the clauses around the choices from `from` on leave no choice
    /// in. Gives a clause that cannot hold, if there is one.
    fn follow(&mut self, mut from: usize) -> Option<usize> {
        while let Some(choice) = self.trail.get(from).copied() {
            from = from.saturating_add(1);
            let clauses = self.within.get(choice).cloned().unwrap_or_default();
            for index in clauses {
                if self.apply(index) {
                    return Some(index);
                }
            }
        }
        None
    }

    /// Settles the last open literal of a clause. Whether none can hold.
    fn apply(&mut self, index: usize) -> bool {
        let Some(clause) = self.problem.clauses.get(index) else {
            return false;
        };
        let mut open = None;
        for (choice, wanted) in clause {
            match self.value(*choice) {
                Some(value) if value == *wanted => return false,
                Some(_) => {}
                None if open.is_some() => return false,
                None => open = Some((*choice, *wanted)),
            }
        }
        match open {
            Some((choice, wanted)) => {
                self.set(choice, wanted, Some(index));
                false
            }
            None => true,
        }
    }

    /// The assumed choices, those settled after the first `length` for no reason,
    /// that a clause which cannot hold follows from.
    fn blame(&self, clause: usize, length: usize) -> Vec<usize> {
        let place: std::collections::HashMap<usize, usize> =
            self.trail.iter().copied().zip(0..).collect();
        let mut seen = std::collections::HashSet::new();
        let mut work = vec![clause];
        let mut blamed = Vec::new();
        while let Some(index) = work.pop() {
            for (choice, _) in self.problem.clauses.get(index).into_iter().flatten() {
                let is_late = place.get(choice).is_some_and(|at| *at >= length);
                if !is_late || !seen.insert(*choice) {
                    continue;
                }
                match self.reasons.get(*choice).copied().flatten() {
                    Some(reason) => work.push(reason),
                    None => blamed.push(*choice),
                }
            }
        }
        blamed.sort_unstable();
        blamed
    }

    /// Sets of open choices with none in common, of each of which one has to be
    /// paid for. `None` if no answer has these values.
    fn dues(&mut self) -> Option<Vec<Vec<usize>>> {
        let length = self.trail.len();
        let mut dues: Vec<Vec<usize>> = Vec::new();
        let mut named = vec![false; self.values.len()];
        'again: loop {
            for choice in 0..self.values.len() {
                let is_assumed = self.price(choice) > 0
                    && self.value(choice).is_none()
                    && !named.get(choice).is_some_and(|is_named| *is_named);
                if !is_assumed {
                    continue;
                }
                let from = self.trail.len();
                self.set(choice, false, None);
                if let Some(clause) = self.follow(from) {
                    let due = self.blame(clause, length);
                    self.undo(length);
                    if due.is_empty() {
                        return None;
                    }
                    for paid in &due {
                        if let Some(known) = named.get_mut(*paid) {
                            *known = true;
                        }
                    }
                    dues.push(due);
                    continue 'again;
                }
            }
            self.undo(length);
            return Some(dues);
        }
    }

    /// What `dues` come to.
    fn total(&self, dues: &[Vec<usize>]) -> Cost {
        let least = |due: &Vec<usize>| due.iter().map(|choice| self.price(*choice)).min();
        dues.iter().filter_map(least).sum()
    }

    /// The first open choice of a clause that does not hold yet, one that costs
    /// nothing if there is one.
    fn undecided(&self) -> Option<usize> {
        let mut paid = None;
        for clause in &self.problem.clauses {
            let holds = |(choice, wanted): &(usize, bool)| self.value(*choice) == Some(*wanted);
            if clause.iter().any(holds) {
                continue;
            }
            for (choice, _) in clause {
                if self.value(*choice).is_none() {
                    if self.price(*choice) == 0 {
                        return Some(*choice);
                    }
                    paid = paid.or(Some(*choice));
                }
            }
        }
        paid
    }

    /// Looks at the values so far.
    fn look(&mut self) -> Look {
        let Some(open) = self.undecided() else {
            return Look::Done;
        };
        let Some(dues) = self.dues() else {
            return Look::Never;
        };
        let usual = self.problem.usual.get(open).is_some_and(|usual| *usual);
        let next = dues
            .first()
            .and_then(|due| due.first())
            .map_or((open, usual), |choice| (*choice, true));
        Look::Open {
            bound: self.total(&dues),
            next,
        }
    }

    /// The values, with the usual one for each choice nothing settles.
    fn finished(&self) -> Vec<bool> {
        let usual = &self.problem.usual;
        self.values
            .iter()
            .zip(usual)
            .map(|(value, other)| value.unwrap_or(*other))
            .collect()
    }

    /// Settles what the clauses alone settle. Whether they can hold.
    fn start(&mut self) -> bool {
        for index in 0..self.problem.clauses.len() {
            if self.apply(index) {
                return false;
            }
        }
        self.follow(0).is_none()
    }
}

/// A cheapest answer of `problem` by `method`. Where that takes looking at more
/// partial ones than `reach` allows, the best that was found by then, or else the
/// first one after that. `None` if there is none.
pub(super) fn cheapest(problem: &Problem, method: Method, reach: Reach) -> Option<Found> {
    let most = reach.most;
    let mut state = State::new(problem);
    if !state.start() {
        return None;
    }
    let settled = state.cost;
    let dues = state.dues()?;
    let bound = settled.saturating_add(state.total(&dues));
    let found = match method {
        Method::BranchAndBound => {
            let mut search = DepthFirst {
                best: None,
                looked: 0,
                held: 0,
                most,
                is_strict: false,
            };
            search.descend(&mut state, 0);
            let is_cut = search.looked > most;
            (search.best?, search.looked, search.held, is_cut)
        }
        #[cfg(test)]
        Method::AStar => {
            let (best, looked, held) = best_first(&mut state, most)?;
            (best, looked, held, false)
        }
    };
    let ((cost, values), looked, held, is_cut) = found;
    let certain = if reach.certify && !is_cut && bound < cost {
        let sure = conflicts(problem, most).unwrap_or_default();
        bound.max(sure.iter().map(|(_, amount)| *amount).sum())
    } else {
        bound
    };
    Some(Found {
        values,
        cost,
        bound: certain,
        looked,
        held,
        is_cut,
    })
}

/// Choices of which one has to be paid for, with an amount.
type Conflict = (Vec<usize>, Cost);

/// Conflicts of `problem`, each the choices of which one has to be paid for, with
/// an amount. No choice is in conflicts that come to more than it costs, so no
/// answer costs less than the amounts come to.
///
/// More than the bound of the search finds: whether a set of choices can go
/// unpaid is answered exactly, so a conflict may need both cases of a choice that
/// costs nothing. `None` if that takes looking at more than `most` partial
/// answers.
fn conflicts(problem: &Problem, most: usize) -> Option<Vec<Conflict>> {
    let mut left = problem.cost.clone();
    let mut found = Vec::new();
    loop {
        let open = left.iter().zip(0..).filter(|(cost, _)| **cost > 0);
        let mut conflict: Vec<usize> = open.map(|(_, choice)| choice).collect();
        if can_go_unpaid(problem, &conflict, most)? {
            return Some(found);
        }
        // Leave out what is not needed, the last first.
        for index in (0..conflict.len()).rev() {
            let mut fewer = conflict.clone();
            fewer.remove(index);
            if !can_go_unpaid(problem, &fewer, most)? {
                conflict = fewer;
            }
        }
        let costs = conflict.iter().filter_map(|choice| left.get(*choice));
        let amount = costs.min().copied()?;
        for choice in &conflict {
            if let Some(cost) = left.get_mut(*choice) {
                *cost = cost.saturating_sub(amount);
            }
        }
        found.push((conflict, amount));
    }
}

/// Whether some answer has none of `choices`.
fn can_go_unpaid(problem: &Problem, choices: &[usize], most: usize) -> Option<bool> {
    let unpaid = choices.iter().map(|choice| vec![(*choice, false)]);
    let free = Problem {
        cost: vec![0; problem.cost.len()],
        usual: problem.usual.clone(),
        clauses: problem.clauses.iter().cloned().chain(unpaid).collect(),
    };
    let mut state = State::new(&free);
    if !state.start() {
        return Some(false);
    }
    let mut search = DepthFirst {
        best: None,
        looked: 0,
        held: 0,
        most,
        is_strict: true,
    };
    search.descend(&mut state, 0);
    match search.best {
        Some(_) => Some(true),
        None => (search.looked <= most).then_some(false),
    }
}

/// The values of an answer, after what they cost.
type Priced = (Cost, Vec<bool>);

/// What branch and bound remembers.
struct DepthFirst {
    /// The best answer so far, with its cost.
    best: Option<Priced>,
    /// How many partial answers it looked at.
    looked: usize,
    /// How deep it went.
    held: usize,
    /// How many it may look at.
    most: usize,
    /// Whether that holds before there is an answer too.
    is_strict: bool,
}

impl DepthFirst {
    /// Whether to stop here. A strict limit holds without an answer too.
    const fn is_over(&self) -> bool {
        self.looked > self.most && (self.best.is_some() || self.is_strict)
    }

    /// Looks at every answer with the values of `state`.
    fn descend(&mut self, state: &mut State<'_>, depth: usize) {
        self.looked = self.looked.saturating_add(1);
        self.held = self.held.max(depth);
        if self.is_over() {
            return;
        }
        let is_worse =
            |cost: Cost, best: &Option<Priced>| best.as_ref().is_some_and(|known| cost >= known.0);
        if is_worse(state.cost, &self.best) {
            return;
        }
        match state.look() {
            Look::Never => {}
            Look::Done => self.best = Some((state.cost, state.finished())),
            Look::Open { bound, next } => {
                let length = state.trail.len();
                for value in [next.1, !next.1] {
                    if is_worse(state.cost.saturating_add(bound), &self.best) {
                        return;
                    }
                    state.set(next.0, value, None);
                    if state.follow(length).is_none() {
                        self.descend(state, depth.saturating_add(1));
                    }
                    state.undo(length);
                }
            }
        }
    }
}

/// An answer with its cost, how many partial ones were looked at, and how many
/// were held at once.
#[cfg(test)]
type Searched = (Priced, usize, usize);

/// Looks at the partial answer with the least bound first, the later one of two
/// that are equal.
#[cfg(test)]
fn best_first(state: &mut State<'_>, most: usize) -> Option<Searched> {
    let start = state.trail.len();
    let mut waiting = BinaryHeap::from([(Reverse(state.cost), 0_usize, Vec::new())]);
    let mut looked = 0_usize;
    let mut held = 1;
    while let Some((Reverse(least), _, path)) = waiting.pop() {
        looked = looked.saturating_add(1);
        if looked > most {
            return None;
        }
        state.undo(start);
        for (choice, value) in &path {
            if state.value(*choice).is_none() {
                let from = state.trail.len();
                state.set(*choice, *value, None);
                state.follow(from);
            }
        }
        match state.look() {
            Look::Never => {}
            Look::Done if state.cost <= least => {
                return Some(((state.cost, state.finished()), looked, held));
            }
            Look::Done => waiting.push((Reverse(state.cost), looked, path)),
            Look::Open { bound, next } => {
                let total = state.cost.saturating_add(bound);
                if total > least {
                    waiting.push((Reverse(total), looked, path));
                    continue;
                }
                let length = state.trail.len();
                for (value, order) in [(!next.1, 0), (next.1, 1)] {
                    state.set(next.0, value, None);
                    if state.follow(length).is_none() {
                        let mut longer = path.clone();
                        longer.push((next.0, value));
                        waiting.push((
                            Reverse(state.cost.max(total)),
                            looked.saturating_mul(2).saturating_add(order),
                            longer,
                        ));
                    }
                    state.undo(length);
                }
                held = held.max(waiting.len());
            }
        }
    }
    None
}
