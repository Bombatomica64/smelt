//! Which generated enum stores an instance of a generic union.
//!
//! `interface Cell<T> { held: Leaf<T> | Node<T> }` declares the field of its
//! struct as a generic enum, `SmeltUnionN<T>`. The checker's type of the field
//! of a `Cell<number>` is another union, `Leaf<number> | Node<number>`, with no
//! parameter left in it. The two are one Rust type, `SmeltUnionN<f64>`, as they
//! are for a hand-written `enum Held<T>`: an enum of its own for the instance is
//! a type no `Cell<f64>` can hold. A recursive generic alias (`type E<T> = { k:
//! "n"; v: T } | { k: "g"; o: E<T> }`) reaches one through its own field.
//!
//! The rule, stated once: a union that is some generic declaration's field
//! union at type arguments is that union's enum at those arguments. When several
//! declarations have such a union (`Leaf<A> | Node<A>` in one, `Leaf<A> |
//! Node<B>` in another, `Box<T> | string` beside `T | string`), the most general
//! is the enum of them all: one with a bare parameter as an arm before one
//! without, then the one with the most parameters, then the first of the type
//! table. Where neither of two is an instance of the other (`Box<T> | string`
//! beside `T | Box<number>`, which `Box<number> | string` both is), a union that
//! has an enum without this rule goes first.
//!
//! The arms of a union stand in the order of the type table, which is another
//! one for the instance than for the declaration. An instance therefore lists
//! its arms in the order the enum declares them ([`UnionInstance::arms`]).
//!
//! # Which declared unions have an enum
//!
//! A record is generic in Rust over its own parameters, so a union that mentions
//! them can be an enum over them, provided the field is one type: at every
//! instance of the record in the program, the instance's union is the declared
//! one at the instance's arguments. It is not when the argument dissolves in the
//! union (`T | string` at `number | boolean`, at `string` or at `unknown`), or
//! when the arguments cannot be told from the union alone (`A | B`). Nor is it
//! when an element of the union may be missing where the enum has no arm for
//! `undefined` ([`without_missing_value`]). Such a union stays erased for the
//! whole program ([`FieldUnions::settle`]).

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal module: `pub(crate)` states the visibility the items really have"
)]

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{FuncId, Mir};

use crate::missing_elements::MissingElements;

/// The unions the fields of generic declarations are declared with.
#[derive(Debug, Default)]
pub(crate) struct FieldUnions {
    /// Those with an enum, by the shape their instances share, the most general
    /// first.
    by_shape: HashMap<Shape, Vec<Declared>>,
}

/// One declared union.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Declared {
    /// The union.
    ty: TypeId,
    /// Whether one of its arms is a bare type parameter.
    bare: bool,
    /// How many type parameters it mentions.
    params: usize,
    /// Whether its arms give it an enum without a field to store it for.
    own_enum: bool,
}

/// A union as the instance of a generic one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UnionInstance {
    /// The union whose enum stores it.
    pub(crate) generic: TypeId,
    /// Its arms, in the order that enum declares them.
    pub(crate) arms: Vec<TypeId>,
    /// The type each parameter of `generic` stands for.
    arguments: HashMap<Symbol, TypeId>,
}

impl UnionInstance {
    /// The type the parameter `name` of the generic union stands for.
    pub(crate) fn argument(&self, name: Symbol) -> Option<TypeId> {
        self.arguments.get(&name).copied()
    }

    /// Each parameter of the generic union with the type it stands for.
    pub(crate) fn arguments(&self) -> impl Iterator<Item = (Symbol, TypeId)> {
        self.arguments.iter().map(|(name, ty)| (*name, *ty))
    }
}

/// What a union and its instances have in common: the kinds of the arms that
/// are no bare parameter, in no order, and whether one more arm is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Shape {
    /// The kinds ([`arm_kind`]), sorted.
    arms: Vec<u64>,
    /// Whether another arm stands for a bare parameter.
    bare: bool,
}

impl Shape {
    /// The shape of `arms`, in which the ones `is_bare` names are parameters;
    /// `None` when there are several of those.
    fn of(mir: &Mir, arms: &[TypeId], is_bare: impl Fn(usize) -> bool) -> Option<Self> {
        let mut kinds: Vec<u64> = arms
            .iter()
            .enumerate()
            .filter(|(index, _)| !is_bare(*index))
            .map(|(_, arm)| arm_kind(mir, *arm))
            .collect();
        kinds.sort_unstable();
        match arms.len().checked_sub(kinds.len()) {
            Some(0) => Some(Self {
                arms: kinds,
                bare: false,
            }),
            Some(1) => Some(Self {
                arms: kinds,
                bare: true,
            }),
            _ => None,
        }
    }
}

/// The record a type names, or else its constructor (list, dictionary, text):
/// what an arm and the same arm of an instance have in common.
fn arm_kind(mir: &Mir, arm: TypeId) -> u64 {
    let mut hasher = DefaultHasher::new();
    match mir.types.get(arm) {
        Some(Type::Class { name, .. }) => name.hash(&mut hasher),
        Some(kind) => std::mem::discriminant(kind).hash(&mut hasher),
        None => {}
    }
    hasher.finish()
}

/// Whether `ty` is a bare type parameter.
fn is_param(mir: &Mir, ty: TypeId) -> bool {
    matches!(mir.types.get(ty), Some(Type::TypeParam { .. }))
}

impl FieldUnions {
    /// The field unions of `mir`'s generic classes and interfaces. `is_generic`
    /// answers which type parameters are Rust generics wherever they are named.
    /// `missing` tells which elements the program may read or leave where there
    /// are none.
    pub(crate) fn of(
        mir: &Mir,
        is_generic: &dyn Fn(Symbol) -> bool,
        missing: &MissingElements,
    ) -> Self {
        let mut unions = Self::default();
        let mut seen = HashSet::new();
        let records = RecordUnions::of(mir);
        for (_, own, found) in &records.unions {
            for ty in found {
                if seen.insert(*ty) {
                    unions.add(
                        mir,
                        *ty,
                        &|name| own.contains(&name) || is_generic(name),
                        is_generic,
                    );
                }
            }
        }
        for same_shape in unions.by_shape.values_mut() {
            same_shape.sort_by_key(|declared| {
                (
                    !declared.bare,
                    std::cmp::Reverse(declared.params),
                    declared.ty.0,
                )
            });
        }
        unions.settle(
            mir,
            &records,
            &without_missing_value(mir, is_generic, missing),
        );
        unions
    }

    /// Add the declared union `ty` when its arms all have a Rust type.
    /// `always_generic` answers for the type parameters outside its record.
    fn add(
        &mut self,
        mir: &Mir,
        ty: TypeId,
        is_generic: &dyn Fn(Symbol) -> bool,
        always_generic: &dyn Fn(Symbol) -> bool,
    ) {
        let Some(Type::Union(arms)) = mir.types.get(ty) else {
            return;
        };
        let mut params = HashSet::new();
        collect_params(mir, ty, &mut params);
        if params.is_empty() || !crate::union_storage::union_is_concrete(mir, ty, is_generic) {
            return;
        }
        let bare = |index: usize| arms.get(index).is_some_and(|arm| is_param(mir, *arm));
        if let Some(shape) = Shape::of(mir, arms, bare) {
            self.by_shape
                .entry(shape.clone())
                .or_default()
                .push(Declared {
                    ty,
                    bare: shape.bare,
                    params: params.len(),
                    own_enum: crate::union_storage::union_is_concrete(mir, ty, always_generic),
                });
        }
    }

    /// Take out every union that some instance of its record is not an instance
    /// of. Taking one out can give the instances of another one its own enum, so
    /// this repeats until nothing changes; each round takes one out at least.
    /// The enum of a union of `valueless` goes too ([`without_missing_value`]).
    fn settle(&mut self, mir: &Mir, records: &RecordUnions, valueless: &[TypeId]) {
        loop {
            let mut refused: HashSet<TypeId> = valueless
                .iter()
                .filter_map(|ty| Some(self.instance(mir, *ty)?.generic))
                .collect();
            for (record, _, found) in &records.unions {
                for (arguments, declared) in records
                    .instances
                    .get(record)
                    .into_iter()
                    .flatten()
                    .flat_map(|arguments| found.iter().map(move |ty| (arguments, *ty)))
                {
                    let Some(own) = self.instance(mir, declared) else {
                        continue;
                    };
                    if !self.is_stored_alike(mir, declared, &own, arguments) {
                        refused.insert(own.generic);
                    }
                }
            }
            if refused.is_empty() {
                return;
            }
            for same_shape in self.by_shape.values_mut() {
                same_shape.retain(|declared| !refused.contains(&declared.ty));
            }
        }
    }

    /// Whether the union `declared`, stored as `own`, is at `arguments` stored
    /// in the same enum at the same arguments.
    fn is_stored_alike(
        &self,
        mir: &Mir,
        declared: TypeId,
        own: &UnionInstance,
        arguments: &HashMap<Symbol, TypeId>,
    ) -> bool {
        let Some(Type::Union(arms)) = mir.types.get(declared) else {
            return true;
        };
        let mut held = Vec::with_capacity(arms.len());
        for declared_arm in arms {
            // A type the program never names is no slot's type.
            let Some(arm) = substitute(mir, *declared_arm, arguments) else {
                return true;
            };
            // It dissolves in the union, or meets another arm.
            let dissolves = matches!(
                mir.types.get(arm),
                Some(
                    Type::Union(_)
                        | Type::Optional(..)
                        | Type::None(_)
                        | Type::Unknown
                        | Type::Never
                ) | None
            );
            if dissolves || held.contains(&arm) {
                return false;
            }
            held.push(arm);
        }
        held.sort_unstable_by_key(|arm| arm.0);
        let Some(instance) = mir.types.lookup(&Type::Union(held)) else {
            return true;
        };
        self.instance(mir, instance).is_some_and(|found| {
            found.generic == own.generic
                && own.arguments.iter().all(|(name, bound)| {
                    substitute(mir, *bound, arguments)
                        .is_none_or(|own_bound| found.argument(*name) == Some(own_bound))
                })
        })
    }

    /// The declared union whose enum stores `ty`, with the arms and arguments
    /// `ty` has there: `ty` itself when it is the most general one.
    pub(crate) fn instance(&self, mir: &Mir, ty: TypeId) -> Option<UnionInstance> {
        let Some(Type::Union(arms)) = mir.types.get(ty) else {
            return None;
        };
        if self.by_shape.is_empty() {
            return None;
        }
        let mut found: Vec<Declared> = (0..arms.len())
            .map(Some)
            .chain([None])
            .filter_map(|bare| Shape::of(mir, arms, |index| Some(index) == bare))
            .filter_map(|shape| self.by_shape.get(&shape))
            .flatten()
            .copied()
            .collect();
        found.sort_by_key(|declared| {
            (
                !declared.bare,
                std::cmp::Reverse(declared.params),
                declared.ty.0,
            )
        });
        found.dedup();
        let bound = |declared: &Declared| {
            let mut arguments = HashMap::new();
            let bound_arms = binds_arms(mir, declared.ty, ty, &mut arguments)?;
            Some(UnionInstance {
                generic: declared.ty,
                arms: bound_arms,
                arguments,
            })
        };
        let first = found.iter().find(|declared| bound(declared).is_some())?;
        // A union with an enum anyway that is no instance of the first one keeps
        // the types both could hold.
        let kept = found.iter().find(|declared| {
            declared.own_enum
                && !first.own_enum
                && bound(declared).is_some()
                && binds_arms(mir, first.ty, declared.ty, &mut HashMap::new()).is_none()
        });
        bound(kept.unwrap_or(first))
    }
}

/// The unions a missing element is needed of where their enum could not say
/// `undefined`.
///
/// A union erased for want of a generic parameter reads `undefined` there. Its
/// enum does so in the arm of a parameter that is erased too; with none, as in
/// `T[] | string` or in a method of a class generic over `T`, a missing element
/// would read as a value the program never had. A union with an enum of its own
/// has that question already (`docs/null-and-undefined.md`, "Open").
fn without_missing_value(
    mir: &Mir,
    is_generic: &dyn Fn(Symbol) -> bool,
    missing: &MissingElements,
) -> Vec<TypeId> {
    let class_params: HashMap<FuncId, HashSet<Symbol>> = mir
        .classes
        .iter()
        .flat_map(|class| {
            let params: HashSet<Symbol> =
                class.type_params.iter().map(|param| param.name).collect();
            class
                .methods
                .iter()
                .chain(&class.static_methods)
                .chain(&class.constructor)
                .map(move |function| (*function, params.clone()))
        })
        .collect();
    missing
        .unfound()
        .iter()
        .filter(|(function, ty)| {
            let Some(Type::Union(arms)) = mir.types.get(*ty) else {
                return false;
            };
            let erased_arm = |arm: &TypeId| match mir.types.get(*arm) {
                Some(Type::TypeParam { name }) => !class_params
                    .get(function)
                    .is_some_and(|own| own.contains(name)),
                kind => kind == Some(&Type::Unknown),
            };
            !crate::union_storage::union_is_concrete(mir, *ty, is_generic)
                && !arms.iter().any(erased_arm)
        })
        .map(|(_, ty)| *ty)
        .collect()
}

/// The unions in the fields of a program's generic records, and the arguments
/// the records are used at.
struct RecordUnions {
    /// Each generic record with its parameters and the unions its fields hold.
    unions: Vec<(Symbol, HashSet<Symbol>, Vec<TypeId>)>,
    /// The arguments each record is named or extended at, by parameter.
    instances: HashMap<Symbol, Vec<HashMap<Symbol, TypeId>>>,
}

impl RecordUnions {
    /// Those of `mir`.
    fn of(mir: &Mir) -> Self {
        let interfaces = mir
            .interfaces
            .iter()
            .map(|record| (record.name, &record.type_params, &record.fields));
        let classes = mir
            .classes
            .iter()
            .map(|record| (record.name, &record.type_params, &record.fields));
        let mut unions = Vec::new();
        let mut params: HashMap<Symbol, Vec<Symbol>> = HashMap::new();
        for (name, declared, fields) in interfaces.chain(classes) {
            if declared.is_empty() {
                continue;
            }
            let own: Vec<Symbol> = declared.iter().map(|param| param.name).collect();
            let mut found = Vec::new();
            let mut seen = HashSet::new();
            let mut pending: Vec<TypeId> = fields.iter().map(|field| field.ty).collect();
            while let Some(ty) = pending.pop() {
                let Some(kind) = mir.types.get(ty).filter(|_| seen.insert(ty)) else {
                    continue;
                };
                pending.extend(kind.children());
                if matches!(kind, Type::Union(_)) {
                    found.push(ty);
                }
            }
            unions.push((name, own.iter().copied().collect(), found));
            params.insert(name, own);
        }
        // At a function a union keeps its arms (`crate::function_arguments`).
        let kept: HashSet<&Type> = mir
            .function_instances
            .iter()
            .filter_map(|ty| mir.types.get(*ty))
            .collect();
        let named = mir.types.all().iter().filter_map(|ty| {
            let Type::Class { name, args } = ty else {
                return None;
            };
            Some((*name, args))
        });
        let extended = mir
            .interfaces
            .iter()
            .flat_map(|record| &record.extends)
            .map(|parent| (parent.parent, &parent.args));
        let derived = mir
            .classes
            .iter()
            .filter_map(|record| Some((record.base?, &record.base_args)));
        let mut instances: HashMap<Symbol, Vec<HashMap<Symbol, TypeId>>> = HashMap::new();
        for (name, args) in named.chain(extended).chain(derived) {
            let instance = Type::Class {
                name,
                args: args.clone(),
            };
            if kept.contains(&instance) {
                continue;
            }
            if let Some(own) = params.get(&name).filter(|_| !args.is_empty()) {
                instances
                    .entry(name)
                    .or_default()
                    .push(own.iter().copied().zip(args.iter().copied()).collect());
            }
        }
        Self { unions, instances }
    }
}

/// `ty` at `arguments`, when the program names that type.
fn substitute(mir: &Mir, ty: TypeId, arguments: &HashMap<Symbol, TypeId>) -> Option<TypeId> {
    let kind = mir.types.get(ty)?;
    if let Type::TypeParam { name } = kind {
        return Some(arguments.get(name).copied().unwrap_or(ty));
    }
    let mut rewritten = kind.try_map_children(|child| substitute(mir, child, arguments))?;
    if rewritten == *kind {
        return Some(ty);
    }
    if let Type::Union(arms) = &mut rewritten {
        arms.sort_unstable_by_key(|arm| arm.0);
    }
    mir.types.lookup(&rewritten)
}

/// Add the type parameters `ty` mentions to `params`.
fn collect_params(mir: &Mir, ty: TypeId, params: &mut HashSet<Symbol>) {
    match mir.types.get(ty) {
        Some(Type::TypeParam { name }) => {
            params.insert(*name);
        }
        Some(kind) => {
            for child in kind.children() {
                collect_params(mir, child, params);
            }
        }
        None => {}
    }
}

/// Whether `generic` is `instance` once each of its parameters stands for one
/// type, recorded in `arguments`.
fn binds(
    mir: &Mir,
    generic: TypeId,
    instance: TypeId,
    arguments: &mut HashMap<Symbol, TypeId>,
) -> bool {
    let (Some(declared), Some(held)) = (mir.types.get(generic), mir.types.get(instance)) else {
        return false;
    };
    match (declared, held) {
        (Type::TypeParam { name }, _) => {
            return *arguments.entry(*name).or_insert(instance) == instance;
        }
        (Type::Union(_), Type::Union(_)) => {
            return binds_arms(mir, generic, instance, arguments).is_some();
        }
        _ => {}
    }
    let mut parts = held.children();
    let Some(rebuilt) = declared.try_map_children(|child| {
        parts
            .next()
            .filter(|part| binds(mir, child, *part, arguments))
    }) else {
        return false;
    };
    rebuilt == *held
}

/// The arms of the union `instance` in the order of the arms of the union
/// `generic` they are, when it is an instance of it.
fn binds_arms(
    mir: &Mir,
    generic: TypeId,
    instance: TypeId,
    arguments: &mut HashMap<Symbol, TypeId>,
) -> Option<Vec<TypeId>> {
    let (Some(Type::Union(declared)), Some(Type::Union(held))) =
        (mir.types.get(generic), mir.types.get(instance))
    else {
        return None;
    };
    if declared.len() != held.len() {
        return None;
    }
    // A bare parameter is whatever the other arms leave.
    let mut order: Vec<usize> = (0..declared.len()).collect();
    order.sort_by_key(|index| declared.get(*index).is_some_and(|arm| is_param(mir, *arm)));
    let mut chosen = vec![None; declared.len()];
    let mut taken = vec![false; held.len()];
    let arms = Arms {
        mir,
        declared,
        held,
        order: &order,
    };
    arms.assign(0, &mut chosen, &mut taken, arguments)
        .then(|| chosen.into_iter().collect())?
}

/// Two unions whose arms are being matched.
struct Arms<'a> {
    /// The program.
    mir: &'a Mir,
    /// The arms of the generic union.
    declared: &'a [TypeId],
    /// The arms of the instance.
    held: &'a [TypeId],
    /// The order in which the declared arms choose.
    order: &'a [usize],
}

impl Arms<'_> {
    /// Give the declared arms from `step` on an arm of the instance each, not
    /// `taken` yet and of the same kind, the one at the same position first.
    fn assign(
        &self,
        step: usize,
        chosen: &mut [Option<TypeId>],
        taken: &mut [bool],
        arguments: &mut HashMap<Symbol, TypeId>,
    ) -> bool {
        let Some(index) = self.order.get(step).copied() else {
            return true;
        };
        let Some(declared) = self.declared.get(index).copied() else {
            return false;
        };
        let bare = is_param(self.mir, declared);
        let others = (0..self.held.len()).filter(|other| *other != index);
        for position in std::iter::once(index).chain(others) {
            let Some(arm) = self.held.get(position).copied() else {
                continue;
            };
            if taken.get(position) != Some(&false)
                || !(bare || arm_kind(self.mir, declared) == arm_kind(self.mir, arm))
            {
                continue;
            }
            let mut tried = arguments.clone();
            if !binds(self.mir, declared, arm, &mut tried) {
                continue;
            }
            if let (Some(slot), Some(mark)) = (chosen.get_mut(index), taken.get_mut(position)) {
                *slot = Some(arm);
                *mark = true;
            }
            if self.assign(step.saturating_add(1), chosen, taken, &mut tried) {
                *arguments = tried;
                return true;
            }
            if let Some(mark) = taken.get_mut(position) {
                *mark = false;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests;
