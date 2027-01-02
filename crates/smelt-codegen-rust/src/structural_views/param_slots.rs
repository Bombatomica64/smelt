//! Records handed to a slot over a type parameter.
//!
//! ```ts
//! function clear<T>(box: Box<T>, items: T[]): void { box.value = items[items.length]!; }
//! const named: Box<string> = { value: "a" };
//! clear(named, ["a"]);
//! ```
//!
//! Where `T` is a Rust generic, the call binds it to `string` and hands `named` over as it
//! is. Where it is erased, the slot is a `Box<unknown>`, and the same object is seen at
//! other type arguments ([`crate::view_retarget`]). Which of the two it is follows from
//! the generic decision, which is made in the light of the views. So the views are planned
//! with the parameters known to be erased, none at first, and they keep the slots over the
//! others: when the decision erases one that a kept slot needs, the program is planned
//! again (`Kept` in `crate::prepared`).

use std::collections::HashSet;

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::Mir;

use crate::generic_bindings::{
    CalleeTypeParamBindings, substituted_type_id_interning, visit_type_params,
};

/// The slots over type parameters that a record is handed to, by the type of the record
/// and of the slot, but for those the plan has a crossing for.
#[derive(Debug, Default)]
pub(super) struct ParamSlots {
    /// The records and classes that can be seen at other type arguments
    /// ([`crate::view_retarget::wrapped_records`],
    /// [`crate::view_retarget::classes_seen_whole`]).
    wrapped: HashSet<Symbol>,
    /// The slots.
    waiting: HashSet<(TypeId, TypeId)>,
    /// The types of the slots that a record crosses into, their erased parameters as the
    /// erased value.
    crossed: HashSet<TypeId>,
}

impl ParamSlots {
    /// None yet, for a program with these records `wrapped`.
    pub(super) fn of(wrapped: HashSet<Symbol>) -> Self {
        Self {
            wrapped,
            ..Self::default()
        }
    }

    /// Whether the record of type `held` crosses to other type arguments in `slot` with
    /// the parameters `erased`; one that does not is kept.
    pub(super) fn crosses(
        &mut self,
        mir: &Mir,
        (held, slot): (TypeId, TypeId),
        erased: &HashSet<Symbol>,
    ) -> bool {
        let is_crossing = crosses(mir, (held, slot), erased);
        if is_crossing {
            if let Some(seen) = erased_type(mir, slot, erased) {
                self.see_crossed(mir, seen, &mut HashSet::new());
            }
        } else {
            self.waiting.insert((held, slot));
        }
        is_crossing
    }

    /// Adds each record in `ty` to those crossed into, and what it holds: the program
    /// may write that through the record. Those `within` are being added.
    fn see_crossed(&mut self, mir: &Mir, ty: TypeId, within: &mut HashSet<Symbol>) {
        let Some(kind) = mir.types.get(ty) else {
            return;
        };
        for part in kind.children() {
            self.see_crossed(mir, part, within);
        }
        let Type::Class { name, args } = kind else {
            return;
        };
        self.crossed.insert(ty);
        if !within.insert(*name) {
            return;
        }
        let params = super::record_type_params(mir, *name);
        let mut bindings = CalleeTypeParamBindings::unbound(params.iter().copied());
        for (param, arg) in params.iter().zip(args) {
            bindings.state(*param, *arg);
        }
        for (_, declared) in crate::view_retarget::handed_properties(mir, *name) {
            if let Some(held) = substituted_type_id_interning(mir, declared, &bindings) {
                self.see_crossed(mir, held, within);
            }
        }
        within.remove(name);
    }

    /// The types of the slots that a record crosses into at its call.
    pub(super) fn crossed(&self) -> impl Iterator<Item = TypeId> + '_ {
        self.crossed.iter().copied()
    }

    /// Whether `record`, a record or a class, can be seen at other type arguments with all
    /// it holds.
    pub(super) fn sees_whole(&self, record: Symbol) -> bool {
        self.wrapped.contains(&record)
    }

    /// The classes among those that an object of crosses into a slot at its call.
    pub(super) fn crossed_classes<'plan>(
        &'plan self,
        mir: &'plan Mir,
    ) -> impl Iterator<Item = Symbol> + 'plan {
        self.crossed
            .iter()
            .filter_map(|ty| match mir.types.get(*ty) {
                Some(Type::Class { name, .. })
                    if self.sees_whole(*name)
                        && crate::classes::find_class(mir, *name).is_some() =>
                {
                    Some(*name)
                }
                _ => None,
            })
    }

    /// Whether a kept slot would be one of other type arguments if each type parameter that
    /// can be erased were: if not, no decision matters.
    ///
    /// The decision is about the type parameters of functions
    /// (`ProvisionalPlan::erased_params`). One that a class declares for itself is in the
    /// slots of its own methods (`new Cache<T>()` in `Cache<T>`), and never erased there.
    pub(super) fn has_waiting(&self, mir: &Mir) -> bool {
        let of_functions: HashSet<Symbol> = mir
            .functions
            .iter()
            .flat_map(|function| function.type_params.iter().map(|param| param.name))
            .collect();
        let mut params = HashSet::new();
        for (_, slot) in &self.waiting {
            visit_type_params(mir, *slot, &mut |name| {
                if of_functions.contains(&name) {
                    params.insert(name);
                }
                false
            });
        }
        self.wait_for(mir, &params)
    }

    /// Whether a kept slot is one of other type arguments with the parameters `erased`,
    /// for a record that can be seen at them.
    pub(super) fn wait_for(&self, mir: &Mir, erased: &HashSet<Symbol>) -> bool {
        !erased.is_empty()
            && self.waiting.iter().any(|(held, slot)| {
                crosses(mir, (*held, *slot), erased)
                    && matches!(mir.types.get(*slot), Some(Type::Class { name, .. })
                        if self.wrapped.contains(name))
            })
    }
}

/// `ty` with the parameters `erased` as the erased value.
fn erased_type(mir: &Mir, ty: TypeId, erased: &HashSet<Symbol>) -> Option<TypeId> {
    let unknown = mir.types.intern_late(Type::Unknown);
    let mut bindings = CalleeTypeParamBindings::unbound(erased.iter().copied());
    for name in erased {
        bindings.state(*name, unknown);
    }
    substituted_type_id_interning(mir, ty, &bindings)
}

/// Whether some type argument of `slot` names a parameter of `erased` and is another type
/// than that of the record `held`.
fn crosses(mir: &Mir, (held, slot): (TypeId, TypeId), erased: &HashSet<Symbol>) -> bool {
    let (Some(Type::Class { args: given, .. }), Some(Type::Class { args: wanted, .. })) =
        (mir.types.get(held), mir.types.get(slot))
    else {
        return false;
    };
    given.iter().zip(wanted).any(|(from, to)| {
        visit_type_params(mir, *to, &mut |name| erased.contains(&name))
            && !is_same(mir, (*from, *to), erased)
    })
}

/// Whether two types are one where each of the parameters `erased` is an erased value.
fn is_same(mir: &Mir, (left, right): (TypeId, TypeId), erased: &HashSet<Symbol>) -> bool {
    if left == right {
        return true;
    }
    let (Some(one), Some(other)) = (mir.types.get(left), mir.types.get(right)) else {
        return false;
    };
    let is_erased = |ty: &Type| {
        *ty == Type::Unknown
            || matches!(ty, Type::TypeParam { name } if name.is_own_param() || erased.contains(name))
    };
    if is_erased(one) || is_erased(other) {
        return is_erased(one) && is_erased(other);
    }
    // The two with the same type for each part.
    let around = |ty: &Type| ty.try_map_children(|_| Some(left));
    around(one) == around(other)
        && one
            .children()
            .zip(other.children())
            .all(|(from, to)| is_same(mir, (from, to), erased))
}
