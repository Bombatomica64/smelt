//! Whether a `Map` or a `Set` of a program may be seen at another type than its own.
//!
//! ```text
//! const counts = new Map<string, number>();
//! const seen: Map<string, unknown> = counts;   // at another entry type
//! const raw: any = counts;                     // without one
//! class Memo { entries = counts }  put(new Memo());  // through what holds it
//! ```
//!
//! Such a container needs a runtime behind which one object answers at both types
//! (`runtime/live_container.rs`, `runtime/seen_container.rs`). In a program that has
//! none it would only be a test in every method.
//!
//! A container type is a name of its objects like a record type is ([`super`]), but one
//! that may meet no other: where it does, the answer is yes ([`differs`]). It is yes as
//! well where a record that holds one belongs to a group with a name without a type, or
//! goes to a place that is stored without one, such as a union that is no enum. The
//! theorem `one_name` in `proofs/src/Names.antt` says that a container then keeps its
//! one name.
//!
//! What an operation does with a container is what the op table says of it
//! ([`smelt_hir::moves`]): `map.set(key, value)` puts the value beside others of its
//! type, not beside the map. An operation nobody described may do anything with it.

use std::collections::HashSet;

use smelt_hir::moves::{LIST, Moved, T};
use smelt_hir::{Type, TypeId};
use smelt_mir::{Mir, Operand, Rvalue};

use super::{At, Names, Walk, arms, strip_optionals};

/// The containers of a program that may be seen at another type than their own.
#[derive(Default)]
pub(super) struct SeenContainers {
    /// The types of `Map` among them, in groups.
    groups: Vec<MapGroup>,
    /// Whether a `Set` is one.
    set: bool,
    /// Whether any `Map` may be one: what an unknown operation is given, or one whose
    /// type names a type parameter, which stands for types that are not here.
    every_map: bool,
}

/// The types of `Map` that one map may have.
#[derive(Default)]
struct MapGroup {
    /// The types.
    maps: HashSet<TypeId>,
    /// Whether the map may be held without one of them: in a value without a type, or
    /// under the name of a record it is passed for. Such groups are one.
    open: bool,
}

impl MapGroup {
    /// Whether a map may be in both.
    fn meets(&self, other: &Self) -> bool {
        (self.open && other.open) || !self.maps.is_disjoint(&other.maps)
    }
}

impl SeenContainers {
    /// Notes those in the types `seen`, which a container may have together, and with
    /// `open` a name that is none of them.
    pub(super) fn note(&mut self, mir: &Mir, seen: &[TypeId], open: bool) {
        let mut group = MapGroup {
            maps: HashSet::new(),
            open,
        };
        for ty in seen {
            mir.types.for_each_part(*ty, |part, kind| {
                if !matches!(kind, Type::JsMap(..)) {
                    self.set |= matches!(kind, Type::Set(_));
                } else if mir.types.mentions_type_param(part) {
                    self.every_map = true;
                } else {
                    group.maps.insert(part);
                }
            });
        }
        if group.maps.is_empty() {
            return;
        }
        let (met, mut groups): (Vec<_>, Vec<_>) = std::mem::take(&mut self.groups)
            .into_iter()
            .partition(|own| own.meets(&group));
        for own in met {
            group.maps.extend(own.maps);
            group.open |= own.open;
        }
        groups.push(group);
        self.groups = groups;
    }

    /// Notes that any may be.
    pub(super) const fn note_any(&mut self) {
        self.every_map = true;
    }

    /// Whether there is one.
    pub(super) fn any(&self) -> bool {
        self.every_map || self.set || !self.groups.is_empty()
    }

    /// Those that may hold an entry of another type.
    ///
    /// The entry is there since the map was built, or by its `set`, each at a type the map
    /// has a name of: another `Map` type, which is then in the same group (`one_name` in
    /// `proofs/src/Names.antt`: a map whose type is alone in its group never gets another),
    /// or none, which takes an open group.
    pub(super) fn foreign(self, mir: &Mir) -> ForeignMaps {
        let sets_untyped = smelt_mir::sets_entries_untyped(mir);
        let has_other_writer =
            |group: &MapGroup| group.maps.len() > 1 || (group.open && sets_untyped);
        ForeignMaps {
            maps: self
                .groups
                .into_iter()
                .filter(has_other_writer)
                .flat_map(|group| group.maps)
                .collect(),
            every_map: self.every_map,
        }
    }
}

/// The types of `Map` that may hold an entry their type does not allow.
#[derive(Clone, Debug, Default)]
pub(crate) struct ForeignMaps {
    /// Some of them.
    maps: HashSet<TypeId>,
    /// Whether every one is.
    every_map: bool,
}

impl ForeignMaps {
    /// Whether there is one.
    pub(crate) fn any(&self) -> bool {
        self.every_map || !self.maps.is_empty()
    }

    /// Whether `map` is one.
    pub(crate) fn holds(&self, map: TypeId) -> bool {
        self.every_map || self.maps.contains(&map)
    }
}

/// Whether `mir` has a `Map` or a `Set` at all.
pub(super) fn has_any(mir: &Mir) -> bool {
    let mut found = false;
    mir.visit_types(&mut |ty| {
        found = found || holds_one(mir, ty);
    });
    found
}

/// Whether the type `ty` spells a `Map` or a `Set`.
pub(super) fn holds_one(mir: &Mir, ty: TypeId) -> bool {
    mir.types.get(ty).is_some_and(|kind| {
        crate::runtime_demand::type_holds(mir, kind, |part| {
            matches!(part, Type::JsMap(..) | Type::Set(_))
        })
    })
}

/// Whether a value of the type `kind` is stored without it.
pub(super) fn is_stored_erased(mir: &Mir, ty: TypeId, kind: &Type) -> bool {
    matches!(kind, Type::IndexedAccess { .. })
        || (matches!(kind, Type::Union(_))
            && !crate::union_storage::union_is_concrete(mir, ty, &|_| false))
}

/// Whether a container in a value of the type `one` may be seen at another type where
/// the value goes to a slot of the type `other`, or the other way.
pub(super) fn differs(names: &mut Names<'_>, one: At, other: At) -> bool {
    let mir = names.mir;
    let bare = |at: At| At {
        ty: strip_optionals(mir, at.ty),
        ..at
    };
    let (left, right) = (bare(one), bare(other));
    let same_params = left.owner == right.owner || !mir.types.mentions_type_param(left.ty);
    if left.ty == right.ty && same_params {
        return false;
    }
    let (inside, facing) = (names.named(left), names.named(right));
    if !inside.container && !facing.container {
        return false;
    }
    let (Some(kind), Some(seen)) = (mir.types.get(left.ty), mir.types.get(right.ty)) else {
        return true;
    };
    // An async function answers what its promise is settled with.
    match (kind, seen) {
        (Type::Future(_), Type::Future(_)) => {}
        (Type::Future(item), _) => return differs(names, At { ty: *item, ..left }, right),
        (_, Type::Future(item)) => return differs(names, left, At { ty: *item, ..right }),
        _ => {}
    }
    if matches!(kind, Type::Union(_)) || matches!(seen, Type::Union(_)) {
        // An arm goes to the one it is, or to one of its form.
        if inside.untyped || inside.erased || facing.untyped || facing.erased {
            return true;
        }
        let (own, others) = (arms(mir, left.ty), arms(mir, right.ty));
        return own.iter().any(|arm| {
            !others.contains(arm)
                && others
                    .iter()
                    .any(|met| std::mem::discriminant(*arm) == std::mem::discriminant(*met))
        }) || !own.iter().any(|arm| others.contains(arm));
    }
    let same_form = match (kind, seen) {
        (Type::JsMap(..) | Type::Set(_), _) | (_, Type::JsMap(..) | Type::Set(_)) => false,
        (
            Type::Class { name, .. },
            Type::Class {
                name: other_name, ..
            },
        ) => name == other_name,
        _ => std::mem::discriminant(kind) == std::mem::discriminant(seen),
    };
    if !same_form || kind.children().count() != seen.children().count() {
        return true;
    }
    kind.children()
        .zip(seen.children())
        .any(|(part, slot)| differs(names, At { ty: part, ..left }, At { ty: slot, ..right }))
}

/// Notes in `letters` the types of what stands at each letter of `moved` in a value of
/// the type `at`. Answers whether the type is what the line says.
fn spell(mir: &Mir, at: At, moved: Moved, letters: &mut Vec<(u8, At)>) -> bool {
    let present = strip_optionals(mir, at.ty);
    let parts = || {
        let children = mir.types.get(present).into_iter().flat_map(Type::children);
        children.map(|ty| At { ty, ..at }).collect::<Vec<_>>()
    };
    let is = |test: fn(&Type) -> bool| mir.types.get(present).is_some_and(test);
    match moved {
        Moved::Read => true,
        Moved::Is(letter) => {
            letters.push((letter, at));
            true
        }
        Moved::Of(lines) | Moved::SeenOf(lines) => {
            let inner = parts();
            !is(|kind| {
                matches!(
                    kind,
                    Type::Class { .. } | Type::Union(_) | Type::Function(_)
                )
            }) && inner.len() == lines.len()
                && inner
                    .into_iter()
                    .zip(lines)
                    .all(|(part, line)| spell(mir, part, *line, letters))
        }
        Moved::Each(line) => {
            is(|kind| matches!(kind, Type::Tuple(_)))
                && parts()
                    .into_iter()
                    .all(|part| spell(mir, part, *line, letters))
        }
        Moved::Function(takes, gives) => {
            let mut inner = parts();
            let answer = inner.pop();
            is(|kind| matches!(kind, Type::Function(_)))
                && inner.len() <= takes.len()
                && inner
                    .into_iter()
                    .zip(takes)
                    .all(|(part, line)| spell(mir, part, *line, letters))
                && answer.is_some_and(|part| spell(mir, part, *gives, letters))
        }
    }
}

/// What is known of what an operation does with each operand, and of what it gives.
fn described(value: &Rvalue) -> Option<(Vec<(&Operand, Moved)>, Moved)> {
    const SETTLED: Moved = Moved::Of(&[T]);
    if let Rvalue::List(items) | Rvalue::Set(items) = value {
        return Some((items.iter().map(|item| (item, T)).collect(), LIST));
    }
    if let Rvalue::Await(future) = value {
        return Some((vec![(future, SETTLED)], T));
    }
    // A part of something is read at the type it has there.
    if matches!(
        value,
        Rvalue::Unary { .. }
            | Rvalue::BoundMethod { .. }
            | Rvalue::BoundField { .. }
            | Rvalue::OptionalField { .. }
            | Rvalue::OptionalIndex { .. }
            | Rvalue::TupleIndex { .. }
            | Rvalue::TupleSlice { .. }
            | Rvalue::GlobalTextPush { .. }
    ) {
        return Some((Vec::new(), Moved::Read));
    }
    value.moved()
}

impl Walk<'_, '_> {
    /// Notes what the operation `value`, whose answer goes to `slots`, does with the
    /// containers it is given.
    pub(super) fn containers(&mut self, value: &Rvalue, slots: &[At]) {
        let mir = self.mir;
        let mut letters = Vec::new();
        let known = described(value);
        let hands_on = |gives: Moved| gives != Moved::Read;
        if let Some((operands, gives)) = &known {
            for (operand, moved) in operands {
                for at in self.operand(operand) {
                    let as_said = spell(mir, at, *moved, &mut letters);
                    if !as_said && (hands_on(*gives) || !matches!(moved, Moved::SeenOf(_))) {
                        self.names.erase(at);
                    }
                }
            }
            for slot in slots {
                if !spell(mir, *slot, *gives, &mut letters) {
                    self.names.erase(*slot);
                }
            }
        } else {
            // Its properties are those of a value without a type.
            if matches!(value, Rvalue::ClassValue { .. }) {
                self.names.seen.note_any();
            }
            let mut given = Vec::new();
            value.reads(|operand| given.extend(self.operand(operand)));
            for at in given {
                self.names.erase(at);
            }
        }
        for (index, (letter, one)) in letters.iter().enumerate() {
            for (other_letter, other) in letters.iter().skip(index.saturating_add(1)) {
                if letter == other_letter {
                    self.names.see(*one, *other);
                }
            }
        }
    }
}
