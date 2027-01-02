//! Where the values of a program stand, and which places hold the same ones.
//!
//! ```ts
//! const modes: Mode[] = ["fast"];
//! const again = modes;             // the elements of both are one place
//! const mode = modes[0];           // `mode` is given what stands there
//! ```
//!
//! A *place* is a position in the type of something that holds a value: a variable, what
//! a function returns, a property, and inside each of those a list's element, a map's
//! key, what a function takes and gives. Two places are related in one of two ways.
//!
//! - They are *one*: what is put in either is in both. That is so for the parts of a
//!   container, a function or an object that has two names, and for what two records
//!   both declare when an object goes between them.
//! - One is *given* what the other holds: a value was copied. Only a text is copied; a
//!   list that is assigned is the same list.
//!
//! Places that are one are put together (a union-find), and with them the parts of the
//! same number. A place is *open* when a value the program does not describe may be in
//! it: from a cast, from an operation nobody described ([`smelt_hir::moves`]), or
//! through a type that says nothing. So are then its parts, and the properties of the
//! objects in it.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the definitions, the literal unions and the plain texts all read these places"
)]

use std::collections::{HashMap, HashSet};
use std::mem::discriminant;
use std::rc::Rc;

use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{Symbol, Type, TypeId, TypeParamDef};

use crate::closure_sites::SiteLookup;
use crate::definitions::Follow;
use crate::{BlockId, BodyOwner, ClosureId, FuncId, HirOrigin, LocalId, Mir, MirBody, MirFunction};

/// The type of a value nobody typed.
pub(crate) const UNKNOWN_TYPE: TypeId = TypeId(u32::MAX);

/// Whose type parameters a type names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Scope {
    /// A function's, and if it is a method its class's.
    Function(FuncId),
    /// A class's or an interface's.
    Record(Symbol),
    /// Nobody's that is known.
    Unknown,
}

/// Something that holds a value and declares its type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Slot {
    /// A local of a body.
    Local(BodyOwner, LocalId),
    /// What a body returns, or what the promise it returns settles to.
    Answer(BodyOwner),
    /// A module-level `let`, by its index.
    Global(u32),
    /// A property of a record, by the names of the one that declares it and its own.
    Field(Symbol, Symbol),
    /// A part of a method without a body, by the names of its class or interface and
    /// its own: a parameter by its position, or what it returns, after those.
    Signature(Symbol, Symbol, usize),
    /// A type argument that a class or interface gives one it extends, by the names of
    /// both.
    Heritage(Symbol, Symbol, usize),
    /// A type argument stated by the call that ends a block.
    Argument(BodyOwner, BlockId, usize),
    /// Every value of a type parameter's type in its declaration. Nothing there knows
    /// what they are, so they are one place.
    Parameter(Scope, Symbol),
}

/// A place, by its number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct PlaceId(usize);

/// What the type parameters of a declaration are where it is used.
pub(crate) type Bound = Rc<Vec<(Symbol, Seen)>>;

/// Which place, and which type arguments, a use is of.
type Use = (PlaceId, Option<*const Vec<(Symbol, Seen)>>);

/// A place as one use of its declaration sees it: the `value: T` of a `Box<Mode>`.
#[derive(Debug, Clone)]
pub(crate) struct Seen {
    /// The place.
    place: PlaceId,
    /// What its type parameters are here. Without any they stand for themselves.
    bound: Option<Bound>,
}

impl From<PlaceId> for Seen {
    fn from(place: PlaceId) -> Self {
        Self { place, bound: None }
    }
}

impl Seen {
    /// `place` where the type parameters of its declaration are `bound`.
    pub(crate) fn bound(place: PlaceId, parameters: &[(Symbol, Self)]) -> Self {
        let bound = (!parameters.is_empty()).then(|| Rc::new(parameters.to_vec()));
        Self { place, bound }
    }
}

/// What a caller of a function value gets from the body it runs.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Answer {
    /// The type the body returns.
    pub(crate) ty: TypeId,
    /// Whether the caller gets a promise of it.
    pub(crate) is_async: bool,
    /// How many of its first parameters the caller does not see.
    pub(crate) skipped: usize,
}

/// How a value goes from one place to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    /// It is stored there: a text is copied, anything else is the same value.
    Given,
    /// The two places are one.
    One,
}

/// One place.
#[derive(Debug)]
struct Node {
    /// Its type, without the absent values it may be.
    ty: TypeId,
    /// Whose type parameters that names.
    scope: Scope,
    /// The place it was made as a part of.
    part_of: Option<PlaceId>,
    /// A place it is one with. The last of the chain stands for all.
    next: Option<PlaceId>,
    /// Its parts, by position in [`Type::children`]. Only the last of a chain has them.
    parts: Vec<(usize, PlaceId)>,
    /// Whether it is open. Only that of the last of a chain counts.
    open: bool,
}

/// Which places a program has, and which of them are one.
#[derive(Debug, Default)]
pub(crate) struct Graph {
    /// Every place.
    nodes: Vec<Node>,
    /// The place of each slot.
    slots: HashMap<Slot, PlaceId>,
}

impl Graph {
    /// The place of `slot`, if the program has it.
    pub(crate) fn known(&self, slot: Slot) -> Option<PlaceId> {
        self.slots.get(&slot).copied()
    }

    /// The node of `place`.
    #[expect(
        clippy::indexing_slicing,
        reason = "a place is made with its node, and none is ever taken out"
    )]
    fn node(&self, place: PlaceId) -> &Node {
        &self.nodes[place.0]
    }

    /// [`Self::node`], to be changed.
    #[expect(
        clippy::indexing_slicing,
        reason = "a place is made with its node, and none is ever taken out"
    )]
    fn node_mut(&mut self, place: PlaceId) -> &mut Node {
        &mut self.nodes[place.0]
    }

    /// The place that stands for all that `place` is one with.
    pub(crate) fn root(&self, mut place: PlaceId) -> PlaceId {
        while let Some(next) = self.node(place).next {
            place = next;
        }
        place
    }

    /// The parts of `place` that anything asked for.
    pub(crate) fn parts(&self, place: PlaceId) -> impl Iterator<Item = PlaceId> + '_ {
        let parts = self.node(self.root(place)).parts.iter();
        parts.map(|(_, part)| *part)
    }

    /// The part of `place` at `position`, if anything asked for it before.
    pub(crate) fn known_part(&self, place: PlaceId, position: usize) -> Option<PlaceId> {
        let parts = &self.node(self.root(place)).parts;
        let is_it = |(own, _): &&(usize, PlaceId)| *own == position;
        // Mostly they were asked for in order, and a union has many.
        let found = parts.get(position).filter(is_it);
        found
            .or_else(|| parts.iter().find(is_it))
            .map(|(_, part)| *part)
    }
}

/// The places of a program.
pub(crate) struct Places<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// How far a text is followed.
    follow: Follow,
    /// The places found so far.
    pub(crate) graph: Graph,
    /// Each place a text is copied from, with the one that is given it.
    pub(crate) given: Vec<(PlaceId, PlaceId)>,
    /// The records whose objects are in an open place.
    open_records: HashSet<Symbol>,
    /// Each two records that were put together, by the places of the objects.
    views: HashSet<(PlaceId, PlaceId)>,
    /// The records that the objects of each record came from.
    origins: HashMap<Symbol, HashSet<Symbol>>,
    /// Each property that an object of a record is asked for by another name of it, and
    /// that the record does not say it has.
    unsaid: HashSet<(Symbol, Symbol)>,
    /// Each type parameter's place, with what it is at one use. If the first is open,
    /// the declaration may hand on a value that was given it nowhere.
    instances: Vec<(PlaceId, PlaceId)>,
    /// Each two uses that are being put together.
    meeting: HashSet<(Use, Use)>,
    /// The function each closure is written in.
    around: HashMap<ClosureId, FuncId>,
}

impl<'mir> Places<'mir> {
    /// The places of `mir`. None is known yet.
    pub(crate) fn new(mir: &'mir Mir, follow: Follow) -> Self {
        let sites = mir.closure_sites();
        let around = mir.closures.iter().filter_map(|closure| {
            let mut own = closure.id;
            // A closure in a closure: as many steps as there are closures at most.
            for _ in 0..=mir.closures.len() {
                match sites.get(own.index())? {
                    SiteLookup::One(site) => match site.owner {
                        BodyOwner::Function(function) => return Some((closure.id, function)),
                        BodyOwner::Closure(outer) => own = outer,
                    },
                    SiteLookup::Unconstructed | SiteLookup::Many => return None,
                }
            }
            None
        });
        Self {
            mir,
            follow,
            graph: Graph::default(),
            given: Vec::new(),
            open_records: HashSet::new(),
            views: HashSet::new(),
            origins: HashMap::new(),
            unsaid: HashSet::new(),
            instances: Vec::new(),
            meeting: HashSet::new(),
            around: around.collect(),
        }
    }

    /// The place of `slot`, whose type is `ty`.
    pub(crate) fn slot(&mut self, slot: Slot, ty: TypeId) -> PlaceId {
        if let Some(known) = self.graph.slots.get(&slot) {
            return *known;
        }
        let scope = match slot {
            Slot::Local(owner, _) | Slot::Answer(owner) | Slot::Argument(owner, ..) => {
                match owner {
                    BodyOwner::Function(function) => Scope::Function(function),
                    BodyOwner::Closure(closure) => self
                        .around
                        .get(&closure)
                        .map_or(Scope::Unknown, |function| Scope::Function(*function)),
                }
            }
            Slot::Field(record, _) | Slot::Signature(record, ..) | Slot::Heritage(record, ..) => {
                Scope::Record(record)
            }
            Slot::Global(_) | Slot::Parameter(..) => Scope::Unknown,
        };
        let made = self.add(ty, scope);
        self.graph.slots.insert(slot, made);
        if let Slot::Field(record, _) = slot
            && self.open_records.contains(&record)
        {
            self.open(made);
        }
        made
    }

    /// A place for a value of type `ty`, which names the type parameters of `scope`.
    fn add(&mut self, ty: TypeId, scope: Scope) -> PlaceId {
        let held = peel_optional(&self.mir.types, ty).0;
        let Some(Type::TypeParam { name }) = self.mir.types.get(held) else {
            return self.push(held, scope);
        };
        let declares =
            |params: &[TypeParamDef]| params.iter().find(|own| own.name == *name).cloned();
        let declared = match scope {
            Scope::Function(id) => self.mir.function(id).and_then(|function| {
                let of_class = || {
                    let class = method_class(function)?;
                    Some((
                        Scope::Record(class),
                        declares(&self.mir.class_named(class)?.type_params)?,
                    ))
                };
                declares(&function.type_params)
                    .map(|own| (scope, own))
                    .or_else(of_class)
            }),
            Scope::Record(record) => declares(self.type_parameters(record)).map(|own| (scope, own)),
            Scope::Unknown => None,
        };
        let Some((owner, parameter)) = declared else {
            let made = self.push(held, scope);
            self.open(made);
            return made;
        };
        self.parameter(owner, &parameter)
    }

    /// The place of the values of the type parameter `declared` of `scope`.
    pub(crate) fn parameter(&mut self, scope: Scope, declared: &TypeParamDef) -> PlaceId {
        let slot = Slot::Parameter(scope, declared.name);
        if let Some(known) = self.graph.slots.get(&slot) {
            return *known;
        }
        let ty = self.mir.types.lookup(&Type::TypeParam {
            name: declared.name,
        });
        let place = self.push(ty.unwrap_or(UNKNOWN_TYPE), scope);
        self.graph.slots.insert(slot, place);
        // Its declaration may compare it with texts, and give one of them as it.
        if declared
            .constraint
            .is_some_and(|bound| self.holds_text(bound))
        {
            self.open(place);
        }
        place
    }

    /// The type parameters of the class or interface `record`.
    pub(crate) fn type_parameters(&self, record: Symbol) -> &'mir [TypeParamDef] {
        let class = self.mir.class_named(record).map(|class| &class.type_params);
        let interface = || self.mir.interface_named(record).map(|own| &own.type_params);
        class.or_else(interface).map_or(&[], Vec::as_slice)
    }

    /// Whether a value of type `ty` can have a text in it, not counting the properties
    /// of objects.
    fn holds_text(&self, ty: TypeId) -> bool {
        self.mir.types.holds(ty, Type::is_text)
    }

    /// A new place.
    fn push(&mut self, ty: TypeId, scope: Scope) -> PlaceId {
        let own = PlaceId(self.graph.nodes.len());
        self.graph.nodes.push(Node {
            ty,
            scope,
            part_of: None,
            next: None,
            parts: Vec::new(),
            open: false,
        });
        own
    }

    /// The node of `place`.
    fn node(&self, place: PlaceId) -> &Node {
        self.graph.node(place)
    }

    /// See [`Graph::root`].
    pub(crate) fn root(&self, place: PlaceId) -> PlaceId {
        self.graph.root(place)
    }

    /// The type of the values in `place`, without the absent ones.
    pub(crate) fn kind(&self, place: PlaceId) -> Option<&'mir Type> {
        self.mir.types.get(self.node(place).ty)
    }

    /// Whether `place` holds texts and nothing else.
    pub(crate) fn is_text(&self, place: PlaceId) -> bool {
        self.kind(place).is_some_and(Type::is_text)
    }

    /// Whether a value of type `ty` is followed by itself, not by its parts: a text, and
    /// where its characters are asked for any value whose type is not known. An object
    /// that gets into one of those opens it, and is open from there on.
    pub(crate) fn is_followed(&self, ty: &Type) -> bool {
        ty.is_text() || self.follow == Follow::Characters && matches!(ty, Type::Unknown)
    }

    /// [`Self::is_followed`] for the values in `place`.
    pub(crate) fn holds_followed(&self, place: PlaceId) -> bool {
        self.kind(place).is_some_and(|ty| self.is_followed(ty))
    }

    /// Whether no text can be in `place`, which holds only primitive values.
    pub(crate) fn holds_no_text(&self, place: PlaceId) -> bool {
        self.is_empty(self.kind(place))
    }

    /// Whether only primitive values are in `seen`.
    pub(crate) fn is_primitive(&self, seen: &Seen) -> bool {
        let is_one =
            |ty: Option<&Type>| ty.is_some_and(|own| self.is_followed(own)) || self.is_empty(ty);
        match self.kind_of(seen) {
            Some(Type::Union(arms)) => arms
                .iter()
                .all(|arm| is_one(self.mir.types.get(peel_optional(&self.mir.types, *arm).0))),
            other => is_one(other),
        }
    }

    /// Whether `place` is open.
    pub(crate) fn is_open(&self, place: PlaceId) -> bool {
        self.node(self.root(place)).open
    }

    /// Every open place of values that are followed.
    pub(crate) fn open_texts(&self) -> impl Iterator<Item = PlaceId> + '_ {
        let all = (0..self.graph.nodes.len()).map(PlaceId);
        all.filter(|place| self.holds_followed(*place) && self.is_open(*place))
    }

    /// The part of `place` at `position`, if its type has one there.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other kind is treated alike, a new one included"
    )]
    pub(crate) fn part(&mut self, place: PlaceId, position: usize) -> Option<PlaceId> {
        let root = self.root(place);
        if let Some(known) = self.graph.known_part(root, position) {
            return Some(known);
        }
        let (kind, scope) = (self.kind(root)?, self.node(root).scope);
        let ty = kind.children().nth(position)?;
        let made = self.holder_of_itself(root, ty).unwrap_or_else(|| {
            let own = self.add(ty, scope);
            self.graph.node_mut(own).part_of.get_or_insert(root);
            own
        });
        self.graph.node_mut(root).parts.push((position, made));
        // The keys of an object are strings to all that lists them. A text beside other
        // values is no enum, nor is one below a union that is part of itself: that is one
        // type wherever it stands.
        let stays_text = match kind {
            Type::Dict(..) if position == 0 => true,
            _ => {
                self.follow == Follow::Whole
                    && self.is_text(made)
                    && (matches!(kind, Type::Union(_))
                        || self.holders(root).any(|own| self.holds_itself(own)))
            }
        };
        if stays_text || self.node(root).open {
            self.open(made);
        }
        if let Type::Class { name, .. } = kind
            && let Some(parameter) = self.type_parameters(*name).get(position)
        {
            let declared = self.parameter(Scope::Record(*name), parameter);
            self.instances.push((declared, made));
        }
        Some(made)
    }

    /// The place that `place` is in the end a part of and whose type is `ty`, a union that is
    /// part of itself: a `Json` and every `Json` in it are one place.
    fn holder_of_itself(&self, place: PlaceId, ty: TypeId) -> Option<PlaceId> {
        let held = peel_optional(&self.mir.types, ty).0;
        if !self.mir.types.is_part_of_itself(held) {
            return None;
        }
        self.holders(place).find(|own| self.node(*own).ty == held)
    }

    /// `place`, and those it is in the end a part of.
    fn holders(&self, place: PlaceId) -> impl Iterator<Item = PlaceId> + '_ {
        // Each was made before its parts, except a parameter, which starts a chain.
        std::iter::successors(Some(place), |own| {
            self.node(*own).part_of.filter(|holder| holder.0 < own.0)
        })
    }

    /// Whether the values in `place` are of a union that is part of itself.
    fn holds_itself(&self, place: PlaceId) -> bool {
        let held = peel_optional(&self.mir.types, self.node(place).ty).0;
        self.mir.types.is_part_of_itself(held)
    }

    /// `seen` as the place it is here: a type parameter is what it is bound to.
    fn stands(&self, mut seen: Seen) -> Seen {
        while let (Some(bound), Some(Type::TypeParam { name })) =
            (&seen.bound, self.kind(seen.place))
        {
            let Some((_, given)) = bound.iter().find(|(parameter, _)| parameter == name) else {
                break;
            };
            seen = given.clone();
        }
        // A type that names no parameter is the same in every use.
        if seen.bound.is_some() && !self.mir.types.mentions_type_param(self.node(seen.place).ty) {
            seen.bound = None;
        }
        seen
    }

    /// The part of `seen` at `position`.
    pub(crate) fn part_of(&mut self, seen: &Seen, position: usize) -> Option<Seen> {
        let own = self.stands(seen.clone());
        let place = self.part(own.place, position)?;
        Some(self.stands(Seen {
            place,
            bound: own.bound,
        }))
    }

    /// What the values in `seen` are.
    pub(crate) fn kind_of(&self, seen: &Seen) -> Option<&'mir Type> {
        self.kind(self.stands(seen.clone()).place)
    }

    /// The place of `seen`, when it is the same in every use.
    pub(crate) fn place_of(&self, seen: &Seen) -> PlaceId {
        self.stands(seen.clone()).place
    }

    /// The property `name` of an object in `object`, of a record that declares it.
    pub(crate) fn property(&mut self, object: &Seen, name: Symbol) -> Option<Seen> {
        let own = self.stands(object.clone());
        let Some(Type::Class {
            name: seen_as,
            args,
        }) = self.kind(own.place)
        else {
            return None;
        };
        let mut record = *seen_as;
        let mut given = Vec::new();
        for position in 0..args.len() {
            given.push(self.part_of(&own, position)?);
        }
        if let Some(interface) = self.mir.interface_named(record)
            && let Some(field) = interface.fields.iter().find(|field| field.name == name)
        {
            let place = self.slot(Slot::Field(record, name), field.ty);
            return Some(self.at(place, record, given));
        }
        for class in self.mir.class_mro(record) {
            let declared = self.mir.class_named(class)?;
            if class != record {
                given = self.heritage(record, class, &given);
                record = class;
            }
            if let Some(field) = declared.fields.iter().find(|field| field.name == name) {
                let place = self.slot(Slot::Field(class, name), field.ty);
                return Some(self.at(place, class, given));
            }
        }
        None
    }

    /// The type arguments that `record`, whose own are `given`, gives the class
    /// `parent` it extends. Only the classes of a single chain have any.
    fn heritage(&mut self, record: Symbol, parent: Symbol, given: &[Seen]) -> Vec<Seen> {
        let Some(class) = self
            .mir
            .class_named(record)
            .filter(|own| own.base == Some(parent))
        else {
            return Vec::new();
        };
        let mut arguments = Vec::new();
        for (position, ty) in class.base_args.iter().enumerate() {
            let place = self.slot(Slot::Heritage(record, parent, position), *ty);
            arguments.push(self.at(place, record, given.to_vec()));
        }
        arguments
    }

    /// The type arguments that `record` gives its ancestor `ancestor`.
    pub(crate) fn inherited(&mut self, record: Symbol, ancestor: Symbol) -> Vec<Seen> {
        let mut given = Vec::new();
        for parameter in self.type_parameters(record) {
            given.push(self.parameter(Scope::Record(record), parameter).into());
        }
        let mut own = record;
        for class in self.mir.class_mro(record).into_iter().skip(1) {
            given = self.heritage(own, class, &given);
            own = class;
            if class == ancestor {
                break;
            }
        }
        given
    }

    /// The type that `record` itself declares its property `name` with.
    pub(crate) fn declared(&self, record: Symbol, name: Symbol) -> Option<TypeId> {
        let class = self.mir.class_named(record).map(|own| &own.fields);
        let interface = self.mir.interface_named(record).map(|own| &own.fields);
        let mut fields = class.into_iter().chain(interface).flatten();
        fields
            .find(|field| field.name == name)
            .map(|field| field.ty)
    }

    /// `place`, of a declaration in `record`, where its type parameters are `given`.
    pub(crate) fn at(&self, place: PlaceId, record: Symbol, given: Vec<Seen>) -> Seen {
        let names = self
            .type_parameters(record)
            .iter()
            .map(|parameter| parameter.name);
        Seen::bound(place, &names.zip(given).collect::<Vec<_>>())
    }

    /// Whether a value of type `ty` has nothing in it to follow.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other kind is treated alike, a new one included"
    )]
    fn is_empty(&self, ty: Option<&Type>) -> bool {
        ty.is_some_and(|own| match own {
            Type::Union(arms) => arms
                .iter()
                .all(|arm| self.is_empty(self.mir.types.get(*arm))),
            Type::Optional(inner, _) => self.is_empty(self.mir.types.get(*inner)),
            _ => matches!(
                own,
                Type::Bool
                    | Type::Int
                    | Type::PyInt
                    | Type::Float
                    | Type::FixedInt(_)
                    | Type::BigInt
                    | Type::Never
                    | Type::None(_)
            ),
        })
    }

    /// `seen`, to be compared with others.
    fn use_of(&self, seen: &Seen) -> Use {
        (self.root(seen.place), seen.bound.as_ref().map(Rc::as_ptr))
    }

    /// Relates `given` and `taking` by `way`.
    pub(crate) fn meet(&mut self, way: Way, given: &Seen, taking: &Seen) {
        let (from, to) = (self.stands(given.clone()), self.stands(taking.clone()));
        let (source, target) = (self.root(from.place), self.root(to.place));
        if source == target && from.bound.is_none() && to.bound.is_none() {
            return;
        }
        let (Some(held), Some(wanted)) = (self.kind(source), self.kind(target)) else {
            return self.lose(way, source, target);
        };
        if self.is_empty(Some(held)) || self.is_empty(Some(wanted)) {
            // A value without a text goes nowhere another one is.
            return;
        }
        let is_bound = from.bound.is_some() || to.bound.is_some();
        // Two that are not made one are met again where they are parts of themselves.
        let both = (self.use_of(&from), self.use_of(&to));
        let comes_back = is_bound || self.holds_itself(source) && self.holds_itself(target);
        if comes_back && !self.meeting.insert(both) {
            return;
        }
        match (held, wanted) {
            _ if self.is_followed(held) && self.is_followed(wanted) => {
                if way == Way::One && held.is_text() == wanted.is_text() {
                    self.unite(source, target);
                } else {
                    self.given.push((from.place, to.place));
                    if way == Way::One {
                        self.given.push((to.place, from.place));
                    }
                }
            }
            (Type::Union(_), Type::Union(_)) if !is_bound && held == wanted => {
                self.unite(source, target);
            }
            (Type::Union(arms), _) => {
                let taken_as = self.node(target).ty;
                for position in 0..arms.len() {
                    if self.is_left_out(arms, position, taken_as) {
                        continue;
                    }
                    if let Some(arm) = self.part_of(&from, position)
                        && (matches!(wanted, Type::Union(_)) || self.may_be(&arm, &to))
                    {
                        self.meet(way, &arm, &to);
                    }
                }
            }
            (_, Type::Union(arms)) => {
                let own = self.node(source).ty;
                let has_its_own = !is_bound && arms.contains(&own);
                let mut entered = false;
                for (position, declared) in arms.iter().enumerate() {
                    // It goes into the arm of its very type.
                    if has_its_own && *declared != own {
                        continue;
                    }
                    if let Some(arm) = self.part_of(&to, position)
                        && self.may_be(&from, &arm)
                    {
                        entered = true;
                        self.meet(way, &from, &arm);
                    }
                }
                if !entered {
                    self.lose(way, source, target);
                }
            }
            (Type::Class { name, .. }, Type::Class { name: other, .. }) if name != other => {
                self.view(&from, &to);
            }
            (Type::Function(own), Type::Function(other)) => {
                // One that takes fewer is given the rest for nothing.
                for position in 0..own.params.len().min(other.params.len()) {
                    self.meet_parts((&from, position), (&to, position));
                }
                self.meet_parts((&from, own.params.len()), (&to, other.params.len()));
            }
            _ if discriminant(held) == discriminant(wanted)
                && !matches!(held, Type::Unknown | Type::PyValue | Type::TypeParam { .. })
                && held.children().count() == wanted.children().count() =>
            {
                for position in 0..held.children().count() {
                    self.meet_parts((&from, position), (&to, position));
                }
                if !is_bound {
                    self.unite(source, target);
                }
            }
            _ => self.lose(way, source, target),
        }
        if comes_back {
            self.meeting.remove(&both);
        }
    }

    /// Makes one place of a part of each of two values.
    fn meet_parts(&mut self, from: (&Seen, usize), to: (&Seen, usize)) {
        if let Some(own) = self.part_of(from.0, from.1)
            && let Some(other) = self.part_of(to.0, to.1)
        {
            self.meet(Way::One, &own, &other);
        }
    }

    /// Whether a value in the arm at `position` of the union `arms` is never taken as
    /// `target`, which is some of those arms: it is narrowed away, and taking it throws.
    /// What the objects of a record are told apart by does not depend on its type
    /// arguments.
    fn is_left_out(&self, arms: &[TypeId], position: usize, target: TypeId) -> bool {
        let types = &self.mir.types;
        let kept = match types.get(target) {
            Some(Type::Union(kept)) => kept.as_slice(),
            _ => std::slice::from_ref(&target),
        };
        let Some(arm) = arms.get(position) else {
            return false;
        };
        let Some(Type::Class { name: from, .. }) = types.get(*arm) else {
            return false;
        };
        let is_one_of = |all: &[TypeId], wanted: TypeId| {
            all.iter()
                .any(|own| *own == wanted || self.is_same_record(*own, wanted))
        };
        kept.len() < arms.len()
            && !is_one_of(kept, *arm)
            && kept.iter().all(|other| {
                is_one_of(arms, *other)
                    && match types.get(*other) {
                        Some(Type::Class { name: to, .. }) => self.mir.never_enters(*from, *to),
                        Some(Type::String | Type::List(_) | Type::Set(_) | Type::Tuple(_)) => true,
                        kind => self.is_empty(kind),
                    }
            })
    }

    /// Whether both types are of one record, whatever their type arguments.
    fn is_same_record(&self, one: TypeId, other: TypeId) -> bool {
        let types = &self.mir.types;
        matches!(
            (types.get(one), types.get(other)),
            (Some(Type::Class { name, .. }), Some(Type::Class { name: wanted, .. })) if name == wanted
        )
    }

    /// Whether a value of `arm`, one of the types of a union, may be what `other` holds.
    fn may_be(&self, arm: &Seen, other: &Seen) -> bool {
        let (Some(own), Some(wanted)) = (self.kind_of(arm), self.kind_of(other)) else {
            return true;
        };
        let is_object = |ty: &Type| matches!(ty, Type::Class { .. } | Type::Dict(..));
        let is_unknown =
            |ty: &Type| matches!(ty, Type::Unknown | Type::PyValue | Type::TypeParam { .. });
        own.is_text() && wanted.is_text()
            || discriminant(own) == discriminant(wanted)
            || is_object(own) && is_object(wanted)
            || is_unknown(own)
            || is_unknown(wanted)
    }

    /// Makes one place of `source` and `target`, whose parts are one or as good as.
    fn unite(&mut self, source: PlaceId, target: PlaceId) {
        let (from, to) = (self.root(source), self.root(target));
        if from == to {
            return;
        }
        let parts = std::mem::take(&mut self.graph.node_mut(from).parts);
        let is_open = self.node(from).open;
        self.graph.node_mut(from).next = Some(to);
        for (position, part) in parts {
            if let Some(other) = self.graph.known_part(to, position) {
                self.meet(Way::One, &part.into(), &other.into());
            } else {
                self.graph.node_mut(to).parts.push((position, part));
                if self.node(to).open {
                    self.open(part);
                }
            }
        }
        if is_open {
            self.open(to);
        }
    }

    /// The types of two places do not say how a value of one is a value of the other.
    fn lose(&mut self, way: Way, source: PlaceId, target: PlaceId) {
        // A text that is copied stays what it is.
        if way == Way::One || !self.is_text(source) {
            self.open(source);
        }
        self.open(target);
    }

    /// Opens `place`.
    pub(crate) fn open(&mut self, place: PlaceId) {
        let root = self.root(place);
        if std::mem::replace(&mut self.graph.node_mut(root).open, true) {
            return;
        }
        let Some(kind) = self.kind(root) else { return };
        // Also those that nothing has asked for: a record in one is open too.
        for position in 0..kind.children().count() {
            if let Some(part) = self.part(root, position) {
                self.open(part);
            }
        }
        if let Type::Class { name, .. } = kind {
            self.open_record(*name);
        }
    }

    /// Opens the use `seen` of a place if it holds texts.
    pub(crate) fn open_text(&mut self, seen: &Seen) {
        if self.kind_of(seen).is_some_and(Type::is_text) {
            self.open_seen(seen);
        }
    }

    /// Opens what the use `seen` of a place holds.
    pub(crate) fn open_seen(&mut self, seen: &Seen) {
        self.open_parts(seen, &mut HashSet::new());
    }

    /// [`Self::open_seen`] for what is not in `walked` yet: a place can be a part of
    /// itself.
    fn open_parts(&mut self, seen: &Seen, walked: &mut HashSet<Use>) {
        let own = self.stands(seen.clone());
        if !walked.insert(self.use_of(&own)) {
            return;
        }
        self.open(own.place);
        let parts = self
            .kind(own.place)
            .map_or(0, |kind| kind.children().count());
        if own.bound.is_some() {
            for position in 0..parts {
                if let Some(part) = self.part_of(&own, position) {
                    self.open_parts(&part, walked);
                }
            }
        }
    }

    /// Opens every property of the objects of `record`, and of what it extends.
    pub(crate) fn open_record(&mut self, record: Symbol) {
        if !self.open_records.insert(record) {
            return;
        }
        let interface = self.mir.interface_named(record);
        for field in interface.into_iter().flat_map(|own| &own.fields) {
            let place = self.slot(Slot::Field(record, field.name), field.ty);
            self.open(place);
        }
        let Some(class) = self.mir.class_named(record) else {
            return;
        };
        for field in &class.fields {
            let place = self.slot(Slot::Field(record, field.name), field.ty);
            self.open(place);
        }
        for method in &class.methods {
            self.open_function(*method);
        }
        for parent in class.program_bases() {
            self.open_record(parent);
        }
    }

    /// Opens what `function` takes and gives.
    pub(crate) fn open_function(&mut self, function: FuncId) {
        let Some(own) = self.mir.function(function) else {
            return;
        };
        let owner = BodyOwner::Function(function);
        for param in &own.params {
            if let Some(local) = own.locals.get(param.index()) {
                let place = self.slot(Slot::Local(owner, *param), local.ty);
                self.open(place);
            }
        }
        let answer = self.slot(Slot::Answer(owner), own.return_ty);
        self.open_answer(answer);
    }

    /// Opens what a function gives to code that is not followed. That code can change an
    /// object it is given, but no text: the characters stay those the function gives.
    /// Its type is another matter, since that code takes any text.
    pub(crate) fn open_answer(&mut self, answer: PlaceId) {
        if self.follow == Follow::Whole || !self.is_primitive(&answer.into()) {
            self.open(answer);
        }
    }

    /// An object of the record in `from` is seen as one of that in `to`: what both
    /// declare is one place.
    fn view(&mut self, from: &Seen, to: &Seen) {
        if !self
            .views
            .insert((self.root(from.place), self.root(to.place)))
        {
            return;
        }
        let (Some(Type::Class { name: origin, .. }), Some(Type::Class { name, .. })) =
            (self.kind(from.place), self.kind(to.place))
        else {
            return;
        };
        self.origins.entry(*name).or_default().insert(*origin);
        // An object is one of a class below its own only if that class made it, and then
        // what the class adds is in its own properties.
        let is_made_there =
            self.mir.has_class(*name) && self.mir.class_derives_from(*name, *origin);
        for field in self.record_fields(*name) {
            let Some(shown) = self.property(to, field) else {
                continue;
            };
            if let Some(own) = self.property(from, field) {
                self.meet(Way::One, &own, &shown);
            } else if let Some(method) = self.method(from, field) {
                self.meet_function(&shown, method, from);
            } else if !is_made_there {
                // Something else answers it, or it is added.
                self.unsaid.insert((*origin, field));
                self.open_seen(&shown);
            }
        }
    }

    /// The names of the properties of `record`, inherited ones included.
    pub(crate) fn record_fields(&self, record: Symbol) -> Vec<Symbol> {
        let interface = self.mir.interface_named(record).into_iter();
        let classes = self.mir.class_mro(record).into_iter();
        let fields = classes
            .filter_map(|name| self.mir.class_named(name))
            .flat_map(|class| &class.fields);
        let mut names: Vec<_> = fields
            .chain(interface.flat_map(|own| &own.fields))
            .map(|field| field.name)
            .collect();
        names.sort_unstable_by_key(|name| name.0);
        names.dedup();
        names
    }

    /// The method `name` of an object in `object`.
    fn method(&self, object: &Seen, name: Symbol) -> Option<FuncId> {
        let Some(Type::Class { name: record, .. }) = self.kind_of(object) else {
            return None;
        };
        self.method_of(*record, name)
    }

    /// The method `name` of an object of `record`.
    pub(crate) fn method_of(&self, record: Symbol, name: Symbol) -> Option<FuncId> {
        self.mir.class_mro(record).into_iter().find_map(|class| {
            let methods = self.mir.class_named(class)?.methods.iter();
            methods.copied().find(|id| {
                self.mir.function(*id).is_some_and(|own| {
                    matches!(own.origin, HirOrigin::ClassMethod { method, .. } if method == name)
                })
            })
        })
    }

    /// The function value in `value` is the method `function` of an object in `object`.
    pub(crate) fn meet_function(&mut self, value: &Seen, function: FuncId, object: &Seen) {
        let Some(own) = self.mir.function(function) else {
            return;
        };
        let owner = BodyOwner::Function(function);
        // What the class's type parameters are is said by the object.
        let receiver = own.params.first().and_then(|this| {
            Some(self.slot(Slot::Local(owner, *this), own.locals.get(this.index())?.ty))
        });
        let bound = receiver.and_then(|this| self.bound_by(&this.into(), object));
        self.meet_body(
            value,
            own.as_mir_body(),
            Answer {
                ty: own.return_ty,
                is_async: own.is_async,
                skipped: 1,
            },
            bound.as_ref(),
        );
    }

    /// The function value in `value` is the method `function` of the object it is in.
    pub(crate) fn meet_method(&mut self, value: &Seen, function: FuncId) {
        let Some(own) = self.mir.function(function) else {
            return;
        };
        self.meet_body(
            value,
            own.as_mir_body(),
            Answer {
                ty: own.return_ty,
                is_async: own.is_async,
                skipped: 1,
            },
            None,
        );
    }

    /// The type parameters that the type of `declared` names, where a value of it is one
    /// in `given`: `Box<T>` for a `Box<Mode>`.
    pub(crate) fn bound_by(&mut self, declared: &Seen, given: &Seen) -> Option<Bound> {
        let own = self.stands(given.clone());
        let (
            Some(Type::Class { name, args }),
            Some(Type::Class {
                name: other,
                args: parts,
            }),
        ) = (self.kind(declared.place), self.kind(own.place))
        else {
            return None;
        };
        let mut arguments = Vec::new();
        for position in 0..parts.len() {
            arguments.push(self.part_of(&own, position)?);
        }
        let mut record = *other;
        for class in self.mir.class_mro(*other) {
            if class != record {
                arguments = self.heritage(record, class, &arguments);
                record = class;
            }
            if class == *name {
                break;
            }
        }
        let bound: Vec<_> = args
            .iter()
            .zip(arguments)
            .filter_map(|(arg, argument)| {
                let Type::TypeParam { name: parameter } = self.mir.types.get(*arg)? else {
                    return None;
                };
                Some((*parameter, argument))
            })
            .collect();
        (record == *name && !bound.is_empty()).then(|| Rc::new(bound))
    }

    /// The function value in `value` runs `body`, and gives `answer`. Its type
    /// parameters are `bound`.
    pub(crate) fn meet_body(
        &mut self,
        value: &Seen,
        body: MirBody<'_>,
        answer: Answer,
        bound: Option<&Bound>,
    ) {
        let Some(Type::Function(called)) = self.kind_of(value) else {
            // A name of another type: whoever calls it does so unseen.
            for param in body.params {
                if let Some(local) = body.local_decl(*param) {
                    let place = self.slot(Slot::Local(body.owner, *param), local.ty);
                    self.open(place);
                }
            }
            let gives = self.slot(Slot::Answer(body.owner), answer.ty);
            self.open_answer(gives);
            return self.open_seen(value);
        };
        for (position, param) in body.params.iter().skip(answer.skipped).enumerate() {
            let Some(local) = body.local_decl(*param) else {
                continue;
            };
            let place = self.slot(Slot::Local(body.owner, *param), local.ty);
            if position >= called.params.len() {
                continue;
            }
            if let Some(given) = self.part_of(value, position) {
                self.meet(
                    Way::One,
                    &given,
                    &Seen {
                        place,
                        bound: bound.cloned(),
                    },
                );
            }
        }
        let place = self.slot(Slot::Answer(body.owner), answer.ty);
        let Some(mut gives) = self.part_of(value, called.params.len()) else {
            return;
        };
        if answer.is_async
            && matches!(self.kind_of(&gives), Some(Type::Future(_)))
            && let Some(settled) = self.part_of(&gives, 0)
        {
            gives = settled;
        }
        self.meet(
            Way::One,
            &Seen {
                place,
                bound: bound.cloned(),
            },
            &gives,
        );
    }

    /// Says that the type parameter in `declared` is `given` at one use.
    pub(crate) fn instantiate(&mut self, declared: PlaceId, given: PlaceId) {
        self.instances.push((declared, given));
    }

    /// Opens what is open by way of another: what an open type parameter is at its uses,
    /// and the objects of an open record that came from others.
    pub(crate) fn settle(&mut self) {
        loop {
            let found: Vec<_> = self
                .instances
                .iter()
                .filter(|(declared, given)| self.is_open(*declared) && !self.is_open(*given))
                .map(|(_, given)| *given)
                .collect();
            let open = self
                .open_records
                .iter()
                .flat_map(|record| self.came_from(*record));
            let records: Vec<_> = open
                .filter(|own| !self.open_records.contains(own))
                .collect();
            if found.is_empty() && records.is_empty() {
                break;
            }
            for given in found {
                self.open(given);
            }
            for record in records {
                self.open_record(record);
            }
        }
        let known: Vec<_> = self
            .unsaid
            .iter()
            .flat_map(|(record, name)| {
                self.came_from(*record)
                    .into_iter()
                    .map(move |origin| (origin, *name))
            })
            .collect();
        let mut has_more = false;
        for (record, name) in known {
            let classes = self.mir.class_mro(record).into_iter().chain([record]);
            let declaring = classes.filter_map(|class| Some((class, self.declared(class, name)?)));
            let all: Vec<_> = declaring.collect();
            for (class, ty) in all {
                let place = self.slot(Slot::Field(class, name), ty);
                has_more |= !self.is_open(place);
                self.open(place);
            }
        }
        if has_more {
            self.settle();
        }
    }

    /// The other records that an object of `record` can be one of.
    fn came_from(&self, record: Symbol) -> HashSet<Symbol> {
        let mut found = HashSet::new();
        let mut open = vec![record];
        while let Some(own) = open.pop() {
            for origin in self.origins.get(&own).into_iter().flatten() {
                if found.insert(*origin) {
                    open.push(*origin);
                }
            }
        }
        found
    }
}

/// The class `function` is a method or the constructor of.
const fn method_class(function: &MirFunction) -> Option<Symbol> {
    match function.origin {
        HirOrigin::ClassConstructor { class, .. }
        | HirOrigin::ClassMethod { class, .. }
        | HirOrigin::ClassStaticMethod { class, .. } => Some(class),
        HirOrigin::Body(_) => None,
    }
}
