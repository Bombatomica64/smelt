//! Which integers a function's parameters are given, over the whole program.
//!
//! A parameter is known only where every call is. That takes a function that its
//! module exports under no name, and direct calls ([`Callee::Static`]) from
//! bodies this pass analyzes. A function used as a value (a callback, an object
//! member) is called by a closure whose own parameters may be anything, so the
//! calls it gets that way are unknown by themselves. Methods and constructors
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

/// The direct calls that end the blocks of a body: block, callee, arguments.
fn calls(blocks: &[BasicBlock]) -> impl Iterator<Item = (usize, FuncId, &[Operand])> {
    blocks.iter().enumerate().filter_map(|(index, block)| {
        if let Some(Terminator::Call {
            callee: Callee::Static(callee, _),
            args,
            ..
        }) = &block.terminator
        {
            return Some((index, *callee, args.as_slice()));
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
        for (_, callee, _) in calls(blocks) {
            known.remove(&callee);
        }
    }
    for blocks in analyzed {
        for (_, callee, args) in calls(blocks) {
            let is_short = known
                .get(&callee)
                .and_then(|parameters| parameters.last())
                .is_some_and(|(position, _)| args.len() <= *position);
            if is_short {
                known.remove(&callee);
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
    pub(super) entry: HashMap<LocalId, Value>,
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
            entry: HashMap::new(),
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
            for (block, callee, args) in calls(body.blocks) {
                let Some(parameters) = known.get(&callee) else {
                    continue;
                };
                let state = solution.states.get(block).unwrap_or(&None);
                let Some(state) = analysis.exit_state(block, state) else {
                    continue;
                };
                let given = parameters.iter().map(|(position, _)| {
                    args.get(*position).map_or_else(
                        || Some(Value::any()),
                        |arg| analysis.operand_value(arg, &state),
                    )
                });
                let Some(entry) = entries.get_mut(&callee) else {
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
                let target = body_of.get(&callee).copied();
                let round = rounds.entry(callee).or_default();
                *round = round.saturating_add(1);
                let thresholds = target
                    .and_then(|target| bodies.get(target))
                    .map_or(&[][..], |target| &target.prepared.thresholds);
                *entry = if *round > WIDEN_AFTER {
                    super::widen_state(&Some(entry.clone()), &Some(joined), thresholds)
                        .unwrap_or_default()
                } else {
                    joined
                };
                if let Some(target) = target
                    && !queue.contains(&target)
                {
                    queue.push_back(target);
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
    let entry: HashMap<LocalId, Value> = body
        .function
        .and_then(|function| known.get(&function).zip(entries.get(&function)))
        .map(|(parameters, values)| {
            parameters
                .iter()
                .zip(values)
                .filter_map(|((_, local), value)| Some((*local, (*value)?)))
                .collect()
        })
        .unwrap_or_default();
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
    let entry_of: HashMap<FuncId, &HashMap<LocalId, Value>> = bodies
        .iter()
        .zip(solutions)
        .filter_map(|(body, solution)| Some((body.function?, &solution.entry)))
        .collect();
    bodies.iter().zip(solutions).find_map(|(body, solution)| {
        let analysis = body.prepared.analysis(body.blocks, &solution.entry);
        calls(body.blocks).find_map(|(block, callee, args)| {
            let parameters = known.get(&callee)?;
            let state = analysis.exit_state(block, solution.states.get(block)?)?;
            let holds = parameters.iter().all(|(position, local)| {
                let claimed = entry_of.get(&callee).and_then(|entry| entry.get(local));
                let given = args.get(*position).map_or_else(
                    || Some(Value::any()),
                    |arg| analysis.operand_value(arg, &state),
                );
                match (claimed, given) {
                    (_, None) => true,
                    (Some(claimed), Some(given)) => claimed.contains(given),
                    (None, Some(_)) => false,
                }
            });
            (!holds).then_some(callee)
        })
    })
}
