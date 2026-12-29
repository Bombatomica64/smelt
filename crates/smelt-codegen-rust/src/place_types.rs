//! The declared types of the places a MIR body reads, without emitter state.
#![expect(
    clippy::redundant_pub_crate,
    reason = "the crate-wide class passes read these"
)]

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{
    BasicBlock, Callee, GlobalProjection, LocalDecl, LocalId, Mir, Operand, Place, Rvalue,
    Terminator,
};

use crate::classify::strip_optionals;

/// The type of the slot `operand` reads; a constant reads none.
pub(crate) fn operand_ty(mir: &Mir, locals: &[LocalDecl], operand: &Operand) -> Option<TypeId> {
    place_ty(mir, locals, operand.place()?)
}

/// The declared type of `local`, without its optional layers.
pub(crate) fn local_ty(mir: &Mir, locals: &[LocalDecl], local: LocalId) -> Option<TypeId> {
    crate::classify::declared_local_type(locals, local).map(|ty| strip_optionals(mir, ty))
}

/// The type of the slot `place` names.
pub(crate) fn place_ty(mir: &Mir, locals: &[LocalDecl], place: &Place) -> Option<TypeId> {
    match place {
        Place::Local(local) => local_ty(mir, locals, *local),
        Place::Field { field, .. }
        | Place::Global {
            projection: GlobalProjection::Field(field),
            ..
        } => field_ty(mir, owner_ty(mir, locals, place)?, *field),
        Place::Index { base, .. } => element_ty(mir, local_ty(mir, locals, *base)?),
        Place::Global {
            base,
            projection: GlobalProjection::Index { .. },
        } => element_ty(mir, strip_optionals(mir, mir.global(*base)?.ty)),
    }
}

/// The type of the slot `place` names, where a field has the type its record's
/// type arguments give it: the `value: V` of a `Cell<V>` is a `T` in a `Cell<T>`.
pub(crate) fn settled_ty(mir: &Mir, locals: &[LocalDecl], place: &Place) -> Option<TypeId> {
    let declared = place_ty(mir, locals, place)?;
    let Some(Type::Class { name, args }) =
        owner_ty(mir, locals, place).and_then(|owner| mir.types.get(owner))
    else {
        return Some(declared);
    };
    let given = crate::structural_views::record_type_params(mir, *name)
        .into_iter()
        .zip(args.iter().copied())
        .collect();
    Some(crate::generic_bindings::substitute_existing_type(
        mir, declared, &given,
    ))
}

/// The type of the value whose field `place` names.
pub(crate) fn owner_ty(mir: &Mir, locals: &[LocalDecl], place: &Place) -> Option<TypeId> {
    match place {
        Place::Field { base, .. } => local_ty(mir, locals, *base),
        Place::Global {
            base,
            projection: GlobalProjection::Field(_),
        } => mir
            .global(*base)
            .map(|global| strip_optionals(mir, global.ty)),
        Place::Local(_) | Place::Index { .. } | Place::Global { .. } => None,
    }
}

/// The declared type of the field `field` of the record type `record`.
pub(crate) fn field_ty(mir: &Mir, record: TypeId, field: Symbol) -> Option<TypeId> {
    let Some(Type::Class { name, .. }) = mir.types.get(record) else {
        return None;
    };
    crate::classify::record_field_type(mir, *name, field)
}

/// The type of what indexing a `container` answers.
pub(crate) fn element_ty(mir: &Mir, container: TypeId) -> Option<TypeId> {
    match mir.types.get(container) {
        Some(Type::List(element) | Type::Dict(_, element) | Type::JsMap(_, element)) => {
            Some(*element)
        }
        _ => None,
    }
}

/// The types of the objects a change of whose properties their integrity level may
/// refuse (`Object.freeze`), with an error that names the object's class.
pub(crate) fn guarded_types(mir: &Mir) -> Vec<TypeId> {
    let guarded = |locals: &[LocalDecl], blocks: &[BasicBlock]| -> Vec<TypeId> {
        blocks
            .iter()
            .filter_map(|block| {
                if let Some(Terminator::Call {
                    callee: Callee::Op(op, _),
                    ..
                }) = &block.terminator
                    && let Rvalue::ObjectIntegrityGuard { object, .. } = &**op
                {
                    operand_ty(mir, locals, object)
                } else {
                    None
                }
            })
            .collect()
    };
    let functions = mir
        .functions
        .iter()
        .flat_map(|function| guarded(&function.locals, &function.blocks));
    let closures = mir
        .closures
        .iter()
        .flat_map(|closure| guarded(&closure.locals, &closure.blocks));
    functions.chain(closures).collect()
}
