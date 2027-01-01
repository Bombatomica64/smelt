//! Which lists and `Map`s each statement may write: where the sharing model ends the use
//! of an element, or of the value of a key, that is read in place.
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
use super::{Analysis, BodyFacts, Frame, LocalTarget, ReqKey, Site, Written, for_each_site};
use crate::{BodyOwner, LocalId, Mir, Operand, Place, Read, Rvalue, Statement, Terminator};
use smelt_hir::Type;

/// A statement of a body, or its terminator.
type BodySite = (BodyOwner, Site);
/// A list that a statement may write unless the callers keep to these.
type Waiting = (BodySite, LocalId, Vec<ReqKey>);

/// The lists whose elements each statement may write, of those the program reads
/// an element of or walks with an array method, and the `Map`s it looks a key up in.
#[derive(Debug, Default)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "`unreachable_pub` asks for the visibility this lint calls redundant"
)]
pub(crate) struct ListWrites {
    /// By body, block position and statement, the terminator last. Each list
    /// once, in the order of the locals.
    written: HashMap<BodySite, Vec<LocalId>>,
    /// Those that a statement only gives away: the code it runs writes none of them.
    given: HashSet<(BodySite, LocalId)>,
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
        let (written, given) = Self::found_by(analysis);
        Self {
            written,
            given,
            rebound: written_captures(mir)
                .into_iter()
                .map(|(body, local)| (body.into(), local))
                .collect(),
        }
    }

    /// With the writes to the `Map`s of `mir` that a key is looked up in.
    pub(super) fn and_maps(mut self, mir: &Mir) -> Self {
        let looks_up = |value: &Rvalue| looked_up_in(value).is_some();
        let mut statements = mir
            .bodies()
            .flat_map(|body| body.blocks)
            .flat_map(|block| &block.statements);
        if !statements.any(|statement| statement.value().is_some_and(looks_up)) {
            return self;
        }
        let mut analysis = Analysis::of(mir, Written::Collections);
        analysis.solve_effects();
        for (site, maps) in Self::found_by(&analysis).0 {
            let known = self.written.entry(site).or_default();
            known.extend(maps);
            known.sort_unstable();
        }
        self
    }

    /// By statement, what `analysis` finds written of the containers that are read.
    fn found_by(
        analysis: &Analysis<'_>,
    ) -> (
        HashMap<BodySite, Vec<LocalId>>,
        HashSet<(BodySite, LocalId)>,
    ) {
        let mut written: HashMap<BodySite, Vec<LocalId>> = HashMap::new();
        let mut given = HashSet::new();
        // What the callers must keep to for a list to stay as it is.
        let mut waiting: Vec<Waiting> = Vec::new();
        for body in &analysis.bodies {
            let lists = analysis.containers_read(body);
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
                    if waits || fills(statement, terminator, *list) {
                        written.entry(key).or_default().push(*list);
                        continue;
                    }
                    if gives_away(statement, terminator, *list) {
                        written.entry(key).or_default().push(*list);
                        let writes = reachable.contains(list)
                            && !matches!(
                                Analysis::interpret(body, &effect, LocalTarget::Local(*list)),
                                Ok(needed) if needed.is_empty()
                            );
                        if !writes {
                            given.insert((key, *list));
                        }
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
        (written, given)
    }

    /// Whether a closure may put another value in the variable `local`, one that
    /// `body` declares or captures.
    pub(crate) fn is_rebound(&self, body: BodyOwner, local: LocalId) -> bool {
        self.rebound.contains(&(body, local))
    }

    /// Whether the code that the statement at `site` of `body` runs, or its terminator,
    /// may write an element of `list`. Giving the list away is no write.
    pub(crate) fn code_writes(&self, body: BodyOwner, site: Site, list: LocalId) -> bool {
        self.at(body, site).contains(&list) && !self.given.contains(&((body, site), list))
    }

    /// The lists and `Map`s that the statement at `site` of `body`, or its terminator,
    /// may write an element of, take away, or put another one in the variable of.
    pub(crate) fn at(&self, body: BodyOwner, site: Site) -> &[LocalId] {
        let found = self.written.get(&(body, site));
        found.map_or(&[], Vec::as_slice)
    }
}

impl Analysis<'_> {
    /// The containers of the kind whose writes count that `body` reads a part of.
    fn containers_read(&self, body: &BodyFacts<'_>) -> HashSet<LocalId> {
        if self.written == Written::Lists {
            return self.lists_read(body);
        }
        let blocks = body.blocks.iter();
        blocks
            .flat_map(|block| &block.statements)
            .filter_map(Statement::value)
            .filter_map(looked_up_in)
            .filter(|map| {
                let ty = body.local_ty(*map).and_then(|ty| self.mir.types.get(ty));
                matches!(ty, Some(Type::JsMap(..)))
            })
            .collect()
    }

    /// The lists `body` reads an element of, or walks with an array method.
    fn lists_read(&self, body: &BodyFacts<'_>) -> HashSet<LocalId> {
        let mut lists: HashSet<LocalId> = body
            .blocks
            .iter()
            .filter_map(walk_parts)
            .map(|(list, _)| list)
            .collect();
        let mut walked = Vec::new();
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
                if let Some(Rvalue::ListCallback { list, .. } | Rvalue::ListReduce { list, .. }) =
                    found.value()
                {
                    walked.extend(list.local().filter(|local| self.is_list(body, *local)));
                }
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
        lists.extend(walked);
        lists
    }
}

/// The local whose container `value` looks a key up in, to answer its value or nothing.
#[expect(
    clippy::redundant_pub_crate,
    reason = "read by the sharing model, outside this module"
)]
pub(crate) const fn looked_up_in(value: &Rvalue) -> Option<LocalId> {
    if let Rvalue::DictGet {
        dict,
        default: None,
        ..
    } = value
    {
        dict.local()
    } else {
        None
    }
}

/// Whether other code runs before `value` is there.
const fn suspends(value: &Rvalue) -> bool {
    matches!(
        value,
        Rvalue::Await(_) | Rvalue::GeneratorYield { .. } | Rvalue::GeneratorDelegate { .. }
    )
}

/// Whether the variable `list` gets another value here.
fn fills(statement: Option<&Statement>, terminator: Option<&Terminator>, list: LocalId) -> bool {
    statement.and_then(Statement::defs) == Some(list)
        || terminator.and_then(Terminator::defs) == Some(list)
}

/// Whether the variable `list` gives its value away here.
fn gives_away(
    statement: Option<&Statement>,
    terminator: Option<&Terminator>,
    list: LocalId,
) -> bool {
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
    is_moved
}
