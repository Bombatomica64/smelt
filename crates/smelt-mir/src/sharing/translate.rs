//! The program as steps of the model.
//!
//! A local whose value Rust would clone is a [`Name`], and so is every place that
//! keeps a value: an operand an operation holds on to ([`Held`]), what a `return`
//! gives, an argument of a call. Handing a local's value to one is a [`Step::Site`].
//!
//! # What stays outside
//!
//! An element of a list is a part of what the list's variable holds, and reading
//! one is a [`Step::Part`]: the local it goes to, or the parameter, can refer to
//! the element where it is. What writes the list ends that ([`Step::Ends`],
//! [`crate::list_borrow::ListWrites`]). So is the value that a `Map` has for a key:
//! the local refers to it or holds nothing, and one that is given the value where
//! it is there refers to the same.
//!
//! The model knows a function's own variables. A value read from anywhere else is
//! a copy the answer does not decide, and [`Outside`] says from where. So is one
//! read from a variable that something else can write while the function runs: a
//! variable a closure shares, a parameter taken by a reference that writes, one
//! that may be read before it is assigned.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{Symbol, Type, TypeId, UnknownKind};

use super::check::{Uses, onward, uses};
use super::facts::Facts;
use super::signatures::{Signatures, Taken, is_handle};
use super::uses::{Held, converts_a_parameter, takes_contents};
use super::{Block, Body, Name, Path, Site, Step};
use crate::absent_locals::{Absent, absent_only_locals, operand_absence};
use crate::arm_fields::BodyArmFields;
use crate::borrow_region::BodyNames;
use crate::definite_assignment::yield_edges;
use crate::flow_graph::liveness::private_locals;
use crate::int_bools::place_ty;
use crate::list_borrow::looked_up_in;
use crate::stored_fields::StoredFields;
use crate::{
    BlockId, BodyOwner, BuiltinFn, Callee, Edge, FuncId, LocalId, LocalInit, Mir, MirBody, Operand,
    Place, Read, Rvalue, Statement, Terminator,
};

mod parts;

use parts::{Part, is_script};

/// Why a value handed on is a copy whatever the answer says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Outside {
    /// It is read out of a field or an element, which keeps it.
    Container,
    /// It is read out of a variable of the module.
    Global,
    /// A closure holds the variable too.
    Captured,
    /// The variable is a parameter taken by a reference that writes.
    Written,
    /// The variable may be read before it is assigned.
    Unbound,
}

/// Where a site or a copy is in the program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Spot {
    /// The body.
    pub owner: BodyOwner,
    /// The block.
    pub block: BlockId,
    /// The statement, or `None` for the terminator.
    pub statement: Option<usize>,
    /// Which of the operands it reads, in the order of evaluation.
    pub operand: usize,
    /// The variable that has the value, or the one with the field or the element.
    pub local: Option<LocalId>,
    /// The type of the value.
    pub ty: Option<TypeId>,
    /// Whether the program copies there now: nothing has made it a move.
    pub copies: bool,
    /// Whether the place may only look at the value: an argument of a function
    /// value, or an operation that makes its result of what the value holds.
    pub asks: bool,
}

/// Where the steps of a body are: by block, as the steps are.
pub(super) type Places = Vec<Vec<Spot>>;

/// A choice between an owner and a reference. The names of an argument and of
/// the parameter it fills share one: a signature says it for both.
pub(super) type Kind = usize;

/// A program as the model sees it.
#[derive(Debug, Default)]
pub(super) struct Model {
    /// Its functions, then its closures.
    pub program: Vec<Body>,
    /// The choice of each name, by body.
    pub kind: Vec<Vec<Kind>>,
    /// How many of the choices are parameters'. They come first.
    pub parameters: usize,
    /// The choices that are settled: whether the name owns its value.
    pub settled: Vec<Option<bool>>,
    /// Where each site is.
    pub sites: Vec<Spot>,
    /// Where each step is: by body and block, as the steps are.
    pub places: Vec<Places>,
    /// The copies the answer does not decide.
    pub outside: Vec<(Spot, Outside)>,
    /// The body in each row.
    pub owners: Vec<BodyOwner>,
    /// The name of each local that has one, by body.
    pub names: Vec<HashMap<LocalId, Name>>,
    /// See [`Self::uses`].
    pub used: OnceCell<Vec<Uses>>,
}

/// The program that is translated.
#[derive(Clone, Copy)]
pub(super) struct Source<'mir> {
    /// It.
    pub mir: &'mir Mir,
    /// The classes whose instances are handles.
    pub shared: &'mir HashSet<Symbol>,
    /// How its parameters are taken.
    pub signatures: &'mir Signatures,
    /// What other analyses say of it.
    pub facts: &'mir Facts,
    /// The fields that are only places in the value that has them.
    pub stored: &'mir StoredFields,
}

impl Model {
    /// The names that each body uses. Every answer that is tried asks for them.
    pub(super) fn uses(&self) -> &[Uses] {
        self.used
            .get_or_init(|| self.program.iter().map(uses).collect())
    }

    /// Whether `step` gives its name what the program moves: a variable, or a part of
    /// one, that nothing needs again.
    pub(super) fn hands_over(&self, step: &Step) -> bool {
        matches!(step, Step::Site { site, .. }
            if self.sites.get(*site).is_some_and(|spot| !spot.copies))
    }

    /// The model of a program.
    pub(super) fn of(source: Source<'_>) -> Self {
        let mut model = Self::default();
        let bodies: Vec<_> = source.mir.bodies().collect();
        let mut outside = Vec::with_capacity(bodies.len());
        for (row, body) in bodies.iter().enumerate() {
            let taken = source.signatures.parameters(row);
            let first = model.settled.len();
            let closed = closed_locals(source, row, *body);
            let is_closed =
                |local: &LocalId| closed.get(local.index()).is_some_and(Option::is_some);
            let is_free = |local: &LocalId| {
                let decl = body.local_decl(*local);
                decl.is_none_or(|it| is_plain(source.mir, it.ty))
            };
            let settle = |(how, local): (&Taken, &LocalId)| match how {
                // What the function does with it is not all in the model, or Rust
                // copies it for nothing.
                Taken::Free => (is_closed(local) || is_free(local)).then_some(true),
                Taken::Owned | Taken::Written => Some(true),
                Taken::Lent => Some(false),
            };
            model
                .settled
                .extend(taken.iter().zip(body.params).map(settle));
            model.owners.push(body.owner);
            model.kind.push((first..model.settled.len()).collect());
            model
                .names
                .push(body.params.iter().copied().zip(0..).collect());
            outside.push(closed);
        }
        model.parameters = model.settled.len();
        let counts: Vec<usize> = bodies.iter().map(|body| body.params.len()).collect();
        let mut made = 0;
        for (row, (body, closed)) in bodies.into_iter().zip(outside).enumerate() {
            let (translated, places) =
                Translation::of(source, &mut model, &mut made, (row, body), closed).run();
            model.program.push(translated);
            model.places.push(places);
        }
        model.settle_assigned(&counts);
        // A temporary has a number no site has.
        let sites = model.sites.len();
        for step in model
            .program
            .iter_mut()
            .flat_map(|body| &mut body.blocks)
            .flat_map(|block| &mut block.steps)
        {
            if let Step::Fresh { place, .. } = step {
                *place = place.saturating_add(sites);
            }
        }
        model.give_up_parts();
        model
    }

    /// Takes a read of a part that its variable does not need again for a move, as the
    /// program has it for a whole variable ([`crate::opt::MoveOnLastUse`]).
    fn give_up_parts(&mut self) {
        let mut last = Vec::new();
        for (body, uses) in self.program.iter().zip(self.uses()) {
            for block in &body.blocks {
                let mut later = onward(block, uses);
                for step in block.steps.iter().rev() {
                    if let Step::Site {
                        site, from, path, ..
                    } = step
                        && !path.is_empty()
                        && !later.needs(*from, path)
                    {
                        last.push(*site);
                    }
                    later.step_back(step);
                }
            }
        }
        for site in last {
            if let Some(spot) = self.sites.get_mut(site) {
                spot.copies = false;
            }
        }
    }
}

impl Model {
    /// Settles that a parameter the function assigns owns its values.
    /// `counts` has how many parameters each body has: its first names.
    fn settle_assigned(&mut self, counts: &[usize]) {
        for ((body, kinds), count) in self.program.iter().zip(&self.kind).zip(counts) {
            let steps = body.blocks.iter().flat_map(|block| &block.steps);
            for kind in steps
                .filter_map(Step::fills)
                .filter(|name| name < count)
                .filter_map(|name| kinds.get(name))
            {
                if let Some(open @ None) = self.settled.get_mut(*kind) {
                    *open = Some(true);
                }
            }
        }
    }
}

/// What reading a local gives.
#[derive(Clone, Copy)]
#[expect(
    variant_size_differences,
    reason = "one is made for each read and none is stored"
)]
enum Content {
    /// A value that Rust copies for nothing.
    Plain,
    /// What a name of the model holds.
    Name(Name),
    /// A copy, whatever the answer says.
    Copy(Outside),
}

/// A [`Step::Ends`], by its block and its position there, with the lists that are
/// written.
type Ended<'mir> = (usize, usize, &'mir [LocalId]);

/// The translation of one body.
struct Translation<'mir, 'model> {
    /// The program.
    source: Source<'mir>,
    /// What is made of it.
    model: &'model mut Model,
    /// How many values the program makes so far.
    made: &'model mut usize,
    /// The position of the body.
    row: usize,
    /// The body.
    body: MirBody<'mir>,
    /// What reading each local gives, where the body does not decide it.
    closed: Vec<Option<Outside>>,
    /// The position of each block of the body.
    positions: HashMap<BlockId, usize>,
    /// The position of the one that is read.
    position: usize,
    /// Its temporaries that stand for `null` or `undefined`.
    absent: HashMap<LocalId, Absent>,
    /// The blocks made so far.
    blocks: Vec<Block>,
    /// Where each of their steps is.
    places: Places,
    /// The block that is written.
    at: usize,
    /// Where the program is.
    spot: Spot,
    /// Whether it is TypeScript.
    is_script: bool,
    /// The locals that can be references to a value held elsewhere.
    guards: HashSet<LocalId>,
    /// The temporaries that only name a field.
    fields: Option<&'mir BodyNames>,
    /// The temporaries that hold one field of an arm, and not the arm.
    arms: Option<&'mir BodyArmFields>,
    /// The lists that no name of the model holds, each with the name that stands
    /// for it.
    captured: HashMap<LocalId, Name>,
    /// The parts taken so far, each with the list.
    parts: Vec<(Site, LocalId)>,
    /// The locals that hold the value a `Map` has for a key, or nothing.
    looked_up: HashSet<LocalId>,
    /// Every [`Step::Ends`], with the lists that are written there.
    ended: Vec<Ended<'mir>>,
}

/// The parts that end where each set of lists is written.
type EndedByLists<'mir> = HashMap<&'mir [LocalId], Rc<[Site]>>;

impl<'mir, 'model> Translation<'mir, 'model> {
    /// The translation of `body`, the one at `row`. `closed` says why each of its
    /// locals is outside the model, where it is.
    fn of(
        source: Source<'mir>,
        model: &'model mut Model,
        made: &'model mut usize,
        (row, body): (usize, MirBody<'mir>),
        closed: Vec<Option<Outside>>,
    ) -> Self {
        let mut translation = Self {
            is_script: is_script(source.mir, body.owner),
            guards: HashSet::new(),
            positions: body.positions(),
            position: 0,
            fields: source.facts.names.of(body.owner),
            arms: source.facts.arms.of(body.owner),
            captured: HashMap::new(),
            parts: Vec::new(),
            looked_up: HashSet::new(),
            ended: Vec::new(),
            absent: absent_only_locals(body.locals, body.blocks),
            closed,
            blocks: vec![Block::default(); body.blocks.len().saturating_add(1)],
            places: Vec::new(),
            spot: Spot {
                owner: body.owner,
                block: body.entry,
                statement: None,
                operand: 0,
                local: None,
                ty: None,
                copies: false,
                asks: false,
            },
            source,
            model,
            made,
            row,
            body,
            at: 0,
        };
        translation.looked_up = translation.looked_up();
        translation.guards = translation.references();
        translation
    }

    /// Writes every block, and says where its steps are. The first only leads to
    /// the entry.
    fn run(mut self) -> (Body, Places) {
        let entry = self.block(self.body.entry);
        self.leads_to(entry);
        for (position, block) in self.body.blocks.iter().enumerate() {
            self.position = position;
            self.at = position.saturating_add(1);
            self.spot.block = block.id;
            for (index, statement) in block.statements.iter().enumerate() {
                self.spot.statement = Some(index);
                self.spot.operand = 0;
                self.ends();
                self.statement(statement);
            }
            self.spot.statement = None;
            self.spot.operand = 0;
            if let Some(terminator) = &block.terminator {
                self.ends();
                self.terminator(terminator);
            }
        }
        // Many statements write the same lists.
        let mut taken = EndedByLists::new();
        for (block, position, lists) in std::mem::take(&mut self.ended) {
            let found = self.blocks.get_mut(block);
            if let Some(Step::Ends(sites)) = found.and_then(|it| it.steps.get_mut(position)) {
                let of_lists = taken.entry(lists).or_insert_with(|| {
                    let parts = self.parts.iter();
                    let written = parts.filter(|(_, list)| lists.contains(list));
                    written.map(|(site, _)| *site).collect()
                });
                *sites = Rc::clone(of_lists);
            }
        }
        self.places.resize_with(self.blocks.len(), Vec::new);
        let body = Body {
            blocks: self.blocks,
        };
        (body, self.places)
    }

    /// The model's block of a block.
    fn block(&self, id: BlockId) -> usize {
        let position = self.positions.get(&id);
        position.map_or(0, |index| index.saturating_add(1))
    }

    /// Adds a step to the block that is written.
    fn step(&mut self, step: Step) {
        if self.places.len() <= self.at {
            self.places.resize_with(self.at.saturating_add(1), Vec::new);
        }
        if let (Some(block), Some(places)) =
            (self.blocks.get_mut(self.at), self.places.get_mut(self.at))
        {
            block.steps.push(step);
            places.push(self.spot);
        }
    }

    /// Lets `next` come after the block that is written.
    fn leads_to(&mut self, next: usize) {
        if let Some(block) = self.blocks.get_mut(self.at) {
            block.next.push(next);
        }
    }

    /// Leaves the block along `edge`, which gives its local a value on the way.
    fn leaves(&mut self, edge: &Edge) {
        let target = self.block(edge.target);
        let given = edge.defines.and_then(|local| self.named(local));
        let Some(name) = given else {
            self.leads_to(target);
            return;
        };
        let from = self.at;
        let between = self.blocks.len();
        self.leads_to(between);
        self.blocks.push(Block::default());
        self.at = between;
        self.fresh(name);
        self.leads_to(target);
        self.at = from;
    }

    /// A name that no local has.
    fn name(&mut self, kind: Kind) -> Name {
        let Some(kinds) = self.model.kind.get_mut(self.row) else {
            return 0;
        };
        kinds.push(kind);
        kinds.len().saturating_sub(1)
    }

    /// A choice of its own.
    fn choice(&mut self, settled: Option<bool>) -> Kind {
        self.model.settled.push(settled);
        self.model.settled.len().saturating_sub(1)
    }

    /// What reading `local` gives.
    fn read(&mut self, local: LocalId) -> Content {
        if let Some(Some(outside)) = self.closed.get(local.index()) {
            return Content::Copy(*outside);
        }
        let is_plain = self
            .body
            .local_decl(local)
            .is_none_or(|decl| is_plain(self.source.mir, decl.ty));
        if is_plain {
            return Content::Plain;
        }
        let known = self
            .model
            .names
            .get(self.row)
            .and_then(|names| names.get(&local))
            .copied();
        Content::Name(known.unwrap_or_else(|| {
            // A local that would be a reference where the program makes a value
            // for it needs a second variable to hold that value.
            let only_names = self.guards.contains(&local);
            let kind = self.choice((!only_names).then_some(true));
            let name = self.name(kind);
            if let Some(names) = self.model.names.get_mut(self.row) {
                names.insert(local, name);
            }
            name
        }))
    }

    /// The name of `local`, if it has one.
    fn named(&mut self, local: LocalId) -> Option<Name> {
        match self.read(local) {
            Content::Name(name) => Some(name),
            Content::Plain | Content::Copy(_) => None,
        }
    }

    /// The program makes a value for `name`.
    fn fresh(&mut self, name: Name) {
        let place = *self.made;
        *self.made = place.saturating_add(1);
        self.step(Step::Fresh { place, name });
    }

    /// `to = ` the part `from`.
    fn site(&mut self, to: Name, (from, path): Part) {
        let site: Site = self.model.sites.len();
        self.model.sites.push(self.spot);
        self.step(Step::Site {
            site,
            to,
            from,
            path,
        });
    }

    /// Whether `place` is an element of a list that can be read where it is: its
    /// list.
    fn list_of(&self, place: &Place) -> Option<LocalId> {
        element_list(self.source, self.body, place).filter(|list| self.stays(*list))
    }

    /// Whether what the variable `list` holds can be read where it is.
    fn stays(&self, list: LocalId) -> bool {
        match self.closed.get(list.index()).copied().flatten() {
            None => true,
            // The variable holds the same list for as long as the closure runs.
            Some(Outside::Captured) => !self.source.facts.writes.is_rebound(self.body.owner, list),
            // The caller's variable. What puts another list in it ends the use
            // of the elements ([`crate::list_borrow::ListWrites`]).
            Some(Outside::Written) => true,
            Some(Outside::Container | Outside::Global | Outside::Unbound) => false,
        }
    }

    /// `to` is given the element of `list` that `operand` reads.
    fn part(&mut self, to: Name, list: LocalId, operand: &Operand) {
        self.reads(operand);
        self.part_of(to, list);
    }

    /// `to` is given a part of what `list` holds, read where the program is.
    fn part_of(&mut self, to: Name, list: LocalId) {
        let handle = self.part_at(&Place::Local(list));
        let (from, path) = handle.unwrap_or_else(|| {
            if let Some(known) = self.captured.get(&list) {
                return (*known, Path::new());
            }
            // Someone else has it, for longer than the body runs.
            let kind = self.choice(Some(false));
            let name = self.name(kind);
            self.captured.insert(list, name);
            (name, Path::new())
        });
        let site: Site = self.model.sites.len();
        self.model.sites.push(self.spot);
        self.parts.push((site, list));
        self.step(Step::Part {
            site,
            to,
            from,
            path,
        });
    }

    /// What the statement writes ends the use of the elements it may write.
    ///
    /// It is said twice for each statement: before anything it reads, because the
    /// generated code can hold an operand while the statement writes, and before
    /// it looks at what it still needs after the write.
    fn ends(&mut self) {
        let Ok(position) = u32::try_from(self.position) else {
            return;
        };
        let statement = self
            .spot
            .statement
            .map_or(u32::MAX, |index| u32::try_from(index).unwrap_or(u32::MAX));
        let site = (position, statement);
        let lists = self.source.facts.writes.at(self.body.owner, site);
        if lists.is_empty() {
            return;
        }
        self.step(Step::Ends(Rc::default()));
        let step = self.blocks.get(self.at).map_or(0, |it| it.steps.len());
        self.ended.push((self.at, step.saturating_sub(1), lists));
    }

    /// The guards that the generated code reads where it uses `local`, a
    /// temporary that only names a field of an object behind a handle. A field that
    /// is a place in its variable is read where the program reads it.
    fn reads_through(&mut self, local: LocalId, looks: &mut Vec<Part>) {
        let mut at = local;
        while let Some((root, field)) = self.fields.and_then(|names| names.get(&at)) {
            if self.field_in(*root, *field).is_some() {
                return;
            }
            at = *root;
            if self.guards.contains(&at) {
                looks.extend(self.named(at).map(|name| (name, Path::new())));
            }
        }
    }

    /// Looks at everything that reading `place` reads.
    fn reads_place(&mut self, place: &Place, looks: &mut Vec<Part>) {
        let mut through = Vec::new();
        place.read_locals(&mut |local| through.push(local));
        let part = self.part_at(place);
        let is_part = part.is_some();
        looks.extend(part);
        for local in through {
            self.reads_through(local, looks);
            if !is_part {
                looks.extend(self.part_at(&Place::Local(local)));
            }
        }
    }

    /// The part `from` goes to a place that keeps it.
    fn keep(&mut self, from: Part) {
        let kind = self.choice(Some(true));
        let to = self.name(kind);
        self.site(to, from);
    }

    /// Goes on to `operand`, the next one the program reads.
    fn reads(&mut self, operand: &Operand) {
        self.spot.operand = self.spot.operand.saturating_add(1);
        self.spot.local = operand.place().and_then(|place| match place {
            Place::Local(local) => Some(*local),
            Place::Field { base, .. } | Place::Index { base, .. } => Some(*base),
            Place::Global { .. } => None,
        });
        self.spot.ty = operand
            .place()
            .and_then(|place| place_ty(self.source.mir, self.body, place));
        self.spot.copies = matches!(operand, Operand::Copy(_));
    }

    /// Reads `operand`: a value that is `held` goes to a place that keeps it, and
    /// `looks` gets the names to look at.
    fn operand(&mut self, operand: &Operand, held: bool, looks: &mut Vec<Part>) {
        self.reads(operand);
        let Some(place) = operand.place() else {
            return;
        };
        let is_plain = place_ty(self.source.mir, self.body, place)
            .is_some_and(|ty| is_plain(self.source.mir, ty));
        let is_kept = held && !is_plain;
        if let Some(part) = self.part_at(place).filter(|_| is_kept) {
            place.read_locals(&mut |local| self.reads_through(local, looks));
            self.keep(part);
            return;
        }
        self.reads_place(place, looks);
        if is_kept {
            let outside = match place {
                Place::Global { .. } => Outside::Global,
                Place::Local(local) => match self.read(*local) {
                    Content::Copy(outside) => outside,
                    Content::Plain | Content::Name(_) => return,
                },
                Place::Field { .. } | Place::Index { .. } => Outside::Container,
            };
            self.model.outside.push((self.spot, outside));
        }
    }

    /// Calls `function`. One read out of a record is a member of it, and may read all
    /// of the record.
    fn calls(&mut self, function: &Operand, looks: &mut Vec<Part>) {
        if let Some(Place::Field { base, .. }) = function.place() {
            looks.extend(self.part_at(&Place::Local(*base)));
        }
    }

    /// Reads what an operation works on. The value it writes into and gives back
    /// is the answer: it leaves its variable after the write.
    fn operands(&mut self, value: &Rvalue, looks: &mut Vec<Part>) -> Option<(Part, Spot)> {
        if let Some(read) = self.item_read(value) {
            self.reads(read.operand);
            self.reads_part(&read, looks);
            looks.push(read.part);
            return None;
        }
        let held = Held::by(value);
        let written = Self::written(value).filter(|operand| operand.local().is_some());
        let mut given_back = None;
        let converts = converts_a_parameter(value) && !self.asks_absence(value);
        self.spot.asks = matches!(value, Rvalue::ClosureCall { .. }) || takes_contents(value);
        if let Rvalue::ClosureCall { callee, .. } = value {
            self.calls(callee, looks);
        }
        value.reads(|operand| {
            let is_written = written.is_some_and(|other| std::ptr::eq(other, operand));
            if is_written
                && held.holds(operand)
                && let Some(part) = operand.place().and_then(|place| self.part_at(place))
            {
                self.reads(operand);
                given_back = Some((part, self.spot));
            } else {
                let takes = held.holds(operand) && self.is_used_up(value, operand)
                    || converts && self.is_of_a_parameter(operand);
                self.operand(operand, takes, looks);
            }
        });
        self.spot.asks = false;
        given_back
    }

    /// Whether `operation`, which can make its result of what `operand` holds, does
    /// so for a value of this type: a `Map` gives its values up where a record is
    /// read, as is a `Map` of texts, whose hidden keys are passed over; and a text
    /// grows where two numbers are added.
    fn is_used_up(&self, operation: &Rvalue, operand: &Operand) -> bool {
        let ty = operand
            .place()
            .and_then(|place| place_ty(self.source.mir, self.body, place))
            .and_then(|found| self.source.mir.types.get(found));
        if let Rvalue::DictProjection { .. } = operation {
            return matches!(ty, Some(Type::JsMap(key, _))
                if !self.source.mir.types.get(*key).is_some_and(Type::is_text));
        }
        !matches!(operation, Rvalue::Binary { .. }) || ty.is_some_and(Type::is_text)
    }

    /// Whether `operation` is a test for `null` or `undefined`: a value of a type
    /// parameter answers it where it is.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "recognises the two forms of the test; any other operation asks something else"
    )]
    fn asks_absence(&self, operation: &Rvalue) -> bool {
        match operation {
            Rvalue::Binary { op, lhs, rhs } => {
                op.is_equality()
                    && [lhs, rhs]
                        .into_iter()
                        .any(|operand| operand_absence(operand, &self.absent).is_some())
            }
            Rvalue::UnknownIs { kind, .. } => {
                matches!(kind, UnknownKind::Null | UnknownKind::Undefined)
            }
            _ => false,
        }
    }

    /// Whether `operand` is a local of a type parameter, or of an optional of one.
    fn is_of_a_parameter(&self, operand: &Operand) -> bool {
        let types = &self.source.mir.types;
        operand
            .local()
            .and_then(|local| self.body.local_decl(local))
            .is_some_and(|decl| {
                let (held, ..) = peel_optional(types, decl.ty);
                matches!(types.get(held), Some(Type::TypeParam { .. }))
            })
    }

    /// The local whose variable `value` may write into, through a name.
    const fn written(value: &Rvalue) -> Option<&Operand> {
        if let Rvalue::UnionMethod { receiver, .. }
        | Rvalue::BoundMethod { receiver, .. }
        | Rvalue::OptionalMethod { receiver, .. } = value
        {
            Some(receiver)
        } else {
            value.mutated_receiver()
        }
    }

    /// A write through `base`. A holder of the same handle sees it; any other
    /// value changes where the name holds it. So does a value of no known type: a
    /// write of a property to one that holds none puts another value there.
    fn write_through(&mut self, base: LocalId, looks: &mut Vec<Part>) {
        let Some((name, path)) = self.part_at(&Place::Local(base)) else {
            return;
        };
        let is_shared = self.body.local_decl(base).is_some_and(|decl| {
            let is_erased = self.source.mir.types.get(decl.ty) == Some(&Type::Unknown);
            !is_erased && is_handle(self.source.mir, self.source.shared, decl.ty)
        });
        if is_shared {
            looks.push((name, path));
        } else {
            self.step(Step::Change(name, path));
        }
    }

    /// A write into what is at `place`: into that part of its variable, or else
    /// through the variable.
    fn write_into(&mut self, place: &Place, looks: &mut Vec<Part>) {
        match place {
            Place::Local(local) => self.write_through(*local, looks),
            Place::Field { base, .. } | Place::Index { base, .. } => {
                if let Some((name, path)) = self.part_at(place) {
                    self.step(Step::Change(name, path));
                } else {
                    self.write_through(*base, looks);
                }
            }
            Place::Global { .. } => {}
        }
    }

    /// Does `value`, and gives `into` what it gives.
    fn operation(&mut self, value: &Rvalue, mut looks: Vec<Part>) {
        let given_back = self.operands(value, &mut looks);
        self.ends();
        if let Some(place) = Self::written(value).and_then(Operand::place) {
            self.write_into(place, &mut looks);
        }
        self.look(looks);
        if let Some((part, spot)) = given_back {
            self.spot = spot;
            self.keep(part);
        }
    }

    /// Copies the item `value` reads out of a list that may lack it, to a place of
    /// type `ty`: `xs?.[0]` leaves the item in its list, as `xs[0]` does.
    fn item_kept(&mut self, value: &Rvalue, ty: Option<TypeId>) {
        let Rvalue::OptionalIndex { receiver, .. } = value else {
            return;
        };
        if ty.is_none_or(|held| is_plain(self.source.mir, held)) {
            return;
        }
        // The result comes after the operands.
        self.reads(receiver);
        self.spot.copies = true;
        self.model.outside.push((self.spot, Outside::Container));
    }

    /// Looks at every one of `parts`.
    ///
    /// After the write of the same operation: Rust holds what an operation looks
    /// at while it writes.
    fn look(&mut self, parts: Vec<Part>) {
        for (name, path) in parts {
            self.step(Step::Look(name, path));
        }
    }

    /// Writes one statement.
    fn statement(&mut self, statement: &Statement) {
        match statement {
            Statement::StorageLive(_) => {}
            Statement::Assign { dest, value }
            | Statement::AssignPlace {
                place: Place::Local(dest),
                value,
            } => {
                if !self.names_again(*dest, value)
                    && !self.names_element(*dest, value)
                    && !self.names_value(*dest, value)
                {
                    if !self.reads_an_arm(*dest, value) {
                        self.operation(value, Vec::new());
                        let ty = self.body.local_decl(*dest).map(|decl| decl.ty);
                        self.item_kept(value, ty);
                    }
                    if let Some(name) = self.named(*dest) {
                        self.fresh(name);
                    }
                }
            }
            Statement::AssignPlace { .. } | Statement::DictEntryUpdate { .. } => {
                self.store(statement);
            }
        }
        let edges = yield_edges(statement);
        if edges.is_empty() {
            return;
        }
        for edge in &edges {
            self.leaves(edge);
        }
        let rest = self.blocks.len();
        self.leads_to(rest);
        self.blocks.push(Block::default());
        self.at = rest;
    }

    /// Whether `dest = value` narrows a union to read a field of it. The union is
    /// looked at where it is, and the field is a value of its own.
    fn reads_an_arm(&mut self, dest: LocalId, value: &Rvalue) -> bool {
        if !self.arms.is_some_and(|arms| arms.contains_key(&dest)) {
            return false;
        }
        let mut looks = Vec::new();
        value.reads(|operand| self.operand(operand, false, &mut looks));
        self.ends();
        self.look(looks);
        true
    }

    /// Whether `dest = value` names what another local holds, or a part of it, of
    /// the same type. Then it is a site.
    fn names_again(&mut self, dest: LocalId, value: &Rvalue) -> bool {
        let wanted = self.body.local_decl(dest).map(|decl| decl.ty);
        let mut found = self.value_read(value).filter(|it| Some(it.ty) == wanted);
        if found.is_none() {
            found = self.present_read(value).filter(|it| Some(it.ty) == wanted);
        }
        let Some(read) = found else {
            return false;
        };
        let Some(to) = self.named(dest) else {
            return false;
        };
        self.reads(read.operand);
        self.spot.ty = Some(read.ty);
        let mut looks = Vec::new();
        self.reads_part(&read, &mut looks);
        self.look(looks);
        self.site(to, read.part);
        true
    }

    /// Whether `dest = value` reads an element of a list, of the type of `dest`.
    fn names_element(&mut self, dest: LocalId, value: &Rvalue) -> bool {
        let Some((operand, list)) = named_element(self.source, self.body, dest, value)
            .filter(|(operand, _)| operand.place().is_some_and(|it| self.list_of(it).is_some()))
        else {
            return false;
        };
        let Some(to) = self.named(dest) else {
            return false;
        };
        let mut looks = Vec::new();
        if let Some(place) = operand.place() {
            self.reads_place(place, &mut looks);
        }
        self.look(looks);
        self.part(to, list, operand);
        true
    }

    /// Whether `dest = value` looks a key up in a `Map`, for a value that can be read
    /// where it is.
    fn names_value(&mut self, dest: LocalId, value: &Rvalue) -> bool {
        let Some(map) = named_value(self.source, self.body, dest, value) else {
            return false;
        };
        let (true, Rvalue::DictGet { dict, key, .. }) = (self.stays(map), value) else {
            return false;
        };
        let Some(to) = self.named(dest) else {
            return false;
        };
        let mut looks = Vec::new();
        self.reads_place(&Place::Local(map), &mut looks);
        self.operand(key, false, &mut looks);
        self.look(looks);
        self.reads(dict);
        self.spot.ty = self.body.local_decl(dest).map(|decl| decl.ty);
        self.spot.copies = true;
        self.part_of(to, map);
        true
    }

    /// Writes a statement that stores into a place.
    fn store(&mut self, statement: &Statement) {
        let mut looks = Vec::new();
        let mut bases = Vec::new();
        let mut keys = Vec::new();
        let value = statement.value();
        let mut parts = 0_usize;
        if let Some(stored) = value {
            stored.reads(|_| parts = parts.saturating_add(1));
        }
        let mut read = 0_usize;
        statement.reads(|_| read = read.saturating_add(1));
        // The operands of the value come last.
        let own = read.saturating_sub(parts);
        let mut index = 0_usize;
        statement.reads(|part| {
            match part {
                Read::Base(base) => bases.push(base),
                Read::Operand(operand) if index < own => keys.push(operand.clone()),
                Read::Operand(_) => {}
            }
            index = index.saturating_add(1);
        });
        for key in &keys {
            self.operand(key, true, &mut looks);
        }
        let given_back = value.and_then(|stored| self.operands(stored, &mut looks));
        if let Statement::AssignPlace { place, value: item } = statement {
            self.item_kept(item, place_ty(self.source.mir, self.body, place));
        }
        self.ends();
        if let Some((name, path)) = self.part_replaced(statement) {
            // What is there until now may be a part of what the value looks at.
            self.look(looks.clone());
            self.step(Step::Store(name, path));
        } else if let Statement::AssignPlace {
            place: place @ (Place::Field { .. } | Place::Index { .. }),
            ..
        } = statement
        {
            self.write_into(place, &mut looks);
        } else {
            for base in bases {
                self.write_through(base, &mut looks);
            }
        }
        self.look(looks);
        if let Some((part, spot)) = given_back {
            self.spot = spot;
            self.keep(part);
        }
    }

    /// Writes the end of a block.
    fn terminator(&mut self, terminator: &Terminator) {
        let mut looks = Vec::new();
        match terminator {
            Terminator::Goto(_) => {}
            Terminator::Switch { cond: operand, .. }
            | Terminator::Match {
                scrutinee: operand, ..
            } => self.operand(operand, false, &mut looks),
            Terminator::Await {
                future: operand, ..
            }
            | Terminator::Return(operand)
            | Terminator::Throw(operand) => self.operand(operand, true, &mut looks),
            Terminator::Call { callee, args, .. } => self.call(callee, args, &mut looks),
        }
        self.ends();
        self.look(looks);
        for edge in &terminator.edges() {
            self.leaves(edge);
        }
    }

    /// Hands `args` to `callee` and calls it.
    fn call(&mut self, callee: &Callee, args: &[Operand], looks: &mut Vec<Part>) {
        let holds = match callee {
            Callee::Static(function, _) => {
                self.static_call(*function, args, looks);
                return;
            }
            Callee::Op(value, _) => {
                self.operation(value, std::mem::take(looks));
                return;
            }
            Callee::Indirect(function) => {
                self.calls(function, looks);
                self.operand(function, false, looks);
                true
            }
            Callee::BaseInit(_) => true,
            Callee::Builtin(builtin) => match builtin {
                BuiltinFn::ConsoleLog { .. }
                | BuiltinFn::ConsoleWrite
                | BuiltinFn::ConsoleErrorWrite
                | BuiltinFn::PanicThrow
                | BuiltinFn::RemovePrototypeMember
                | BuiltinFn::ListedPrototypeMembers => false,
                BuiltinFn::ErasedListWriteBack | BuiltinFn::AddPrototypeMember => true,
            },
        };
        self.spot.asks = matches!(callee, Callee::Indirect(_));
        for arg in args {
            self.operand(arg, holds, looks);
        }
        self.spot.asks = false;
    }

    /// Calls a function of the program. Each parameter has an argument, one that
    /// the call leaves out has a value made for it.
    fn static_call(&mut self, callee: FuncId, args: &[Operand], looks: &mut Vec<Part>) {
        let function = callee.index();
        let taken: Vec<Taken> = self.source.signatures.parameters(function).to_vec();
        if args.len() > taken.len() {
            for arg in args {
                self.operand(arg, true, looks);
            }
            return;
        }
        let mut given = Vec::with_capacity(taken.len());
        let mut written = Vec::new();
        for (index, how) in taken.iter().enumerate() {
            let kind = self
                .model
                .kind
                .get(function)
                .and_then(|kinds| kinds.get(index))
                .copied()
                .unwrap_or_default();
            let name = self.name(kind);
            given.push(name);
            let arg = args.get(index);
            let same = arg
                .and_then(|read| Some((read, read.place()?)))
                .filter(|(_, place)| {
                    let ty = place_ty(self.source.mir, self.body, place)
                        .filter(|it| self.takes_type(callee, index, *it));
                    // A type parameter takes what the variable holds, there or not.
                    let found = self
                        .found_at(place)
                        .filter(|it| self.parameter_type(callee, index) == Some(*it));
                    ty.or(found)
                        .is_some_and(|it| !is_plain(self.source.mir, it))
                });
            let direct = same.and_then(|(_, place)| Some((place, self.part_at(place)?)));
            if let (Some((place, _)), Some(read)) = (&direct, arg) {
                self.reads(read);
                place.read_locals(&mut |local| self.reads_through(local, looks));
            }
            let element = same
                .filter(|_| *how != Taken::Written)
                .and_then(|(read, place)| Some((read, self.list_of(place)?)));
            if let Some((read, list)) = element {
                if let Some(place) = read.place() {
                    self.reads_place(place, looks);
                }
                self.part(name, list, read);
                continue;
            }
            match (direct, arg) {
                (Some((_, from)), _) if *how != Taken::Written => {
                    self.site(name, from);
                }
                (Some((_, from)), _) => {
                    written.push(from);
                    self.fresh(name);
                }
                (None, Some(other)) => {
                    self.operand(other, matches!(how, Taken::Free | Taken::Owned), looks);
                    self.fresh(name);
                }
                (None, None) => self.fresh(name),
            }
        }
        self.ends();
        // A `&mut` has the variable to itself, also where that is a handle.
        for (name, path) in written {
            self.step(Step::Change(name, path));
        }
        self.look(std::mem::take(looks));
        self.step(Step::Call {
            function,
            args: given,
        });
    }

    /// The type `callee` declares for its parameter `index`.
    fn parameter_type(&self, callee: FuncId, index: usize) -> Option<TypeId> {
        let function = self.source.mir.function(callee)?;
        let parameter = function.params.get(index)?;
        Some(function.as_mir_body().local_decl(*parameter)?.ty)
    }

    /// Whether the parameter of `callee` at `index` holds a value of the type
    /// `given` as it is: they are one type, once the type parameters of `callee`
    /// are what the call makes them. A union given for a bare type parameter is
    /// erased on the way.
    fn takes_type(&self, callee: FuncId, index: usize, given: TypeId) -> bool {
        let mir = self.source.mir;
        let (Some(function), Some(wanted)) =
            (mir.function(callee), self.parameter_type(callee, index))
        else {
            return false;
        };
        if wanted == given {
            return true;
        }
        let is_erased = matches!(mir.types.get(wanted), Some(Type::TypeParam { .. }))
            && matches!(mir.types.get(given), Some(Type::Union(_)));
        let own: Vec<Symbol> = mir
            .own_type_params(function)
            .iter()
            .map(|declared| declared.name)
            .collect();
        !is_erased && mir.types.unify(wanted, given, &own, &mut HashMap::new())
    }
}

/// The list whose element `place` is, where a reference to the element is one to a
/// value of its type.
fn element_list(source: Source<'_>, body: MirBody<'_>, place: &Place) -> Option<LocalId> {
    let Place::Index { base, .. } = place else {
        return None;
    };
    let types = &source.mir.types;
    let Some(Type::List(item)) = types.get(body.local_decl(*base)?.ty) else {
        return None;
    };
    (!is_plain(source.mir, *item)).then_some(*base)
}

/// The operand and the list, where `dest = value` reads an element that has the
/// type of `dest`.
fn named_element<'mir>(
    source: Source<'_>,
    body: MirBody<'_>,
    dest: LocalId,
    value: &'mir Rvalue,
) -> Option<(&'mir Operand, LocalId)> {
    let Rvalue::Use(operand) = value else {
        return None;
    };
    let place = operand.place()?;
    let list = element_list(source, body, place)?;
    (place_ty(source.mir, body, place) == Some(body.local_decl(dest)?.ty))
        .then_some((operand, list))
}

/// The `Map`, where `dest = value` looks a key up in one and `dest` holds its value or
/// nothing: the value alone says neither.
fn named_value(
    source: Source<'_>,
    body: MirBody<'_>,
    dest: LocalId,
    value: &Rvalue,
) -> Option<LocalId> {
    let types = &source.mir.types;
    let map = looked_up_in(value).filter(|_| is_script(source.mir, body.owner))?;
    let Some(Type::JsMap(_, held)) = types.get(body.local_decl(map)?.ty) else {
        return None;
    };
    let Some(Type::Optional(found, _)) = types.get(body.local_decl(dest)?.ty) else {
        return None;
    };
    (found == held
        && !matches!(types.get(*held), Some(Type::Optional(..)))
        && !is_plain(source.mir, *held))
    .then_some(map)
}

/// Why each local of `body` is outside the model, where it is.
fn closed_locals(source: Source<'_>, row: usize, body: MirBody<'_>) -> Vec<Option<Outside>> {
    let captures: Vec<LocalId> = body
        .captures
        .iter()
        .filter_map(|capture| capture.target_local)
        .collect();
    let private = private_locals(body.blocks, body.locals.len(), &captures);
    let taken = source.signatures.parameters(row);
    let updated: HashSet<LocalId> = body
        .blocks
        .iter()
        .flat_map(|block| &block.statements)
        .filter_map(|statement| match statement {
            Statement::DictEntryUpdate { current, .. } => Some(*current),
            Statement::Assign { .. }
            | Statement::AssignPlace { .. }
            | Statement::StorageLive(_) => None,
        })
        .collect();
    let is_written = |local: LocalId| {
        body.params
            .iter()
            .zip(taken)
            .any(|(param, how)| *param == local && *how == Taken::Written)
    };
    body.locals
        .iter()
        .zip(0..)
        .map(|(decl, index)| {
            let local = LocalId(index);
            if !private.contains(local) {
                Some(Outside::Captured)
            } else if is_written(local) {
                Some(Outside::Written)
            } else if decl.init == LocalInit::MaybeUnbound {
                Some(Outside::Unbound)
            } else if updated.contains(&local) {
                Some(Outside::Container)
            } else {
                None
            }
        })
        .collect()
}

/// Whether Rust copies a value of this type for nothing.
fn is_plain(mir: &Mir, ty: TypeId) -> bool {
    match mir.types.get(ty) {
        Some(
            Type::Bool
            | Type::Int
            | Type::Float
            | Type::FixedInt(_)
            | Type::Variants(_)
            | Type::None(_)
            | Type::Never,
        ) => true,
        Some(Type::Optional(item, _)) => is_plain(mir, *item),
        Some(Type::Tuple(items) | Type::Union(items)) => {
            items.iter().all(|item| is_plain(mir, *item))
        }
        _ => false,
    }
}
