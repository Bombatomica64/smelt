//! Existence checks: the "does this reference exist" validation of rvalues,
//! operands, places, callees and locals used by structural validation and the
//! definite-assignment checker.

use crate::{BodyOwner, Callee, GlobalProjection, Mir, MirBody, Operand, Place, Rvalue};

use super::{ValidationError, error, local_index, owner_name};

/// Validate that IDs referenced by an rvalue point to existing MIR entities.
pub(super) fn validate_rvalue_exists(
    mir: &Mir,
    body: MirBody<'_>,
    value: &Rvalue,
    errors: &mut Vec<ValidationError>,
) {
    value.reads(|operand| validate_operand_exists(mir, body, operand, errors));
    if let Rvalue::Closure { id, .. } = value
        && mir
            .closures
            .get(usize::try_from(id.0).unwrap_or(usize::MAX))
            .is_none()
    {
        errors.push(error(format!(
            "closure rvalue references unknown closure {id:?}"
        )));
    }
    if let Rvalue::GlobalGet { global }
    | Rvalue::GlobalSet { global, .. }
    | Rvalue::GlobalTextPush { global, .. } = value
    {
        validate_global_exists(mir, *global, errors);
    }
}

/// Ensure a global index names an entry of [`Mir::globals`].
fn validate_global_exists(mir: &Mir, global: u32, errors: &mut Vec<ValidationError>) {
    if mir.global(global).is_none() {
        errors.push(error(format!("MIR references unknown global {global}")));
    }
}

/// Validate that IDs referenced by an operand point to existing MIR entities.
pub(super) fn validate_operand_exists(
    mir: &Mir,
    body: MirBody<'_>,
    operand: &Operand,
    errors: &mut Vec<ValidationError>,
) {
    match operand {
        Operand::Copy(place) | Operand::Move(place) => {
            validate_place_exists(mir, body, place, errors);
        }
        Operand::Const(_) => {}
    }
}

/// Validate that a place references valid locals and projected fields.
pub(super) fn validate_place_exists(
    mir: &Mir,
    body: MirBody<'_>,
    place: &Place,
    errors: &mut Vec<ValidationError>,
) {
    match place {
        Place::Local(local) => {
            validate_local_exists(body, *local, errors);
        }
        Place::Field { base, .. } => validate_local_exists(body, *base, errors),
        Place::Index {
            base,
            index,
            bounds,
            ..
        } => {
            validate_local_exists(body, *base, errors);
            validate_operand_exists(mir, body, index, errors);
            if !bounds.is_total() {
                validate_proven_in_bounds(mir, body, *base, index, errors);
            }
        }
        // There is no base local; the base is an index into `Mir::globals`,
        // checked for range, and the index operand is checked like any other.
        Place::Global { base, projection } => {
            validate_global_exists(mir, *base, errors);
            if let GlobalProjection::Index { index, .. } = projection {
                validate_operand_exists(mir, body, index, errors);
            }
        }
    }
}

/// A read or store marked [`crate::IndexBounds::ProvenInBounds`] must be one codegen can
/// index directly: a list base, and a `FixedInt` local or a constant that names
/// a slot as the index. Anything else means the analysis marked a shape its proof does not cover.
fn validate_proven_in_bounds(
    mir: &Mir,
    body: MirBody<'_>,
    base: crate::LocalId,
    index: &Operand,
    errors: &mut Vec<ValidationError>,
) {
    let type_of = |local: crate::LocalId| {
        body.locals
            .get(local_index(local))
            .and_then(|decl| mir.types.get(decl.ty))
    };
    let list_base = matches!(type_of(base), Some(smelt_hir::Type::List(_)));
    let integer_index = match index {
        Operand::Const(constant) => constant.list_slot().is_some(),
        Operand::Copy(_) | Operand::Move(_) => index
            .local()
            .is_some_and(|local| matches!(type_of(local), Some(smelt_hir::Type::FixedInt(_)))),
    };
    if !(list_base && integer_index) {
        errors.push(error(format!(
            "{:?} marks the element of {base:?} at {index:?} proven in bounds, but only a list base with a FixedInt or constant index can be",
            body.owner
        )));
    }
}

/// Validate that a callee target exists and references valid receiver places.
pub(super) fn validate_callee_exists(
    mir: &Mir,
    body: MirBody<'_>,
    callee: &Callee,
    errors: &mut Vec<ValidationError>,
) {
    match callee {
        Callee::Static(func, type_args) => match mir.function(*func) {
            Some(function) => {
                if !type_args.fit(mir.own_type_params(function)) {
                    errors.push(error(format!(
                        "{} calls {} at type arguments {type_args}, which are not one per type parameter it declares, in order",
                        owner_name(mir, body.owner),
                        owner_name(mir, BodyOwner::Function(*func)),
                    )));
                }
                for ty in type_args.types() {
                    if mir.types.get(ty).is_none() {
                        errors.push(error(format!(
                            "a type argument of {} references unknown type {ty:?}",
                            owner_name(mir, BodyOwner::Function(*func)),
                        )));
                    }
                }
            }
            None => errors.push(error(format!("call references unknown function {func:?}"))),
        },
        Callee::BaseInit(func) => {
            if mir.function(*func).is_none() {
                errors.push(error(format!("call references unknown function {func:?}")));
            }
        }
        Callee::Indirect(operand) => {
            validate_operand_exists(mir, body, operand, errors);
        }
        Callee::Op(op, _) => {
            op.reads(|operand| validate_operand_exists(mir, body, operand, errors));
        }
        Callee::Builtin(_) => {}
    }
}

/// Ensure a local ID points to an existing local declaration.
pub(super) fn validate_local_exists(
    body: MirBody<'_>,
    local: crate::LocalId,
    errors: &mut Vec<ValidationError>,
) {
    if body.locals.get(local_index(local)).is_none() {
        errors.push(error(format!(
            "{:?} references unknown local {:?}",
            body.owner, local
        )));
    }
}
