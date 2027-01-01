//! The walk over the parts of a type.
//!
//! A type can be part of itself: in `type Json = number | Json[]` the union is
//! an arm's element. The table holds such a union under one id its own parts
//! refer to ([`TypeInterner::reserve_union`]), so a function that asks a type
//! about its parts by calling itself would not end. It says here what it looks
//! for instead, and the walk looks at every such union once. Every cycle passes
//! through one, so a program without them pays for an empty list.

use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};

use crate::{Symbol, Type, TypeId, TypeInterner};

/// What a walk asks each type.
type Look<'a> = dyn FnMut(TypeId, &Type) -> Step + 'a;

/// What a walk over two types asks each pair.
type LookAtPair<'a> = dyn FnMut(Pair, &Type, &Type) -> Step<Pair> + 'a;

/// What becomes of each type in a rewrite.
type Rewriter<'a, T> = dyn FnMut(&mut T, TypeId, &Type) -> Rewrite + 'a;

/// What a rewrite made of each type.
type Made<S> = HashMap<TypeId, TypeId, S>;

/// Two types compared.
type Pair = (TypeId, TypeId);

/// How a walk goes on from one type, or from two it compares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step<T = TypeId> {
    /// This is what the walk looks for: it ends.
    Found,
    /// Neither the type nor its parts are.
    Past,
    /// Look at each of its parts ([`Type::children`]).
    Into,
    /// Look at these only.
    Each(Vec<T>),
}

impl<T: Copy> Step<T> {
    /// [`Self::Found`] if `is_found`, else [`Self::Past`].
    #[must_use]
    pub const fn found(is_found: bool) -> Self {
        if is_found { Self::Found } else { Self::Past }
    }

    /// [`Self::Found`] if `is_found`, else [`Self::Into`].
    #[must_use]
    pub const fn found_or_into(is_found: bool) -> Self {
        if is_found { Self::Found } else { Self::Into }
    }

    /// Look at these only.
    #[must_use]
    pub fn each<'a>(parts: impl IntoIterator<Item = &'a T>) -> Self
    where
        T: 'a,
    {
        Self::Each(parts.into_iter().copied().collect())
    }
}

/// What a rewrite makes of one type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rewrite {
    /// This type instead.
    To(TypeId),
    /// The same type of rewritten parts.
    Parts,
    /// This type of rewritten parts.
    PartsOf(Type),
    /// Nothing: the whole rewrite has no answer.
    Fail,
}

impl Rewrite {
    /// `replaced`, or the same type of rewritten parts.
    #[must_use]
    pub fn to_or_parts(replaced: Option<TypeId>) -> Self {
        replaced.map_or(Self::Parts, Self::To)
    }
}

/// How a rewritten type gets its id: `None` where the table lacks it and may not grow.
pub trait Table {
    /// The table.
    fn types(&self) -> &TypeInterner;
    /// The id of `ty`.
    fn put(&mut self, ty: Type) -> Option<TypeId>;
    /// The id of `ty`, which is what became of `of`.
    fn put_for(&mut self, _of: TypeId, ty: Type) -> Option<TypeId> {
        self.put(ty)
    }
}

/// The table as it is.
#[derive(Debug)]
pub struct Known<'a>(pub &'a TypeInterner);

/// The table with the types only a consumer asked for ([`TypeInterner::intern_late`]).
#[derive(Debug)]
pub struct Late<'a>(pub &'a TypeInterner);

impl Table for TypeInterner {
    fn types(&self) -> &TypeInterner {
        self
    }

    fn put(&mut self, ty: Type) -> Option<TypeId> {
        Some(self.intern(ty))
    }
}

impl Table for Known<'_> {
    fn types(&self) -> &TypeInterner {
        self.0
    }

    fn put(&mut self, ty: Type) -> Option<TypeId> {
        self.0.lookup(&ty)
    }
}

impl Table for Late<'_> {
    fn types(&self) -> &TypeInterner {
        self.0
    }

    fn put(&mut self, ty: Type) -> Option<TypeId> {
        Some(self.0.intern_late(ty))
    }
}

/// `ty` with what `rewrite` makes of it and of its parts, `None` once one has no answer.
///
/// A type in which nothing changes keeps its id.
pub fn rewritten<T: Table + ?Sized>(
    table: &mut T,
    ty: TypeId,
    mut rewrite: impl FnMut(&mut T, TypeId, &Type) -> Rewrite,
) -> Option<TypeId> {
    let mut inside: Inside<'_, T> = Inside {
        rewrite: &mut rewrite,
        unions: Vec::new(),
        known: None,
    };
    inside.rewritten(table, ty)
}

/// [`rewritten`] for a rewrite asked of many types: `known` has the answers so far.
pub fn rewritten_once<T: Table + ?Sized, S: BuildHasher>(
    table: &mut T,
    ty: TypeId,
    known: &mut HashMap<TypeId, TypeId, S>,
    mut rewrite: impl FnMut(&mut T, TypeId, &Type) -> Rewrite,
) -> Option<TypeId> {
    let mut inside = Inside {
        rewrite: &mut rewrite,
        unions: Vec::new(),
        known: Some(known),
    };
    inside.rewritten(table, ty)
}

/// `ty` with the types `given` for the type parameters it mentions.
pub fn substituted<T: Table + ?Sized, S: BuildHasher>(
    table: &mut T,
    ty: TypeId,
    given: &HashMap<Symbol, TypeId, S>,
) -> Option<TypeId> {
    rewritten(table, ty, |_, _, kind| {
        Rewrite::to_or_parts(kind.param().and_then(|name| given.get(&name)).copied())
    })
}

/// A rewrite on its way through a type.
struct Inside<'a, T: ?Sized, S = RandomState> {
    /// What becomes of each type.
    rewrite: &'a mut Rewriter<'a, T>,
    /// The unions that are part of themselves it is in.
    unions: Vec<TypeId>,
    /// What came out before, for a rewrite that keeps it.
    known: Option<&'a mut Made<S>>,
}

impl<T: Table + ?Sized, S: BuildHasher> Inside<'_, T, S> {
    /// `ty` rewritten ([`rewritten`]).
    fn rewritten(&mut self, table: &mut T, ty: TypeId) -> Option<TypeId> {
        if let Some(known) = self.known.as_ref().and_then(|known| known.get(&ty)) {
            return Some(*known);
        }
        if self.unions.contains(&ty) {
            return Some(ty);
        }
        let Some(kind) = table.types().get(ty).cloned() else {
            return Some(ty);
        };
        let of = match (self.rewrite)(table, ty, &kind) {
            Rewrite::To(other) => return Some(self.keep(ty, other)),
            Rewrite::Fail => return None,
            Rewrite::Parts => None,
            Rewrite::PartsOf(other) => Some(other),
        };
        let is_recursive = table.types().is_part_of_itself(ty);
        if is_recursive {
            self.unions.push(ty);
        }
        let mapped = of
            .as_ref()
            .unwrap_or(&kind)
            .try_map_children(|part| self.rewritten(table, part));
        if is_recursive {
            self.unions.pop();
        }
        let mapped = mapped?;
        let made = if mapped == kind {
            ty
        } else {
            table.put_for(ty, mapped)?
        };
        Some(self.keep(ty, made))
    }

    /// `made` of `ty`, noted where the answers are kept.
    fn keep(&mut self, ty: TypeId, made: TypeId) -> TypeId {
        if let Some(known) = &mut self.known {
            known.insert(ty, made);
        }
        made
    }
}

impl TypeInterner {
    /// Whether `look` finds what it looks for in `ty` or below it.
    ///
    /// `look` answers for a type alone, whatever led to it: a type that is part
    /// of itself is looked at once.
    pub fn search(&self, ty: TypeId, mut look: impl FnMut(TypeId, &Type) -> Step) -> bool {
        self.search_from(ty, &mut look, &mut Vec::new())
    }

    /// [`Self::search`] below unions already looked at, `met`.
    fn search_from(&self, ty: TypeId, look: &mut Look<'_>, met: &mut Vec<TypeId>) -> bool {
        if self.is_part_of_itself(ty) {
            if met.contains(&ty) {
                return false;
            }
            met.push(ty);
        }
        let Some(kind) = self.get(ty) else {
            return false;
        };
        match look(ty, kind) {
            Step::Found => true,
            Step::Past => false,
            Step::Into => kind
                .children()
                .any(|part| self.search_from(part, look, met)),
            Step::Each(parts) => parts
                .into_iter()
                .any(|part| self.search_from(part, look, met)),
        }
    }

    /// [`Self::search`] over two types at once, part by part: `Into` goes on with
    /// the first parts of both, then the second. Two types that are both part of
    /// themselves are compared once, so a question whether all agree is asked as
    /// whether two do not.
    pub fn search_pairs(
        &self,
        pair: Pair,
        mut look: impl FnMut(Pair, &Type, &Type) -> Step<Pair>,
    ) -> bool {
        self.search_pairs_from(pair, &mut look, &mut Vec::new())
    }

    /// [`Self::search_pairs`] below pairs already looked at, `met`.
    fn search_pairs_from(
        &self,
        pair: Pair,
        look: &mut LookAtPair<'_>,
        met: &mut Vec<Pair>,
    ) -> bool {
        if self.is_part_of_itself(pair.0) && self.is_part_of_itself(pair.1) {
            if met.contains(&pair) {
                return false;
            }
            met.push(pair);
        }
        let (Some(one), Some(other)) = (self.get(pair.0), self.get(pair.1)) else {
            return false;
        };
        match look(pair, one, other) {
            Step::Found => true,
            Step::Past => false,
            Step::Into => one
                .children()
                .zip(other.children())
                .any(|parts| self.search_pairs_from(parts, look, met)),
            Step::Each(pairs) => pairs
                .into_iter()
                .any(|parts| self.search_pairs_from(parts, look, met)),
        }
    }

    /// Whether `ty` or one of its parts is one that `is_it` names.
    pub fn holds(&self, ty: TypeId, mut is_it: impl FnMut(&Type) -> bool) -> bool {
        self.search(ty, |_, kind| Step::found_or_into(is_it(kind)))
    }

    /// Calls `visit` with `ty` and each of its parts, a type before its parts.
    pub fn for_each_part(&self, ty: TypeId, mut visit: impl FnMut(TypeId, &Type)) {
        self.search(ty, |part, kind| {
            visit(part, kind);
            Step::Into
        });
    }

    /// Whether `ty` mentions any type parameter.
    #[must_use]
    pub fn mentions_type_param(&self, ty: TypeId) -> bool {
        self.holds(ty, |kind| matches!(kind, Type::TypeParam { .. }))
    }

    /// Whether `ty` is a union that is part of itself and mentions no type parameter: a
    /// substitution leaves it as it is.
    #[must_use]
    pub fn is_closed_recursion(&self, ty: TypeId) -> bool {
        self.is_part_of_itself(ty) && !self.mentions_type_param(ty)
    }

    /// Whether `ty` mentions the type parameter `name`.
    #[must_use]
    pub fn mentions_param(&self, ty: TypeId, name: Symbol) -> bool {
        self.holds(
            ty,
            |kind| matches!(kind, Type::TypeParam { name: found } if *found == name),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `type Tree = number | Tree[]` in a table of its own.
    fn tree() -> (TypeInterner, TypeId, TypeId) {
        let mut types = TypeInterner::default();
        let number = types.intern(Type::Float);
        let tree = types.reserve_union(Symbol(0));
        let list = types.intern(Type::List(tree));
        types.define_union(tree, vec![number, list]);
        (types, tree, list)
    }

    #[test]
    fn a_union_that_is_part_of_itself_has_one_id() {
        let (mut types, tree, list) = tree();
        let number = types.intern(Type::Float);
        assert_eq!(types.intern(Type::Union(vec![list, number])), tree);
        assert_eq!(types.lookup(&Type::Union(vec![number, list])), Some(tree));
        assert_eq!(types.get(list), Some(&Type::List(tree)));
    }

    #[test]
    fn a_walk_looks_at_it_once() {
        let (types, tree, list) = tree();
        for start in [tree, list] {
            let mut looks = 0;
            types.for_each_part(start, |part, _| looks += u32::from(part == tree));
            assert_eq!(looks, 1);
        }
        assert!(types.holds(list, |kind| matches!(kind, Type::Float)));
        assert!(!types.holds(list, |kind| matches!(kind, Type::String)));
    }

    #[test]
    fn a_rewrite_that_replaces_nothing_in_it_keeps_it() {
        let (mut types, tree, _) = tree();
        let text = types.intern(Type::String);
        let pair = types.intern(Type::Tuple(vec![text, tree]));
        let flag = types.intern(Type::Bool);
        let rewritten = rewritten(&mut types, pair, |_, _, kind| {
            Rewrite::to_or_parts(matches!(kind, Type::String).then_some(flag))
        });
        assert_eq!(
            rewritten.and_then(|id| types.get(id)),
            Some(&Type::Tuple(vec![flag, tree]))
        );
    }
}
