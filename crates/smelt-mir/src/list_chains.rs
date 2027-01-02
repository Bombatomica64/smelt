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
//! source, so none of those closures may take it along. No callback has a parameter for
//! the list its method walks (the third of `map`, the fourth of `reduce`).
//!
//! # Turns nobody can tell
//!
//! The pieces of a chain are the callbacks of its methods. What a piece does is its
//! [`Footprint`]. That of a function it calls is part of it, and so is what the method
//! reads of the item and of the answer: `flatMap` reads the list it is answered, and a
//! value turned into another type is read whole. A piece is *quiet* when
//! it writes nothing, shows nothing and ends. The chain is one loop if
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
//! * where the end can stop early (`some`, `every`, `find`), that piece is the last: items
//!   after the stop never reach the others, whose runs would be missing.
//!
//! What the last method is given besides, as the separator of `join`, is worked out
//! before the loop. Where a piece in front of it is not quiet, it has to be a constant
//! or a variable no closure writes.
//!
//! A chain that breaks a rule is cut at that method: what is in front of the cut is
//! a list, and a new chain may start from it.
//!
//! # What is read for the whole loop
//!
//! The statement of the last method runs the callbacks of all. Its own operands are read
//! where the source reads them, after the earlier methods, whose callbacks the rule above
//! keeps from writing them. Of an earlier statement the loop has the callbacks, which are
//! values of their own, and the list of the first method. That one is read for longer than
//! its statement ran, so a question asked of that statement alone does not answer for it:
//! [`ListChains::only_looks`] says whether any callback of the loop writes at all.

use std::collections::{BTreeSet, HashMap, HashSet};

use smelt_hir::{FunctionType, ListCallbackOp, ListWalk, Type, TypeId};

use crate::footprint::{Footprint, Footprints};
use crate::list_borrow::ListWrites;
use crate::{
    BasicBlock, BodyOwner, LocalId, LocalKind, Mir, MirBody, Operand, Place, Rvalue, Statement,
};

#[cfg(test)]
mod tests;

/// The lists of a program that need not exist.
#[derive(Debug, Clone, Default)]
pub struct ListChains {
    /// By body, the lists that are handed on item by item.
    passed_on: HashMap<BodyOwner, HashSet<LocalId>>,
    /// By body, what the last statement of each loop defines whose callbacks write
    /// nothing.
    looking: HashMap<BodyOwner, HashSet<LocalId>>,
}

/// The callback of a method.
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

    /// Whether `list` of `body` is handed on item by item to the one statement
    /// that uses it.
    #[must_use]
    pub fn is_passed_on(&self, body: BodyOwner, list: LocalId) -> bool {
        self.passed_on
            .get(&body)
            .is_some_and(|lists| lists.contains(&list))
    }

    /// Whether no callback writes anything of the methods that are one loop in the
    /// statement of `body` that defines `last`. What the list walked is read from may then
    /// stay borrowed for the whole loop.
    #[must_use]
    pub fn only_looks(&self, body: BodyOwner, last: LocalId) -> bool {
        self.looking
            .get(&body)
            .is_some_and(|ends| ends.contains(&last))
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

impl Finder<'_> {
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
                let Some(piece) = self.piece(&step, (*dest, value), (position, at)) else {
                    continue;
                };
                let before = step.list.local().filter(|list| single.contains(list));
                let joined = before.and_then(|list| {
                    let chain = chains.get(&list)?;
                    self.joins(chain, &piece, &step, (block, at))
                        .then(|| (list, chain.clone()))
                });
                let mut chain = if let Some((list, chain)) = joined {
                    let owner = self.body.owner;
                    found.passed_on.entry(owner).or_default().insert(list);
                    let looks = |it: &Piece| it.does.writes.is_empty();
                    if looks(&piece) && chain.pieces.iter().all(looks) {
                        found.looking.entry(owner).or_default().insert(*dest);
                    }
                    chain
                } else {
                    Chain {
                        source: step.list.local(),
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
        }
    }

    /// What `step`, the statement at `(block, at)` that gives `dest` the `value`, runs for
    /// each item. `None` if it cannot be part of a chain: the code is not known, or is
    /// given the list.
    fn piece(
        &self,
        step: &Step<'_>,
        (dest, value): (LocalId, &Rvalue),
        (block, at): (usize, usize),
    ) -> Option<Piece> {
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
        let mut does = self.footprints.closure(id);
        // A closure can be seen as a function of other types.
        let params = closure.params.iter().zip(&called.params);
        for (own, given) in params {
            let slot = closure.as_mir_body().local_decl(*own)?.ty;
            does.add(&self.footprints.converted(Some(*given), Some(slot)));
        }
        let answer = Some(called.return_ty);
        does.add(&self.footprints.converted(Some(closure.return_ty), answer));
        does.add(&self.method(step, called, (dest, value))?);
        (!step.goes_on || does.writes.is_empty()).then_some(Piece { does, sites })
    }

    /// What the method of `step`, whose `value` is for `dest`, does for each item beside its
    /// callback `called`: it gives it the item, and makes something of the answer. What it
    /// turns into another type it copies.
    fn method(
        &self,
        step: &Step<'_>,
        called: &FunctionType,
        (dest, value): (LocalId, &Rvalue),
    ) -> Option<Footprint> {
        let types = &self.mir.types;
        let type_of = |local: LocalId| self.body.local_decl(local).map(|it| it.ty);
        let item_of = |list: Option<TypeId>| {
            let Type::List(item) = types.get(list?)? else {
                return None;
            };
            Some(*item)
        };
        let item = item_of(self.footprints.operand_type(self.body, step.list))?;
        let (made, answer) = (type_of(dest)?, called.return_ty);
        let turned = |from, to| self.footprints.converted(Some(from), Some(to));
        let mut params = called.params.iter().copied();
        let mut found = Footprint::default();
        let Rvalue::ListCallback { op, .. } = value else {
            // `reduce`, whose callback has the result so far in front.
            found.add(&turned(answer, made));
            if let Some(so_far) = params.next() {
                found.add(&turned(made, so_far));
            }
            for initial in &step.others {
                found.add(&self.footprints.given(self.body, initial, Some(made)));
            }
            found.add(
                &params
                    .next()
                    .map_or_else(Footprint::default, |it| turned(item, it)),
            );
            return Some(found);
        };
        found.add(
            &params
                .next()
                .map_or_else(Footprint::default, |it| turned(item, it)),
        );
        found.add(&match op {
            ListCallbackOp::Map => turned(answer, item_of(Some(made))?),
            ListCallbackOp::FlatMap => self.footprints.flattened(answer, item_of(Some(made))?),
            // It hands on the item as it is.
            ListCallbackOp::Filter if item_of(Some(made)) != Some(item) => return None,
            ListCallbackOp::ForEach => Footprint::default(),
            ListCallbackOp::Filter
            | ListCallbackOp::Find
            | ListCallbackOp::FindIndex
            | ListCallbackOp::FindLast
            | ListCallbackOp::FindLastIndex
            | ListCallbackOp::Some
            | ListCallbackOp::Every => self.footprints.truth(self.body, answer),
        });
        Some(found)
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
        // Whatever name it writes the list through, `ListWrites` has the answer.
        chain.source.is_some_and(|source| {
            let mut sites = loud.sites.iter();
            !self.writes.is_rebound(owner, source)
                && !sites.any(|site| self.writes.at(owner, *site).contains(&source))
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
