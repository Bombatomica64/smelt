//! Which lists each statement may write: where the sharing model ends the use
//! of an element that is read in place.
//!
//! This is the one source of [`crate::sharing`]'s `Step::Ends`, and nothing
//! checks it. An answer is "may be written" unless the analysis shows otherwise.
//! A call the analysis cannot follow, a callback whose every binding is not
//! known, a getter, a setter, a conversion that runs program code and an `await`
//! write every list they could reach, and two lists may be one unless their
//! origins say that they are not.

use std::collections::HashSet;

use super::captured_reads::{operand_base, written_captures};
use super::{Analysis, BodyFacts, Frame, LocalTarget, ReqKey, Site, for_each_site};
use crate::{
    BodyKey, BodyOwner, LocalId, Mir, Operand, Place, Read, Rvalue, Statement, Terminator,
};

/// The lists whose elements each statement may write, of those the program reads
/// an element of.
#[derive(Debug, Default)]
pub(crate) struct ListWrites {
    /// By body, block position and statement, the terminator last.
    written: HashSet<(BodyKey, Site, LocalId)>,
    /// The variables that a closure puts another value in.
    rebound: HashSet<(BodyKey, LocalId)>,
}

impl ListWrites {
    /// The writes of every body of `mir`.
    pub(crate) fn compute(mir: &Mir) -> Self {
        let mut analysis = Analysis::new(mir);
        analysis.solve_effects();
        let mut written = HashSet::new();
        // What the callers must keep to for a list to stay as it is.
        let mut waiting: Vec<((BodyKey, Site, LocalId), Vec<ReqKey>)> = Vec::new();
        for body in &analysis.bodies {
            let lists = analysis.lists_read(body);
            if lists.is_empty() {
                continue;
            }
            for_each_site(body.blocks, |site, statement, terminator| {
                let waits = statement.and_then(Statement::value).is_some_and(suspends)
                    || matches!(terminator, Some(Terminator::Await { .. }));
                let effect = analysis.site_effect(Frame::root(body), statement, terminator);
                for list in &lists {
                    let key = (body.key, site, *list);
                    if waits || replaces(statement, terminator, *list) {
                        written.insert(key);
                        continue;
                    }
                    match Analysis::interpret(body, &effect, LocalTarget::Local(*list)) {
                        Err(_) => {
                            written.insert(key);
                        }
                        Ok(needed) if needed.is_empty() => {}
                        Ok(needed) => waiting.push((key, needed)),
                    }
                }
            });
        }
        let roots = waiting.iter().flat_map(|(_, needed)| needed).copied();
        let solved = analysis.solve_requirements(roots);
        let holds = |needed: &ReqKey| matches!(solved.get(needed), Some(Ok(_)));
        let broken = waiting
            .into_iter()
            .filter(|(_, needed)| !needed.iter().all(holds));
        written.extend(broken.map(|(key, _)| key));
        Self {
            written,
            rebound: written_captures(mir),
        }
    }

    /// Whether a closure may put another value in the variable `local`, one that
    /// `body` declares or captures.
    pub(crate) fn is_rebound(&self, body: BodyOwner, local: LocalId) -> bool {
        self.rebound.contains(&(key_of(body), local))
    }

    /// Whether the statement at `site` of `body`, or its terminator, may write an
    /// element of `list`, put another list in the variable, or take it away.
    pub(crate) fn may_write(&self, body: BodyOwner, site: Site, list: LocalId) -> bool {
        self.written.contains(&(key_of(body), site, list))
    }
}

impl Analysis<'_> {
    /// The lists `body` reads an element of.
    fn lists_read(&self, body: &BodyFacts<'_>) -> HashSet<LocalId> {
        let mut lists = HashSet::new();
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

/// The key of a body.
const fn key_of(body: BodyOwner) -> BodyKey {
    match body {
        BodyOwner::Function(id) => BodyKey::Function(id),
        BodyOwner::Closure(id) => BodyKey::Closure(id),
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
