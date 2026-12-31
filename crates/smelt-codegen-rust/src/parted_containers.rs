//! Containers that one place of the program has at another type than the next.
//!
//! ```text
//! def put(names: list[str]) -> None:     # `names` keeps the members of `Color`
//!     names.append(Color.RED)
//! ```
//!
//! A `list[str]` that the program looks into has the type `list[str | Color]`, and so
//! has every place the same list goes to: the list is shared. Where one of the places is
//! left out, the list is converted on its way, and what is put in the new one is not in
//! the first. The Python frontend finds the places from the source, before it knows the
//! types, so what it finds is checked here: [`parted_classes`] names the classes that a
//! container has on one side of a flow only. The frontend then leaves those out of every
//! container, as if nothing asked for them.

use std::collections::{BTreeSet, HashMap, HashSet};

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::int_bools::operand_ty;
use smelt_mir::{BasicBlock, Callee, LocalId, Mir, MirBody, Operand, Rvalue, Terminator};

use crate::classify::{SlotOwner, called_instance, for_each_operand_flow, strip_optionals};
use crate::place_types::owner_ty;
use crate::structural_views::record_type_params;

/// The classes of `kept` that some container of `mir` has in its items at one end of a
/// flow and not at the other. `int` stands for the numbers a `float` keeps.
///
/// What goes into an `Any` may come out of any other, so a container that is put in one
/// flows to every type that one is read at.
#[must_use]
pub fn parted_classes(mir: &Mir, kept: &BTreeSet<String>) -> BTreeSet<String> {
    let mut flows = Flows::default();
    let functions = mir.functions.iter();
    let of_functions = functions.map(|each| (each.as_mir_body(), each.return_ty));
    let closures = mir.closures.iter();
    let of_closures = closures.map(|each| (each.as_mir_body(), each.return_ty));
    for (body, return_ty) in of_functions.chain(of_closures) {
        flows.read(mir, body, return_ty);
    }
    // Whatever the class, only what is shared can be parted.
    let is_shared = |ty: &TypeId| is_shared(mir, *ty);
    let shared = |types: &HashSet<TypeId>| -> Vec<TypeId> {
        types.iter().copied().filter(is_shared).collect()
    };
    let read = shared(&flows.read_from_any);
    let given = shared(&flows.given_to_any).into_iter();
    let through_any = given.flat_map(|source| read.iter().map(move |target| (source, *target)));
    let direct = flows.direct.iter().copied();
    let whole: HashSet<_> = through_any.chain(direct).collect();
    let single = whole
        .into_iter()
        .flat_map(|(source, slot)| arm_pairs(mir, source, slot));
    let ends: HashSet<_> = single
        .filter(|(source, slot)| is_shared(source) && is_shared(slot))
        .collect();
    let answers = flows.results.iter().filter_map(|(operands, slot)| {
        let wanted = strip_optionals(mir, *slot);
        let held = parts_of(mir, operands);
        let is_new = has_part(mir, wanted, &is_container) && !held.contains(&wanted);
        is_new.then_some((held, wanted))
    });
    let results: Vec<_> = answers.collect();
    let parts = |class: &&String| {
        let kind = Kept { mir, class };
        let mut each = ends.iter();
        let mut answered = results.iter();
        each.any(|(source, slot)| kind.is_parted(*source, *slot))
            || answered.any(|(from, to)| from.iter().any(|part| kind.is_parted(*part, *to)))
    };
    kept.iter().filter(parts).cloned().collect()
}

/// Where the values of a program go, by their types.
#[derive(Default)]
struct Flows {
    /// The type of a value, and that of a place it goes to.
    direct: HashSet<(TypeId, TypeId)>,
    /// The types of the values that go into an `Any`.
    given_to_any: HashSet<TypeId>,
    /// The types that an `Any` is read at.
    read_from_any: HashSet<TypeId>,
    /// The types of what each operation is given, and that of the place its result goes
    /// to: `names, n = pair`.
    results: HashSet<(Vec<TypeId>, TypeId)>,
}

impl Flows {
    /// Add those of `body`, which answers a `return_ty`.
    fn read(&mut self, mir: &Mir, body: MirBody<'_>, return_ty: TypeId) {
        let values = || body.blocks.iter().flat_map(BasicBlock::values);
        let read_once = body.view().single_use_temps();
        let new = new_containers(body, &read_once);
        let places = Places { mir, body, new };
        // Where an `Any` is there for one read, what goes in comes out at that type.
        let mut converted = HashMap::new();
        for value in values() {
            if let Rvalue::PyValueRead {
                value: any, target, ..
            } = value
            {
                match any.local().filter(|local| read_once.contains(local)) {
                    Some(local) => drop(converted.insert(local, *target)),
                    None => drop(self.read_from_any.insert(*target)),
                }
            }
        }
        let copied: Vec<&Operand> = values().flat_map(copied).collect();
        let program = (body.locals, body.blocks);
        for_each_operand_flow(mir, program, return_ty, true, |operand, slot, owner| {
            let target = if let SlotOwner::Local(dest) = owner {
                converted.remove(&dest)
            } else {
                None
            };
            let declared = target.unwrap_or(slot);
            let instance = if let SlotOwner::Instance(ty) = owner {
                Some(ty)
            } else {
                None
            };
            for place in types_at(mir, instance, declared) {
                if copied.iter().any(|other| std::ptr::eq(*other, operand)) {
                    self.items(&places, operand, place);
                } else {
                    self.value(&places, operand, place);
                }
            }
        });
        for block in body.blocks {
            let assigned = block.statements.iter();
            let ops = assigned.filter_map(|each| Some((each.value()?, each.assigned_local()?)));
            for (value, dest) in ops {
                self.result(&places, value, dest);
            }
            if let Some(Terminator::Call {
                callee, args, dest, ..
            }) = &block.terminator
            {
                self.answer(&places, callee, args, *dest);
            }
        }
        // The others are filled from a variable of the module or by a call.
        self.read_from_any.extend(converted.into_values());
    }

    /// What `callee` answers goes to `dest`.
    fn answer(&mut self, places: &Places<'_>, callee: &Callee, args: &[Operand], dest: LocalId) {
        match callee {
            Callee::Static(id, _) => {
                let mir = places.mir;
                let place = places.body.local_decl(dest).map(|decl| decl.ty);
                if let (Some(function), Some(slot)) = (mir.function(*id), place) {
                    let instance = called_instance(mir, places.body.locals, *id, args, dest);
                    let answers = types_at(mir, instance, function.return_ty).into_iter();
                    self.direct.extend(answers.map(|ty| (ty, slot)));
                }
            }
            Callee::Op(value, _) => self.result(places, value, dest),
            Callee::Indirect(function) => {
                if let Some(slot) = places.body.local_decl(dest) {
                    self.results.insert((places.types_of(function), slot.ty));
                }
            }
            Callee::Builtin(_) | Callee::BaseInit(_) => {}
        }
    }

    /// The result of `value` goes to `dest`: maybe a container that one of the operands
    /// has in it. That of a container just made is made at the type of its place, and a
    /// value that is only moved is no result: [`Self::value`] follows both.
    fn result(&mut self, places: &Places<'_>, value: &Rvalue, dest: LocalId) {
        let is_followed = matches!(value, Rvalue::Use(_) | Rvalue::PyValueRead { .. });
        let Some(slot) = places.body.local_decl(dest).filter(|_| !is_followed) else {
            return;
        };
        if makes_container(value) {
            return;
        }
        let mut given = Vec::new();
        value.reads(|operand| given.extend(places.types_of(operand)));
        // The list that `map` answers is new, so only what its items hold is not.
        if matches!(value, Rvalue::ListCallback { .. }) {
            let held = places.mir.types.get(strip_optionals(places.mir, slot.ty));
            let items = held.into_iter().flat_map(Type::children);
            self.results.extend(items.map(|item| (given.clone(), item)));
        } else {
            self.results.insert((given, slot.ty));
        }
    }

    /// `operand` goes to a place of the type `slot`. Nothing else has a container that
    /// was just made, so it may as well be made at that type: only its items count.
    fn value(&mut self, places: &Places<'_>, operand: &Operand, slot: TypeId) {
        let mir = places.mir;
        let held = strip_optionals(mir, slot);
        let made = operand.local().and_then(|local| places.new.get(&local));
        match (made, mir.types.get(held)) {
            (_, Some(Type::PyValue)) => {
                self.given_to_any.extend(places.types_of(operand));
            }
            (Some(Rvalue::List(items)), Some(&Type::List(item)))
            | (Some(Rvalue::Set(items)), Some(&Type::Set(item))) => {
                for each in items {
                    self.value(places, each, item);
                }
            }
            (Some(Rvalue::Dict(entries)), Some(&Type::Dict(key, item))) => {
                for (name, each) in entries {
                    self.value(places, name, key);
                    self.value(places, each, item);
                }
            }
            (Some(Rvalue::ListConcat { left, right }), Some(Type::List(_))) => {
                self.items(places, left, held);
                self.items(places, right, held);
            }
            (Some(Rvalue::ListCopy { list }), Some(Type::List(_))) => {
                self.items(places, list, held);
            }
            _ => {
                for source in places.types_of(operand) {
                    let given = strip_optionals(mir, source);
                    if mir.types.get(given) == Some(&Type::PyValue) {
                        self.read_from_any.insert(slot);
                    } else {
                        self.direct.insert((source, slot));
                    }
                }
            }
        }
    }

    /// The items of the container `operand` go to one of the type `slot`.
    fn items(&mut self, places: &Places<'_>, operand: &Operand, slot: TypeId) {
        let is_new = |local| places.new.contains_key(&local);
        if operand.local().is_some_and(is_new) {
            return self.value(places, operand, slot);
        }
        let held = |ty| places.mir.types.get(strip_optionals(places.mir, ty));
        for source in places.types_of(operand) {
            if let (Some(from), Some(to)) = (held(source), held(slot)) {
                self.direct.extend(from.children().zip(to.children()));
            }
        }
    }
}

/// What is known of the body whose values are followed.
struct Places<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// The body.
    body: MirBody<'mir>,
    /// See [`new_containers`].
    new: HashMap<LocalId, &'mir Rvalue>,
}

impl Places<'_> {
    /// The type of what `operand` reads: that of a field is the one it has in the
    /// instance it is read from.
    fn types_of(&self, operand: &Operand) -> Vec<TypeId> {
        let place = operand.place();
        let instance = place.and_then(|read| owner_ty(self.mir, self.body.locals, read));
        let declared = operand_ty(self.mir, self.body, operand);
        declared.map_or_else(Vec::new, |ty| types_at(self.mir, instance, ty))
    }
}

/// What the type `declared`, written in the class of `instance` or in one that it
/// inherits from, is for that instance: the `list[T]` of a `Box[str]` is a `list[str]`.
/// Two of these classes may each have a `T`, so there is one answer for each.
fn types_at(mir: &Mir, instance: Option<TypeId>, declared: TypeId) -> Vec<TypeId> {
    let around = instance.map_or_else(Vec::new, |ty| lineage(mir, ty));
    let answers = around
        .iter()
        .filter_map(|class| at_arguments(mir, declared, *class));
    let found: HashSet<TypeId> = answers.filter(|ty| *ty != declared).collect();
    if found.is_empty() {
        vec![declared]
    } else {
        found.into_iter().collect()
    }
}

/// The class or interface type `ty` and those it inherits from, each at the arguments
/// that `ty` gives it.
fn lineage(mir: &Mir, ty: TypeId) -> Vec<TypeId> {
    let mut found = Vec::new();
    let mut pending = vec![strip_optionals(mir, ty)];
    while let Some(class) = pending.pop() {
        if found.contains(&class) {
            continue;
        }
        found.push(class);
        let Some(Type::Class { name, .. }) = mir.types.get(class) else {
            continue;
        };
        let bases = mir.class_named(*name).into_iter().flat_map(|known| {
            let first = known.base.map(|base| (base, known.base_args.clone()));
            // The MIR says no arguments for these: the frontend refuses a generic one.
            debug_assert!(
                known
                    .extra_bases
                    .iter()
                    .all(|base| record_type_params(mir, *base).is_empty()),
                "a base after the first has type parameters, whose arguments are not known here"
            );
            let extra = known.extra_bases.iter().map(|base| (*base, Vec::new()));
            first.into_iter().chain(extra)
        });
        let extended = mir.interface_named(*name).into_iter().flat_map(|known| {
            let each = known.extends.iter();
            each.map(|heritage| (heritage.parent, heritage.args.clone()))
        });
        for (base, args) in bases.chain(extended) {
            let written = mir.types.intern_late(Type::Class { name: base, args });
            let inherited = at_arguments(mir, written, class).unwrap_or(written);
            pending.push(inherited);
        }
    }
    found
}

/// `declared` with the type parameters of the class type `instance` replaced by its
/// arguments.
fn at_arguments(mir: &Mir, declared: TypeId, instance: TypeId) -> Option<TypeId> {
    let Some(Type::Class { name, args }) = mir.types.get(instance) else {
        return None;
    };
    let params = record_type_params(mir, *name).into_iter();
    let given: HashMap<Symbol, TypeId> = params.zip(args.iter().copied()).collect();
    (!given.is_empty()).then(|| replaced(mir, declared, &given))
}

/// `ty` with each type parameter in it that `given` has replaced.
fn replaced(mir: &Mir, ty: TypeId, given: &HashMap<Symbol, TypeId>) -> TypeId {
    let Some(kind) = mir.types.get(ty) else {
        return ty;
    };
    if let Type::TypeParam { name } = kind {
        return given.get(name).copied().unwrap_or(ty);
    }
    let rewritten = kind.try_map_children(|part| Some(replaced(mir, part, given)));
    let changed = rewritten.filter(|made| made != kind);
    changed.map_or(ty, |made| mir.types.intern_late(made))
}

/// The variables of `body` that hold a container just made and are among those
/// `read_once`, with what makes it.
fn new_containers<'mir>(
    body: MirBody<'mir>,
    read_once: &HashSet<LocalId>,
) -> HashMap<LocalId, &'mir Rvalue> {
    let statements = body.blocks.iter().flat_map(|block| &block.statements);
    let made =
        statements.filter_map(|statement| Some((statement.assigned_local()?, statement.value()?)));
    made.filter(|(local, value)| read_once.contains(local) && makes_container(value))
        .collect()
}

/// Whether `value` is a container that is made there.
const fn makes_container(value: &Rvalue) -> bool {
    matches!(
        value,
        Rvalue::List(_)
            | Rvalue::Set(_)
            | Rvalue::Dict(_)
            | Rvalue::ListConcat { .. }
            | Rvalue::ListCopy { .. }
    )
}

/// The containers that `value` copies the items of.
fn copied(value: &Rvalue) -> Vec<&Operand> {
    if let Rvalue::ListConcat { left, right } = value {
        vec![left, right]
    } else if let Rvalue::ListExtend { other, .. }
    | Rvalue::SetUpdate { other, .. }
    | Rvalue::DictUpdate { other, .. } = value
    {
        vec![other]
    } else if let Rvalue::ListUnshift { items, .. } | Rvalue::ListSplice { items, .. } = value {
        let spread = items.iter().filter(|item| item.spread);
        spread.map(|item| &item.value).collect()
    } else {
        Vec::new()
    }
}

/// One class whose instances some containers keep.
#[derive(Clone, Copy)]
struct Kept<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// The class.
    class: &'mir str,
}

impl Kept<'_> {
    /// Whether a container in a value of type `source` keeps the class and the same one
    /// does not as a `slot`, or the other way round. A text or a number is a value of its
    /// own at each place, so it does not matter which of them keep it.
    fn is_parted(self, source: TypeId, slot: TypeId) -> bool {
        let [from, to] = [source, slot].map(|ty| strip_optionals(self.mir, ty));
        if from == to {
            return false;
        }
        let types = &self.mir.types;
        let (Some(given), Some(held)) = (types.get(from), types.get(to)) else {
            return false;
        };
        match (given, held) {
            (Type::Union(arms), _) => arms.iter().any(|arm| self.is_parted(*arm, to)),
            (_, Type::Union(arms)) => {
                !arms.contains(&from) && arms.iter().any(|arm| self.is_parted(from, *arm))
            }
            (Type::List(_), Type::List(_))
            | (Type::Set(_), Type::Set(_))
            | (Type::Dict(..), Type::Dict(..)) => self.differs(from, to),
            // An instance of a class goes to a place for one that it inherits from.
            (Type::Class { .. }, Type::Class { .. }) => {
                let above = lineage(self.mir, from).into_iter().map(|class| (class, to));
                let below = lineage(self.mir, to).into_iter().map(|class| (class, from));
                let mut both = above.chain(below);
                both.any(|(class, other)| {
                    self.is_same_kind(class, other) && self.differs(class, other)
                })
            }
            // These cannot change, but what they hold can.
            (Type::Tuple(_), Type::Tuple(_)) | (Type::Function(_), Type::Function(_)) => {
                let mut parts = given.children().zip(held.children());
                parts.any(|(part, place)| self.is_parted(part, place))
            }
            // One takes its items from the other: `iter(rows)`.
            _ => {
                let shared = |ty: &TypeId| is_shared(self.mir, *ty);
                let places: Vec<TypeId> = held.children().filter(shared).collect();
                let mut parts = given.children().filter(shared);
                parts.any(|part| places.iter().any(|place| self.is_parted(part, *place)))
            }
        }
    }

    /// Whether two types are both lists, or of one class, whatever they are made of.
    fn is_same_kind(self, one: TypeId, other: TypeId) -> bool {
        let (Some(from), Some(to)) = (self.mir.types.get(one), self.mir.types.get(other)) else {
            return false;
        };
        if let (Type::Class { name, .. }, Type::Class { name: known, .. }) = (from, to) {
            name == known
        } else {
            std::mem::discriminant(from) == std::mem::discriminant(to)
        }
    }

    /// Whether at one place of two types of a container one has the class and the other
    /// only the type it is made of.
    fn differs(self, one: TypeId, other: TypeId) -> bool {
        if one == other {
            return false;
        }
        let of_int = self.class == "int";
        let base = if of_int { Type::Float } else { Type::PyStr };
        let is_class = |ty: &Type| {
            matches!(ty, Type::PyInt if of_int)
                || matches!(ty, Type::Class { name, .. } if self.mir.symbols.get(*name) == Some(self.class))
        };
        let (first, second) = (arms_of(self.mir, one), arms_of(self.mir, other));
        let has = |arms: &[TypeId], is_wanted: &dyn Fn(&Type) -> bool| {
            let mut found = arms.iter().filter_map(|arm| self.mir.types.get(*arm));
            found.any(is_wanted)
        };
        let is_base = |ty: &Type| *ty == base;
        let is_one_sided = has(&first, &is_class) != has(&second, &is_class);
        if is_one_sided && has(&first, &is_base) && has(&second, &is_base) {
            return true;
        }
        let mut pairs = first
            .iter()
            .flat_map(|from| second.iter().map(move |to| (*from, *to)));
        pairs.any(|(from, to)| self.is_same_kind(from, to) && self.differs_within(from, to))
    }

    /// [`Self::differs`] for the types that two of one kind are made of.
    fn differs_within(self, one: TypeId, other: TypeId) -> bool {
        let parts = |ty| self.mir.types.get(ty).into_iter().flat_map(Type::children);
        let mut both = parts(one).zip(parts(other));
        both.any(|(from, to)| self.differs(from, to))
    }
}

/// The types that a value may have as a `source`, each with those a `slot` may hold it
/// at: none for one that the slot has as it is.
fn arm_pairs(mir: &Mir, source: TypeId, slot: TypeId) -> Vec<(TypeId, TypeId)> {
    let [from, to] = [source, slot].map(|ty| arms_of(mir, ty));
    let moved = from.iter().filter(|arm| !to.contains(arm));
    let pairs = moved.flat_map(|arm| to.iter().map(move |other| (*arm, *other)));
    pairs.collect()
}

/// The types that a value of the type `ty` may have.
fn arms_of(mir: &Mir, ty: TypeId) -> Vec<TypeId> {
    let held = strip_optionals(mir, ty);
    if let Some(Type::Union(arms)) = mir.types.get(held) {
        arms.iter().flat_map(|arm| arms_of(mir, *arm)).collect()
    } else {
        vec![held]
    }
}

/// Whether `ty` has a part that is one object at each place it goes to and that may keep
/// a class: a container, or an instance of a class that has or inherits type arguments.
fn is_shared(mir: &Mir, ty: TypeId) -> bool {
    has_part(mir, ty, &|part| {
        let may_inherit = |name: &Symbol| {
            mir.class_named(*name)
                .is_some_and(|class| class.base.is_some())
                || mir
                    .interface_named(*name)
                    .is_some_and(|known| !known.extends.is_empty())
        };
        is_container(part)
            || matches!(part, Type::Class { name, args } if !args.is_empty() || may_inherit(name))
    })
}

/// Whether `ty` is a container that can change.
const fn is_container(ty: &Type) -> bool {
    matches!(ty, Type::List(_) | Type::Set(_) | Type::Dict(..))
}

/// Whether `ty` is, or is made of, a type that `is_wanted`. The types that `ty` is
/// written with are a tree: a class says its arguments, not its fields.
fn has_part(mir: &Mir, ty: TypeId, is_wanted: &dyn Fn(&Type) -> bool) -> bool {
    let Some(found) = mir.types.get(ty) else {
        return false;
    };
    is_wanted(found) || found.children().any(|part| has_part(mir, part, is_wanted))
}

/// The types `given` and all that they are made of.
fn parts_of(mir: &Mir, given: &[TypeId]) -> HashSet<TypeId> {
    let mut parts = HashSet::new();
    let mut pending = given.to_vec();
    while let Some(part) = pending.pop() {
        if parts.insert(part) {
            let held = mir.types.get(part).into_iter();
            pending.extend(held.flat_map(Type::children));
        }
    }
    parts
}
