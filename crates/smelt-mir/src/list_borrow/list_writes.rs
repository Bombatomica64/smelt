//! Which lists each statement may write: where the sharing model ends the use
//! of an element that is read in place.
//!
//! This is the one source of [`crate::sharing`]'s `Step::Ends`, and nothing
//! checks it. An answer is "may be written" unless the analysis shows otherwise.
//! A call the analysis cannot follow, a callback whose every binding is not
//! known, a getter, a setter, a conversion that runs program code and an `await`
//! write every list they could reach (`operation_code` names what each operation may
//! run), a store writes one unless the type of its base rules a list out, and two lists may be one unless their
//! origins say that they are not.

use std::collections::{HashMap, HashSet};

use super::captured_reads::{operand_base, written_captures};
use super::method_walk::walk_parts;
use super::{Analysis, BodyFacts, Frame, LocalTarget, ReqKey, Site, for_each_site};
use crate::{BodyOwner, LocalId, Mir, Operand, Place, Read, Rvalue, Statement, Terminator};

/// A statement of a body, or its terminator.
type BodySite = (BodyOwner, Site);
/// A list that a statement may write unless the callers keep to these.
type Waiting = (BodySite, LocalId, Vec<ReqKey>);

/// The lists whose elements each statement may write, of those the program reads
/// an element of or walks with an array method.
#[derive(Debug, Default)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "`unreachable_pub` asks for the visibility this lint calls redundant"
)]
pub(crate) struct ListWrites {
    /// By body, block position and statement, the terminator last. Each list
    /// once, in the order of the locals.
    written: HashMap<BodySite, Vec<LocalId>>,
    /// The variables that a closure puts another value in.
    rebound: HashSet<(BodyOwner, LocalId)>,
}

impl ListWrites {
    /// The writes of every body of `mir`.
    pub(crate) fn compute(mir: &Mir) -> Self {
        let mut analysis = Analysis::new(mir);
        analysis.solve_effects();
        Self::of(&analysis, mir)
    }

    /// The writes of every body of `mir`, which `analysis` solved the effects of.
    pub(super) fn of(analysis: &Analysis<'_>, mir: &Mir) -> Self {
        let mut written: HashMap<BodySite, Vec<LocalId>> = HashMap::new();
        // What the callers must keep to for a list to stay as it is.
        let mut waiting: Vec<Waiting> = Vec::new();
        for body in &analysis.bodies {
            let lists = analysis.lists_read(body);
            if lists.is_empty() {
                continue;
            }
            let reachable: HashSet<LocalId> = lists
                .iter()
                .copied()
                .filter(|list| !analysis.unpublished(body, *list))
                .collect();
            for_each_site(body.blocks, |site, statement, terminator| {
                let waits = statement.and_then(Statement::value).is_some_and(suspends)
                    || matches!(terminator, Some(Terminator::Await { .. }));
                let key = (BodyOwner::from(body.key), site);
                let effect = analysis.site_effect(Frame::root(body), statement, terminator);
                for list in &lists {
                    if waits || replaces(statement, terminator, *list) {
                        written.entry(key).or_default().push(*list);
                        continue;
                    }
                    if !reachable.contains(list) {
                        continue;
                    }
                    match Analysis::interpret(body, &effect, LocalTarget::Local(*list)) {
                        Err(_) => {
                            written.entry(key).or_default().push(*list);
                        }
                        Ok(needed) if needed.is_empty() => {}
                        Ok(needed) => waiting.push((key, *list, needed)),
                    }
                }
            });
        }
        let roots = waiting.iter().flat_map(|(.., needed)| needed).copied();
        let solved = analysis.solve_requirements(roots);
        let holds = |needed: &ReqKey| matches!(solved.get(needed), Some(Ok(_)));
        for (key, list, needed) in waiting {
            if !needed.iter().all(holds) {
                written.entry(key).or_default().push(list);
            }
        }
        for lists in written.values_mut() {
            lists.sort_unstable();
        }
        Self {
            written,
            rebound: written_captures(mir)
                .into_iter()
                .map(|(body, local)| (body.into(), local))
                .collect(),
        }
    }

    /// Whether a closure may put another value in the variable `local`, one that
    /// `body` declares or captures.
    pub(crate) fn is_rebound(&self, body: BodyOwner, local: LocalId) -> bool {
        self.rebound.contains(&(body, local))
    }

    /// The lists that the statement at `site` of `body`, or its terminator, may
    /// write an element of, take away, or put another list in the variable of.
    pub(crate) fn at(&self, body: BodyOwner, site: Site) -> &[LocalId] {
        let found = self.written.get(&(body, site));
        found.map_or(&[], Vec::as_slice)
    }
}

impl Analysis<'_> {
    /// The lists `body` reads an element of, or walks with an array method.
    fn lists_read(&self, body: &BodyFacts<'_>) -> HashSet<LocalId> {
        let mut lists: HashSet<LocalId> = body
            .blocks
            .iter()
            .filter_map(walk_parts)
            .map(|(list, _)| list)
            .collect();
        for_each_site(body.blocks, |_, statement, terminator| {
            let mut read = |operand: &Operand| {
                if let Operand::Copy(place) | Operand::Move(place) = operand
                    && let Place::Index { base, .. } = place
                    && self.is_list(body, *base)
                {
                    lists.insert(*base);
                }
            };
            if let Some(found) = statement {
                found.reads(|part| {
                    if let Read::Operand(operand) = part {
                        read(operand);
                    }
                });
            }
            if let Some(found) = terminator {
                found.reads(&mut read);
            }
        });
        lists
    }
}

/// Whether other code runs before `value` is there.
const fn suspends(value: &Rvalue) -> bool {
    matches!(
        value,
        Rvalue::Await(_) | Rvalue::GeneratorYield { .. } | Rvalue::GeneratorDelegate { .. }
    )
}

/// Whether the variable `list` gets another value here, or gives its value away.
fn replaces(statement: Option<&Statement>, terminator: Option<&Terminator>, list: LocalId) -> bool {
    let is_filled = statement.and_then(Statement::defs) == Some(list)
        || terminator.and_then(Terminator::defs) == Some(list);
    let mut is_moved = false;
    let mut read = |operand: &Operand| {
        is_moved |= matches!(operand, Operand::Move(Place::Local(_)))
            && operand_base(operand) == Some(list);
    };
    if let Some(found) = statement {
        found.reads(|part| {
            if let Read::Operand(operand) = part {
                read(operand);
            }
        });
    }
    if let Some(found) = terminator {
        found.reads(&mut read);
    }
    is_filled || is_moved
}
