//! The recursive type a declaration that names itself is.
//!
//! In `type Json = number | Json[]` the right-hand side is lowered before `Json` has a
//! type, so it mentions the name (`Type::Class` of `Json`, which nothing declares).
//! [`TypeInterner::close_recursion`] puts the type in its place: each union that mentions
//! the name gets an id first and its arms after ([`TypeInterner::reserve_union`]), so an
//! arm can hold the union. A name reached without passing a union (`type L = L[]`) has no
//! id to refer to, and the declaration stays as it was lowered.
//!
//! Whether another declaration closed the same union already is a question that comes back to
//! itself ([`Relation`]).
//!
//! A union is known by its arms once every union and absence among them is taken apart:
//! `(number | A)[]` in `type A = (number | A)[] | string` holds the arms of `A` too. A
//! declaration mentions finitely many types, so there are finitely many such unions.

use std::collections::HashMap;

use crate::type_normalize::{rebuild_optional, wrap_optional};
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
    /// The name it mentions itself by.
    name: Symbol,
    /// Its right-hand side, as it was lowered.
    body: TypeId,
    /// The union with each set of arms.
    unions: HashMap<Vec<TypeId>, TypeId>,
    /// What each type that was met is closed.
    closed: HashMap<TypeId, TypeId>,
    /// Which unions of the right-hand side are one that another declaration closed.
    same: Relation,
}

impl TypeInterner {
    /// The type of the declaration `name`, whose right-hand side was lowered to `body`:
    /// `body` itself unless it mentions the name inside a union.
    pub fn close_recursion(&mut self, name: Symbol, body: TypeId) -> TypeId {
        if !self.holds(body, |kind| is_named(kind, name)) || self.names_openly(name, body) {
            return body;
        }
        let closed = self.closed_at(name, body);
        self.recursive_aliases.push((closed, name));
        closed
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
        let mut closing = Closing {
            types: self,
            name,
            body,
            unions: HashMap::new(),
            closed: HashMap::new(),
            same: Relation::default(),
        };
        closing.closed(body)
    }

    /// Whether a path from `body` to the name passes no union.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a walk names the types it is about"
    )]
    fn names_openly(&self, name: Symbol, body: TypeId) -> bool {
        self.search(body, |_, kind| match kind {
            Type::Union(_) => Step::Past,
            _ => Step::found_or_into(is_named(kind, name)),
        })
    }
}

/// Whether `kind` is a mention of the declaration `name`.
fn is_named(kind: &Type, name: Symbol) -> bool {
    matches!(kind, Type::Class { name: found, args } if *found == name && args.is_empty())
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
            // It may mention the name below, and then is a union of its own.
            Type::Union(_) if self.mentions_name(ty) => self.closed_union(ty),
            Type::Optional(inner, absence) => {
                let inner = self.closed(inner);
                wrap_optional(self.types, inner, absence)
            }
            _ if is_named(&kind, self.name) => self.closed(self.body),
            _ => match kind.try_map_children(|part| Some(self.closed(part))) {
                Some(closed) if closed != kind => self.types.intern(closed),
                _ => ty,
            },
        };
        self.closed.insert(ty, closed);
        closed
    }

    /// Whether `ty` mentions the declaration.
    fn mentions_name(&self, ty: TypeId) -> bool {
        self.types.holds(ty, |kind| is_named(kind, self.name))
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
                let id = self.types.reserve_union(self.name);
                self.unions.insert(arms.own.clone(), id);
                let closed = arms.own.iter().map(|arm| self.closed(*arm)).collect();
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
                .all(|arm| closed.iter().any(|other| self.is_same(*arm, *other)))
            && closed
                .iter()
                .all(|arm| own.iter().any(|other| self.is_same(*other, *arm)))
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
        if is_named(kind, self.name) {
            return self.is_same(self.body, closed);
        }
        let takes_apart = |kind: &Type| match kind {
            Type::Union(_) => true,
            Type::Optional(_, absence) => *absence != Absence::Declined,
            _ => false,
        };
        if !takes_apart(kind) {
            let shape = |kind: &Type| kind.try_map_children(|_| Some(TypeId(0)));
            return shape(kind) == shape(other)
                && kind
                    .children()
                    .zip(other.children())
                    .collect::<Vec<_>>()
                    .into_iter()
                    .all(|(part, closed)| self.is_same(part, closed));
        }
        let (own, arms) = (self.arms_of(ty), self.arms_of(closed));
        if (own.undefined, own.null) != (arms.undefined, arms.null) {
            return false;
        }
        // One of this declaration that is not finished has no arms to compare.
        let present = crate::type_normalize::peel_optional(self.types, closed).0;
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
            Some(kind) if is_named(kind, self.name) => self.take_apart(self.body, arms, met),
            _ => arms.own.push(ty),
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

    #[test]
    fn a_name_outside_a_union_leaves_the_declaration_as_it_is() {
        // type L = L[]
        let (mut types, own) = table();
        let body = types.intern(Type::List(own));

        assert_eq!(types.close_recursion(Symbol(0), body), body);
    }
}
