//! The recursive type a declaration that names itself is.
//!
//! In `type Json = number | Json[]` the right-hand side is lowered before `Json` has a
//! type, so it mentions the name (`Type::Class` of `Json`, which nothing declares).
//! [`TypeInterner::close_recursion`] puts the type in its place: each union that mentions
//! the name gets an id first and its arms after ([`TypeInterner::reserve_union`]), so an
//! arm can hold the union. Where a path to the name passes no union (`type L = L[]`,
//! `type Link = [number, Link] | null`), what the declaration is made of becomes the one arm
//! of a union of its own: a value of it is a value of that arm ([`TypeInterner::only_arm`]).
//!
//! Declarations that name each other (`type Left = Right[] | number`, `type Right = Left[]`)
//! are closed with the right-hand sides of all of them at hand.
//!
//! Whether another declaration closed the same union already is a question that comes back to
//! itself ([`Relation`]).
//!
//! A union is known by its arms once every union and absence among them is taken apart:
//! `(number | A)[]` in `type A = (number | A)[] | string` holds the arms of `A` too. A
//! declaration mentions finitely many types, so there are finitely many such unions.

use std::collections::HashMap;

use crate::type_normalize::{peel_optional, rebuild_optional, wrap_optional};
use crate::type_walk::{Rewrite, rewritten};
use crate::{Absence, Relation, Step, Symbol, Type, TypeId, TypeInterner};

/// The arms of a union, none of them a union or an absence, and the absences beside them.
#[derive(Debug, Default)]
struct Arms {
    /// The arms, as they were lowered.
    own: Vec<TypeId>,
    /// Whether `undefined` is one.
    undefined: bool,
    /// Whether `null` is one.
    null: bool,
}

/// One declaration being closed.
struct Closing<'types> {
    /// The table.
    types: &'types mut TypeInterner,
    /// The declaration.
    name: Symbol,
    /// The right-hand side, as it was lowered, of each name that is mentioned.
    bodies: &'types [(Symbol, TypeId)],
    /// What is made one arm of a union: the right-hand sides, without their absences, that
    /// come back to themselves without passing a union.
    open: Vec<TypeId>,
    /// The union with each set of arms.
    unions: HashMap<Vec<TypeId>, TypeId>,
    /// What each type that was met is closed.
    closed: HashMap<TypeId, TypeId>,
    /// Which unions of the right-hand side are one that another declaration closed.
    same: Relation,
}

impl TypeInterner {
    /// The type of the declaration `name`, whose right-hand side was lowered to `body`:
    /// `body` itself unless it mentions the name.
    pub fn close_recursion(&mut self, name: Symbol, body: TypeId) -> TypeId {
        self.close_recursion_among(name, &[(name, body)])
    }

    /// The type of the declaration `name`, one of `bodies`: declarations that may name each
    /// other, each with its right-hand side as it was lowered.
    pub fn close_recursion_among(&mut self, name: Symbol, bodies: &[(Symbol, TypeId)]) -> TypeId {
        let own = bodies.iter().find(|(declared, _)| *declared == name);
        let Some(&(_, body)) = own else {
            return self.intern(Type::Class {
                name,
                args: Vec::new(),
            });
        };
        let names_one = |kind: &Type| bodies.iter().any(|(declared, _)| is_named(kind, *declared));
        if !self.holds(body, names_one) {
            return self.declared_with_arm(name, body).unwrap_or(body);
        }
        if bodies
            .iter()
            .any(|(_, body)| self.is_only_a_name(*body, bodies))
        {
            return body;
        }
        let closed = self.closed_among(name, body, bodies);
        self.recursive_aliases.push((closed, name));
        closed
    }

    /// The union that the declaration `name` is, where `body` is its only arm: what its
    /// right-hand side lowers to where the name in it has its type already.
    fn declared_with_arm(&mut self, name: Symbol, body: TypeId) -> Option<TypeId> {
        let (arm, undefined, null) = peel_optional(self, body);
        let mut all = self.recursive_unions().iter();
        let found =
            all.find(|(union, declared)| *declared == name && self.only_arm(*union) == Some(arm));
        let (union, _) = *found?;
        Some(rebuild_optional(self, union, undefined, null))
    }

    /// The only arm of `ty`, a union that is part of itself and has no other: a value of `ty`
    /// is one of that type.
    #[must_use]
    pub fn only_arm(&self, ty: TypeId) -> Option<TypeId> {
        match self.get(ty) {
            Some(Type::Union(arms)) if self.is_part_of_itself(ty) => match arms.as_slice() {
                [arm] => Some(*arm),
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether a value of `arm`, one of the union `ty`, holds another value of `ty` in place:
    /// `[Pair, Pair]` in `type Pair = number | [Pair, Pair]` does, `Json[]` does not. Stored
    /// in place it would have no size.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a walk names the types it is about"
    )]
    #[must_use]
    pub fn arm_holds_union(&self, ty: TypeId, arm: TypeId) -> bool {
        self.is_part_of_itself(ty)
            && self.search(arm, |part, kind| match kind {
                _ if part == ty => Step::Found,
                Type::Tuple(_) | Type::Optional(..) | Type::Union(_) => Step::Into,
                _ => Step::Past,
            })
    }

    /// The arm a default value of the union `ty` is made of: the first, and of a union that is
    /// part of itself the first whose default takes the fewest steps, so that making one ends.
    /// `[Pair, Pair]` in `type Pair = [Pair, Pair] | Mark` needs a `Pair` first. `None` where
    /// every arm does, a type that has no value.
    #[must_use]
    pub fn default_arm(&self, ty: TypeId) -> Option<TypeId> {
        let Some(Type::Union(arms)) = self.get(ty) else {
            return None;
        };
        if !self.is_part_of_itself(ty) {
            return arms.first().copied();
        }
        let steps = |arm: &TypeId| Some((self.default_steps(*arm, &mut vec![ty])?, *arm));
        let first = arms
            .iter()
            .filter_map(steps)
            .min_by_key(|(steps, _)| *steps);
        first.map(|(_, arm)| arm)
    }

    /// How many types deep the shortest default value of `ty` is, inside those of the unions
    /// `open`. A list, a record and an absence need no other.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a walk names the types it is about"
    )]
    fn default_steps(&self, ty: TypeId, open: &mut Vec<TypeId>) -> Option<usize> {
        let steps = match self.get(ty)? {
            Type::Tuple(items) => {
                let deepest = items.iter().try_fold(0, |deepest, item| {
                    Some(self.default_steps(*item, open)?.max(deepest))
                })?;
                deepest + 1
            }
            Type::Union(_) if open.contains(&ty) => return None,
            Type::Union(arms) if self.is_part_of_itself(ty) => {
                open.push(ty);
                let arms = arms.iter().filter_map(|arm| self.default_steps(*arm, open));
                let fewest = arms.min();
                open.pop();
                fewest? + 1
            }
            _ => 0,
        };
        Some(steps)
    }

    /// The name and the arms of the union `ty` that is part of itself, which the arms mention
    /// by that name: what a declaration is before it is closed. A rewrite of the arms is put
    /// back with [`Self::closed_at`].
    pub fn opened_union(&mut self, ty: TypeId) -> Option<(Symbol, TypeId)> {
        let name = self.recursion_name(ty)?;
        let Some(Type::Union(arms)) = self.get(ty).cloned() else {
            return None;
        };
        let own = self.intern(Type::Class {
            name,
            args: Vec::new(),
        });
        let opened = arms
            .into_iter()
            .map(|arm| {
                let named = |_: &mut Self, part: TypeId, _: &Type| {
                    Rewrite::to_or_parts((part == ty).then_some(own))
                };
                rewritten(self, arm, named)
            })
            .collect::<Option<Vec<_>>>()?;
        Some((name, self.intern(Type::Union(opened))))
    }

    /// `body` with its own type for each mention of `name` in it.
    pub fn closed_at(&mut self, name: Symbol, body: TypeId) -> TypeId {
        self.closed_among(name, body, &[(name, body)])
    }

    /// `body`, the right-hand side of `name`, with the type of each declaration of `bodies`
    /// for its name.
    fn closed_among(&mut self, name: Symbol, body: TypeId, bodies: &[(Symbol, TypeId)]) -> TypeId {
        let open = bodies.iter().map(|(_, body)| *body);
        let open = open.filter(|body| self.names_openly(*body, bodies));
        let open = open.map(|body| peel_optional(self, body).0).collect();
        let mut closing = Closing {
            types: self,
            name,
            bodies,
            open,
            unions: HashMap::new(),
            closed: HashMap::new(),
            same: Relation::default(),
        };
        closing.closed(body)
    }

    /// Whether `body` is the name of one of `bodies` and so on without end: `type A = A`.
    fn is_only_a_name(&self, body: TypeId, bodies: &[(Symbol, TypeId)]) -> bool {
        let next = |ty: &TypeId| {
            let kind = self.get(peel_optional(self, *ty).0)?;
            let named = bodies.iter().find(|(name, _)| is_named(kind, *name));
            named.map(|(_, body)| *body)
        };
        std::iter::successors(Some(body), next)
            .nth(bodies.len())
            .is_some()
    }

    /// Whether a path from `body` comes back to it, over the names of `bodies`, and passes no
    /// union.
    fn names_openly(&self, body: TypeId, bodies: &[(Symbol, TypeId)]) -> bool {
        let mut met = Vec::new();
        let mut left = vec![body];
        while let Some(next) = left.pop() {
            for (name, other) in bodies {
                if !met.contains(other) && self.mentions_openly(next, *name) {
                    met.push(*other);
                    left.push(*other);
                }
            }
        }
        met.contains(&body)
    }

    /// Whether `ty` mentions `name` outside every union.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a walk names the types it is about"
    )]
    fn mentions_openly(&self, ty: TypeId, name: Symbol) -> bool {
        self.search(ty, |_, kind| match kind {
            Type::Union(_) => Step::Past,
            _ => Step::found_or_into(is_named(kind, name)),
        })
    }
}

/// Whether `kind` is a mention of the declaration `name`.
fn is_named(kind: &Type, name: Symbol) -> bool {
    matches!(kind, Type::Class { name: found, args } if *found == name && args.is_empty())
}

/// `kind` without what its parts are.
fn shape(kind: &Type) -> Option<Type> {
    kind.try_map_children(|_| Some(TypeId(0)))
}

impl Closing<'_> {
    /// `ty` with the declaration's type for each mention of it.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a walk names the types it is about"
    )]
    fn closed(&mut self, ty: TypeId) -> TypeId {
        if let Some(known) = self.closed.get(&ty) {
            return *known;
        }
        let Some(kind) = self.types.get(ty).cloned() else {
            return ty;
        };
        let closed = match kind {
            _ if self.types.is_part_of_itself(ty) => ty,
            _ if self.open.contains(&ty) => self.closed_union(ty),
            // It may mention the name below, and then is a union of its own.
            Type::Union(_) if self.mentions_name(ty) => self.closed_union(ty),
            Type::Optional(inner, absence) => {
                let inner = self.closed(inner);
                wrap_optional(self.types, inner, absence)
            }
            _ => match self.body_of(&kind) {
                Some(body) => self.closed(body),
                None => self.with_closed_parts(ty, &kind),
            },
        };
        self.closed.insert(ty, closed);
        closed
    }

    /// `ty`, of the shape `kind`, with its parts closed.
    fn with_closed_parts(&mut self, ty: TypeId, kind: &Type) -> TypeId {
        match kind.try_map_children(|part| Some(self.closed(part))) {
            Some(closed) if closed != *kind => self.types.intern(closed),
            _ => ty,
        }
    }

    /// The arm `ty` of a union, closed. An arm that is a union's only one is not that union.
    fn closed_arm(&mut self, ty: TypeId) -> TypeId {
        match self.types.get(ty).cloned() {
            Some(kind) if self.open.contains(&ty) => self.with_closed_parts(ty, &kind),
            _ => self.closed(ty),
        }
    }

    /// The right-hand side of the declaration that `kind` mentions.
    fn body_of(&self, kind: &Type) -> Option<TypeId> {
        let mut all = self.bodies.iter();
        all.find(|(name, _)| is_named(kind, *name))
            .map(|(_, body)| *body)
    }

    /// Whether `ty` mentions a declaration that is being closed.
    fn mentions_name(&self, ty: TypeId) -> bool {
        self.types.holds(ty, |kind| self.body_of(kind).is_some())
    }

    /// The name of the union `ty`: that of the declaration it is the right-hand side of.
    fn name_of(&self, ty: TypeId) -> Symbol {
        let mut all = self.bodies.iter();
        all.find(|(_, body)| peel_optional(self.types, *body).0 == ty)
            .map_or(self.name, |(name, _)| *name)
    }

    /// What the union or absence `ty` is made of, each arm once.
    fn arms_of(&self, ty: TypeId) -> Arms {
        let mut arms = Arms::default();
        self.take_apart(ty, &mut arms, &mut Vec::new());
        arms.own.sort_unstable_by_key(|arm| arm.0);
        arms.own.dedup();
        arms
    }

    /// The union `ty`, closed.
    fn closed_union(&mut self, ty: TypeId) -> TypeId {
        let arms = self.arms_of(ty);
        let union = match self.unions.get(&arms.own) {
            Some(known) => *known,
            None => self.known_union(&arms.own).unwrap_or_else(|| {
                let id = self.types.reserve_union(self.name_of(ty));
                self.unions.insert(arms.own.clone(), id);
                let closed = arms.own.iter().map(|arm| self.closed_arm(*arm)).collect();
                self.types.define_union(id, closed);
                id
            }),
        };
        rebuild_optional(self.types, union, arms.undefined, arms.null)
    }

    /// The union another declaration closed that is the one with the arms `own`: two modules
    /// may each declare the same `Json`, and a value of one is a value of the other.
    fn known_union(&mut self, own: &[TypeId]) -> Option<TypeId> {
        let all = self.types.recursive_unions().to_vec();
        let (known, _) = all.into_iter().find(|(known, _)| {
            let arms = self.arms_of(*known).own;
            self.are_same_arms(own, &arms)
        })?;
        self.unions.insert(own.to_vec(), known);
        Some(known)
    }

    /// Whether each of `own` is one of `closed`, and the other way round.
    fn are_same_arms(&mut self, own: &[TypeId], closed: &[TypeId]) -> bool {
        own.len() == closed.len()
            && own
                .iter()
                .all(|arm| closed.iter().any(|other| self.is_same_arm(*arm, *other)))
            && closed
                .iter()
                .all(|arm| own.iter().any(|other| self.is_same_arm(*other, *arm)))
    }

    /// Whether the arm `ty` is `closed` once it is closed itself.
    fn is_same_arm(&mut self, ty: TypeId, closed: TypeId) -> bool {
        if !self.open.contains(&ty) {
            return self.is_same(ty, closed);
        }
        self.types.get(ty).map(shape) == self.types.get(closed).map(shape)
            && self.are_same_parts(ty, closed)
    }

    /// Whether the parts of `ty` are those of `closed`, two types of one shape.
    fn are_same_parts(&mut self, ty: TypeId, closed: TypeId) -> bool {
        let parts = |ty| {
            let kind = self.types.get(ty);
            kind.map_or_default(|kind| kind.children().collect::<Vec<_>>())
        };
        let (own, closed) = (parts(ty), parts(closed));
        own.into_iter()
            .zip(closed)
            .all(|(part, closed)| self.is_same(part, closed))
    }

    /// Whether `ty` is `closed` once it is closed itself.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a walk names the types it is about"
    )]
    fn is_same(&mut self, ty: TypeId, closed: TypeId) -> bool {
        if ty == closed {
            return true;
        }
        let (Some(kind), Some(other)) = (self.types.get(ty), self.types.get(closed)) else {
            return false;
        };
        if let Some(body) = self.body_of(kind) {
            return self.is_same(body, closed);
        }
        let takes_apart = |kind: &Type| match kind {
            Type::Union(_) => true,
            Type::Optional(_, absence) => *absence != Absence::Declined,
            _ => false,
        };
        if !takes_apart(kind) && !self.open.contains(&ty) {
            return shape(kind) == shape(other) && self.are_same_parts(ty, closed);
        }
        let (own, arms) = (self.arms_of(ty), self.arms_of(closed));
        if (own.undefined, own.null) != (arms.undefined, arms.null) {
            return false;
        }
        // One of this declaration that is not finished has no arms to compare.
        let present = peel_optional(self.types, closed).0;
        if self.unions.get(&own.own) == Some(&present) {
            return true;
        }
        let pair = (ty, closed);
        if let Some(known) = self.same.open(pair) {
            return known;
        }
        let is_same = self.are_same_arms(&own.own, &arms.own);
        self.same.close(pair, is_same)
    }

    /// Add what the arm `ty` is made of to `arms`; `met` are the unions around it.
    fn take_apart(&self, ty: TypeId, arms: &mut Arms, met: &mut Vec<TypeId>) {
        match self.types.get(ty) {
            Some(Type::Union(inner)) if !met.contains(&ty) => {
                met.push(ty);
                for arm in inner {
                    self.take_apart(*arm, arms, met);
                }
            }
            // `type A = number | A` says nothing of the second arm.
            Some(Type::Union(_)) => {}
            Some(Type::Optional(inner, absence)) if *absence != Absence::Declined => {
                arms.undefined |= *absence == Absence::Undefined;
                arms.null |= *absence == Absence::Null;
                self.take_apart(*inner, arms, met);
            }
            Some(Type::None(Absence::Undefined)) => arms.undefined = true,
            Some(Type::None(Absence::Null)) => arms.null = true,
            Some(kind) => match self.body_of(kind) {
                Some(body) => self.take_apart(body, arms, met),
                None => arms.own.push(ty),
            },
            None => arms.own.push(ty),
        }
    }
}

#[cfg(test)]
#[expect(
    clippy::expect_used,
    clippy::panic,
    reason = "a test fails where its own types are wrong"
)]
mod tests {
    use super::*;
    use crate::type_normalize::{NormalizeOptions, normalize_type};

    /// A table, and a mention of the declaration `Symbol(0)` in it.
    fn table() -> (TypeInterner, TypeId) {
        let mut types = TypeInterner::default();
        let own = types.intern(Type::Class {
            name: Symbol(0),
            args: Vec::new(),
        });
        (types, own)
    }

    #[test]
    fn a_part_that_names_the_declaration_is_the_union_with_its_absence() {
        // type Json = null | number | Json[]
        let (mut types, own) = table();
        let float = types.intern(Type::Float);
        let list = types.intern(Type::List(own));
        let union = types.intern(Type::Union(vec![float, list]));
        let body = types.intern(Type::Optional(union, Absence::Null));

        let json = types.close_recursion(Symbol(0), body);

        let Some(&Type::Optional(union, Absence::Null)) = types.get(json) else {
            panic!("the absence stays outside: {:?}", types.get(json));
        };
        assert!(types.is_part_of_itself(union));
        let list = types.intern(Type::List(json));
        assert_eq!(types.get(union), Some(&Type::Union(vec![float, list])));
        // Written out by hand it is the same type.
        assert_eq!(types.intern(Type::Union(vec![list, float])), union);
        let null = types.intern(Type::NULL);
        assert_eq!(types.intern(Type::Union(vec![null, list, float])), json);
        // The second lowering of the declaration mentions the type and not the name.
        assert_eq!(types.close_recursion(Symbol(0), json), json);
    }

    #[test]
    fn the_same_declaration_elsewhere_is_the_same_type() {
        // type Json = number | Json[], twice, and type Words = string | Words[]
        let (mut types, _) = table();
        let float = types.intern(Type::Float);
        let text = types.intern(Type::String);
        let mut declare = |name: u32, item: TypeId| {
            let own = types.intern(Type::Class {
                name: Symbol(name),
                args: Vec::new(),
            });
            let list = types.intern(Type::List(own));
            let body = types.intern(Type::Union(vec![item, list]));
            types.close_recursion(Symbol(name), body)
        };
        let json = declare(0, float);
        assert_eq!(declare(1, float), json);
        assert_ne!(declare(2, text), json);
        assert!(!types.holds(json, |kind| is_named(kind, Symbol(0))));
    }

    #[test]
    fn a_tuple_with_a_position_more_is_another_type() {
        // type Short = number | [number, Short] and type Long = number | [number, Long, string]
        let (mut types, _) = table();
        let float = types.intern(Type::Float);
        let text = types.intern(Type::String);
        let mut declare = |name: u32, last: &[TypeId]| {
            let own = types.intern(Type::Class {
                name: Symbol(name),
                args: Vec::new(),
            });
            let tuple = types.intern(Type::Tuple([&[float, own], last].concat()));
            let body = types.intern(Type::Union(vec![float, tuple]));
            types.close_recursion(Symbol(name), body)
        };
        let short = declare(0, &[]);
        let long = declare(1, &[text]);
        assert_ne!(long, short);
        assert_eq!(declare(2, &[]), short);
        assert_eq!(declare(3, &[text]), long);
    }

    #[test]
    fn an_opened_union_with_another_arm_is_another_type() {
        // type Json = number | Json[], with a string wherever a number is
        let (mut types, own) = table();
        let float = types.intern(Type::Float);
        let text = types.intern(Type::String);
        let list = types.intern(Type::List(own));
        let body = types.intern(Type::Union(vec![float, list]));
        let json = types.close_recursion(Symbol(0), body);

        assert_eq!(types.opened_union(json), Some((Symbol(0), body)));
        assert_eq!(types.closed_at(Symbol(0), body), json);
        let wider = types.intern(Type::Union(vec![float, text, list]));
        let wide = types.closed_at(Symbol(0), wider);
        let inner = types.intern(Type::List(wide));
        let Some(Type::Union(arms)) = types.get(wide) else {
            panic!("{:?}", types.get(wide));
        };
        assert!(arms.contains(&inner) && arms.contains(&text));
        // Once more it is the same one.
        assert_eq!(types.closed_at(Symbol(0), wider), wide);
    }

    #[test]
    fn a_union_without_a_name_is_closed_where_it_stands() {
        // type Tree = (number | Tree)[]
        let (mut types, own) = table();
        let float = types.intern(Type::Float);
        let union = types.intern(Type::Union(vec![float, own]));
        let body = types.intern(Type::List(union));

        let tree = types.close_recursion(Symbol(0), body);

        let Some(Type::List(item)) = types.get(tree) else {
            panic!("a list stays one: {:?}", types.get(tree));
        };
        assert_eq!(types.get(*item), Some(&Type::Union(vec![float, tree])));
    }

    #[test]
    fn a_nested_union_takes_in_the_arms_of_the_declaration() {
        // type A = (number | A)[] | string
        let (mut types, own) = table();
        let [float, string] = [Type::Float, Type::String].map(|ty| types.intern(ty));
        let inner = types.intern(Type::Union(vec![float, own]));
        let list = types.intern(Type::List(inner));
        let body = types.intern(Type::Union(vec![list, string]));

        let outer = types.close_recursion(Symbol(0), body);

        let Some(Type::Union(arms)) = types.get(outer) else {
            panic!("a union stays one: {:?}", types.get(outer));
        };
        let list = *arms.iter().find(|arm| **arm != string).expect("the list");
        let Some(Type::List(item)) = types.get(list) else {
            panic!("the first arm is the list: {:?}", types.get(list));
        };
        assert_eq!(
            types.get(*item),
            Some(&Type::Union(vec![float, string, list]))
        );
    }

    /// What each of `bodies` is closed, in order.
    fn closed_all(types: &mut TypeInterner, bodies: &[(Symbol, TypeId)]) -> Vec<TypeId> {
        let names = bodies.iter().map(|(name, _)| *name);
        names
            .map(|name| types.close_recursion_among(name, bodies))
            .collect()
    }

    #[test]
    fn a_declaration_without_a_union_is_one_of_a_single_arm() {
        // type L = L[]
        let (mut types, own) = table();
        let body = types.intern(Type::List(own));

        let list = types.close_recursion(Symbol(0), body);

        let arm = types.only_arm(list).expect("one arm");
        assert_eq!(types.get(arm), Some(&Type::List(list)));
        // Opened and closed again, and declared again, it is the same one.
        assert_eq!(types.opened_union(list), Some((Symbol(0), body)));
        assert_eq!(types.closed_at(Symbol(0), body), list);
        assert_eq!(types.only_arm(arm), None);
        // The second lowering mentions the type and not the name.
        assert_eq!(types.close_recursion(Symbol(0), arm), list);
    }

    #[test]
    fn the_absence_of_a_single_arm_stays_outside() {
        // type Link = [number, Link] | null
        let (mut types, own) = table();
        let float = types.intern(Type::Float);
        let pair = types.intern(Type::Tuple(vec![float, own]));
        let body = types.intern(Type::Optional(pair, Absence::Null));

        let link = types.close_recursion(Symbol(0), body);

        let Some(&Type::Optional(present, Absence::Null)) = types.get(link) else {
            panic!("the absence stays outside: {:?}", types.get(link));
        };
        let arm = types.only_arm(present).expect("one arm");
        assert_eq!(types.get(arm), Some(&Type::Tuple(vec![float, link])));
        assert_eq!(types.recursive_alias(link), Some(Symbol(0)));
        // It is in normal form, and so is a union of it and the absence.
        let normal =
            |types: &mut TypeInterner, ty| normalize_type(types, ty, NormalizeOptions::default());
        assert_eq!(normal(&mut types, link), link);
        let null = types.intern(Type::NULL);
        let written = types.intern(Type::Union(vec![present, null]));
        assert_eq!(normal(&mut types, written), link);
    }

    #[test]
    fn a_default_is_made_of_an_arm_that_ends() {
        // type Pair = [Pair, Pair] | Mark; type Only = [Only]
        let (mut types, own) = table();
        let pair = types.intern(Type::Tuple(vec![own, own]));
        let mark = types.intern(Type::Class {
            name: Symbol(7),
            args: Vec::new(),
        });
        let body = types.intern(Type::Union(vec![pair, mark]));
        let only = types.intern(Type::Tuple(vec![own]));

        let plain = types.default_arm(body);
        let pair_ty = types.close_recursion(Symbol(0), body);
        let only = types.close_recursion(Symbol(0), only);

        assert_eq!(plain, Some(pair));
        assert_eq!(types.default_arm(pair_ty), Some(mark));
        assert_eq!(types.default_arm(only), None);
    }

    #[test]
    fn declarations_that_name_each_other_are_closed_together() {
        // type Left = [string, Right] | number; type Right = [Left, Left] | null
        let (mut types, left) = table();
        let right = types.intern(Type::Class {
            name: Symbol(1),
            args: Vec::new(),
        });
        let [float, string] = [Type::Float, Type::String].map(|ty| types.intern(ty));
        let named = types.intern(Type::Tuple(vec![string, right]));
        let pair = types.intern(Type::Tuple(vec![left, left]));
        let bodies = [
            (Symbol(0), types.intern(Type::Union(vec![named, float]))),
            (Symbol(1), types.intern(Type::Optional(pair, Absence::Null))),
        ];

        let closed = closed_all(&mut types, &bodies);

        // The way back from Right to itself passes the union Left, so it needs none.
        let [left, right] = closed[..] else {
            panic!("two declarations")
        };
        assert!(types.is_part_of_itself(left));
        let Some(&Type::Optional(pair, Absence::Null)) = types.get(right) else {
            panic!("{:?}", types.get(right));
        };
        assert_eq!(types.get(pair), Some(&Type::Tuple(vec![left, left])));
        let named = types.intern(Type::Tuple(vec![string, right]));
        assert_eq!(types.get(left), Some(&Type::Union(vec![float, named])));
        // In the other order they are the same two.
        let other: Vec<_> = bodies.iter().rev().copied().collect();
        assert_eq!(closed_all(&mut types, &other), [right, left]);
    }

    #[test]
    fn a_declaration_of_nothing_else_stays_as_it_is() {
        // type A = A
        let (mut types, own) = table();

        assert_eq!(types.close_recursion(Symbol(0), own), own);
    }
}
