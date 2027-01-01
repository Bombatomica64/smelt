//! Which list methods in a row are one loop, with no list in between.
//!
//! ```text
//! %2 = list_filter %0, %1        xs.filter(f)
//! %4 = list_map %2, %3             .map(g)
//! %6 = list_reduce %4, 0, %5       .reduce(h, 0)
//! ```
//!
//! A hand-written port is one iterator chain: `xs.iter().filter(f).map(g).fold(0, h)`.
//! It makes no list for `%2` and `%4`, and each item goes through the whole chain
//! before the next one starts. So this is not a matter of speed alone: the source
//! runs every `f` before the first `g`, and the chain takes turns.
//!
//! [`ListChains::is_passed_on`] names the lists that need not exist. The program
//! still has the statement that makes one; the generated code writes it where the
//! list is used, as part of that iterator chain.
//!
//! # The list nobody sees
//!
//! It is a temporary with one reader, the next method, and it is made in the same
//! block with nothing between the two that could do anything: closures and
//! constants are all that stands there. The list walked is read later than in the
//! source, so none of those closures may take it along. No callback has a parameter for the list
//! its method walks (the third of `map`, the fourth of `reduce`).
//!
//! # Turns nobody can tell
//!
//! The pieces of a chain are the callbacks of its methods, and at the end of it the
//! last callback or the body of a loop. What a piece does is its [`Footprint`]; it is
//! *quiet* when it writes nothing, shows nothing and ends. The chain is one loop if
//! (`proofs/src/Chain.antt`):
//!
//! * at most one piece is not quiet. Its runs stay in their order, and a quiet one
//!   between them shows nothing;
//! * that piece writes nothing the others read: no kind of storage of theirs and no
//!   variable they capture ([`Cells::meet`](crate::footprint::Cells::meet)). If it is
//!   not the first, it does not write the list walked either, which the first method is
//!   through with by then in the source. A first callback may: the source walks the
//!   list as that one leaves it too. That of `Array.from(xs, f)` writes nothing, since
//!   the source goes on to the items it adds;
//! * where the end can stop early (`some`, `every`, `find`, a loop that is left), that
//!   piece is the last: items after the stop never reach the others, whose runs
//!   would be missing.
//!
//! What the last method is given besides, as the separator of `join`, is worked out
//! before the loop. Where a piece in front of it is not quiet, it has to be a constant
//! or a variable no closure writes.
//!
//! A chain that breaks a rule is cut at that method: what is in front of the cut is
//! a list, and a new chain may start from it.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use smelt_hir::{ListCallbackOp, ListWalk, Type};

use crate::footprint::{Cells, Footprint, Footprints};
use crate::list_borrow::ListWrites;
use crate::{
    BasicBlock, BlockId, BodyOwner, Constant, LocalId, LocalKind, Mir, MirBody, Operand, Place,
    Rvalue, Statement, Terminator,
};

#[cfg(test)]
mod tests;

/// The header of a loop, with its body.
type Header = (BodyOwner, BlockId);

/// The lists of a program that need not exist, and the loops over one.
#[derive(Debug, Clone, Default)]
pub struct ListChains {
    /// By body, the lists that are handed on item by item.
    passed_on: HashMap<BodyOwner, HashSet<LocalId>>,
    /// By body and header, the loops over such a list.
    walks: HashMap<Header, ChainWalk>,
}

/// A loop over the items of a list that is not made:
/// `for (const x of xs.filter(f)) { .. }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChainWalk {
    /// The list.
    pub list: LocalId,
    /// The position in it, which only the loop itself reads.
    pub index: LocalId,
    /// What the header works out to see whether there is another item.
    pub test: [LocalId; 2],
    /// Where the body of the loop starts.
    pub inside: BlockId,
    /// The block that steps to the next item, and does nothing else.
    pub latch: BlockId,
    /// Where the program goes on after the loop.
    pub exit: BlockId,
}

impl ChainWalk {
    /// Whether the iterator stands for `local`.
    #[must_use]
    pub fn replaces(&self, local: LocalId) -> bool {
        local == self.index || self.test.contains(&local)
    }
}

/// The callback of a method, or the body of a loop.
#[derive(Debug, Clone, Default)]
struct Piece {
    /// What it does.
    does: Footprint,
    /// The statements that run it, by the block's position and their own.
    sites: Vec<(u32, u32)>,
}

/// Methods in a row that are one loop.
#[derive(Debug, Clone)]
struct Chain {
    /// The list walked, where it is a variable.
    source: Option<LocalId>,
    /// What a write of an item of that list writes.
    items: Cells,
    /// The variables it is read from.
    read_from: Vec<LocalId>,
    /// The position of the first method in its block.
    first: usize,
    /// The methods, by position.
    steps: BTreeSet<usize>,
    /// Their callbacks.
    pieces: Vec<Piece>,
}

/// What a method does with the items it is handed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Takes {
    /// It hands items on.
    On,
    /// It takes all of them.
    All,
    /// It may stop before the last.
    Some,
}

/// A statement that takes the items of a list one after the other.
struct Step<'a> {
    /// The list.
    list: &'a Operand,
    /// What it calls for each.
    callback: Option<&'a Operand>,
    /// At which position the callback would be given the list itself.
    list_position: usize,
    /// Whether it goes on to the items added meanwhile, as `Array.from(xs, f)` does and
    /// the iterator of a chain does not.
    goes_on: bool,
    /// How many of them it takes.
    takes: Takes,
    /// What else it is given.
    others: Vec<&'a Operand>,
}

impl<'a> Step<'a> {
    /// `value` as such a statement.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "an allowlist: the generated code has an iterator for these"
    )]
    fn of(mir: &Mir, body: MirBody<'_>, value: &'a Rvalue) -> Option<Self> {
        let item_type = |list: &Operand| {
            let decl = body.local_decl(list.local()?)?;
            let Some(Type::List(item)) = mir.types.get(decl.ty) else {
                return None;
            };
            mir.types.get(*item)
        };
        let plain = |list, takes, others| {
            Some(Self {
                list,
                callback: None,
                list_position: 0,
                goes_on: false,
                takes,
                others,
            })
        };
        let has_plain_text = |list: &Operand| {
            let held = match item_type(list) {
                Some(Type::Optional(held, _)) => mir.types.get(*held),
                item => item,
            };
            matches!(held, Some(Type::String | Type::Float | Type::Bool))
        };
        match value {
            Rvalue::ListCallback {
                op,
                walk,
                list,
                callback,
            } => Some(Self {
                list,
                callback: Some(callback),
                list_position: 2,
                goes_on: *walk == ListWalk::Iterator,
                takes: match op {
                    ListCallbackOp::Map | ListCallbackOp::Filter | ListCallbackOp::FlatMap => {
                        Takes::On
                    }
                    ListCallbackOp::ForEach => Takes::All,
                    ListCallbackOp::Find
                    | ListCallbackOp::FindIndex
                    | ListCallbackOp::Some
                    | ListCallbackOp::Every => Takes::Some,
                    // From the last item to the first.
                    ListCallbackOp::FindLast | ListCallbackOp::FindLastIndex => return None,
                },
                others: Vec::new(),
            }),
            Rvalue::ListReduce {
                list,
                initial,
                callback,
                from_right: false,
            } => Some(Self {
                list,
                callback: Some(callback),
                list_position: 3,
                goes_on: false,
                takes: Takes::All,
                others: initial.iter().collect(),
            }),
            Rvalue::Len { operand } => plain(operand, Takes::All, Vec::new()),
            Rvalue::IsEmpty { operand, .. } => plain(operand, Takes::Some, Vec::new()),
            Rvalue::ListToSet { list } => plain(list, Takes::All, Vec::new()),
            // Making the text of an object can run its `toString`.
            Rvalue::StringJoin { items, separator } if has_plain_text(items) => {
                plain(items, Takes::All, vec![separator])
            }
            Rvalue::NumericExtrema {
                args,
                spread: Some(list),
                ..
            } if matches!(item_type(list), Some(Type::Float)) => {
                plain(list, Takes::All, args.iter().collect())
            }
            _ => None,
        }
    }
}

impl ListChains {
    /// The chains of `mir`, whose statements write the lists `writes` says.
    pub(crate) fn of(mir: &Mir, writes: &ListWrites) -> Self {
        let mut found = Self::default();
        let has_any = mir.bodies().flat_map(|body| body.blocks).any(|block| {
            let values = block.statements.iter().filter_map(Statement::value);
            values
                .into_iter()
                .any(|value| matches!(value, Rvalue::ListCallback { .. }))
        });
        if !has_any {
            return found;
        }
        let footprints = Footprints::of(mir, writes);
        for body in mir.bodies() {
            let is_generator = match body.owner {
                BodyOwner::Function(id) => mir.function(id).is_none_or(|it| it.is_generator),
                BodyOwner::Closure(id) => mir.closure(id).is_none_or(|it| it.is_generator),
            };
            if !is_generator {
                Finder {
                    mir,
                    body,
                    writes,
                    footprints: &footprints,
                }
                .find(&mut found);
            }
        }
        found
    }

    /// Whether `list` of `body` is handed on item by item to the one statement, or
    /// the loop, that uses it.
    #[must_use]
    pub fn is_passed_on(&self, body: BodyOwner, list: LocalId) -> bool {
        self.passed_on
            .get(&body)
            .is_some_and(|lists| lists.contains(&list))
    }

    /// The loop that `header` of `body` starts, if it is over such a list.
    #[must_use]
    pub fn walk(&self, body: BodyOwner, header: BlockId) -> Option<&ChainWalk> {
        self.walks.get(&(body, header))
    }

    /// The loops of `body` over such a list.
    pub fn walks_of(&self, body: BodyOwner) -> impl Iterator<Item = &ChainWalk> {
        let of_body = self
            .walks
            .iter()
            .filter(move |((owner, _), _)| *owner == body);
        of_body.map(|(_, walk)| walk)
    }
}

/// Whether the `pieces` of a loop may take turns, item by item, where the source runs
/// the first for all items, then the second, and so on. The last may stop early if
/// `stops`.
///
/// `one_loop` in `proofs/src/Chain.antt`, where `one_loop_sound` shows that nobody can
/// tell.
fn one_loop(pieces: &[&Footprint], stops: bool) -> bool {
    let Some((first, rest)) = pieces.split_first() else {
        return true;
    };
    if rest.is_empty() {
        return true;
    }
    let is_unmoved = first.is_quiet() && rest.iter().all(|it| !first.reads.meet(&it.writes));
    let moves_none = !stops
        && rest
            .iter()
            .all(|it| it.is_quiet() && !it.reads.meet(&first.writes));
    (is_unmoved || moves_none) && one_loop(rest, stops)
}

/// Finds the chains of one body.
struct Finder<'a> {
    /// The program.
    mir: &'a Mir,
    /// The body.
    body: MirBody<'a>,
    /// Which lists each statement may write.
    writes: &'a ListWrites,
    /// What the code of the program does.
    footprints: &'a Footprints<'a>,
}

impl<'a> Finder<'a> {
    /// Adds the chains of the body to `found`.
    fn find(&self, found: &mut ListChains) {
        let single = self.body.view().single_use_temps();
        for (position, block) in self.body.blocks.iter().enumerate() {
            let mut chains: HashMap<LocalId, Chain> = HashMap::new();
            for (at, statement) in block.statements.iter().enumerate() {
                let Statement::Assign { dest, value } = statement else {
                    continue;
                };
                let Some(step) = Step::of(self.mir, self.body, value) else {
                    continue;
                };
                let Some(piece) = self.piece(&step, (position, at)) else {
                    continue;
                };
                let before = step.list.local().filter(|list| single.contains(list));
                let joined = before.and_then(|list| {
                    let chain = chains.get(&list)?;
                    self.joins(chain, &piece, &step, (block, at))
                        .then(|| (list, chain.clone()))
                });
                let mut chain = if let Some((list, chain)) = joined {
                    found
                        .passed_on
                        .entry(self.body.owner)
                        .or_default()
                        .insert(list);
                    chain
                } else {
                    Chain {
                        source: step.list.local(),
                        items: self.footprints.items_of(self.body, step.list),
                        read_from: read_from(step.list).collect(),
                        first: at,
                        steps: BTreeSet::new(),
                        pieces: Vec::new(),
                    }
                };
                if step.takes == Takes::On {
                    chain.steps.insert(at);
                    chain.pieces.push(piece);
                    chains.insert(*dest, chain);
                }
            }
            if let Some((header, walk)) = self.walk(block, &chains) {
                found
                    .passed_on
                    .entry(self.body.owner)
                    .or_default()
                    .insert(walk.list);
                found.walks.insert((self.body.owner, header), walk);
            }
        }
    }

    /// What `step`, the statement at `(block, at)`, runs for each item. `None` if it
    /// cannot be part of a chain: the code is not known, or is given the list.
    fn piece(&self, step: &Step<'_>, (block, at): (usize, usize)) -> Option<Piece> {
        let sites = vec![(u32::try_from(block).ok()?, u32::try_from(at).ok()?)];
        let Some(callback) = step.callback else {
            return Some(Piece {
                does: Footprint::default(),
                sites,
            });
        };
        let held = callback.local()?;
        let id = self.footprints.held_closure(self.body, held)?;
        let closure = self.mir.closure(id)?;
        let Some(Type::Function(called)) = self.mir.types.get(self.body.local_decl(held)?.ty)
        else {
            return None;
        };
        if called.rest.is_some()
            || closure.rest.is_some()
            || called.params.len() > step.list_position
        {
            return None;
        }
        let does = self.footprints.closure(id);
        (!step.goes_on || does.writes.is_empty()).then_some(Piece { does, sites })
    }

    /// Whether `step` of `block`, at the position `at` with the callback `piece`, may
    /// take the items of `chain` as they come.
    fn joins(
        &self,
        chain: &Chain,
        piece: &Piece,
        step: &Step<'_>,
        (block, at): (&BasicBlock, usize),
    ) -> bool {
        let fixed = |operand: &&Operand| match operand {
            Operand::Const(_) => true,
            Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => {
                !self.writes.is_rebound(self.body.owner, *local)
            }
            Operand::Copy(_) | Operand::Move(_) => false,
        };
        let mut pieces = chain.pieces.clone();
        pieces.push(piece.clone());
        self.nothing_between(chain, block, at)
            && self.take_turns(chain, &pieces, step.takes == Takes::Some)
            && (chain.pieces.iter().all(|it| it.does.is_quiet()) || step.others.iter().all(fixed))
    }

    /// Whether `pieces` may take turns over the list that `chain` walks. Besides what
    /// their footprints say, they share that list, which the iterator holds.
    fn take_turns(&self, chain: &Chain, pieces: &[Piece], stops: bool) -> bool {
        let owner = self.body.owner;
        let footprints: Vec<&Footprint> = pieces.iter().map(|it| &it.does).collect();
        if !one_loop(&footprints, stops) {
            return false;
        }
        // The first method walks the list as its callback leaves it in the source too.
        // The walk then holds no borrow of it, as that of the one method.
        let mut later = pieces.iter().skip(1);
        let Some(loud) = later.find(|it| !it.does.is_quiet()) else {
            return true;
        };
        // What only prints or throws takes nothing away from the iterator.
        if loud.does.writes.is_empty() {
            return true;
        }
        chain.source.is_some_and(|source| {
            let writes_items = || {
                loud.does.writes.meet(&chain.items)
                    && (loud.sites.iter())
                        .any(|site| self.writes.at(owner, *site).contains(&source))
            };
            !self.writes.is_rebound(owner, source) && !writes_items()
        })
    }

    /// Whether the statements of `block` from the first method of `chain` up to `end`
    /// are its methods, and what makes a closure or a constant for a temporary.
    fn nothing_between(&self, chain: &Chain, block: &BasicBlock, end: usize) -> bool {
        let is_temp = |local: LocalId| {
            let decl = self.body.local_decl(local);
            decl.is_some_and(|it| matches!(it.kind, LocalKind::Temp))
                && !chain.read_from.contains(&local)
        };
        let takes_source = |captured: &Operand| {
            matches!(captured, Operand::Move(_))
                && read_from(captured).any(|local| chain.read_from.contains(&local))
        };
        let is_constant = |value: &Rvalue| {
            matches!(value, Rvalue::List(items) if items.is_empty())
                || matches!(value, Rvalue::Use(Operand::Const(_)))
        };
        let between = block.statements.iter().enumerate().take(end);
        between
            .skip(chain.first)
            .all(|(at, statement)| match statement {
                _ if chain.steps.contains(&at) => true,
                Statement::Assign { dest, value } => {
                    is_temp(*dest)
                        && if let Rvalue::Closure { captures, .. } = value {
                            !captures.iter().any(takes_source)
                        } else {
                            is_constant(value)
                        }
                }
                Statement::AssignPlace {
                    place: Place::Local(dest),
                    value: Rvalue::Use(Operand::Const(_)),
                } => is_temp(*dest),
                Statement::AssignPlace { .. }
                | Statement::DictEntryUpdate { .. }
                | Statement::StorageLive(_) => false,
            })
    }

    /// The loop that `block` leads to, by its header, if it takes the items of one of
    /// `chains` as they come.
    fn walk(
        &self,
        block: &BasicBlock,
        chains: &HashMap<LocalId, Chain>,
    ) -> Option<(BlockId, ChainWalk)> {
        let Some(Terminator::Goto(header)) = &block.terminator else {
            return None;
        };
        let walk = self.loop_over_temporary(*header, block.id)?;
        let chain = chains.get(&walk.list)?;
        let mut inside = Piece::default();
        for (at, part) in self.blocks_of(*header, &walk) {
            let position = u32::try_from(at).ok()?;
            // A `catch` around the loop is written around its body alone.
            if matches!(
                part.terminator,
                Some(
                    Terminator::Call {
                        unwind: Some(_),
                        ..
                    } | Terminator::Await { .. }
                )
            ) {
                return None;
            }
            // The iterator holds the variables it reads from.
            let defs = part.statements.iter().filter_map(Statement::defs);
            if defs
                .chain(part.terminator.as_ref().and_then(Terminator::defs))
                .any(|local| chain.read_from.contains(&local))
            {
                return None;
            }
            inside.does.add(&self.footprints.block(self.body, part));
            let count = u32::try_from(part.statements.len()).ok()?;
            let sites = (0..count).chain([u32::MAX]);
            inside
                .sites
                .extend(sites.map(|statement| (position, statement)));
        }
        let mut pieces = chain.pieces.clone();
        pieces.push(inside);
        (self.nothing_between(chain, block, block.statements.len())
            && self.take_turns(chain, &pieces, true))
        .then_some((*header, walk))
    }

    /// The blocks that run for one item in the loop of `header`.
    fn blocks_of(&self, header: BlockId, walk: &ChainWalk) -> Vec<(usize, &'a BasicBlock)> {
        let positions = self.body.positions();
        let mut seen = HashSet::from([header, walk.exit, walk.inside]);
        let mut open = VecDeque::from([walk.inside]);
        let mut found = Vec::new();
        while let Some(id) = open.pop_front() {
            let Some(position) = positions.get(&id).copied() else {
                continue;
            };
            let Some(block) = self.body.blocks.get(position) else {
                continue;
            };
            found.push((position, block));
            let next = block.terminator.iter().flat_map(Terminator::successors);
            open.extend(next.filter(|target| seen.insert(*target)));
        }
        found
    }

    /// The loop of `header`, entered from `before`, if it goes over a temporary list
    /// from the first item to the last, and nothing else uses the list or the
    /// position:
    ///
    /// ```text
    /// header:  length = len(list); more = index < length; if more
    /// inside:  item = list[index]; ..
    /// latch:   index = index + 1; goto header
    /// ```
    fn loop_over_temporary(&self, header: BlockId, before: BlockId) -> Option<ChainWalk> {
        let block = |id: BlockId| self.body.blocks.iter().find(|it| it.id == id);
        let test = block(header)?;
        let [
            Statement::Assign {
                dest: length,
                value: Rvalue::Len { operand: measured },
            },
            Statement::Assign {
                dest: more,
                value:
                    Rvalue::Binary {
                        op: smelt_hir::BinOp::Lt,
                        lhs,
                        rhs,
                    },
            },
        ] = test.statements.as_slice()
        else {
            return None;
        };
        let Some(Terminator::Switch {
            cond,
            then_block,
            else_block,
        }) = &test.terminator
        else {
            return None;
        };
        let (list, index) = (measured.local()?, lhs.local()?);
        let mut inside = block(*then_block)?.statements.iter();
        let first = inside.find(|it| !matches!(it, Statement::StorageLive(_)))?;
        let (Statement::Assign { value, .. }
        | Statement::AssignPlace {
            place: Place::Local(_),
            value,
        }) = first
        else {
            return None;
        };
        let Rvalue::Use(Operand::Copy(read) | Operand::Move(read)) = value else {
            return None;
        };
        let Place::Index {
            base, index: at, ..
        } = read
        else {
            return None;
        };
        let leads = |to: BlockId| {
            let all = self.body.blocks.iter().filter(move |it| {
                let terminator = it.terminator.as_ref();
                terminator.is_some_and(|ending| ending.successors().contains(&to))
            });
            all.map(|it| it.id).collect::<Vec<_>>()
        };
        let back: Vec<BlockId> = leads(header)
            .into_iter()
            .filter(|id| *id != before)
            .collect();
        let [latch] = back.as_slice() else {
            return None;
        };
        let steps = match block(*latch)?.statements.as_slice() {
            [step] => step.defs() == Some(index) && adds_one(step.value()?, index),
            _ => false,
        };
        let starts = block(before)?.statements.iter().any(|it| {
            it.defs() == Some(index)
                && matches!(
                    it.value(),
                    Some(Rvalue::Use(Operand::Const(Constant::Int(0))))
                )
        });
        let view = self.body.view();
        let is_walk = *base == list
            && at.local() == Some(index)
            && rhs.local() == Some(*length)
            && cond.local() == Some(*more)
            && steps
            && starts
            && matches!(block(*latch)?.terminator, Some(Terminator::Goto(_)))
            && leads(*then_block) == [header]
            && view.is_temp(list)
            && view.assignment_count(list) == 1
            && view.read_count(list) == 2
            && view.assignment_count(index) == 2
            && view.read_count(index) == 3
            && view.read_count(*length) == 1
            && view.read_count(*more) == 1;
        is_walk.then_some(ChainWalk {
            list,
            index,
            test: [*length, *more],
            inside: *then_block,
            latch: *latch,
            exit: *else_block,
        })
    }
}

/// The variables the value of `operand` is read from.
fn read_from(operand: &Operand) -> impl Iterator<Item = LocalId> {
    operand.place().into_iter().flat_map(|place| {
        let (base, index) = match place {
            Place::Local(local) => (Some(*local), None),
            Place::Field { base, .. } => (Some(*base), None),
            Place::Index { base, index, .. } => (Some(*base), index.local()),
            Place::Global { .. } => (None, None),
        };
        base.into_iter().chain(index)
    })
}

/// Whether `value` is `index + 1`.
fn adds_one(value: &Rvalue, index: LocalId) -> bool {
    matches!(
        value,
        Rvalue::Binary {
            op: smelt_hir::BinOp::Add,
            lhs,
            rhs: Operand::Const(Constant::Int(1)),
        } if lhs.local() == Some(index)
    )
}
