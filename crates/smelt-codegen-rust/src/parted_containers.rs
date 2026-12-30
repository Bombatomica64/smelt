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

use smelt_hir::{Type, TypeId};
use smelt_mir::int_bools::operand_ty;
use smelt_mir::{BasicBlock, LocalId, Mir, MirBody, Operand, Rvalue};

use crate::classify::{SlotOwner, for_each_operand_flow, strip_optionals};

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
    let read = &flows.read_from_any;
    let given = flows.given_to_any.iter();
    let through_any = given.flat_map(|source| read.iter().map(|target| (*source, *target)));
    let ends: HashSet<_> = through_any.chain(flows.direct.iter().copied()).collect();
    let parts = |class: &&String| {
        let kind = Kept { mir, class };
        let mut each = ends.iter();
        each.any(|(source, slot)| kind.is_parted(*source, *slot))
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
            let place = target.unwrap_or(slot);
            if copied.iter().any(|other| std::ptr::eq(*other, operand)) {
                self.items(&places, operand, place);
            } else {
                self.value(&places, operand, place);
            }
        });
        // The others are filled from a variable of the module or by a call.
        self.read_from_any.extend(converted.into_values());
    }

    /// `operand` goes to a place of the type `slot`. Nothing else has a container that
    /// was just made, so it may as well be made at that type: only its items count.
    fn value(&mut self, places: &Places<'_>, operand: &Operand, slot: TypeId) {
        let mir = places.mir;
        let held = strip_optionals(mir, slot);
        let made = operand.local().and_then(|local| places.new.get(&local));
        match (made, mir.types.get(held)) {
            (_, Some(Type::PyValue)) => {
                let given = operand_ty(mir, places.body, operand);
                self.given_to_any.extend(given);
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
                let Some(source) = operand_ty(mir, places.body, operand) else {
                    return;
                };
                let given = strip_optionals(mir, source);
                if mir.types.get(given) == Some(&Type::PyValue) {
                    self.read_from_any.insert(slot);
                } else {
                    self.direct.insert((source, slot));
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
        let types = &places.mir.types;
        let source = operand_ty(places.mir, places.body, operand);
        let sides = [source, Some(slot)].map(|ty| types.get(strip_optionals(places.mir, ty?)));
        if let [Some(from), Some(to)] = sides {
            self.direct.extend(from.children().zip(to.children()));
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

/// The variables of `body` that hold a container just made and are among those
/// `read_once`, with what makes it.
fn new_containers<'mir>(
    body: MirBody<'mir>,
    read_once: &HashSet<LocalId>,
) -> HashMap<LocalId, &'mir Rvalue> {
    let statements = body.blocks.iter().flat_map(|block| &block.statements);
    let made =
        statements.filter_map(|statement| Some((statement.assigned_local()?, statement.value()?)));
    let makes_one = |value: &Rvalue| {
        matches!(
            value,
            Rvalue::List(_)
                | Rvalue::Set(_)
                | Rvalue::Dict(_)
                | Rvalue::ListConcat { .. }
                | Rvalue::ListCopy { .. }
        )
    };
    made.filter(|(local, value)| read_once.contains(local) && makes_one(value))
        .collect()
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
            (Type::Class { name, .. }, Type::Class { name: other, .. }) if name == other => {
                self.differs(from, to)
            }
            // These cannot change, but what they hold can.
            (Type::Tuple(_), Type::Tuple(_)) | (Type::Function(_), Type::Function(_)) => {
                let mut parts = given.children().zip(held.children());
                parts.any(|(part, place)| self.is_parted(part, place))
            }
            // One takes its items from the other: `iter(rows)`.
            _ => given.children().any(|part| {
                let part_goes_on = |place| self.is_parted(part, place);
                self.has_container(part) && held.children().any(part_goes_on)
            }),
        }
    }

    /// Whether `ty` is, or is made of, a container that can change.
    fn has_container(self, ty: TypeId) -> bool {
        self.has_part(ty, &|part| {
            matches!(part, Type::List(_) | Type::Set(_) | Type::Dict(..))
        })
    }

    /// Whether one of two types of a container has the class and the other only the type
    /// it is made of.
    fn differs(self, one: TypeId, other: TypeId) -> bool {
        let of_int = self.class == "int";
        let is_class = |ty: &Type| {
            matches!(ty, Type::PyInt if of_int)
                || matches!(ty, Type::Class { name, .. } if self.mir.symbols.get(*name) == Some(self.class))
        };
        let is_base =
            |ty: &Type| matches!(ty, Type::Float if of_int) || matches!(ty, Type::PyStr if !of_int);
        let has = |ty| self.has_part(ty, &is_class);
        let has_base = |ty| self.has_part(ty, &is_base);
        has(one) != has(other) && has_base(one) && has_base(other)
    }

    /// Whether `ty` is, or is made of, a type that `is_wanted`. The types that `ty` is
    /// written with are a tree: a class says its arguments, not its fields.
    fn has_part(self, ty: TypeId, is_wanted: &dyn Fn(&Type) -> bool) -> bool {
        let Some(found) = self.mir.types.get(ty) else {
            return false;
        };
        is_wanted(found) || found.children().any(|part| self.has_part(part, is_wanted))
    }
}
