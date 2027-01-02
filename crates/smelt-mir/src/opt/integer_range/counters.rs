//! Counters that nothing compares, bounded by how often they can step.
//!
//! ```text
//! let paid = 0;
//! for (const sale of sales) if (sale.paid) paid++;
//! ```
//!
//! No test looks at `paid`, so its range alone has no end. But the loop ends: its
//! index goes up by one each turn and stays below the length of a list. So `paid`
//! steps at most once per turn, and is at most that many steps past where it
//! started.
//!
//! # The rule
//!
//! * A loop has a **clock**: a local that only steps one way inside it, by one or
//!   more, steps on every turn, and is a whole number in a known range whenever it
//!   does. Its values there are all different, so there are no more steps than
//!   numbers in the range, and one more visit to the head than that.
//! * A step of a counter runs at most once per visit to the head of the innermost
//!   loop around it. That loop is entered at most once per visit to the head of the
//!   next one, and so on: the numbers of visits multiply, up to the first loop in
//!   which the counter starts again on every way to the step.
//! * The counter is never further from a value it started at than all its steps
//!   together, each taken as often as it can run ([`Cap`]). Where that is within
//!   2^53, every sum on the way is exact.
//!
//! The number of steps is proved to bound the counter, and the clock the number of
//! steps (`proofs/src/Counted.antt`). That the graph has the shape the rule asks for
//! is tested.

use std::collections::{HashMap, HashSet};

use smelt_hir::{BinOp, IntWidth, Type, TypeInterner};

use super::arithmetic::Range;
use super::{
    Analysis, BodyMut, Definition, Hulls, Interval, MAX_LENGTH, Prepared, State, Value, Values,
    defined_value, integral_constant,
};
use crate::flow_graph::{Dominators, FlowGraph};
use crate::{BasicBlock, Constant, LocalId, Operand, Place, Rvalue, Statement, Terminator};

/// Sets of caps tried. Each can bound the clock of another counter.
const MAX_ROUNDS: usize = 3;

/// What each local that a counter steps by adds: the local, and whether it is taken
/// away.
type Amounts = HashMap<(LocalId, bool), Range>;

/// The counters of a body that are bounded by their steps.
#[derive(Debug, Default)]
pub(super) struct Caps {
    /// Per counter, what it can hold.
    counters: HashMap<LocalId, Cap>,
}

/// What a counter can hold.
#[derive(Debug, Clone)]
struct Cap {
    /// The range of all its values.
    range: Range,
    /// What each local it steps by adds, as [`Step::by`] has it.
    steps: Amounts,
}

/// `counter = counter + amount`, or `- amount`.
#[derive(Debug, Clone, Copy)]
struct Step<'body> {
    /// What is added or taken away.
    amount: &'body Operand,
    /// Whether it is taken away.
    is_down: bool,
}

impl<'body> Step<'body> {
    /// The step that `value` is for the local `dest` it is assigned to.
    fn of(dest: LocalId, value: &'body Rvalue) -> Option<Self> {
        let Rvalue::Binary { op, lhs, rhs } = value else {
            return None;
        };
        let is_dest = |operand: &Operand| operand.local() == Some(dest);
        let amount = if matches!(op, BinOp::Add | BinOp::Sub) && is_dest(lhs) {
            rhs
        } else if *op == BinOp::Add && is_dest(rhs) {
            lhs
        } else {
            return None;
        };
        (!is_dest(amount)).then_some(Self {
            amount,
            is_down: *op == BinOp::Sub,
        })
    }

    /// What the step adds when the amount is in `amount`.
    fn by(self, amount: Range) -> Option<Range> {
        if self.is_down {
            Range::new(amount.hi.checked_neg()?, amount.lo.checked_neg()?)
        } else {
            Some(amount)
        }
    }

    /// How [`Cap::steps`] names the amount; `None` for a constant.
    fn key(self) -> Option<(LocalId, bool)> {
        Some((self.amount.local()?, self.is_down))
    }
}

impl Cap {
    /// What `step` adds.
    fn added(&self, step: Step<'_>) -> Option<Range> {
        match step.key() {
            Some(key) => self.steps.get(&key).copied(),
            None => step.by(constant_range(step.amount)?),
        }
    }

    /// What the counter can hold before `step`: one fewer of its steps has run.
    fn before(&self, step: Step<'_>) -> Option<Range> {
        let added = self.added(step)?;
        Range::new(
            self.range.lo.checked_sub(added.lo.min(0))?,
            self.range.hi.checked_sub(added.hi.max(0))?,
        )
    }
}

impl Caps {
    /// Restricts `state` to what the counters can hold.
    pub(super) fn confine(&self, analysis: &Analysis<'_>, state: &mut State) {
        let Some(values) = state else {
            return;
        };
        for (position, value) in values.iter_mut() {
            let counter = analysis.candidates.locals.get(position);
            if let Some(cap) = counter.and_then(|local| self.counters.get(local)) {
                *value = value.map(|held| within(held, cap.range));
            }
        }
    }

    /// Restricts `values` to what a counter can hold when `statement`, about to
    /// run, steps it.
    pub(super) fn before(
        &self,
        analysis: &Analysis<'_>,
        statement: &Statement,
        values: &mut Values,
    ) {
        let Some((dest, value)) = assigned(statement) else {
            return;
        };
        let Some(cap) = self.counters.get(&dest) else {
            return;
        };
        let Some(step) = Step::of(dest, value) else {
            return;
        };
        if let Some(range) = cap.before(step) {
            restrict(analysis, values, dest, range);
        }
        if let Some(amount) = step.amount.local()
            && let Some(range) = cap.added(step).and_then(|added| step.by(added))
        {
            restrict(analysis, values, amount, range);
        }
    }
}

/// Notes in `values` that `local` is a whole number in `range`, if it has a value.
fn restrict(analysis: &Analysis<'_>, values: &mut Values, local: LocalId, range: Range) {
    if let Some(position) = analysis.candidates.index.get(&local)
        && let Some(value) = values.get(*position)
    {
        values.set(*position, Some(within(value, range)));
    }
}

/// `value`, known to be a whole number in `range` too.
fn within(value: Value, range: Range) -> Value {
    let known = if value.whole {
        value.range
    } else {
        Interval { lo: None, hi: None }
    };
    Value::number(known.at_least(Some(range.lo)).at_most(Some(range.hi)))
}

/// What the analysis finds before any counter is bounded.
pub(super) struct Unbounded<'found> {
    /// The state on entry to each block.
    pub(super) states: &'found [State],
    /// Per local, the range of all its definitions.
    pub(super) hulls: &'found Hulls,
}

/// What [`settle`] concludes.
pub(super) struct Settled {
    /// The counters it bounds.
    pub(super) caps: Caps,
    /// The state on entry to each block, given them.
    pub(super) states: Vec<State>,
}

/// Bounds the counters of a body that `unbounded` has no end for. `None` when there is
/// none.
pub(super) fn settle(
    body: &BodyMut<'_>,
    types: &TypeInterner,
    prepared: &Prepared,
    analysis: &Analysis<'_>,
    unbounded: &Unbounded<'_>,
) -> Option<Settled> {
    let mut waiting: Vec<LocalId> = prepared
        .candidates
        .locals
        .iter()
        .copied()
        .filter(|local| {
            !unbounded
                .hulls
                .get(local)
                .is_some_and(|hull| hull.is_bounded())
        })
        .filter(|local| {
            let sites = prepared.definitions.get(local).into_iter().flatten();
            sites
                .filter_map(|site| defined_value(body.blocks, *site))
                .any(|value| Step::of(*local, value).is_some())
        })
        .collect();
    if waiting.is_empty() {
        return None;
    }
    let shape = Shape::new(body.blocks, body.entry.index())?;
    let mut escaping = &body.excluded | &body.shared;
    super::collect_escaping_locals(body.blocks, &mut escaping);
    let mut settled: Option<Settled> = None;
    for _ in 0..MAX_ROUNDS {
        let found: Vec<(LocalId, Cap)> = {
            let caps = settled.as_ref().map(|earlier| &earlier.caps);
            let counted = Counted {
                body,
                types,
                prepared,
                analysis: &analysis.under(caps),
                states: settled
                    .as_ref()
                    .map_or(unbounded.states, |earlier| &earlier.states),
                shape: &shape,
                escaping: &escaping,
            };
            let visits: Vec<Option<i128>> = shape
                .loops
                .iter()
                .map(|around| counted.visits(around))
                .collect();
            waiting
                .iter()
                .filter_map(|local| Some((*local, counted.cap(*local, &visits)?)))
                .collect()
        };
        if found.is_empty() {
            break;
        }
        let mut caps = settled.map_or_else(Caps::default, |earlier| earlier.caps);
        caps.counters.extend(found);
        waiting.retain(|local| !caps.counters.contains_key(local));
        let solved = analysis.under(Some(&caps)).solve();
        settled = Some(Settled {
            caps,
            states: solved,
        });
        if waiting.is_empty() {
            break;
        }
    }
    settled
}

/// One loop: every block that leads back to its head without leaving it.
struct Loop {
    /// The block each turn starts at.
    head: usize,
    /// The blocks, the head included.
    members: HashSet<usize>,
    /// Those that end a turn.
    ends: Vec<usize>,
}

/// The loops of a body whose every loop has one way in.
struct Shape {
    /// The loops, each after those inside it.
    loops: Vec<Loop>,
    /// What every path to a block passes.
    dominators: Dominators,
}

impl Shape {
    /// The loops of `blocks`. `None` when one of them has a second way in.
    fn new(blocks: &[BasicBlock], entry: usize) -> Option<Self> {
        let graph = FlowGraph::of_terminators(blocks, entry);
        let order = graph.reverse_post_order();
        let dominators = graph.dominators();
        let predecessors = graph.predecessors();
        let mut loops = Vec::new();
        let mut later: HashSet<usize> = order.iter().copied().collect();
        for head in &order {
            // Those that come no earlier than the head.
            let ends: Vec<usize> = predecessors
                .get(*head)
                .into_iter()
                .flatten()
                .copied()
                .filter(|source| later.contains(source))
                .collect();
            later.remove(head);
            if ends.is_empty() {
                continue;
            }
            if !ends.iter().all(|end| dominators.dominates(*head, *end)) {
                return None;
            }
            let mut members = HashSet::from([*head]);
            let mut pending = ends.clone();
            while let Some(block) = pending.pop() {
                if members.insert(block) {
                    let sources = predecessors.get(block).into_iter().flatten().copied();
                    pending.extend(sources.filter(|source| dominators.reached(*source)));
                }
            }
            loops.push(Loop {
                head: *head,
                members,
                ends,
            });
        }
        loops.sort_by_key(|around| around.members.len());
        Some(Self { loops, dominators })
    }

    /// The loops around `block`, the innermost first, by their position.
    fn around(&self, block: usize) -> impl Iterator<Item = (usize, &Loop)> {
        self.loops
            .iter()
            .enumerate()
            .filter(move |(_, around)| around.members.contains(&block))
    }
}

/// What a body's counters are bounded with.
struct Counted<'body> {
    /// The body.
    body: &'body BodyMut<'body>,
    /// The program's types.
    types: &'body TypeInterner,
    /// Its candidates and their definitions.
    prepared: &'body Prepared,
    /// The rules for their values.
    analysis: &'body Analysis<'body>,
    /// The state on entry to each block.
    states: &'body [State],
    /// Its loops.
    shape: &'body Shape,
    /// The locals that code outside the body's statements may change.
    escaping: &'body HashSet<LocalId>,
}

impl Counted<'_> {
    /// What each candidate holds just before `site`; `None` when no run gets there.
    fn values_before(&self, site: Definition) -> Option<Values> {
        let mut values = self.states.get(site.block)?.clone()?;
        let statements = &self.body.blocks.get(site.block)?.statements;
        for statement in statements.get(..site.statement)? {
            self.analysis.apply(statement, &mut values);
        }
        if let Some(statement) = statements.get(site.statement) {
            self.analysis.before(statement, &mut values);
        }
        Some(values)
    }

    /// The range of `operand` among `values`.
    fn range_of(&self, operand: &Operand, values: &Values) -> Option<Range> {
        self.analysis.operand_value(operand, values)?.whole_range()
    }

    /// Whether a run that goes on from `block` has run each of its statements. A
    /// throw may leave for a handler before the last one.
    fn is_finished(&self, block: usize) -> bool {
        let end = self
            .body
            .blocks
            .get(block)
            .and_then(|data| data.terminator.as_ref());
        !matches!(
            end,
            Some(
                Terminator::Call {
                    unwind: Some(_),
                    ..
                } | Terminator::Await {
                    unwind: Some(_),
                    ..
                }
            )
        )
    }

    /// How often the head of `around` runs each time the loop is entered.
    fn visits(&self, around: &Loop) -> Option<i128> {
        self.clocks(around)
            .into_iter()
            .filter_map(|(clock, sites)| self.visits_by(around, clock, &sites))
            .min()
    }

    /// The locals that only step inside `around`, with the places.
    fn clocks(&self, around: &Loop) -> HashMap<LocalId, Vec<Definition>> {
        let mut clocks: HashMap<LocalId, Vec<Definition>> = HashMap::new();
        let mut others: HashSet<LocalId> = HashSet::new();
        for block in &around.members {
            let Some(data) = self.body.blocks.get(*block) else {
                continue;
            };
            for (index, statement) in data.statements.iter().enumerate() {
                match assigned(statement) {
                    Some((dest, value)) if Step::of(dest, value).is_some() => {
                        clocks.entry(dest).or_default().push(Definition {
                            block: *block,
                            statement: index,
                        });
                    }
                    _ => others.extend(statement.defs()),
                }
            }
            if let Some(
                Terminator::Call { dest, unwind, .. } | Terminator::Await { dest, unwind, .. },
            ) = &data.terminator
            {
                others.insert(*dest);
                others.extend(unwind.and_then(|handler| handler.exception_local));
            }
        }
        clocks.retain(|local, _| !others.contains(local) && !self.escaping.contains(local));
        clocks
    }

    /// How often the head of `around` can run each time the loop is entered, when
    /// `clock`, which steps at `sites`, does so on every turn.
    fn visits_by(&self, around: &Loop, clock: LocalId, sites: &[Definition]) -> Option<i128> {
        let is_certain = sites.iter().any(|site| {
            self.is_finished(site.block)
                && around
                    .ends
                    .iter()
                    .all(|end| self.shape.dominators.dominates(site.block, *end))
        });
        if !is_certain {
            return None;
        }
        let range = if self.prepared.candidates.contains(clock) {
            self.stepped_range(clock, sites)?
        } else {
            self.index_range(around, clock, sites)?
        };
        visits_of(range)
    }

    /// What `clock` holds before its steps at `sites`, if all of them go the same
    /// way. `None` where one of them may leave it where it is.
    fn stepped_range(&self, clock: LocalId, sites: &[Definition]) -> Option<Range> {
        let mut ranges: Option<Range> = None;
        let mut ways = HashSet::new();
        for site in sites {
            let Some(values) = self.values_before(*site) else {
                continue;
            };
            let step = Step::of(clock, defined_value(self.body.blocks, *site)?)?;
            let added = step.by(self.range_of(step.amount, &values)?)?;
            if added.lo <= 0 && added.hi >= 0 {
                return None;
            }
            ways.insert(added.lo > 0);
            let held = self.range_of(&Operand::Copy(Place::Local(clock)), &values)?;
            ranges = Some(ranges.map_or(held, |found| found.join(held)));
        }
        ranges.filter(|_| ways.len() == 1)
    }

    /// The same for the index of a list's walk, which is a machine integer from the
    /// start: it is stepped in one place, where a test that it is below some length
    /// has held since it changed last.
    fn index_range(&self, around: &Loop, clock: LocalId, sites: &[Definition]) -> Option<Range> {
        let [site] = sites else {
            return None;
        };
        let ty = self.body.locals.get(clock.index())?.ty;
        if self.types.get(ty) != Some(&Type::FixedInt(IntWidth::Usize)) {
            return None;
        }
        let step = Step::of(clock, defined_value(self.body.blocks, *site)?)?;
        let is_forward = !step.is_down && constant_range(step.amount)?.lo > 0;
        let (_, innermost) = self.shape.around(site.block).next()?;
        if !is_forward || innermost.head != around.head {
            return None;
        }
        let is_tested = around.members.iter().any(|block| {
            self.below_length(*block, clock).is_some_and(|inside| {
                inside != around.head && self.shape.dominators.dominates(inside, site.block)
            })
        });
        is_tested
            .then(|| Range::new(0, MAX_LENGTH.checked_sub(1)?))
            .flatten()
    }

    /// Where `block` goes when `index` is below a length, if that is what it tests
    /// and nothing else leads there.
    fn below_length(&self, block: usize, index: LocalId) -> Option<usize> {
        let data = self.body.blocks.get(block)?;
        let Some(Terminator::Switch {
            cond,
            then_block,
            else_block,
        }) = &data.terminator
        else {
            return None;
        };
        let (at, value) = last_assigned(&data.statements, cond.local()?)?;
        let Rvalue::Binary {
            op: BinOp::Lt,
            lhs,
            rhs,
        } = value
        else {
            return None;
        };
        let length = rhs.local()?;
        let (_, measured) = last_assigned(data.statements.get(..at)?, length)?;
        let is_length = matches!(measured, Rvalue::Len { .. } | Rvalue::ArrayLength { .. });
        let is_index = lhs.local() == Some(index)
            && !data
                .statements
                .get(at..)?
                .iter()
                .any(|statement| statement.defs() == Some(index));
        let inside = then_block.index();
        let sources = crate::flow_graph::blocks_into(self.body.blocks, *then_block).count();
        (is_length && is_index && then_block != else_block && sources == 1).then_some(inside)
    }

    /// What `counter` can hold, when the heads of the loops run `visits` times.
    fn cap(&self, counter: LocalId, visits: &[Option<i128>]) -> Option<Cap> {
        let position = *self.prepared.candidates.index.get(&counter)?;
        let mut starts: Option<Range> = None;
        let mut start_at = |range: Range| {
            starts = Some(starts.map_or(range, |found: Range| found.join(range)));
        };
        if let Some(value) = self.analysis.initial_value(position) {
            start_at(value.whole_range()?);
        }
        let mut set: Vec<Definition> = Vec::new();
        let mut steps: Vec<(Definition, Step<'_>)> = Vec::new();
        let mut amounts = Amounts::new();
        for site in self.prepared.definitions.get(&counter)? {
            if !self.shape.dominators.reached(site.block) {
                return None;
            }
            let Some(values) = self.values_before(*site) else {
                continue;
            };
            let value = defined_value(self.body.blocks, *site)?;
            let Some(step) = Step::of(counter, value) else {
                start_at(self.analysis.evaluate(value, &values)?.0.whole_range()?);
                set.push(*site);
                continue;
            };
            if let Some(key) = step.key() {
                let added = step.by(self.range_of(step.amount, &values)?)?;
                amounts
                    .entry(key)
                    .and_modify(|found| *found = found.join(added))
                    .or_insert(added);
            }
            steps.push((*site, step));
        }
        let mut cap = Cap {
            range: starts?,
            steps: amounts,
        };
        let stretches = steps
            .iter()
            .map(|(site, step)| Some((cap.added(*step)?, self.runs(*site, &set, visits)?)))
            .collect::<Option<Vec<_>>>()?;
        cap.range = stretched(cap.range, &stretches)?;
        Some(cap)
    }

    /// How often `step` can run without the counter being set at one of `set`.
    fn runs(&self, step: Definition, set: &[Definition], visits: &[Option<i128>]) -> Option<i128> {
        let mut around_it = Vec::new();
        for (position, around) in self.shape.around(step.block) {
            let starts_again = set.iter().any(|site| {
                around.members.contains(&site.block)
                    && if site.block == step.block {
                        site.statement < step.statement
                    } else {
                        self.is_finished(site.block)
                            && self.shape.dominators.dominates(site.block, step.block)
                    }
            });
            if starts_again {
                break;
            }
            around_it.push(visits.get(position).copied().flatten()?);
        }
        runs_of(&around_it)
    }
}

/// How often the head of a loop can run each time the loop is entered, when its
/// clock is somewhere in `clock` before each step: once for each step, and once more.
fn visits_of(clock: Range) -> Option<i128> {
    clock.hi.checked_sub(clock.lo)?.checked_add(2)
}

/// How often a step can run in loops whose heads run `visits` times.
fn runs_of(visits: &[i128]) -> Option<i128> {
    visits
        .iter()
        .try_fold(1_i128, |runs, more| runs.checked_mul(*more))
}

/// `starts`, and as far past it as `steps` can go: what each adds, and how often it
/// can run. `None` where that is past 2^53.
fn stretched(starts: Range, steps: &[(Range, i128)]) -> Option<Range> {
    let (mut least, mut most) = (starts.lo, starts.hi);
    for (added, runs) in steps {
        least = least.checked_add(added.lo.min(0).checked_mul(*runs)?)?;
        most = most.checked_add(added.hi.max(0).checked_mul(*runs)?)?;
    }
    Range::new(least, most)
}

/// The local `statement` assigns as a whole, and the value.
const fn assigned(statement: &Statement) -> Option<(LocalId, &Rvalue)> {
    match statement {
        Statement::Assign { dest, value }
        | Statement::AssignPlace {
            place: Place::Local(dest),
            value,
        } => Some((*dest, value)),
        Statement::AssignPlace { .. }
        | Statement::DictEntryUpdate { .. }
        | Statement::StorageLive(_) => None,
    }
}

/// The last of `statements` that assigns `local`: where, and the value.
fn last_assigned(statements: &[Statement], local: LocalId) -> Option<(usize, &Rvalue)> {
    let (at, statement) = statements
        .iter()
        .enumerate()
        .rfind(|(_, statement)| statement.defs() == Some(local))?;
    Some((at, assigned(statement)?.1))
}

/// The range of a whole constant.
fn constant_range(operand: &Operand) -> Option<Range> {
    let Operand::Const(constant) = operand else {
        return None;
    };
    let value = if let Constant::Int(value) = constant {
        i128::from(*value)
    } else {
        integral_constant(constant)?
    };
    Range::new(value, value)
}

#[cfg(test)]
mod tests;
