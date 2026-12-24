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
//! Node<B>` in another), the one with the most parameters is the enum of them
//! all, and the first of the type table among equals.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal module: `pub(crate)` states the visibility the items really have"
)]

use std::collections::HashMap;

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::Mir;

/// The unions the fields of generic declarations are declared with.
#[derive(Debug, Default)]
pub(crate) struct FieldUnions {
    /// Each such union and its parameters, by the shape its instances share; the
    /// ones with the most parameters first.
    by_shape: HashMap<Vec<ArmShape>, Vec<(TypeId, usize)>>,
}

/// A union as the instance of a generic one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UnionInstance {
    /// The union whose enum stores it.
    pub(crate) generic: TypeId,
    /// The type each parameter of `generic` stands for.
    arguments: HashMap<Symbol, TypeId>,
}

impl UnionInstance {
    /// The type the parameter `name` of the generic union stands for.
    pub(crate) fn argument(&self, name: Symbol) -> Option<TypeId> {
        self.arguments.get(&name).copied()
    }
}

/// What an arm of a union and the same arm of its instances have in common.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum ArmShape {
    /// The class or interface it names.
    Nominal(Symbol),
    /// Any other type: the arms themselves decide.
    Other,
}

impl FieldUnions {
    /// The field unions of `mir`'s generic classes and interfaces.
    pub(crate) fn of(mir: &Mir) -> Self {
        let mut pending: Vec<TypeId> = Vec::new();
        for class in &mir.classes {
            if !class.type_params.is_empty() {
                pending.extend(class.fields.iter().map(|field| field.ty));
            }
        }
        for interface in &mir.interfaces {
            if !interface.type_params.is_empty() {
                pending.extend(interface.fields.iter().map(|field| field.ty));
            }
        }
        let mut unions = Self::default();
        let mut seen = std::collections::HashSet::new();
        while let Some(ty) = pending.pop() {
            if !seen.insert(ty) {
                continue;
            }
            let Some(kind) = mir.types.get(ty) else {
                continue;
            };
            pending.extend(kind.children());
            if let Type::Union(arms) = kind {
                let mut params = std::collections::HashSet::new();
                collect_params(mir, ty, &mut params);
                if !params.is_empty() {
                    unions
                        .by_shape
                        .entry(union_shape(mir, arms))
                        .or_default()
                        .push((ty, params.len()));
                }
            }
        }
        for same_shape in unions.by_shape.values_mut() {
            same_shape.sort_by_key(|(ty, params)| (std::cmp::Reverse(*params), ty.0));
        }
        unions
    }

    /// The generic union `ty` is an instance of, when the enum that stores it is
    /// another union's. `is_stored` answers whether a union has an enum.
    pub(crate) fn instance(
        &self,
        mir: &Mir,
        ty: TypeId,
        is_stored: &dyn Fn(TypeId) -> bool,
    ) -> Option<UnionInstance> {
        let Some(Type::Union(arms)) = mir.types.get(ty) else {
            return None;
        };
        self.by_shape
            .get(&union_shape(mir, arms))?
            .iter()
            .filter(|(generic, _)| *generic == ty || is_stored(*generic))
            .find_map(|(generic, _)| {
                let mut arguments = HashMap::new();
                binds(mir, *generic, ty, &mut arguments).then_some(UnionInstance {
                    generic: *generic,
                    arguments,
                })
            })
            .filter(|instance| instance.generic != ty)
    }
}

/// The shape of a union with `arms`.
fn union_shape(mir: &Mir, arms: &[TypeId]) -> Vec<ArmShape> {
    arms.iter()
        .map(|arm| {
            if let Some(Type::Class { name, .. }) = mir.types.get(*arm) {
                ArmShape::Nominal(*name)
            } else {
                ArmShape::Other
            }
        })
        .collect()
}

/// Add the type parameters `ty` mentions to `params`.
fn collect_params(mir: &Mir, ty: TypeId, params: &mut std::collections::HashSet<Symbol>) {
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
    if let Type::TypeParam { name } = declared {
        return *arguments.entry(*name).or_insert(instance) == instance;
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

#[cfg(test)]
mod tests;
