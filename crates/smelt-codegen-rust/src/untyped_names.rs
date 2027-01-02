//! The record types whose objects may also have a name without a type, through
//! which the program can write any value to any of their properties.
//!
//! ```text
//! interface Point { x: number }
//! function put(target: any): void { target.x = "big"; }
//! const one: Point = { x: 1 };  put(one);                       // `one.x` is a text now
//! const raw: any = make();  const two = raw as Point;  put(raw); // and so is `two.x`
//! const three = JSON.parse(text) as Point;                       // nothing else names it
//! ```
//!
//! `crate::stray_storage` asks: a typed read of a property that such a write
//! names must look for the value first.
//!
//! # The rule
//!
//! What names an object is a record type, a type parameter or a dictionary type
//! ([`Name`]). Two names meet where a value of one type goes to a slot of another:
//! an object may then have both. Where a value goes between a type and `unknown`,
//! its names have an untyped one beside them. All names that meet, directly or
//! through others, are one group, and one untyped name is enough for the group. An
//! object that a value without a type leads to has one too, so a group gives it to
//! every name its properties hold.
//!
//! A property is one place, whichever of the object's names it is read or written by,
//! so its types in all records of a group meet as well, methods included: the parameter
//! of a method may take `unknown` where the interface it is called through has a record.
//!
//! A statement whose operation is not known here lets each of its values meet every
//! other. Only what cannot keep an object is left out: a comparison, a test of a
//! type, a text. A value that `JSON.parse` has just made has one name, which the
//! statement that types it takes over ([`fresh_values`]).
//!
//! `crate::untyped_records` answers a wider question, and one that is asked by
//! statement: which objects may have a property that their type does not declare.
//! The rule for groups is proved in `proofs/src/Names.antt`.
#![expect(
    clippy::redundant_pub_crate,
    reason = "the plan for stray values asks for the records"
)]

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use indexmap::{IndexMap, map::Entry};
use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{
    BodyOwner, Callee, ClosureId, Constant, FuncId, GlobalProjection, HirOrigin, LocalId, Mir,
    MirBody, Operand, Place, Rvalue, Statement, Terminator, stray_properties::OpenKeys,
};

use crate::classify::{
    declared_local_type, record_field_type, record_fields, record_property, strip_optionals,
};
use crate::untyped_records::{Taken, Temporaries, literal_records, only_prints, place_type, taken};

mod containers;
#[cfg(test)]
mod tests;

pub(crate) use containers::ForeignMaps;
use containers::SeenContainers;

/// By record, some of its properties.
type Properties = HashMap<Symbol, HashSet<Symbol>>;

/// What a program does to its objects through names of another type than theirs. It is
/// found once, with the views (`crate::structural_views`).
#[derive(Clone, Debug, Default)]
pub(crate) struct OtherNames {
    /// Whether a container is stored to at another type than its own
    /// ([`smelt_mir::seen_at::stores_through_a_wider_name`]).
    pub(crate) store_wider: bool,
    /// The properties that a write through a name without a type may leave without a
    /// value of their type, of each record whose objects can have such a name.
    pub(crate) written: Properties,
    /// Whether a `Map` or a `Set` may be seen at another type than its own
    /// ([`containers`]).
    pub(crate) sees_containers_wider: bool,
    /// The types of `Map` that may hold an entry of another type.
    pub(crate) foreign_maps: ForeignMaps,
}

impl OtherNames {
    /// Those of `mir`. Which names meet is the costly question: it is only asked about a
    /// program whose writes may change a property, or that has a container.
    pub(crate) fn of(mir: &Mir) -> Self {
        let store_wider = smelt_mir::seen_at::stores_through_a_wider_name(mir);
        let mut written = open_properties(mir);
        // A container of Python has the runtime for its other names besides this one.
        let is_python = crate::stdlib::is_python(mir);
        let has_containers = containers::has_any(mir);
        let mut sees_containers_wider = has_containers && is_python;
        let mut foreign_maps = ForeignMaps::default();
        if !written.is_empty() || (has_containers && !is_python) {
            let mut names = of(mir);
            if !written.is_empty() {
                let elsewhere = names.records(false);
                written.retain(|record, _| elsewhere.contains(record));
            }
            if has_containers && names.sees_containers_wider() {
                sees_containers_wider = true;
                foreign_maps = names.seen.foreign(mir);
            }
        }
        Self {
            store_wider,
            written,
            sees_containers_wider,
            foreign_maps,
        }
    }
}

/// The properties of each record of `mir` that a write through a name without a type may
/// leave without a value of their type, if the record's objects have such a name.
fn open_properties(mir: &Mir) -> Properties {
    let keys = OpenKeys::of(mir);
    if !keys.has_untyped_writes() {
        return Properties::new();
    }
    let written = |record: Symbol| {
        let fields = crate::structural_views::stored_properties(mir, record)?;
        let found: HashSet<_> = fields
            .into_iter()
            .filter(|field| {
                field.visibility.is_own_property() && keys.write_untyped(field.name, field.ty)
            })
            .map(|field| field.name)
            .collect();
        (!found.is_empty()).then_some((record, found))
    };
    let classes = mir.classes.iter().map(|class| class.name);
    let interfaces = mir.interfaces.iter().map(|shape| shape.name);
    classes.chain(interfaces).filter_map(written).collect()
}

/// The names of `mir`, in groups; see the module docs.
fn of(mir: &Mir) -> Names<'_> {
    let mut names = Names::of(mir);
    names.classes();
    let owners = mir.closure_owners();
    for body in mir.bodies() {
        let owner = match body.owner {
            BodyOwner::Function(id) => Some(id),
            BodyOwner::Closure(id) => owners.get(&id).copied(),
        };
        let Some(result) = result_type(mir, body.owner) else {
            continue;
        };
        Walk {
            mir,
            body,
            owner,
            result: At { owner, ty: result },
            owners: &owners,
            single: Temporaries::of(body.locals, body.blocks),
            literals: literal_targets(body),
            fresh: fresh_values(body),
            names: &mut names,
        }
        .run();
    }
    names.settle();
    names
}

/// What `owner` answers.
fn result_type(mir: &Mir, owner: BodyOwner) -> Option<TypeId> {
    match owner {
        BodyOwner::Function(id) => Some(mir.function(id)?.return_ty),
        BodyOwner::Closure(id) => Some(mir.closure(id)?.return_ty),
    }
}

/// The types a value of type `ty` can be of, without its absent ones.
fn arms(mir: &Mir, ty: TypeId) -> Vec<&Type> {
    let mut found = Vec::new();
    let mut pending = vec![ty];
    while let Some(next) = pending.pop() {
        match mir.types.get(next) {
            Some(kind @ (Type::Optional(..) | Type::Union(_))) => pending.extend(kind.children()),
            Some(kind) => found.push(kind),
            None => {}
        }
    }
    found
}

/// A type, and the function whose type parameters it spells. `None` for one that a
/// declaration spells, whose parameters are its own.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct At {
    /// The function.
    owner: Option<FuncId>,
    /// The type.
    ty: TypeId,
}

/// What an object is named by.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Name {
    /// A record type.
    Record(Symbol),
    /// A type parameter: of the function, or of a declaration, for none.
    Param(Option<FuncId>, Symbol),
    /// A dictionary type, with whose parameters it spells.
    Dictionary(At),
}

/// The names in one type.
#[derive(Default)]
struct Named {
    /// The names.
    names: HashSet<Name>,
    /// Whether the type holds a value without a type.
    untyped: bool,
    /// Whether it holds one that is stored without its type.
    erased: bool,
    /// Whether it holds a `Map` or a `Set`.
    container: bool,
}

/// By property, one of the types that the names of a group give it, and for none, that
/// of every property, which a dictionary type gives. The others have met it.
type Held = IndexMap<Option<Symbol>, At>;

/// Where two types met.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Meeting {
    /// A value of the one goes to a slot of the other: an `A` in a slot of type `A | B`
    /// is no `B`.
    Value,
    /// One place has both, written at either and read at either.
    Place,
    /// One operation has a value of each, which may be the one inside the other.
    Beside,
}

/// The names of a program in groups.
struct Names<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// The next name of the way to the one that stands for the group.
    above: HashMap<Name, Name>,
    /// By the name that stands for a group, the properties of its objects.
    held: HashMap<Name, Held>,
    /// The names that met a value without a type.
    untyped: HashSet<Name>,
    /// The names of what is stored without its type.
    erased: HashSet<Name>,
    /// The containers that met another type than their own.
    seen: SeenContainers,
    /// The pairs of types still to be compared.
    pending: Vec<(At, At, Meeting)>,
    /// All pairs of types ever put there.
    met: HashSet<(At, At, Meeting)>,
    /// The names in each type that was asked for.
    named: HashMap<At, Rc<Named>>,
}

impl<'mir> Names<'mir> {
    /// Those of `mir`, before any has met another.
    fn of(mir: &'mir Mir) -> Self {
        Self {
            mir,
            above: HashMap::new(),
            held: HashMap::new(),
            untyped: HashSet::new(),
            erased: HashSet::new(),
            seen: SeenContainers::default(),
            pending: Vec::new(),
            met: HashSet::new(),
            named: HashMap::new(),
        }
    }

    /// The name that stands for the group of `name`.
    fn root(&self, name: Name) -> Name {
        let mut found = name;
        while let Some(above) = self.above.get(&found) {
            found = *above;
        }
        found
    }

    /// A value of the type `one` goes to a slot of the type `other`, or the other way.
    fn meet(&mut self, one: At, other: At) {
        self.meet_as(one, other, Meeting::Value);
    }

    /// `one` and `other` met as `how` says.
    fn meet_as(&mut self, one: At, other: At, how: Meeting) {
        if one != other && self.met.insert((one, other, how)) {
            self.pending.push((one, other, how));
        }
    }

    /// The names of `at` meet a value without a type.
    fn lose_type(&mut self, at: At) {
        let named = self.named(at);
        self.untyped.extend(&named.names);
        self.note_containers(at);
    }

    /// A value of the type `at` goes where its type is not kept, by an operation that
    /// writes none of its properties.
    fn erase(&mut self, at: At) {
        let named = self.named(at);
        self.erased.extend(&named.names);
        self.note_containers(at);
    }

    /// Notes whether a container has another type in `one` than in `other`, which name
    /// one value.
    fn see(&mut self, one: At, other: At) {
        if containers::differs(self, one, other) {
            // A name that can stand for a map: a dictionary type gives its keys only.
            let hides_map = |name: &Name| !matches!(name, Name::Dictionary(_));
            let open = [self.named(one), self.named(other)]
                .iter()
                .any(|side| side.untyped || side.erased || side.names.iter().any(hides_map));
            self.seen.note(self.mir, &[one.ty, other.ty], open);
        }
    }

    /// Notes the containers in the type `at` as seen without one.
    fn note_containers(&mut self, at: At) {
        if self.named(at).container {
            self.seen.note(self.mir, &[at.ty], true);
        }
    }

    /// The names in the type `at`, those of its parts included, but not those of the
    /// properties of a record.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a type that is not here has the names of its parts"
    )]
    fn named(&mut self, at: At) -> Rc<Named> {
        if let Some(found) = self.named.get(&at) {
            return Rc::clone(found);
        }
        let mut found = Named::default();
        let mut pending = vec![at.ty];
        let mut seen = HashSet::new();
        while let Some(next) = pending.pop() {
            let Some(kind) = self.mir.types.get(next).filter(|_| seen.insert(next)) else {
                continue;
            };
            match kind {
                Type::Unknown => found.untyped = true,
                Type::JsMap(..) | Type::Set(_) => found.container = true,
                Type::TypeParam { name } => {
                    let owner = at.owner.filter(|id| {
                        self.mir.function(*id).is_some_and(|function| {
                            function.type_params.iter().any(|own| own.name == *name)
                        })
                    });
                    found.names.insert(Name::Param(owner, *name));
                }
                Type::Class { name, .. } => {
                    found.untyped |= crate::classes::class_name_renders_erased(self.mir, *name);
                    found.names.insert(Name::Record(*name));
                }
                Type::Dict(..) => {
                    found.names.insert(Name::Dictionary(At { ty: next, ..at }));
                }
                _ => {}
            }
            found.erased |= containers::is_stored_erased(self.mir, next, kind);
            pending.extend(kind.children());
        }
        let shared = Rc::new(found);
        self.named.insert(at, Rc::clone(&shared));
        shared
    }

    /// Compares every pair of types that met. Names that both sides have are the same
    /// name of the same object.
    fn settle(&mut self) {
        while let Some((one, other, how)) = self.pending.pop() {
            let (left, right) = (self.named(one), self.named(other));
            for (side, facing) in [(&left, &right), (&right, &left)] {
                if facing.untyped {
                    self.untyped.extend(
                        side.names
                            .iter()
                            .filter(|name| !(side.untyped && facing.names.contains(name))),
                    );
                }
                if facing.erased && how != Meeting::Beside {
                    self.erased.extend(&side.names);
                }
            }
            if how != Meeting::Beside {
                self.see(one, other);
            }
            let one_place = how == Meeting::Place && left.names != right.names;
            for name in &left.names {
                for facing in &right.names {
                    let apart = !right.names.contains(name) && !left.names.contains(facing);
                    if name != facing && (apart || one_place) {
                        self.link(*name, *facing);
                    }
                }
            }
            if left.names.intersection(&right.names).nth(1).is_some() {
                self.meet_parts(one, other, how);
            }
        }
    }

    /// Lets the parts of two types of one form meet, each the one at its place:
    /// a `[A, B]` that goes to a `[B, A]` has the names of both.
    fn meet_parts(&mut self, one: At, other: At, how: Meeting) {
        let mut found = Vec::new();
        for arm in arms(self.mir, one.ty) {
            for facing in arms(self.mir, other.ty) {
                let same = match (arm, facing) {
                    (Type::Class { name, .. }, Type::Class { name: seen, .. }) => name == seen,
                    _ => std::mem::discriminant(arm) == std::mem::discriminant(facing),
                };
                if same && arm.children().count() == facing.children().count() {
                    found.extend(arm.children().zip(facing.children()));
                }
            }
        }
        for (part, facing) in found {
            self.meet_as(
                At { ty: part, ..one },
                At {
                    ty: facing,
                    ..other
                },
                how,
            );
        }
    }

    /// Makes one group of those of `one` and `other`, two names of one object. A
    /// property is one place, whichever of the names it is read or written by.
    fn link(&mut self, one: Name, other: Name) {
        let (left, right) = (self.root(one), self.root(other));
        if left == right {
            return;
        }
        let (first, second) = (self.take_held(left), self.take_held(right));
        let (above, below, mut kept, rest) = if first.len() < second.len() {
            (right, left, second, first)
        } else {
            (left, right, first, second)
        };
        // What a dictionary type gives is every property's.
        let every = |held: &Held| held.get(&None).copied();
        for (slots, given) in [(&rest, every(&kept)), (&kept, every(&rest))] {
            if let Some(facing) = given {
                for slot in slots.values() {
                    self.meet_as(*slot, facing, Meeting::Place);
                }
            }
        }
        for (name, slot) in rest {
            match kept.entry(name) {
                Entry::Occupied(same) => self.meet_as(*same.get(), slot, Meeting::Place),
                Entry::Vacant(free) => {
                    free.insert(slot);
                }
            }
        }
        self.above.insert(below, above);
        self.held.insert(above, kept);
    }

    /// The properties of the group `root` stands for, taken out: those of the name
    /// itself where nothing met it yet. One whose type names no object and holds no
    /// container is left out.
    fn take_held(&mut self, root: Name) -> Held {
        if let Some(found) = self.held.remove(&root) {
            return found;
        }
        let own: Vec<_> = match root {
            Name::Record(record) => self
                .members(record)
                .into_iter()
                .map(|(name, slot)| (Some(name), slot))
                .collect(),
            Name::Dictionary(at) => match self.mir.types.get(at.ty) {
                Some(Type::Dict(_, value)) => vec![(None, At { ty: *value, ..at })],
                _ => Vec::new(),
            },
            Name::Param(..) => Vec::new(),
        };
        let mut found = Held::new();
        for (name, slot) in own {
            let named = self.named(slot);
            if named.untyped || named.container || !named.names.is_empty() {
                // A method has several: each is in use with those of the other records.
                match found.entry(name) {
                    Entry::Occupied(same) => self.meet_as(*same.get(), slot, Meeting::Place),
                    Entry::Vacant(free) => {
                        free.insert(slot);
                    }
                }
            }
        }
        found
    }

    /// The types of the properties of `record`, by name: of a method and of an
    /// accessor, each type it takes or answers.
    fn members(&self, record: Symbol) -> Vec<(Symbol, At)> {
        let mir = self.mir;
        let declared = |ty| At { owner: None, ty };
        let mut found: Vec<_> = record_fields(mir, record)
            .into_iter()
            .map(|field| (field.name, declared(field.ty)))
            .collect();
        let signatures = if let Some(class) = mir.class_named(record) {
            for id in crate::classes::effective_class_methods(mir, class) {
                let Some(function) = mir.function(id) else {
                    continue;
                };
                let HirOrigin::ClassMethod { method, .. } = function.origin else {
                    continue;
                };
                let own = |ty| {
                    (
                        method,
                        At {
                            owner: Some(id),
                            ty,
                        },
                    )
                };
                // The receiver is the object itself.
                let params = function.params.iter().skip(1);
                found.extend(
                    params
                        .filter_map(|param| declared_local_type(&function.locals, *param))
                        .map(own),
                );
                found.push(own(function.return_ty));
            }
            for own in &class.descriptors {
                found.push((own.name, declared(own.read_ty)));
                found.extend(own.write_ty.map(|ty| (own.name, declared(ty))));
            }
            &class.abstract_methods
        } else if let Some(interface) = mir.interface_named(record) {
            &interface.methods
        } else {
            return found;
        };
        for method in signatures {
            let params = method.params.iter().map(|param| param.ty);
            found.extend(
                params
                    .chain([method.return_ty])
                    .map(|ty| (method.name, declared(ty))),
            );
        }
        found
    }

    /// Makes one group of each class and those it extends: an object of it is one of
    /// theirs.
    fn classes(&mut self) {
        for class in &self.mir.classes {
            for base in class.base.iter().chain(&class.extra_bases) {
                self.link(Name::Record(class.name), Name::Record(*base));
            }
        }
    }

    /// Whether a container may be seen at another type than its own: it met one, or what
    /// holds it did.
    fn sees_containers_wider(&mut self) -> bool {
        for record in self.records(true) {
            for (_, slot) in self.members(record) {
                self.note_containers(slot);
            }
        }
        self.seen.any()
    }

    /// The records of the groups with an untyped name, and of what those lead to. With
    /// `erased`, of those as well whose objects are only stored without their type.
    fn records(&mut self, erased: bool) -> HashSet<Symbol> {
        let mut groups: HashMap<Name, Vec<Name>> = HashMap::new();
        for name in self.above.keys().chain(self.held.keys()) {
            groups.entry(self.root(*name)).or_default().push(*name);
        }
        let mut reached = HashSet::new();
        let stored = self.erased.iter().filter(|_| erased);
        let mut pending: Vec<Name> = self.untyped.iter().chain(stored).copied().collect();
        while let Some(name) = pending.pop() {
            if !reached.insert(name) {
                continue;
            }
            pending.extend(groups.remove(&self.root(name)).into_iter().flatten());
            match name {
                // A method of what is stored without its type is called without it.
                Name::Record(record) if erased => {
                    for (_, slot) in self.members(record) {
                        pending.extend(&self.named(slot).names);
                    }
                }
                Name::Record(record) => {
                    for field in record_fields(self.mir, record) {
                        let slot = At {
                            owner: None,
                            ty: field.ty,
                        };
                        pending.extend(&self.named(slot).names);
                    }
                }
                // A type that names a dictionary names what it holds as well.
                Name::Dictionary(_) | Name::Param(..) => {}
            }
        }
        reached
            .into_iter()
            .filter_map(|name| match name {
                Name::Record(record) => Some(record),
                Name::Param(..) | Name::Dictionary(_) => None,
            })
            .collect()
    }
}

/// The walk through one body.
struct Walk<'mir, 'names> {
    /// The program.
    mir: &'mir Mir,
    /// The body.
    body: MirBody<'mir>,
    /// The function it is in.
    owner: Option<FuncId>,
    /// What it answers.
    result: At,
    /// The function each closure is in.
    owners: &'names HashMap<ClosureId, FuncId>,
    /// Its temporaries that stand for less than their type says.
    single: Temporaries<'mir>,
    /// By the temporary an object literal is made in, the type it is made for.
    literals: HashMap<LocalId, TypeId>,
    /// Its locals that hold the only name of a value.
    fresh: HashSet<LocalId>,
    /// The names of the program.
    names: &'names mut Names<'mir>,
}

impl<'mir> Walk<'mir, '_> {
    /// Lets the types of every statement and terminator meet.
    fn run(mut self) {
        for capture in self.body.captures {
            let inside = capture
                .target_local
                .and_then(|local| declared_local_type(self.body.locals, local));
            if let Some(ty) = inside {
                self.names.meet(self.own(capture.ty), self.own(ty));
            }
        }
        for block in self.body.blocks {
            for statement in &block.statements {
                self.statement(statement);
            }
            if let Some(terminator) = &block.terminator {
                self.terminator(terminator);
            }
        }
    }

    /// `ty`, spelled in this body.
    const fn own(&self, ty: TypeId) -> At {
        At {
            owner: self.owner,
            ty,
        }
    }

    /// The types of what `place` holds. That of a property may spell the parameters of
    /// its record: the arguments the record has here stand beside it.
    fn place(&self, place: &Place) -> Vec<At> {
        let locals = self.body.locals;
        let holder = match place {
            Place::Local(local) => {
                return declared_local_type(locals, *local)
                    .map(|ty| self.own(ty))
                    .into_iter()
                    .collect();
            }
            Place::Field { base, .. } | Place::Index { base, .. } => {
                declared_local_type(locals, *base)
            }
            Place::Global { base, .. } => self.mir.global(*base).map(|global| global.ty),
        };
        let in_record = matches!(
            place,
            Place::Field { .. }
                | Place::Global {
                    projection: GlobalProjection::Field(_),
                    ..
                }
        );
        let mut found = Vec::new();
        for ty in place_type(self.mir, locals, place) {
            if in_record && self.mir.types.mentions_type_param(ty) {
                found.push(At { owner: None, ty });
                found.extend(holder.into_iter().flat_map(|own| self.arguments(own)));
            } else {
                found.push(self.own(ty));
            }
        }
        found
    }

    /// The type arguments of each record a value of type `ty` can be.
    fn arguments(&self, ty: TypeId) -> Vec<At> {
        arms(self.mir, ty)
            .into_iter()
            .filter_map(|arm| {
                let Type::Class { args, .. } = arm else {
                    return None;
                };
                Some(args)
            })
            .flatten()
            .map(|arg| self.own(*arg))
            .collect()
    }

    /// The types of what `operand` hands on: none for a constant, and for the one name
    /// of a fresh value.
    fn operand(&self, operand: &Operand) -> Vec<At> {
        match operand {
            Operand::Move(Place::Local(local)) if self.fresh.contains(local) => Vec::new(),
            Operand::Copy(place) | Operand::Move(place) => self.place(place),
            Operand::Const(_) => Vec::new(),
        }
    }

    /// `operand` goes to a slot of each type of `slots`.
    fn hand(&mut self, operand: &Operand, slots: &[At]) {
        for from in self.operand(operand) {
            for slot in slots {
                self.names.meet(from, *slot);
            }
        }
    }

    /// Every type of `types` meets every other, as `how` says.
    fn all_meet(&mut self, types: &[Vec<At>], how: Meeting) {
        for (index, one) in types.iter().enumerate() {
            for other in types.iter().skip(index.saturating_add(1)) {
                for left in one {
                    for right in other {
                        self.names.meet_as(*left, *right, how);
                    }
                }
            }
        }
    }

    /// Lets the types of `statement` meet.
    fn statement(&mut self, statement: &'mir Statement) {
        match statement {
            Statement::Assign { dest, value } => self.assign(*dest, value),
            Statement::AssignPlace { place, value } => {
                let slots = self.place(place);
                self.value(value, &slots);
            }
            Statement::DictEntryUpdate { current, value, .. } => {
                let slots = self.place(&Place::Local(*current));
                self.containers(value, &slots);
                let mut types = Vec::new();
                statement.read_locals(|local| types.push(self.place(&Place::Local(local))));
                self.all_meet(&types, Meeting::Beside);
            }
            Statement::StorageLive(_) => {}
        }
    }

    /// Lets the types of `value` meet, which `dest` gets.
    fn assign(&mut self, dest: LocalId, value: &'mir Rvalue) {
        if let Rvalue::Use(operand) | Rvalue::UnknownCast { value: operand, .. } = value {
            match self.single.taken_of(dest) {
                Some(Taken::Reading) => return,
                Some(Taken::Properties) => {
                    let slots = self.place(&Place::Local(dest));
                    for held in self.contents(operand) {
                        for slot in &slots {
                            self.names.meet(held, *slot);
                        }
                    }
                    return;
                }
                None => {}
            }
            // An object literal is made for the slot it goes to.
            if let Some(Place::Local(local)) = operand.place()
                && self.literals.contains_key(local)
            {
                // A container is made at its own.
                let own = declared_local_type(self.body.locals, *local);
                for ty in own
                    .into_iter()
                    .filter(|ty| containers::holds_one(self.mir, *ty))
                {
                    for slot in self.place(&Place::Local(dest)) {
                        self.names.see(self.own(ty), slot);
                    }
                }
                return;
            }
        }
        let made = self.literals.get(&dest).copied();
        let slot = made.or_else(|| declared_local_type(self.body.locals, dest));
        let slots: Vec<_> = slot.map(|ty| self.own(ty)).into_iter().collect();
        self.value(value, &slots);
    }

    /// The types of the properties of the object `operand` is.
    fn contents(&self, operand: &Operand) -> Vec<At> {
        let mut found = Vec::new();
        for at in self.operand(operand) {
            let present = strip_optionals(self.mir, at.ty);
            match self.mir.types.get(present) {
                Some(Type::Class { name, .. }) => {
                    found.extend(self.names.members(*name).into_iter().map(|(_, slot)| slot));
                    found.extend(self.arguments(present));
                }
                Some(Type::Dict(_, value)) => found.push(At { ty: *value, ..at }),
                _ => found.push(At { ty: present, ..at }),
            }
        }
        found
    }

    /// Lets the types of `value` meet, which a slot of each type of `slots` gets.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "in an operation that is not here every value may go to every other"
    )]
    fn value(&mut self, value: &'mir Rvalue, slots: &[At]) {
        match value {
            // These keep none of their operands, and answer no object that has a name.
            Rvalue::Binary { .. }
            | Rvalue::TypeofValue { .. }
            | Rvalue::UnknownIs { .. }
            | Rvalue::UnionArmTest { .. }
            | Rvalue::InstanceOf { .. }
            | Rvalue::InstanceOfValue { .. }
            | Rvalue::PrimitiveCast { .. }
            | Rvalue::JsonParse { .. } => {}
            Rvalue::Closure { id, .. } => self.closure(*id, slots),
            Rvalue::ClosureCall { callee, args } => self.indirect_call(callee, args, slots),
            Rvalue::Struct { class, fields } => {
                for (field, item) in fields {
                    let declared = record_field_type(self.mir, *class, *field);
                    self.store(item, declared, slots);
                }
            }
            Rvalue::Dict(entries) => {
                let parts = self.entry_slots(slots);
                for (key, item) in entries {
                    if let Some((keys, values)) = &parts {
                        self.hand(key, keys);
                        self.hand(item, values);
                        continue;
                    }
                    let named = self.literal_slot(key, slots);
                    if named.is_empty() {
                        self.store(item, None, slots);
                    }
                    for ty in named {
                        self.store(item, Some(ty), slots);
                    }
                }
            }
            Rvalue::Tuple(items) => {
                let types = slots.first().and_then(|slot| self.mir.types.get(slot.ty));
                for (index, item) in items.iter().enumerate() {
                    if let Some(Type::Tuple(parts)) = types
                        && let Some(part) = parts.get(index)
                    {
                        let slot = self.own(*part);
                        self.hand(item, &[slot]);
                    } else {
                        self.hand(item, slots);
                    }
                }
            }
            Rvalue::GeneratorYield { value: item, .. } => {
                let result = self.result;
                self.hand(item, &[result]);
            }
            _ => self.operation(value, slots),
        }
    }

    /// The types of the keys and of the values where each of `slots` is a `Map` or a
    /// dictionary, which an entry goes to a part of.
    fn entry_slots(&self, slots: &[At]) -> Option<(Vec<At>, Vec<At>)> {
        let parts =
            slots.iter().map(
                |slot| match self.mir.types.get(strip_optionals(self.mir, slot.ty)) {
                    Some(Type::JsMap(key, value) | Type::Dict(key, value)) => Some((
                        At { ty: *key, ..*slot },
                        At {
                            ty: *value,
                            ..*slot
                        },
                    )),
                    _ => None,
                },
            );
        parts.collect()
    }

    /// The types the property `key` of an object literal has in the records it may be
    /// made for.
    fn literal_slot(&self, key: &Operand, slots: &[At]) -> Vec<TypeId> {
        let Operand::Const(Constant::String(name)) = key else {
            return Vec::new();
        };
        slots
            .iter()
            .flat_map(|slot| literal_records(self.mir, slot.ty))
            .filter_map(|record| record_property(self.mir, record, name))
            .map(|field| field.ty)
            .collect()
    }

    /// `item` goes to a property of the type `declared` of an object of a type of
    /// `slots`, or, for none, to some part of it.
    fn store(&mut self, item: &Operand, declared: Option<TypeId>, slots: &[At]) {
        let Some(ty) = declared else {
            self.hand(item, slots);
            return;
        };
        let mut into = vec![At { owner: None, ty }];
        if self.mir.types.mentions_type_param(ty) {
            into.extend(slots.iter().flat_map(|slot| self.arguments(slot.ty)));
        }
        self.hand(item, &into);
    }

    /// Lets every value that `value`, an operation of its own kind, reads and answers
    /// meet every other.
    fn operation(&mut self, value: &Rvalue, slots: &[At]) {
        let read = taken(value);
        let mut types = vec![slots.to_vec()];
        if let Rvalue::GlobalSet { global, .. } | Rvalue::GlobalGet { global, .. } = value {
            types.extend(self.mir.global(*global).map(|own| vec![self.own(own.ty)]));
        }
        value.reads(|operand| {
            let how = read.iter().find(|(one, _)| std::ptr::eq(*one, operand));
            types.push(match how {
                Some((_, Taken::Reading)) => Vec::new(),
                Some((_, Taken::Properties)) => self.contents(operand),
                None => self.operand(operand),
            });
        });
        let moves_whole = matches!(
            value,
            Rvalue::Use(_)
                | Rvalue::StoreBack(_)
                | Rvalue::UnknownCast { .. }
                | Rvalue::GlobalGet { .. }
                | Rvalue::GlobalSet { .. }
        );
        if moves_whole {
            self.all_meet(&types, Meeting::Value);
        } else {
            self.all_meet(&types, Meeting::Beside);
            self.containers(value, slots);
        }
    }

    /// The closure `id` goes to a slot of a type of `slots`: what calls it through that
    /// type hands values to its parameters.
    fn closure(&mut self, id: ClosureId, slots: &[At]) {
        let Some(closure) = self.mir.closure(id) else {
            return;
        };
        let owner = self.owners.get(&id).copied();
        for slot in slots {
            let present = strip_optionals(self.mir, slot.ty);
            let Some(Type::Function(signature)) = self.mir.types.get(present) else {
                for param in &closure.params {
                    if let Some(ty) = declared_local_type(&closure.locals, *param) {
                        self.names.meet(At { owner, ty }, *slot);
                    }
                }
                let ty = closure.return_ty;
                self.names.meet(At { owner, ty }, *slot);
                continue;
            };
            for (param, seen) in closure.params.iter().zip(&signature.params) {
                if let Some(ty) = declared_local_type(&closure.locals, *param) {
                    self.names.meet(At { owner, ty }, At { ty: *seen, ..*slot });
                }
            }
            let ty = closure.return_ty;
            let answered = At {
                ty: signature.return_ty,
                ..*slot
            };
            self.names.meet(At { owner, ty }, answered);
        }
    }

    /// The function value `callee` is called with `args`, and answers to `slots`.
    fn indirect_call(&mut self, callee: &Operand, args: &[Operand], slots: &[At]) {
        for at in self.operand(callee) {
            let present = strip_optionals(self.mir, at.ty);
            if let Some(Type::Function(signature)) = self.mir.types.get(present) {
                let params: Vec<_> = signature
                    .params
                    .iter()
                    .map(|ty| At { ty: *ty, ..at })
                    .collect();
                let answer = At {
                    ty: signature.return_ty,
                    ..at
                };
                self.call(args, &params, answer, slots);
            } else {
                self.untyped_call(args, slots);
            }
        }
    }

    /// A call hands `args` to parameters of the types `params`, the last taking all
    /// that follow, and its `answer` to `slots`.
    fn call(&mut self, args: &[Operand], params: &[At], answer: At, slots: &[At]) {
        for (index, arg) in args.iter().enumerate() {
            if let Some(param) = params.get(index).or_else(|| params.last()) {
                self.hand(arg, &[*param]);
            }
        }
        for slot in slots {
            self.names.meet(answer, *slot);
        }
    }

    /// A call of which nothing is known.
    fn untyped_call(&mut self, args: &[Operand], slots: &[At]) {
        for arg in args {
            for at in self.operand(arg) {
                self.names.lose_type(at);
            }
        }
        for slot in slots {
            self.names.lose_type(*slot);
        }
    }

    /// Lets the types of `terminator` meet.
    fn terminator(&mut self, terminator: &'mir Terminator) {
        match terminator {
            Terminator::Call {
                callee, args, dest, ..
            } if !only_prints(callee) => {
                let slots = self.place(&Place::Local(*dest));
                match callee {
                    Callee::Op(value, _) => self.assign(*dest, value),
                    Callee::Indirect(function) => self.indirect_call(function, args, &slots),
                    Callee::Builtin(_) => self.untyped_call(args, &slots),
                    Callee::Static(id, _) => self.static_call(*id, args, &slots),
                    // The first argument is the object that is made.
                    Callee::BaseInit(id) => {
                        self.static_call(*id, args.get(1..).unwrap_or_default(), &[]);
                    }
                }
            }
            Terminator::Await { future, dest, .. } => {
                let slots = self.place(&Place::Local(*dest));
                self.hand(future, &slots);
            }
            Terminator::Return(operand) => {
                let result = self.result;
                self.hand(operand, &[result]);
            }
            // What catches it has it without a type.
            Terminator::Throw(operand) => {
                for at in self.operand(operand) {
                    self.names.lose_type(at);
                }
            }
            Terminator::Call { .. }
            | Terminator::Goto(_)
            | Terminator::Switch { .. }
            | Terminator::Match { .. } => {}
        }
    }

    /// The function `id` is called with `args`, and answers to `slots`.
    fn static_call(&mut self, id: FuncId, args: &[Operand], slots: &[At]) {
        let Some(function) = self.mir.function(id) else {
            self.untyped_call(args, slots);
            return;
        };
        let own = |ty| At {
            owner: Some(id),
            ty,
        };
        let params: Vec<_> = function
            .params
            .iter()
            .filter_map(|param| declared_local_type(&function.locals, *param))
            .map(own)
            .collect();
        self.call(args, &params, own(function.return_ty), slots);
    }
}

/// By each temporary of `body` that an object literal is made in, the type of the one
/// slot the literal goes to.
fn literal_targets(body: MirBody<'_>) -> HashMap<LocalId, TypeId> {
    let single = body.view().single_use_temps();
    let mut literals = HashSet::new();
    let mut targets = HashMap::new();
    for statement in body.blocks.iter().flat_map(|block| &block.statements) {
        let Statement::Assign { dest, value } = statement else {
            continue;
        };
        if matches!(value, Rvalue::Dict(_)) && single.contains(dest) {
            literals.insert(*dest);
        } else if let Rvalue::Use(operand) | Rvalue::UnknownCast { value: operand, .. } = value
            && let Some(Place::Local(local)) = operand.place()
            && literals.contains(local)
            && let Some(ty) = declared_local_type(body.locals, *dest)
        {
            targets.insert(*local, ty);
        }
    }
    targets
}

/// The locals of `body` that only ever hold what `JSON.parse` has just made, or what
/// was moved from such a local, and that nothing reads but a move of the whole value.
/// Whoever takes it has the only name of the object and of all it leads to.
fn fresh_values(body: MirBody<'_>) -> HashSet<LocalId> {
    // Whoever calls the body may still have what it is called with.
    let captured = body.captures.iter().filter_map(|own| own.target_local);
    let mut given: HashMap<_, Vec<Option<LocalId>>> = body
        .params
        .iter()
        .copied()
        .chain(captured)
        .map(|local| (local, vec![None]))
        .collect();
    let mut read = HashMap::<LocalId, usize>::new();
    let mut moved = HashMap::<LocalId, usize>::new();
    let count = |counts: &mut HashMap<_, usize>, local| {
        let own = counts.entry(local).or_default();
        *own = own.saturating_add(1);
    };
    for block in body.blocks {
        for statement in &block.statements {
            statement.read_locals(|local| count(&mut read, local));
            if let Some(dest) = statement.defs() {
                let source = statement.value().and_then(|value| source_of(dest, value));
                given.entry(dest).or_default().push(source);
            }
        }
        if let Some(terminator) = &block.terminator {
            terminator.read_locals(|local| count(&mut read, local));
            if let Some(dest) = terminator.defs() {
                let source = if let Terminator::Call {
                    callee: Callee::Op(value, _),
                    ..
                } = terminator
                {
                    source_of(dest, value)
                } else {
                    None
                };
                given.entry(dest).or_default().push(source);
            }
        }
        block.values().for_each(|value| {
            if let Rvalue::Use(operand) | Rvalue::UnknownCast { value: operand, .. } = value
                && let Operand::Move(Place::Local(local)) = operand
            {
                count(&mut moved, *local);
            }
        });
        if let Some(Terminator::Return(Operand::Move(Place::Local(local)))) = &block.terminator {
            count(&mut moved, *local);
        }
    }
    let mut fresh: HashSet<_> = given
        .keys()
        .copied()
        .filter(|local| read.get(local) == moved.get(local))
        .collect();
    loop {
        let kept: HashSet<_> = fresh
            .iter()
            .copied()
            .filter(|local| {
                given.get(local).is_some_and(|sources| {
                    sources.iter().all(|source| {
                        source.is_some_and(|from| from == *local || fresh.contains(&from))
                    })
                })
            })
            .collect();
        if kept.len() == fresh.len() {
            return kept;
        }
        fresh = kept;
    }
}

/// Where the value that `value` gives `dest` was before: `dest` itself for one that is
/// made here.
const fn source_of(dest: LocalId, value: &Rvalue) -> Option<LocalId> {
    if let Rvalue::Use(Operand::Move(Place::Local(from))) = value {
        Some(*from)
    } else if matches!(value, Rvalue::JsonParse { .. }) {
        Some(dest)
    } else {
        None
    }
}
