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

use smelt_hir::{Step, Symbol, Type, TypeId};
use smelt_mir::Mir;

/// Whether `ty` is a union stored as its own generated enum rather than as
/// `SmeltUnknown`. `is_generic_arm` answers which type parameters are Rust
/// generics the enum may be generic over; an arm of any other one is erased.
pub(crate) fn union_is_concrete(
    mir: &Mir,
    ty: TypeId,
    is_generic_arm: &dyn Fn(Symbol) -> bool,
) -> bool {
    matches!(mir.types.get(ty), Some(Type::Union(_)))
        && !mir
            .types
            .search(ty, |_, kind| arm_step(mir, kind, is_generic_arm))
}

/// The parts of an arm that have to be concrete for the arm to be, `Found` when it is not
/// one that is.
fn arm_step(mir: &Mir, kind: &Type, is_generic_arm: &dyn Fn(Symbol) -> bool) -> Step {
    match kind {
        // A mapped type is stored and rendered as its base.
        Type::Mapped(base) => concrete_parts(mir, [*base], false),
        Type::Unknown | Type::IndexedAccess { .. } | Type::Never => Step::Found,
        Type::PyValue => Step::Past,
        // A type parameter of a function that lifts it to a Rust generic
        // is an arm like any other: the union is a generic enum over it
        // (`SmeltUnionN<T>`), which the function spells with its own `T`
        // and a call site at its bindings (`call_result_at`). A parameter
        // that stays erased keeps the union erased, as before
        // (`docs/design/record-identity.md`, generic unions).
        Type::TypeParam { name } => Step::found(!is_generic_arm(*name)),
        // A union nested under a container arm (`number | (number |
        // number[])[]`, the element type of `[1, [2, [3]]]`) is stored as
        // its own generated enum when that union is concrete too. A bare
        // union directly in a union is flattened away by normalization.
        // One with a single arm is a declaration that names itself (`type Nest = Nest[]`).
        Type::Union(arms) if arms.is_empty() || absence_tells_apart(mir, arms) => Step::Found,
        Type::Union(arms) => concrete_parts(mir, arms.iter().copied(), false),
        Type::Class { name, .. } => {
            Step::found(crate::classes::class_name_renders_erased(mir, *name))
        }
        container @ (Type::List(_)
        | Type::Set(_)
        | Type::Future(_)
        | Type::Dict(_, _)
        | Type::JsMap(_, _)
        | Type::Tuple(_)
        | Type::Function(_)
        | Type::GeneratorResult { .. }) => {
            // A key type of only `None` is what a `{}` that nothing fills has, and
            // no Rust type says which dictionary that is.
            let is_never_filled = matches!(container, Type::Dict(key, _) if matches!(mir.types.get(*key), Some(Type::None(_))));
            let may_be_absent = crate::stdlib::is_python(mir)
                || matches!(
                    container,
                    Type::List(_)
                        | Type::Set(_)
                        | Type::Dict(_, _)
                        | Type::JsMap(_, _)
                        | Type::Tuple(_)
                );
            if is_never_filled {
                return Step::Found;
            }
            concrete_parts(mir, container.children(), may_be_absent)
        }
        Type::Generator {
            yield_ty,
            return_ty,
            ..
        } => {
            // One that returns nothing (`Iterator<T>`) completes with `()`.
            let returned = Some(*return_ty)
                .filter(|returned| !matches!(mir.types.get(*returned), Some(Type::None(_))));
            // The caller-provided `.next(value)` type is not stored in the
            // generated wrapper, so a dynamic next-input boundary does not
            // make the generator value itself an erased runtime object.
            concrete_parts(mir, std::iter::once(*yield_ty).chain(returned), false)
        }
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
        | Type::PropKey => Step::Past,
        // Nullish unions remain `Option`/erased-boundary work. Keeping them
        // out of tagged unions preserves missing-property/default semantics;
        // the concrete-union feature targets distinct value-bearing arms.
        Type::None(_) | Type::Optional(..) => Step::Found,
    }
}

/// Whether only what is absent tells two arrays among `arms` apart, as in
/// `[Error, undefined] | [undefined, number]`: a value does not say which of the two it is.
/// Python's tuples are told apart by what they hold.
fn absence_tells_apart(mir: &Mir, arms: &[TypeId]) -> bool {
    let is_array = |arm: &&TypeId| {
        let kind = mir.types.get(**arm);
        matches!(kind, Some(Type::Tuple(_) | Type::List(_)))
    };
    let may_miss = |arm: &TypeId| match mir.types.get(*arm) {
        Some(Type::Tuple(items)) => items.iter().any(|item| {
            let kind = mir.types.get(*item);
            matches!(kind, Some(Type::None(_) | Type::Optional(..)))
        }),
        _ => false,
    };
    !crate::stdlib::is_python(mir)
        && arms.iter().filter(is_array).count() > 1
        && arms.iter().any(may_miss)
}

/// `parts` as what a walk goes on with: `Found` when one can be absent, unless it
/// `may_be`, and then what it is when present.
fn concrete_parts(mir: &Mir, parts: impl IntoIterator<Item = TypeId>, may_be_absent: bool) -> Step {
    let mut held = Vec::new();
    for part in parts {
        let present = if may_be_absent {
            smelt_hir::type_normalize::peel_optional(&mir.types, part).0
        } else {
            part
        };
        match mir.types.get(present) {
            Some(Type::None(_)) if may_be_absent => {}
            Some(Type::None(_) | Type::Optional(..)) | None => return Step::Found,
            Some(_) => held.push(present),
        }
    }
    Step::Each(held)
}

/// Whether `ty` keeps a union that has it as an arm from being erased, where no
/// type parameter does.
pub(crate) fn arm_is_concrete(mir: &Mir, ty: TypeId) -> bool {
    !mir.types
        .search(ty, |_, kind| arm_step(mir, kind, &|_| false))
}
