//! Named locals bound to a list element read: `const item = xs[i]`.
//!
//! A hand port of es-toolkit's `countBy` writes
//! `for (i, item) in arr.iter().enumerate() { let key = mapper(item, i, arr); }`:
//! `item` is a `&T` into the array, never a copy. The generated code copies
//! the element into the local (`item = arr.borrow().get(i).cloned()..`), which
//! for a record is an allocation per field per iteration, and then only lends
//! `&item` to the callback.
//!
//! Codegen may bind such a local to a view of the slot instead, a guard that
//! keeps the list borrowed for as long as the binding lives. Two questions
//! decide it, answered here per local:
//!
//! 1. **Does any use need an owned value?** A use that stores the value
//!    (copies it to another local, pushes it, puts it in a literal or a
//!    field), returns or throws it, captures it in a closure, erases it, or
//!    writes through it needs the element's own copy: a hand port clones
//!    there too (`truthy.push(item.clone())`), so the local keeps today's
//!    copy. Inspecting it, reading a field of it and handing it to a call
//!    only look at it. A final transfer into a dictionary can copy directly
//!    from the view at insertion, skipping the copy on paths that skip it.
//! 2. **May the list be written while the view lives?** The binding's guard
//!    lives until the local is assigned again or the frame ends, so every
//!    statement reachable from the definition before it runs again is
//!    checked: the code it runs, by the same [`Effect`] and caller
//!    requirements as an element read, must not write the list; and the
//!    list local itself must not be rebound or moved (the binding borrows
//!    it). Unsure answers release, as everywhere in this module.
//!
//! A local passing both is [`ElementLocalVerdict::View`]. Others keep the copy.

use std::collections::{HashMap, HashSet, VecDeque};

use super::{
    Analysis, BodyFacts, Effect, Frame, HazardRoute, LocalTarget, ReqKey, Site, local_index,
};
use crate::list_escape::{EscapeReason, ValueUse, rvalue_value_uses};
use crate::{
    BodyKey, Callee, LocalId, LocalInit, Operand, Place, Read, Rvalue, Statement, Terminator,
};

/// A use of an element local that needs an owned value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OwnedUse {
    /// Assigned more than once, or readable before its assignment.
    Redefined,
    /// Copied into another local, a container, a field or a global.
    Stored,
    /// Returned or thrown.
    Returned,
    /// Captured by a closure.
    Captured,
    /// Erased to an untyped value.
    Erased,
    /// Written through a projection, or mutated in place.
    Mutated,
    /// A use the classification does not model.
    Unmodelled,
}

impl OwnedUse {
    /// A short stable label for reports.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Redefined => "redefined",
            Self::Stored => "stored",
            Self::Returned => "returned",
            Self::Captured => "captured",
            Self::Erased => "erased",
            Self::Mutated => "mutated",
            Self::Unmodelled => "unmodelled",
        }
    }
}

/// Why a view of the element may not live as long as the local.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RangeHazard {
    /// Code that runs while the local lives may write the list.
    Write(HazardRoute),
    /// The list local is reassigned or moved while the local lives.
    ListRebound,
    /// The body suspends (`async`, generator): a guard cannot span it.
    Suspends,
}

impl RangeHazard {
    /// A short stable label for reports.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Write(route) => route.label(),
            Self::ListRebound => "list-rebound",
            Self::Suspends => "suspends",
        }
    }
}

/// The verdict on one element local.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementLocalVerdict {
    /// Every use only looks at the value and nothing may write the list while
    /// the local lives: it may be a view of the slot.
    View,
    /// Every use only looks at the value, but a view could not live as long
    /// as the local.
    Released(RangeHazard),
    /// Some use needs an owned value.
    Owned(OwnedUse),
}

/// A local bound to a list element read, and its verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ElementLocal {
    /// The body holding the local.
    pub body: BodyKey,
    /// The local.
    pub local: LocalId,
    /// The list whose element it is bound to.
    pub list: LocalId,
    /// The verdict.
    pub verdict: ElementLocalVerdict,
}

/// An element local whose verdict waits on caller requirements.
pub(super) struct PendingLocal {
    /// Index into the element local list.
    pub(super) position: usize,
    /// The requirements its range rests on.
    pub(super) requirements: Vec<ReqKey>,
}

/// One walk over a view's range: the list at stake, the body's cached site
/// effects, and the caller requirements found so far.
struct RangeWalk<'e> {
    /// The list the view borrows.
    list: LocalId,
    /// Each site's effect, shared by the body's candidates.
    effects: &'e mut HashMap<Site, Effect>,
    /// Requirements on callers the range rests on.
    requirements: HashSet<ReqKey>,
}

/// One definition `local = list[..]` found in a body.
struct Candidate {
    /// The defined local.
    local: LocalId,
    /// The list read.
    list: LocalId,
    /// The defining statement.
    site: Site,
}

/// Every element local found, and those whose verdict waits on caller
/// requirements.
pub(super) type FoundLocals = (Vec<ElementLocal>, Vec<PendingLocal>);

/// The statements that run after a body is entered at `from`, until `until` is
/// reached at its block's top.
#[derive(Debug, Clone, Copy)]
pub(super) struct Stretch {
    /// The first statement.
    pub(super) from: Site,
    /// Where the stretch ends.
    pub(super) until: Site,
}

impl Analysis<'_> {
    /// Every element local of every body, with the requirements still to be
    /// solved for those whose range runs caller-bound code.
    pub(super) fn element_locals(&self) -> FoundLocals {
        let mut locals = Vec::new();
        let mut pending = Vec::new();
        for body in &self.bodies {
            let mut effects = HashMap::new();
            for candidate in self.candidates(body) {
                let outcome = match self.owned_use(body, candidate.local) {
                    Some(owned) => Err(ElementLocalVerdict::Owned(owned)),
                    None if self.body_suspends(body.key) => {
                        Err(ElementLocalVerdict::Released(RangeHazard::Suspends))
                    }
                    None => self
                        .range_requirements(body, &candidate, &mut effects)
                        .map_err(ElementLocalVerdict::Released),
                };
                let verdict = match outcome {
                    Ok(requirements) => {
                        if !requirements.is_empty() {
                            pending.push(PendingLocal {
                                position: locals.len(),
                                requirements,
                            });
                        }
                        ElementLocalVerdict::View
                    }
                    Err(failed) => failed,
                };
                locals.push(ElementLocal {
                    body: body.key,
                    local: candidate.local,
                    list: candidate.list,
                    verdict,
                });
            }
        }
        (locals, pending)
    }

    /// The definitions `local = list[..]` of `body` whose local has the
    /// element's own type and is not a parameter or a capture.
    fn candidates(&self, body: &BodyFacts<'_>) -> Vec<Candidate> {
        let mut found = Vec::new();
        super::for_each_site(body.blocks, |site, statement, _| {
            let Some(Statement::Assign {
                dest,
                value:
                    Rvalue::Use(
                        Operand::Copy(Place::Index { base, .. })
                        | Operand::Move(Place::Index { base, .. }),
                    ),
            }) = statement
            else {
                return;
            };
            let element = body
                .local_ty(*base)
                .and_then(|ty| self.mir.types.get(ty))
                .and_then(|ty| {
                    if let smelt_hir::Type::List(item) = ty {
                        Some(*item)
                    } else {
                        None
                    }
                });
            if element.is_some() && element == body.local_ty(*dest) {
                found.push(Candidate {
                    local: *dest,
                    list: *base,
                    site,
                });
            }
        });
        found
    }

    /// Whether `key` names an `async` or generator body.
    fn body_suspends(&self, key: BodyKey) -> bool {
        match key {
            BodyKey::Function(func) => usize::try_from(func.0)
                .ok()
                .and_then(|index| self.mir.functions.get(index))
                .is_none_or(|function| function.is_async || function.is_generator),
            BodyKey::Closure(id) => usize::try_from(id.0)
                .ok()
                .and_then(|index| self.mir.closures.get(index))
                .is_none_or(|closure| closure.is_async || closure.is_generator),
        }
    }

    /// An exact arm or subset of a record union inspects the binding
    /// without erasing it. Consumers that need the owned payload copy it
    /// at the cast. The range proof still has to rule out all list writes.
    fn narrows_record_union(&self, cast: &Rvalue, local: LocalId, ty: smelt_hir::TypeId) -> bool {
        use smelt_hir::Type;
        let Rvalue::UnknownCast { value, target } = cast else {
            return false;
        };
        let Some(Type::Union(arms)) = self.mir.types.get(ty) else {
            return false;
        };
        if value.local() != Some(local)
            || !arms
                .iter()
                .all(|arm| matches!(self.mir.types.get(*arm), Some(Type::Class { .. })))
        {
            return false;
        }
        arms.contains(target)
            || matches!(self.mir.types.get(*target),
            Some(Type::Union(subset)) if subset.len() < arms.len() && subset.iter().all(|arm| arms.contains(arm)))
    }

    /// The first use of `local` in `body` that needs an owned value, if any.
    fn owned_use(&self, body: &BodyFacts<'_>, local: LocalId) -> Option<OwnedUse> {
        let decl = body.locals.get(local_index(local))?;
        if decl.init == LocalInit::MaybeUnbound
            || body
                .origins(local)
                .iter()
                .any(|origin| matches!(origin, super::Origin::Param(_) | super::Origin::Capture(_)))
        {
            return Some(OwnedUse::Redefined);
        }
        let names = |operand: &Operand| operand.local() == Some(local);
        let mut definitions = 0usize;
        let mut owned: Option<OwnedUse> = None;
        let mut note = |found: OwnedUse| {
            owned = owned.or(Some(found));
        };
        super::for_each_site(body.blocks, |_, statement_at, terminator_at| {
            if let Some(statement) = statement_at {
                if statement.defs() == Some(local) {
                    definitions = definitions.saturating_add(1);
                }
                statement.reads(|read| {
                    if matches!(read, Read::Base(base) if base == local) {
                        note(OwnedUse::Mutated);
                    }
                });
                if let Some(value) = statement.value() {
                    if self.narrows_record_union(value, local, decl.ty) {
                        return;
                    }
                    rvalue_owned_use(value, local, &mut note);
                }
            }
            if let Some(terminator) = terminator_at {
                if terminator.defs() == Some(local) {
                    definitions = definitions.saturating_add(1);
                }
                match terminator {
                    Terminator::Return(operand) | Terminator::Throw(operand) if names(operand) => {
                        note(OwnedUse::Returned);
                    }
                    Terminator::Call { callee, args, .. } => match callee {
                        // A call only lends its arguments; a callee taking
                        // one by value copies it there (codegen decides).
                        Callee::Static(_, _) | Callee::Indirect(_) => {}
                        Callee::Op(value, _) => rvalue_owned_use(value, local, &mut note),
                        Callee::Builtin(_) | Callee::BaseInit(_) => {
                            if args.iter().any(names) {
                                note(OwnedUse::Unmodelled);
                            }
                        }
                    },
                    Terminator::Await { .. } if terminator.reads_local(local) => {
                        note(OwnedUse::Unmodelled);
                    }
                    Terminator::Return(_)
                    | Terminator::Throw(_)
                    | Terminator::Await { .. }
                    | Terminator::Goto(_)
                    | Terminator::Switch { .. }
                    | Terminator::Match { .. } => {}
                }
            }
        });
        if definitions != 1 {
            return Some(OwnedUse::Redefined);
        }
        owned
    }

    /// The caller requirements under which no statement reachable from the
    /// candidate's definition, before it runs again, writes or rebinds its
    /// list; or why one may. `effects` caches each site's effect across the
    /// body's candidates.
    fn range_requirements(
        &self,
        body: &BodyFacts<'_>,
        candidate: &Candidate,
        effects: &mut HashMap<Site, Effect>,
    ) -> Result<Vec<ReqKey>, RangeHazard> {
        // The definition's own block resumes right after it.
        let (def_block, def_statement) = candidate.site;
        let from = (def_block, def_statement.saturating_add(1));
        let stretch = Stretch {
            from,
            until: candidate.site,
        };
        self.writes_between(body, candidate.list, stretch, effects)
    }

    /// The caller requirements under which no statement of `stretch` in `body`
    /// writes or rebinds `list`; or why one may.
    pub(super) fn writes_between(
        &self,
        body: &BodyFacts<'_>,
        list: LocalId,
        stretch: Stretch,
        effects: &mut HashMap<Site, Effect>,
    ) -> Result<Vec<ReqKey>, RangeHazard> {
        let Stretch { from, until } = stretch;
        let positions: HashMap<crate::BlockId, usize> = body
            .blocks
            .iter()
            .enumerate()
            .map(|(position, block)| (block.id, position))
            .collect();
        let (until_block, until_statement) = until;
        let mut walk = RangeWalk {
            list,
            effects,
            requirements: HashSet::new(),
        };
        let mut visited = vec![false; body.blocks.len()];
        // (block, first statement): every block but the first is entered at
        // its top, and entering `until`'s block there reaches the end of the
        // range.
        let mut queue: VecDeque<(u32, u32)> = VecDeque::new();
        queue.push_back(from);
        while let Some((block_index, first)) = queue.pop_front() {
            let Some(block) = usize::try_from(block_index)
                .ok()
                .and_then(|position| body.blocks.get(position))
            else {
                return Err(RangeHazard::Write(HazardRoute::Dynamic));
            };
            let ends = block_index == until_block && first <= until_statement;
            let count = u32::try_from(block.statements.len()).unwrap_or(u32::MAX);
            let last = if ends { until_statement } else { count };
            for statement_index in first..last {
                self.check_range_site(body, (block_index, statement_index), &mut walk)?;
            }
            if ends || block.terminator.is_none() {
                continue;
            }
            self.check_range_site(body, (block_index, u32::MAX), &mut walk)?;
            for edge in block.terminator.iter().flat_map(Terminator::edges) {
                let Some(next) = positions.get(&edge.target).copied() else {
                    return Err(RangeHazard::Write(HazardRoute::Dynamic));
                };
                if let Some(seen) = visited.get_mut(next)
                    && !*seen
                {
                    *seen = true;
                    queue.push_back((u32::try_from(next).unwrap_or(u32::MAX), 0));
                }
            }
        }
        Ok(walk.requirements.into_iter().collect())
    }

    /// Check the statement or terminator at `site`, in a view's range,
    /// against the walk's list: it must not rebind or move the list, and the
    /// code it runs must not write it except under caller requirements.
    fn check_range_site(
        &self,
        body: &BodyFacts<'_>,
        site: Site,
        walk: &mut RangeWalk<'_>,
    ) -> Result<(), RangeHazard> {
        let list = walk.list;
        let (statement_at, terminator_at) = body.at(site);
        let defines_list = statement_at.and_then(Statement::defs) == Some(list)
            || terminator_at.and_then(Terminator::defs) == Some(list);
        let mut moves_list = false;
        let mut visit = |operand: &Operand| {
            moves_list |= matches!(operand, Operand::Move(Place::Local(local)) if *local == list);
        };
        if let Some(statement) = statement_at {
            statement.reads(|read| {
                if let Read::Operand(operand) = read {
                    visit(operand);
                }
            });
        }
        if let Some(terminator) = terminator_at {
            terminator.reads(&mut visit);
        }
        if defines_list || moves_list {
            return Err(RangeHazard::ListRebound);
        }
        let effect = walk
            .effects
            .entry(site)
            .or_insert_with(|| self.site_effect(Frame::root(body), statement_at, terminator_at));
        walk.requirements.extend(
            Self::interpret(body, effect, LocalTarget::Local(list)).map_err(RangeHazard::Write)?,
        );
        Ok(())
    }
}

/// Note the owned use `value` makes of `local`, if any.
fn rvalue_owned_use(value: &Rvalue, local: LocalId, note: &mut impl FnMut(OwnedUse)) {
    let mut whole: Vec<*const Operand> = Vec::new();
    value.reads(|operand| {
        if operand.local() == Some(local) {
            whole.push(std::ptr::from_ref(operand));
        }
    });
    if whole.is_empty() {
        return;
    }
    // A tuple component read (`const [key, value] = entries[i]`) reads a
    // part of the value, as a field read does.
    if matches!(value, Rvalue::TupleIndex { .. }) {
        return;
    }
    // A final store can take its owned copy at the insertion site. The
    // renderer clones a move through an element view, and the range walk
    // still has to prove that the original slot cannot change. Keep keys,
    // receivers and non-final stores subject to the normal ownership rules.
    if let Rvalue::DictSet {
        value: stored @ Operand::Move(Place::Local(_)),
        ..
    } = value
    {
        whole.retain(|operand| !std::ptr::eq(*operand, stored));
    }
    let uses = rvalue_value_uses(value);
    for operand in whole {
        let used = uses
            .iter()
            .find(|(candidate, _)| std::ptr::eq(*candidate, operand))
            .map(|(_, used)| *used);
        match used {
            Some(ValueUse::Looked) => {}
            // A closure call lends its arguments like a call terminator; any
            // other call an operation makes (a spread, a rest list, a
            // dispatched method) is not modelled.
            Some(ValueUse::Called) if matches!(value, Rvalue::ClosureCall { .. }) => {}
            Some(ValueUse::Called) => note(OwnedUse::Unmodelled),
            Some(ValueUse::Mutated) => note(OwnedUse::Mutated),
            Some(ValueUse::Copied | ValueUse::Kept(EscapeReason::StoredInContainer)) => {
                note(OwnedUse::Stored);
            }
            Some(ValueUse::Kept(EscapeReason::Returned)) => note(OwnedUse::Returned),
            Some(ValueUse::Kept(EscapeReason::Captured)) => note(OwnedUse::Captured),
            Some(ValueUse::Kept(EscapeReason::Erased)) => note(OwnedUse::Erased),
            Some(ValueUse::Kept(
                EscapeReason::CallArgument
                | EscapeReason::UnprovenDefinition
                | EscapeReason::UnmodelledUse,
            ))
            | None => note(OwnedUse::Unmodelled),
        }
    }
}
