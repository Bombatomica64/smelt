//! The locals that refer to an element of a list where it is, and where each
//! gives the list back.
//!
//! A name that the answer lends and that is given an element without a copy is a
//! guard: a view. While the variable holds it, the list is borrowed, and a write
//! of the list would fail. The answer says that no such write comes while the
//! view is still used. The variable can hold it for longer than that: until it is
//! given another element, or the function ends. So where the list is written in
//! that time, the view is given back after its last use.
//!
//! It can be given back where a statement stands to do it at, and where every way
//! there holds it. A view that a loop fills may not be there after the loop, which
//! may not have run, though a name that can refer to it is still used. Past any
//! other end of its use, the view counts as used further on ([`Range::ends`]). If a
//! write comes then, the local owns a copy after all, and the answer is looked for
//! again with that settled ([`Refused`]).
//!
//! A view of an element of a view borrows both lists, and the outer view stays for
//! as long as the inner one is held.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use super::facts::Facts;
use super::region::Region;
use super::translate::{Kind, Model};
use super::{Answer, Name, Step};
use crate::loan::{self, Point, Ways};
use crate::{BodyOwner, LocalId, Mir, MirBody, Terminator};

mod parts;

use parts::{PlaceIn, Places, References};

/// A statement, by the block's position and its own in it.
type At = (usize, usize);
/// A statement or, with `None`, the terminator of the block at a position.
type PointAt = (usize, Option<usize>);
/// Where one view is held, point by point, and where it is given back.
type Holding = (Vec<bool>, Vec<LoanEnd>);
/// Places where a view gives its list back, each with the view.
type ViewEnds = Vec<(LocalId, LoanEnd)>;

/// A place where a view gives its list back, by the block's position and the
/// statement's in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LoanEnd {
    /// Right after a statement: the last that uses the view on this way.
    After(usize, usize),
    /// Before the first statement of a block that no longer uses it, or before
    /// the call or the jump the block consists of.
    Before(usize),
}

/// A local that refers to an element where it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct View {
    /// The lists it is given elements of.
    pub lists: BTreeSet<LocalId>,
    /// The statements that give it a copy instead, by the block's position and
    /// the statement's in it.
    pub copied: BTreeSet<At>,
}

/// The views of one body.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BodyViews {
    /// Each with where it refers to.
    pub views: BTreeMap<LocalId, View>,
    /// Where they give their lists back, in the order to do it in where several
    /// do it at one place. A view that is not named keeps its list until the local
    /// is assigned again or the function ends: nothing writes the list until then.
    pub ends: ViewEnds,
    /// The locals that refer to a variable or a part of one. Nothing has to be given
    /// back for them.
    pub references: BTreeSet<LocalId>,
}

/// The views of a program, by body.
pub type Views = HashMap<BodyOwner, BodyViews>;

/// The choices of the locals that cannot give their list back in time: they own.
pub(super) type Refused = Vec<Kind>;

/// What the views of a program are found from.
#[derive(Clone, Copy)]
pub(super) struct Decided<'a> {
    /// The program.
    pub mir: &'a Mir,
    /// The program as the model sees it.
    pub model: &'a Model,
    /// The answer for it.
    pub answer: &'a Answer,
    /// What other analyses say of the program.
    pub facts: &'a Facts,
}

impl Decided<'_> {
    /// The views of every body, or the locals that must own instead.
    pub(super) fn views(self) -> Result<Views, Refused> {
        let mut found = Views::new();
        let mut refused = Vec::new();
        for (row, body) in self.mir.bodies().enumerate() {
            let lent = self.lent(row, body);
            if lent.is_empty() {
                continue;
            }
            match self.views_of(row, body, &lent) {
                Ok(views) => {
                    found.insert(body.owner, views);
                }
                Err(held_on) => refused.extend(held_on.iter().filter_map(|local| {
                    let name = self.model.names.get(row)?.get(local)?;
                    self.model.kind.get(row)?.get(*name).copied()
                })),
            }
        }
        if refused.is_empty() {
            Ok(found)
        } else {
            Err(refused)
        }
    }

    /// The locals of the body at `row` that are references and no parameters, by
    /// name.
    fn lent(self, row: usize, body: MirBody<'_>) -> HashMap<Name, LocalId> {
        let names = self.model.names.get(row).into_iter().flatten();
        names
            .filter(|(_, name)| **name >= body.params.len() && !self.answer.owns(row, **name))
            .map(|(local, name)| (*name, *local))
            .collect()
    }

    /// The views of the body at `row`, whose references are `lent`, or those of them
    /// that must own instead.
    fn views_of(
        self,
        row: usize,
        body: MirBody<'_>,
        lent: &HashMap<Name, LocalId>,
    ) -> Result<BodyViews, Vec<LocalId>> {
        let references = self.references(row, lent)?;
        let given = self.given(row, body, lent);
        let Some(flow) = Flow::of(body, self.facts) else {
            return Err(given.keys().chain(references.keys()).copied().collect());
        };
        let given_away = self.given_away(row, body).into_iter();
        let moved = self.moved_parts(row, body).into_iter();
        let ranges = Ranges {
            flow: &flow,
            places: self.places(row, lent),
            moved: moved
                .filter_map(|(at, part)| Some((flow.point(at)?, part)))
                .collect(),
            given: &given,
            references: &references,
            given_away: given_away
                .filter_map(|(at, local)| Some((flow.point(at)?, local)))
                .collect(),
        };
        let ends = ranges.ends()?;
        let views = given.into_iter().map(|(local, it)| (local, it.view()));
        Ok(BodyViews {
            views: views.collect(),
            ends,
            references: references.into_keys().collect(),
        })
    }

    /// The locals of the body at `row` that refer to an element, each with those it
    /// is given.
    fn given(
        self,
        row: usize,
        body: MirBody<'_>,
        lent: &HashMap<Name, LocalId>,
    ) -> BTreeMap<LocalId, Given> {
        let mut found: BTreeMap<LocalId, Given> = BTreeMap::new();
        let Some(steps) = self.model.program.get(row) else {
            return found;
        };
        let positions = body.positions();
        for step in steps.blocks.iter().flat_map(|block| &block.steps) {
            let Step::Part { site, to, .. } = step else {
                continue;
            };
            let place = lent.get(to).zip(self.model.sites.get(*site));
            if let Some((local, spot)) = place
                && let Some(block) = positions.get(&spot.block)
                && let Some((statement, list)) = spot.statement.zip(spot.local)
            {
                let given = found.entry(*local).or_default();
                let at = (*block, statement);
                if self.answer.copies(*site) {
                    given.copied.insert(at);
                } else {
                    given.viewed.insert(at, list);
                }
            }
        }
        // A local that is only given copies owns them.
        found.retain(|_, given| !given.viewed.is_empty());
        found
    }
}

/// What the assignments of a view give it, by the block's position and the
/// statement's in it.
#[derive(Default)]
struct Given {
    /// An element where it is: its list.
    viewed: BTreeMap<At, LocalId>,
    /// A copy of one.
    copied: BTreeSet<At>,
}

impl Given {
    /// It, as the generated code needs it.
    fn view(self) -> View {
        View {
            lists: self.viewed.into_values().collect(),
            copied: self.copied,
        }
    }
}

/// The statements and terminators of a body, as [`crate::loan`] sees them.
struct Flow<'a> {
    /// Which may run after each other.
    ways: Ways,
    /// Where each is, block after block, each block's terminator last: the
    /// block's position, and the statement's in it.
    places: Vec<PointAt>,
    /// The first point of each block, by its position.
    starts: Vec<usize>,
    /// The points that read each local.
    read: HashMap<LocalId, Vec<usize>>,
    /// The statements that give each local a value.
    filled: HashMap<LocalId, Vec<usize>>,
    /// The lists that each point may write.
    written: Vec<&'a [LocalId]>,
    /// The temporaries that only name a field of each local.
    names: HashMap<LocalId, Vec<LocalId>>,
    /// The points that a throw which is caught leads to.
    caught: HashSet<usize>,
    /// The terminators in front of which a view can be given back: jumps, and calls that no
    /// handler of the body catches.
    ends_before: HashSet<usize>,
}

impl<'a> Flow<'a> {
    /// The points of `body`. `None` for a body with a block that does not end, or
    /// an edge to none.
    fn of(body: MirBody<'_>, facts: &'a Facts) -> Option<Self> {
        let positions = body.positions();
        let mut starts = Vec::with_capacity(body.blocks.len());
        let mut count = 0_usize;
        for block in body.blocks {
            starts.push(count);
            count = count.checked_add(block.statements.len())?.checked_add(1)?;
        }
        let start = |id| starts.get(*positions.get(&id)?).copied();
        let mut next = Vec::with_capacity(count);
        let mut found = Self {
            ways: Ways::default(),
            places: Vec::with_capacity(count),
            starts: Vec::new(),
            read: HashMap::new(),
            filled: HashMap::new(),
            written: Vec::with_capacity(count),
            names: HashMap::new(),
            caught: HashSet::new(),
            ends_before: HashSet::new(),
        };
        for (position, block) in body.blocks.iter().enumerate() {
            let row = u32::try_from(position).ok()?;
            for (index, statement) in block.statements.iter().enumerate() {
                let point = found.places.len();
                statement.read_locals(&mut |local| found.reads(local, point));
                if let Some(local) = statement.defs() {
                    found.filled.entry(local).or_default().push(point);
                }
                let site = (row, u32::try_from(index).ok()?);
                found.written.push(facts.writes.at(body.owner, site));
                found.places.push((position, Some(index)));
                next.push(vec![point.checked_add(1)?]);
            }
            let terminator = block.terminator.as_ref()?;
            let point = found.places.len();
            terminator.read_locals(&mut |local| found.reads(local, point));
            let mut following = Vec::new();
            for edge in terminator.edges() {
                let target = start(edge.target)?;
                following.push(target);
                if let Terminator::Call { unwind, .. } | Terminator::Await { unwind, .. } =
                    terminator
                    && unwind.is_some_and(|handler| handler.catch_block == edge.target)
                {
                    found.caught.insert(target);
                }
            }
            if matches!(
                terminator,
                Terminator::Goto(_) | Terminator::Call { unwind: None, .. }
            ) {
                found.ends_before.insert(point);
            }
            found
                .written
                .push(facts.writes.at(body.owner, (row, u32::MAX)));
            found.places.push((position, None));
            next.push(following);
        }
        for (temp, (base, _)) in facts.names.of(body.owner).into_iter().flatten() {
            found.names.entry(*base).or_default().push(*temp);
        }
        found.starts = starts;
        found.ways = Ways::of(next);
        Some(found)
    }

    /// Notes that the point reads `local`.
    fn reads(&mut self, local: LocalId, point: usize) {
        self.read.entry(local).or_default().push(point);
    }

    /// The point of the statement at `place`.
    fn point(&self, (block, statement): At) -> Option<usize> {
        self.starts.get(block)?.checked_add(statement)
    }

    /// The points that may run after `from` until one of `last` does, which is
    /// among them.
    fn reached(&self, from: usize, last: &[bool]) -> Vec<bool> {
        let mut seen = vec![false; self.places.len()];
        let mut open = VecDeque::from([from]);
        while let Some(index) = open.pop_front() {
            for next in self.ways.next.get(index).into_iter().flatten() {
                if let Some(known) = seen.get_mut(*next)
                    && !std::mem::replace(known, true)
                    && !is_set(last, *next)
                {
                    open.push_back(*next);
                }
            }
        }
        seen
    }
}

/// Whether the point at `index` is in `points`.
fn is_set(points: &[bool], index: usize) -> bool {
    points.get(index).copied().unwrap_or_default()
}

/// The views of one body, and what says how long each can stay.
struct Ranges<'a> {
    /// The body's points.
    flow: &'a Flow<'a>,
    /// Its views.
    given: &'a BTreeMap<LocalId, Given>,
    /// Its references to variables.
    references: &'a References,
    /// The parts of variables that its references refer to.
    places: Places,
    /// The points where a part leaves its variable, or the whole of it.
    moved: Vec<(usize, PlaceIn)>,
    /// The points where a variable may be moved out of, though the answer copies.
    given_away: Vec<(usize, LocalId)>,
}

/// One view, point by point.
struct Range<'a> {
    /// The body's points.
    flow: &'a Flow<'a>,
    /// What each does to this view.
    points: Vec<Point>,
    /// Whether a list it borrows may be written there while it refers to an
    /// element of that list.
    written: Vec<bool>,
    /// Whether it may still be there, if it is never given back.
    kept: Vec<bool>,
}

impl Ranges<'_> {
    /// Where the views give their lists back, or those that cannot in time.
    fn ends(&self) -> Result<ViewEnds, Vec<LocalId>> {
        let mut found = Vec::new();
        let mut refused = Vec::new();
        // Where each view is held. An inner view comes before the one it is in.
        let mut held: BTreeMap<LocalId, Vec<bool>> = BTreeMap::new();
        let all = self.given.keys().chain(self.references.keys());
        let mut open: BTreeSet<LocalId> = all.copied().collect();
        while !open.is_empty() {
            let is_outer = |outer: &LocalId| open.iter().any(|inner| self.is_in(*inner, *outer));
            let Some(local) = open.iter().copied().find(|local| !is_outer(local)) else {
                // Each is an element of another of them.
                refused.extend(open);
                break;
            };
            open.remove(&local);
            let within = held.iter().filter(|(inner, _)| self.is_in(**inner, local));
            let inner = within
                .map(|(_, points)| points.as_slice())
                .collect::<Vec<_>>();
            if let Some(roots) = self.references.get(&local) {
                match self.referred(local, roots, &inner) {
                    Some(points) => {
                        held.insert(local, points);
                    }
                    None => refused.push(local),
                }
                continue;
            }
            let Some(range) = self.range(local, &inner) else {
                refused.push(local);
                continue;
            };
            match range.ends() {
                Some((points, ends)) => {
                    found.extend(ends.into_iter().map(|end| (local, end)));
                    held.insert(local, points);
                }
                None => refused.push(local),
            }
        }
        if refused.is_empty() {
            Ok(found)
        } else {
            Err(refused)
        }
    }

    /// Whether `inner` refers to a part of what `outer` refers to, or to an element
    /// of that list.
    fn is_in(&self, inner: LocalId, outer: LocalId) -> bool {
        let given = self.given.get(&inner);
        let roots = self.references.get(&inner);
        given.is_some_and(|it| it.viewed.values().any(|list| *list == outer))
            || roots.is_some_and(|it| it.contains(&outer))
    }

    /// Where the reference `local` to a part of one of `roots` is used later on.
    /// `None` if one of them may be moved out of there.
    fn referred(
        &self,
        local: LocalId,
        roots: &BTreeSet<LocalId>,
        inner: &[&[bool]],
    ) -> Option<Vec<bool>> {
        let live = loan::live(&self.points(local, inner)?, &self.flow.ways);
        let is_moved =
            |(point, root): &(usize, LocalId)| roots.contains(root) && is_set(&live, *point);
        (!self.given_away.iter().any(is_moved)).then_some(live)
    }

    /// The lists that are borrowed while there is a view of an element of `list`.
    fn borrowed(&self, list: LocalId) -> BTreeSet<LocalId> {
        let mut found = BTreeSet::new();
        let mut open = vec![list];
        while let Some(next) = open.pop() {
            if found.insert(next) {
                let outer = self.given.get(&next);
                open.extend(outer.into_iter().flat_map(|it| it.viewed.values().copied()));
            }
        }
        found
    }

    /// The points where a variable gives up what one of `lists` is reached through.
    fn gone(&self, lists: &BTreeSet<LocalId>) -> BTreeSet<usize> {
        let held = |(name, path): &PlaceIn| {
            let mut places = lists.iter().filter_map(|it| self.places.get(it)).flatten();
            places.any(|(root, list)| root == name && Region::at(list.clone()).hits(path))
        };
        let moved = self.moved.iter().filter(|(_, part)| held(part));
        moved.map(|(point, _)| *point).collect()
    }

    /// `local`, and the temporaries that only name a field reached from it: where
    /// one is used, the generated code reads `local`.
    fn named_through(&self, local: LocalId) -> HashSet<LocalId> {
        let mut found = HashSet::from([local]);
        let mut open = vec![local];
        while let Some(root) = open.pop() {
            for temp in self.flow.names.get(&root).into_iter().flatten() {
                if found.insert(*temp) {
                    open.push(*temp);
                }
            }
        }
        found
    }

    /// The body's points with what each does to `local`, which is also used wherever
    /// one of `inner` is held.
    fn points(&self, local: LocalId, inner: &[&[bool]]) -> Option<Vec<Point>> {
        let mut points = vec![Point::default(); self.flow.places.len()];
        for name in self.named_through(local) {
            for index in self.flow.read.get(&name).into_iter().flatten() {
                points.get_mut(*index)?.uses = true;
            }
        }
        for held in inner {
            for (point, is_held) in points.iter_mut().zip(*held) {
                point.uses |= *is_held;
            }
        }
        for index in self.flow.filled.get(&local).into_iter().flatten() {
            points.get_mut(*index)?.reads = true;
        }
        Some(points)
    }

    /// The view `local`, which is also used wherever one of `inner` is held.
    fn range(&self, local: LocalId, inner: &[&[bool]]) -> Option<Range<'_>> {
        let points = self.points(local, inner)?;
        let assigns: Vec<bool> = points.iter().map(|point| point.reads).collect();
        let mut written = vec![false; points.len()];
        let mut kept = vec![false; points.len()];
        for (place, list) in &self.given.get(&local)?.viewed {
            let from = self.flow.point(*place)?;
            let lists = self.borrowed(*list);
            let gone = self.gone(&lists);
            *kept.get_mut(from)? = true;
            let reached = self.flow.reached(from, &assigns).into_iter().enumerate();
            for (index, _) in reached.filter(|(_, is_there)| *is_there) {
                *kept.get_mut(index)? = true;
                let there = self.flow.written.get(index)?;
                *written.get_mut(index)? |=
                    there.iter().any(|it| lists.contains(it)) || gone.contains(&index);
            }
        }
        Some(Range {
            flow: self.flow,
            points,
            written,
            kept,
        })
    }
}

impl Range<'_> {
    /// Where the view is held, and where it is given back: nowhere, if nothing
    /// writes its list before the local is assigned again. `None` if a write comes
    /// while it is held.
    fn ends(mut self) -> Option<Holding> {
        if !self.written.contains(&true) {
            return Some((self.kept, Vec::new()));
        }
        let ways = &self.flow.ways;
        let assigns: Vec<bool> = self.points.iter().map(|point| point.reads).collect();
        // Where the local may not have been assigned yet: there is nothing to give back.
        let unfilled = if is_set(&assigns, 0) {
            vec![false; assigns.len()]
        } else {
            let mut found = self.flow.reached(0, &assigns);
            *found.first_mut()? = true;
            found
        };
        let (live, ends) = loop {
            let live = loan::live(&self.points, &self.flow.ways);
            let mut ends = Vec::new();
            let mut held_on = Vec::new();
            for (index, (point, following)) in self.points.iter().zip(&ways.next).enumerate() {
                // The assignment takes the list, whether or not the view is used.
                if !point.reads && !is_set(&live, index) {
                    continue;
                }
                let is_filled = point.reads || !is_set(&unfilled, index);
                for next in following.iter().filter(|next| !is_set(&live, **next)) {
                    let given_back = is_filled.then(|| self.end_between(index, *next, &live));
                    match given_back.flatten() {
                        Some(end) if ends.contains(&end) => {}
                        Some(end) => ends.push(end),
                        None => held_on.push(*next),
                    }
                }
            }
            if held_on.is_empty() {
                break (live, ends);
            }
            while let Some(index) = held_on.pop() {
                let point = self.points.get_mut(index)?;
                if !std::mem::replace(&mut point.uses, true) && !point.reads {
                    held_on.extend(ways.next.get(index).into_iter().flatten().copied());
                }
            }
        };
        for ((point, is_written), is_live) in self.points.iter_mut().zip(&self.written).zip(&live) {
            point.ends = *is_written && *is_live;
        }
        loan::ended_at(&self.points, &live)
            .is_none()
            .then_some((live, ends))
    }

    /// Where the view is given back on the way from the point `from`, where it is
    /// held, to `to`, where it is not used. `None` where it cannot be: some other
    /// way to `to` does not hold it, `to` is reached by a throw, or no statement
    /// stands there. An assignment of the local gives the old view back by itself,
    /// but only once the new value is read.
    fn end_between(&self, from: usize, to: usize, live: &[bool]) -> Option<LoanEnd> {
        if self.points.get(to)?.reads {
            return None;
        }
        if let (block, Some(statement)) = *self.flow.places.get(from)? {
            return Some(LoanEnd::After(block, statement));
        }
        let (block, statement) = *self.flow.places.get(to)?;
        let has_place = statement.is_some() || self.flow.ends_before.contains(&to);
        let ways = self.flow.ways.before.get(to)?;
        (has_place && !self.flow.caught.contains(&to) && ways.iter().all(|way| is_set(live, *way)))
            .then_some(LoanEnd::Before(block))
    }
}
