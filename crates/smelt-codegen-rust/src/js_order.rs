//! What a JavaScript sort asks of the items it orders, read off the MIR.
#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible items are shared with the demand scan and the emitter"
)]

use smelt_hir::{Absence, Type, TypeArgumentValue, TypeArguments, TypeId, TypeInterner};
use smelt_mir::{
    Callee, FuncId, HirOrigin, LocalDecl, Mir, MirBody, Operand, Rvalue, Statement, Terminator,
};

/// The type of the items `value` orders by their text, as a JavaScript sort
/// whose comparator is, or may be, absent does.
pub(crate) fn ordered_by_text(mir: &Mir, locals: &[LocalDecl], value: &Rvalue) -> Option<TypeId> {
    let Rvalue::ListSort {
        list,
        comparator,
        key: None,
        ..
    } = value
    else {
        return None;
    };
    let ty = |operand: &Operand| crate::place_types::operand_ty(mir, locals, operand);
    let may_be_absent = comparator.as_ref().is_none_or(|by| {
        ty(by).is_none_or(|by_ty| matches!(mir.types.get(by_ty), Some(Type::Optional(..))))
    });
    match mir.types.get(ty(list)?) {
        Some(Type::List(item)) if may_be_absent => Some(*item),
        _ => None,
    }
}

/// Whether a value of type `ty` may be `undefined`.
pub(crate) fn may_be_undefined(types: &TypeInterner, ty: TypeId) -> bool {
    match types.get(ty) {
        Some(
            Type::Unknown
            | Type::IndexedAccess { .. }
            | Type::Mapped(_)
            | Type::None(Absence::Undefined)
            | Type::Optional(_, Absence::Undefined),
        ) => true,
        Some(Type::Optional(inner, Absence::Null)) => may_be_undefined(types, *inner),
        Some(Type::Union(arms)) => arms.iter().any(|arm| may_be_undefined(types, *arm)),
        _ => false,
    }
}

/// Whether a value of a type parameter may be `undefined`: a class of the
/// program has a type argument that holds one, or a generic function is called
/// with one.
pub(crate) fn a_parameter_may_be_undefined(mir: &Mir) -> bool {
    let in_class = mir.types.all().iter().any(
        |ty| matches!(ty, Type::Class { args, .. } if args.iter().any(|arg| holds_undefined(&mir.types, *arg))),
    );
    in_class || mir.bodies().any(|body| gives_undefined(mir, body))
}

/// Whether `ty` is, or holds, a type that may be `undefined`.
fn holds_undefined(types: &TypeInterner, ty: TypeId) -> bool {
    may_be_undefined(types, ty)
        || types
            .get(ty)
            .is_some_and(|kind| kind.children().any(|child| holds_undefined(types, child)))
}

/// Whether `body` calls a generic function with a value that may be or hold
/// `undefined`.
fn gives_undefined(mir: &Mir, body: MirBody<'_>) -> bool {
    let holds = |operand: &Operand| {
        crate::place_types::operand_ty(mir, body.locals, operand)
            .is_some_and(|ty| holds_undefined(&mir.types, ty))
    };
    let dispatched = |value: &Rvalue| {
        if let Rvalue::UnionMethod { args, .. } | Rvalue::BoundMethod { args, .. } = value {
            args.iter().any(holds)
        } else {
            false
        }
    };
    body.blocks.iter().any(|block| {
        let called = match &block.terminator {
            Some(Terminator::Call { callee, args, .. }) => match callee {
                Callee::Static(id, stated) => {
                    is_generic(mir, *id) && (states_undefined(mir, stated) || args.iter().any(holds))
                }
                Callee::BaseInit(id) => is_generic(mir, *id) && args.iter().any(holds),
                Callee::Op(value, _) => dispatched(value),
                Callee::Indirect(_) | Callee::Builtin(_) => false,
            },
            _ => false,
        };
        called
            || block.statements.iter().any(|statement| {
                matches!(statement, Statement::Assign { value, .. } | Statement::AssignPlace { value, .. }
                    if dispatched(value))
            })
    })
}

/// Whether a class of the program has a method with type parameters of its own.
/// An instance runs one by its key, through a union, a bound or an erased value,
/// so what its type parameters are given is not always said by a call of it
/// (`AbsencePolicies`), nor what it hands on.
pub(crate) fn a_method_has_type_parameters(mir: &Mir) -> bool {
    mir.functions.iter().any(|function| {
        matches!(function.origin, HirOrigin::ClassMethod { .. }) && !function.type_params.is_empty()
    })
}

/// Whether the function `id` has type parameters.
fn is_generic(mir: &Mir, id: FuncId) -> bool {
    mir.function(id)
        .is_some_and(|function| !function.type_params.is_empty())
}

/// Whether a call that states `stated` states a type that may be or hold
/// `undefined`.
fn states_undefined(mir: &Mir, stated: &TypeArguments) -> bool {
    matches!(stated, TypeArguments::Each(arguments) if arguments.iter().any(|argument| {
        matches!(argument.value, TypeArgumentValue::Resolved(ty) if holds_undefined(&mir.types, ty))
    }))
}
