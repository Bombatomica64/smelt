//! The classes and protocols that bound the type parameters each body spells.
//!
//! ```python
//! def label[A: Named](a: A) -> str:
//!     return a.name
//! ```
//!
//! `a.name` is an attribute of `Named`, whatever class the caller gives. A name
//! like `A` belongs to the function or the class that writes it, so what it is
//! bounded by is asked of a body and not of the program.

#![allow(
    clippy::redundant_pub_crate,
    reason = "module-private helpers are shared with the lowering through crate visibility"
)]

use std::collections::HashMap;

use smelt_hir::{Body, Crate, ExprKind, FunctionOwner, Item, Symbol, Type, TypeId, TypeParamDef};

/// The bounded type parameters of each body, by the body's index.
pub(crate) struct ParamBounds {
    /// The class or protocol of each parameter, by its name.
    by_body: Vec<HashMap<Symbol, Symbol>>,
}

impl ParamBounds {
    /// The bounds in every body of `krate`.
    pub(crate) fn of(krate: &Crate) -> Self {
        let mut by_body = vec![HashMap::new(); krate.bodies.len()];
        for item in &krate.items {
            let Item::Function(function) = item else {
                continue;
            };
            let Some(body) = function.body else {
                continue;
            };
            let (FunctionOwner::Constructor { class }
            | FunctionOwner::ClassMethod { class, .. }
            | FunctionOwner::ClassStaticMethod { class, .. }) = function.owner
            else {
                spread(
                    krate,
                    body.0,
                    &bounds_of(krate, &function.type_params),
                    &mut by_body,
                );
                continue;
            };
            let mut found = krate
                .items
                .iter()
                .find_map(|candidate| match candidate {
                    Item::Class(owner) if owner.name == class => Some(&owner.type_params),
                    _ => None,
                })
                .map_or_else(HashMap::new, |params| bounds_of(krate, params));
            for param in &function.type_params {
                found.remove(&param.name);
            }
            found.extend(bounds_of(krate, &function.type_params));
            spread(krate, body.0, &found, &mut by_body);
        }
        Self { by_body }
    }

    /// The class or protocol whose attributes a value of type `ty` has in the body
    /// at `body`, and whether it is what bounds the value's type parameter.
    pub(crate) fn attributes_of(
        &self,
        krate_types: &smelt_hir::TypeInterner,
        body: usize,
        ty: TypeId,
    ) -> Option<(Symbol, bool)> {
        match krate_types.get(ty)? {
            Type::Class { name, .. } => Some((*name, false)),
            Type::TypeParam { name } => Some((*self.by_body.get(body)?.get(name)?, true)),
            _ => None,
        }
    }
}

/// The classes and protocols that bound `params`.
fn bounds_of(krate: &Crate, params: &[TypeParamDef]) -> HashMap<Symbol, Symbol> {
    let bounded = params
        .iter()
        .filter_map(|param| match krate.types.get(param.constraint?)? {
            Type::Class { name, args } if args.is_empty() => Some((param.name, *name)),
            _ => None,
        });
    bounded.collect()
}

/// Give the body at `id`, and the closures made in it, the bounds `found`.
fn spread(
    krate: &Crate,
    id: u32,
    found: &HashMap<Symbol, Symbol>,
    by_body: &mut [HashMap<Symbol, Symbol>],
) {
    if found.is_empty() {
        return;
    }
    let mut pending = vec![id];
    while let Some(next) = pending.pop() {
        let Ok(index) = usize::try_from(next) else {
            continue;
        };
        let (Some(slot), Some(body)) = (by_body.get_mut(index), krate.bodies.get(index)) else {
            continue;
        };
        slot.clone_from(found);
        pending.extend(closures_in(body));
    }
}

/// The bodies of the closures that `body` makes.
fn closures_in(body: &Body) -> impl Iterator<Item = u32> {
    body.exprs.iter().filter_map(|expr| match &expr.kind {
        ExprKind::Closure(closure) => Some(closure.body.0),
        _ => None,
    })
}
