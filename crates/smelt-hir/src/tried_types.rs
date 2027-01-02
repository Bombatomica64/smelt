//! The types only a refused try asked for.
//!
//! An instance of a generic function is lowered to see whether it settles
//! ([`crate::instances`]), and what that asks the type table for stays in it: an
//! id means one type for good, and the tables of a frontend hold some. A program
//! has no enum for a union only such a body named, and the number in the name of
//! another (`SmeltUnion12`) is the one it has without the try.
//!
//! So the table knows which types nothing but a try has asked for, and when one of
//! them was first asked for by something else. [`TypeInterner::drop_tried`] takes
//! the rest out once the program is lowered, and [`TypeInterner::number`] counts
//! the types as if they had never been there.
//!
//! The ids stay as they are, and the arms of a union are in their order: two arms
//! that a refused try asked for first keep the order it asked for them in.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde::{Deserialize, Serialize};

use crate::{Type, TypeId, TypeInterner};

/// When a type was first asked for: how many types the table had, and how many
/// others were asked for since it had that many. A type made then comes last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct Place(u32, u32);

impl Place {
    /// The place of a type that was made when it was first asked for.
    const fn made(id: TypeId) -> Self {
        Self(id.0, u32::MAX)
    }
}

/// Types that were asked for, each with its place.
type Asked = Vec<(TypeId, Place)>;

/// What the tries of a program asked its type table for.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "`unreachable_pub` asks for the visibility this lint calls redundant"
)]
pub(crate) struct TriedTypes {
    /// What each open try asked for that only tries have, the innermost last.
    open: Vec<Asked>,
    /// The ids of the types that only tries have asked for.
    only_tried: BTreeSet<u32>,
    /// The place of each type that a try asked for before the program did, by its id.
    places: BTreeMap<u32, Place>,
    /// How many such types the program asked for.
    turns: u32,
    /// The number of each type of the table, once those left were taken out.
    numbers: Vec<u32>,
    /// How many were.
    gone: u32,
}

impl TriedTypes {
    /// Whether there is nothing to keep count of: no try, and none left a type.
    pub(crate) fn is_idle(&self) -> bool {
        self.open.is_empty() && self.only_tried.is_empty()
    }

    /// Note that the type `id` was just made.
    pub(crate) fn note_made(&mut self, id: TypeId) {
        if let Some(innermost) = self.open.last_mut() {
            innermost.push((id, Place::made(id)));
            self.only_tried.insert(id.0);
        }
    }

    /// Note that the type `id` was asked for again, in a table of `known` types.
    pub(crate) fn note_asked(&mut self, id: TypeId, known: u32) {
        if !self.only_tried.contains(&id.0) {
            return;
        }
        let place = Place(known, self.turns);
        self.turns = self.turns.saturating_add(1);
        self.keep(id, place);
    }

    /// The type `id` was asked for at `place`, by the innermost try if there is one.
    fn keep(&mut self, id: TypeId, place: Place) {
        if let Some(innermost) = self.open.last_mut() {
            innermost.push((id, place));
        } else if self.only_tried.remove(&id.0) && place != Place::made(id) {
            self.places.insert(id.0, place);
        }
    }
}

impl TypeInterner {
    /// What is asked for from here on is for a try, until [`Self::end_try`].
    pub fn begin_try(&mut self) {
        self.tried.open.push(Vec::new());
    }

    /// The innermost try is over. What it asked for is in the program only if the
    /// try `is_kept`.
    pub fn end_try(&mut self, is_kept: bool) {
        let asked = self.tried.open.pop().unwrap_or_default();
        for (id, place) in asked.into_iter().filter(|_| is_kept) {
            self.tried.keep(id, place);
        }
    }

    /// The types that only tries have asked for, for the program to say which of
    /// them it names all the same.
    #[must_use]
    pub fn is_only_tried(&self, id: TypeId) -> bool {
        self.tried.only_tried.contains(&id.0)
    }

    /// The type `id` as a type argument names it, in a program that spells of the types
    /// that only tries asked for no other than `is_spelled` says: one of the rest, or one
    /// made of them, is mentioned ([`Self::set_mentioning`]).
    pub fn without_tried(&mut self, id: TypeId, is_spelled: &impl Fn(TypeId) -> bool) -> TypeId {
        let is_left = |types: &Self, id| types.is_only_tried(id) && !is_spelled(id);
        if Self::is_mentioned(id) || !is_left(self, id) {
            return id;
        }
        let Some(ty) = self.get(id).cloned() else {
            return id;
        };
        let parts = ty.try_map_children(|part| Some(self.without_tried(part, is_spelled)));
        parts.map_or(id, |ty| self.mention(ty))
    }

    /// Take out of the table the types that only tries asked for and the program
    /// does not name (`is_named`), and number the others without them. Each of those
    /// taken out is [`Type::Never`] from then on.
    pub fn drop_tried(&mut self, is_named: impl Fn(TypeId) -> bool) {
        self.absorb_late();
        let mut left = std::mem::take(&mut self.tried.only_tried);
        let places = std::mem::take(&mut self.tried.places);
        if left.is_empty() && places.is_empty() {
            return;
        }
        let ids = || (0..).map(TypeId).zip(self.all());
        let is_kept = |id: &TypeId| !left.contains(&id.0) || is_named(*id);
        let mut pending: Vec<TypeId> = ids().map(|(id, _)| id).filter(is_kept).collect();
        // What a kept type is made of is kept.
        let mut kept: HashSet<TypeId> = pending.iter().copied().collect();
        while let Some(id) = pending.pop() {
            let parts = self.get(id).into_iter().flat_map(Type::children);
            pending.extend(parts.filter(|part| left.contains(&part.0) && kept.insert(*part)));
        }
        left.retain(|id| !kept.contains(&TypeId(*id)));
        let mut order: Vec<TypeId> = kept
            .into_iter()
            .filter(|id| !Self::is_mentioned(*id))
            .collect();
        order.sort_by_key(|id| {
            places
                .get(&id.0)
                .copied()
                .unwrap_or_else(|| Place::made(*id))
        });
        let mut numbers = vec![0; self.all().len()];
        for (number, id) in (0..).zip(order) {
            if let Some(slot) = numbers.get_mut(id.0 as usize) {
                *slot = number;
            }
        }
        self.forget_added(0, |id| !left.contains(&id.0));
        self.tried.numbers = numbers;
        self.tried.gone = u32::try_from(left.len()).unwrap_or(u32::MAX);
    }

    /// The types of the program in the order of their numbers ([`Self::number`]).
    #[must_use]
    pub fn in_order(&self) -> Vec<TypeId> {
        let mut ids: Vec<TypeId> = (0..).map(TypeId).take(self.all().len()).collect();
        ids.sort_by_key(|id| self.number(*id));
        ids
    }

    /// The number of the type `id` among those of the program: the `12` of
    /// `SmeltUnion12`. It is the id itself where no try left a type.
    #[must_use]
    pub fn number(&self, id: TypeId) -> u32 {
        self.tried
            .numbers
            .get(id.0 as usize)
            .copied()
            .unwrap_or_else(|| id.0.saturating_sub(self.tried.gone))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The name the backend gives each union of `types`, in the order it declares them.
    fn unions(types: &TypeInterner) -> Vec<(u32, usize)> {
        let all = types.in_order().into_iter();
        all.filter_map(|id| match types.get(id) {
            Some(Type::Union(arms)) => Some((types.number(id), arms.len())),
            _ => None,
        })
        .collect()
    }

    /// `number | string`, and with `boolean` too.
    fn two_and_three(types: &mut TypeInterner) -> (TypeId, TypeId) {
        let arms = [Type::Float, Type::String, Type::Bool].map(|arm| types.intern(arm));
        let two = types.intern(Type::Union(arms[..2].to_vec()));
        (two, types.intern(Type::Union(arms.to_vec())))
    }

    /// A table as the program without a try has it: a `bigint`, the two unions, and a
    /// list of the second.
    fn plain() -> TypeInterner {
        let mut types = TypeInterner::default();
        types.intern(Type::BigInt);
        let (_, three) = two_and_three(&mut types);
        types.intern(Type::List(three));
        types
    }

    #[test]
    fn what_a_refused_try_asked_for_has_no_place() {
        let mut types = TypeInterner::default();
        types.begin_try();
        let (_, three) = two_and_three(&mut types);
        let refused = types.intern(Type::List(three));
        types.end_try(false);
        types.intern(Type::BigInt);
        types.drop_tried(|_| false);
        assert_eq!(unions(&types), []);
        assert_eq!(types.get(refused), Some(&Type::Never));
        assert_eq!(
            types.lookup(&Type::BigInt).map(|id| types.number(id)),
            Some(0)
        );
    }

    #[test]
    fn a_type_asked_for_after_a_refused_try_is_numbered_from_there() {
        let mut types = TypeInterner::default();
        types.begin_try();
        // In another order than the program asks for them in.
        types.intern(Type::String);
        two_and_three(&mut types);
        types.end_try(false);
        types.intern(Type::BigInt);
        let (_, three) = two_and_three(&mut types);
        let list = types.intern(Type::List(three));
        types.drop_tried(|_| false);
        let expected = plain();
        assert_eq!(unions(&types), unions(&expected));
        assert_eq!(types.number(list), 6);
        let late = types.intern_late(Type::List(list));
        assert_eq!(types.number(late), 7, "a later type comes after them");
    }

    #[test]
    fn a_kept_try_changes_nothing_and_a_refused_one_inside_it_goes() {
        let mut types = TypeInterner::default();
        types.begin_try();
        types.intern(Type::BigInt);
        types.begin_try();
        types.intern(Type::PyInt);
        types.end_try(false);
        let (_, three) = two_and_three(&mut types);
        types.intern(Type::List(three));
        types.end_try(true);
        types.drop_tried(|_| false);
        assert_eq!(unions(&types), unions(&plain()));
        assert_eq!(types.lookup(&Type::PyInt), None);
    }

    #[test]
    fn a_type_the_program_names_keeps_its_parts() {
        let mut types = TypeInterner::default();
        types.begin_try();
        let (two, three) = two_and_three(&mut types);
        let list = types.intern(Type::List(three));
        types.end_try(false);
        types.drop_tried(|id| id == list);
        assert_eq!(types.get(two), Some(&Type::Never));
        assert_eq!(unions(&types), [(3, 3)]);
        assert_eq!(types.number(list), 4);
    }
}
