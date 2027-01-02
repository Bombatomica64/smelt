//! Which integers a function's parameters are given, over the whole program.
//!
//! A parameter is known only where every call is. That takes a function that its
//! module exports under no name, and direct calls ([`Callee::Static`]) from
//! bodies this pass analyzes. A function used as a value (a callback, an object
//! member) is called by a closure whose own parameters may be anything, except the
//! index of a [`super::callbacks`] callback, so the calls it gets that way are
//! known only then. Methods and constructors
//! are left out: an interface or a subclass can call them.
//!
//! A call is an edge from the caller to the entry of the callee, so the ranges
//! are a fixpoint over the program as they are over one body
//! (`Flow.invariant` in `proofs/src/Flow.antt`).

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use smelt_hir::{IntWidth, Language, TypeId};

use super::{Prepared, State, Value, WIDEN_AFTER};
use crate::{BasicBlock, Callee, FuncId, HirOrigin, LocalId, MirFunction, Operand, Terminator};

/// A parameter: its position in the call, and its local.
pub(super) type Parameter = (usize, LocalId);

/// The `number` parameters of each function whose calls are all known.
pub(super) type Known = HashMap<FuncId, Vec<Parameter>>;

/// The value each known parameter may have on entry; `None` before any call.
type Entries = HashMap<FuncId, Vec<Option<Value>>>;

/// The width of each parameter that became an integer.
pub(super) type ParameterWidths = HashMap<(FuncId, usize), IntWidth>;

/// The values a body's parameters have on entry.
pub(super) type Entry = HashMap<LocalId, Value>;

/// A direct call, which ends its block.
struct DirectCall<'body> {
    /// The block it ends.
    block: usize,
    /// The function it calls.
    callee: FuncId,
    /// What it passes.
    args: &'body [Operand],
}

/// The direct calls of a body.
fn calls(blocks: &[BasicBlock]) -> impl Iterator<Item = DirectCall<'_>> {
    blocks.iter().enumerate().filter_map(|(index, block)| {
        if let Some(Terminator::Call {
            callee: Callee::Static(callee, _),
            args,
            ..
        }) = &block.terminator
        {
            return Some(DirectCall {
                block: index,
                callee: *callee,
                args,
            });
        }
        None
    })
}

/// The functions whose calls are all known, given the bodies that are not
/// analyzed (`opaque`) and those that are.
pub(super) fn known<'body>(
    functions: &[MirFunction],
    private: &BTreeSet<FuncId>,
    float: TypeId,
    opaque: impl Iterator<Item = &'body [BasicBlock]>,
    analyzed: impl Iterator<Item = &'body [BasicBlock]>,
) -> Known {
    let mut known: Known = functions
        .iter()
        .filter(|function| {
            matches!(function.origin, HirOrigin::Body(_))
                && function.language == Language::TypeScript
                && !function.is_generator
                && !function.is_test
                && private.contains(&function.id)
        })
        .filter_map(|function| {
            let parameters: Vec<Parameter> = function
                .params
                .iter()
                .copied()
                .enumerate()
                .filter(|(position, local)| {
                    function.rest != Some(*position)
                        && function
                            .locals
                            .get(local.index())
                            .is_some_and(|decl| decl.ty == float)
                })
                .collect();
            (!parameters.is_empty()).then_some((function.id, parameters))
        })
        .collect();
    for blocks in opaque {
        for call in calls(blocks) {
            known.remove(&call.callee);
        }
    }
    for blocks in analyzed {
        for call in calls(blocks) {
            let is_short = known
                .get(&call.callee)
                .and_then(|parameters| parameters.last())
                .is_some_and(|(position, _)| call.args.len() <= *position);
            if is_short {
                known.remove(&call.callee);
            }
        }
    }
    known
}

/// One body of the program: the function it is, if one, its blocks, and what
/// the analysis needs of it.
pub(super) struct Body<'body> {
    /// The function, if the body is not a closure's.
    pub(super) function: Option<FuncId>,
    /// The parameter that is a list operation's index.
    pub(super) index: Option<LocalId>,
    /// The body's blocks.
    pub(super) blocks: &'body [BasicBlock],
    /// Its candidates and definitions.
    pub(super) prepared: &'body Prepared,
}

/// What the fixpoint leaves for one body.
pub(super) struct Solution {
    /// The state on entry to each block.
    pub(super) states: Vec<State>,
    /// The value of each parameter that is a candidate, on entry.
    pub(super) entry: Entry,
}

/// Solves every body, with each known parameter holding what the calls give it.
pub(super) fn solve(bodies: &[Body<'_>], known: &Known) -> Vec<Solution> {
    let body_of: HashMap<FuncId, usize> = bodies
        .iter()
        .enumerate()
        .filter_map(|(index, body)| Some((body.function?, index)))
        .collect();
    let mut entries: Entries = known
        .iter()
        .map(|(function, parameters)| (*function, vec![None; parameters.len()]))
        .collect();
    let mut rounds: HashMap<FuncId, usize> = HashMap::new();
    let mut solutions: Vec<Solution> = bodies
        .iter()
        .map(|_| Solution {
            states: Vec::new(),
            entry: Entry::new(),
        })
        .collect();
    let mut queue: VecDeque<usize> = (0..bodies.len()).collect();
    loop {
        while let Some(index) = queue.pop_front() {
            let (Some(body), Some(solution)) = (bodies.get(index), solutions.get_mut(index)) else {
                continue;
            };
            *solution = solve_body(body, known, &entries);
            let analysis = body.prepared.analysis(body.blocks, &solution.entry);
            for call in calls(body.blocks) {
                let Some(parameters) = known.get(&call.callee) else {
                    continue;
                };
                let before = solution.states.get(call.block).unwrap_or(&None);
                let Some(state) = analysis.exit_state(call.block, before) else {
                    continue;
                };
                let given = parameters.iter().map(|(position, _)| {
                    call.args.get(*position).map_or_else(
                        || Some(Value::any()),
                        |arg| analysis.operand_value(arg, &state),
                    )
                });
                let Some(entry) = entries.get_mut(&call.callee) else {
                    continue;
                };
                let joined: Vec<Option<Value>> = entry
                    .iter()
                    .zip(given)
                    .map(|(old, new)| super::join_value(*old, new))
                    .collect();
                if joined == *entry {
                    continue;
                }
                let target = body_of.get(&call.callee).copied();
                let round = rounds.entry(call.callee).or_default();
                *round = round.saturating_add(1);
                let thresholds = target
                    .and_then(|position| bodies.get(position))
                    .map_or(&[][..], |callee| &callee.prepared.thresholds);
                *entry = if *round > WIDEN_AFTER {
                    entry
                        .iter()
                        .zip(joined)
                        .map(|(old, next)| super::widen_value(*old, next, thresholds))
                        .collect()
                } else {
                    joined
                };
                if let Some(waiting) = target
                    && !queue.contains(&waiting)
                {
                    queue.push_back(waiting);
                }
            }
        }
        // A function no reached call names is still emitted, and nothing is
        // known of what it would be given.
        for (function, entry) in &mut entries {
            if entry.iter().any(Option::is_none) {
                for value in entry.iter_mut().filter(|value| value.is_none()) {
                    *value = Some(Value::any());
                }
                queue.extend(body_of.get(function));
            }
        }
        if queue.is_empty() {
            return solutions;
        }
    }
}

/// Solves one body for the present `entries`.
fn solve_body(body: &Body<'_>, known: &Known, entries: &Entries) -> Solution {
    let mut entry: Entry = body
        .function
        .and_then(|function| known.get(&function).zip(entries.get(&function)))
        .map_or_default(|(parameters, values)| {
            parameters
                .iter()
                .zip(values)
                .filter_map(|((_, local), value)| Some((*local, (*value)?)))
                .collect()
        });
    entry.extend(
        body.index
            .map(|local| (local, super::callbacks::index_value())),
    );
    let states = body.prepared.analysis(body.blocks, &entry).solve();
    Solution { states, entry }
}

/// The known parameters that are given only integers: function and position.
pub(super) fn integers(
    bodies: &[Body<'_>],
    known: &Known,
    solutions: &[Solution],
) -> HashSet<(FuncId, usize)> {
    let mut integers = HashSet::new();
    for (body, solution) in bodies.iter().zip(solutions) {
        let Some((function, parameters)) = body
            .function
            .and_then(|function| Some((function, known.get(&function)?)))
        else {
            continue;
        };
        integers.extend(
            parameters
                .iter()
                .filter(|(_, local)| {
                    solution
                        .entry
                        .get(local)
                        .is_some_and(|value| value.whole_range().is_some())
                })
                .map(|(position, _)| (function, *position)),
        );
    }
    integers
}

/// The first claim about a parameter that some call breaks.
pub(super) fn broken_call(
    bodies: &[Body<'_>],
    known: &Known,
    solutions: &[Solution],
) -> Option<FuncId> {
    let entry_of: HashMap<FuncId, &Entry> = bodies
        .iter()
        .zip(solutions)
        .filter_map(|(body, solution)| Some((body.function?, &solution.entry)))
        .collect();
    bodies.iter().zip(solutions).find_map(|(body, solution)| {
        let analysis = body.prepared.analysis(body.blocks, &solution.entry);
        calls(body.blocks).find_map(|call| {
            let parameters = known.get(&call.callee)?;
            let state = analysis.exit_state(call.block, solution.states.get(call.block)?)?;
            let holds = parameters.iter().all(|(position, local)| {
                let claimed = entry_of
                    .get(&call.callee)
                    .and_then(|entry| entry.get(local));
                let given = call.args.get(*position).map_or_else(
                    || Some(Value::any()),
                    |arg| analysis.operand_value(arg, &state),
                );
                match (claimed, given) {
                    (_, None) => true,
                    (Some(all), Some(some)) => all.contains(some),
                    (None, Some(_)) => false,
                }
            });
            (!holds).then_some(call.callee)
        })
    })
}
