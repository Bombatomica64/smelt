//! How a union is stored in generated Rust: as its own tagged enum, or erased.
//!
//! A union whose arms all have a concrete Rust type is a generated enum
//! (`SmeltUnionN`); any other renders as the `SmeltUnknown` carrier. This is
//! the one place that decides which. The type renderer asks it
//! (`FunctionEmitter::concrete_union_members`), and so does every question
//! about whether a value of the union is erased
//! ([`crate::generic_bindings::actual_type_is_erased`]): a generic bound to a
//! union has to be instantiated at the type the union's values really have.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal module: `pub(crate)` states the visibility the items really have"
)]

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::Mir;

/// Whether `ty` is a union stored as its own generated enum rather than as
/// `SmeltUnknown`. `is_generic_arm` answers which type parameters are Rust
/// generics the enum may be generic over; an arm of any other one is erased.
pub(crate) fn union_is_concrete(
    mir: &Mir,
    ty: TypeId,
    is_generic_arm: &dyn Fn(Symbol) -> bool,
) -> bool {
    matches!(mir.types.get(ty), Some(Type::Union(arms)) if arms.len() >= 2
        && arms
            .iter()
            .all(|arm| union_member_is_concrete(mir, *arm, is_generic_arm)))
}

/// Whether `ty` keeps a union that has it as an arm from being erased, where no
/// type parameter does.
pub(crate) fn arm_is_concrete(mir: &Mir, ty: TypeId) -> bool {
    union_member_is_concrete(mir, ty, &|_| false)
}

/// Determine whether a union member can be stored without runtime erasure.
fn union_member_is_concrete(
    mir: &Mir,
    ty: TypeId,
    is_generic_arm: &dyn Fn(Symbol) -> bool,
) -> bool {
    match mir.types.get(ty) {
        // A mapped type is stored and rendered as its base.
        Some(Type::Mapped(base)) => union_member_is_concrete(mir, *base, is_generic_arm),
        Some(Type::Unknown | Type::IndexedAccess { .. } | Type::Never) | None => false,
        Some(Type::PyValue) => true,
        // A type parameter of a function that lifts it to a Rust generic
        // is an arm like any other: the union is a generic enum over it
        // (`SmeltUnionN<T>`), which the function spells with its own `T`
        // and a call site at its bindings (`call_result_at`). A parameter
        // that stays erased keeps the union erased, as before
        // (`docs/design/record-identity.md`, generic unions).
        Some(Type::TypeParam { name }) => is_generic_arm(*name),
        // A union nested under a container arm (`number | (number |
        // number[])[]`, the element type of `[1, [2, [3]]]`) is stored as
        // its own generated enum when that union is concrete too. A bare
        // union directly in a union is flattened away by normalization.
        Some(Type::Union(_)) => union_is_concrete(mir, ty, is_generic_arm),
        Some(Type::Class { name, .. }) => !crate::classes::class_name_renders_erased(mir, *name),
        Some(
            container @ (Type::List(_)
            | Type::Set(_)
            | Type::Future(_)
            | Type::Dict(_, _)
            | Type::JsMap(_, _)
            | Type::Tuple(_)
            | Type::Function(_)
            | Type::GeneratorResult { .. }),
        ) => {
            // A key type of only `None` is what a `{}` that nothing fills has, and
            // no Rust type says which dictionary that is.
            let is_never_filled = matches!(container, Type::Dict(key, _) if matches!(mir.types.get(*key), Some(Type::None(_))));
            let may_be_absent = crate::stdlib::is_python(mir)
                || matches!(
                    container,
                    Type::List(_) | Type::Set(_) | Type::Dict(_, _) | Type::JsMap(_, _)
                );
            !is_never_filled
                && container
                    .children()
                    .all(|child| part_is_concrete(mir, child, may_be_absent, is_generic_arm))
        }
        Some(Type::Generator {
            yield_ty,
            return_ty,
            ..
        }) => {
            union_member_is_concrete(mir, *yield_ty, is_generic_arm)
                // One that returns nothing (`Iterator<T>`) completes with `()`.
                && (matches!(mir.types.get(*return_ty), Some(Type::None(_)))
                    || union_member_is_concrete(mir, *return_ty, is_generic_arm))
            // The caller-provided `.next(value)` type is not stored in the
            // generated wrapper, so a dynamic next-input boundary does not
            // make the generator value itself an erased runtime object.
        }
        Some(
            Type::Bool
            | Type::Int
            | Type::PyInt
            | Type::FixedInt(_)
            | Type::BigInt
            | Type::Float
            | Type::String
            | Type::Variants(_)
            | Type::PyStr
            | Type::Symbol
            | Type::PropKey,
        ) => true,
        // Nullish unions remain `Option`/erased-boundary work. Keeping them
        // out of tagged unions preserves missing-property/default semantics;
        // the concrete-union feature targets distinct value-bearing arms.
        Some(Type::None(_) | Type::Optional(..)) => false,
    }
}

/// Whether `ty`, a part of a container that is a union's arm, is stored without
/// runtime erasure. An item of a list, set, map or record may be absent like any
/// other value (`Set<number | null> | number`), and so may any part in Python
/// (`tuple[None, str] | tuple[int, str]`): only an arm that may be absent itself
/// is the union's `Option`.
fn part_is_concrete(
    mir: &Mir,
    ty: TypeId,
    may_be_absent: bool,
    is_generic_arm: &dyn Fn(Symbol) -> bool,
) -> bool {
    match mir.types.get(ty) {
        Some(Type::None(_)) if may_be_absent => true,
        Some(Type::Optional(inner, _)) if may_be_absent => {
            part_is_concrete(mir, *inner, may_be_absent, is_generic_arm)
        }
        _ => union_member_is_concrete(mir, ty, is_generic_arm),
    }
}
