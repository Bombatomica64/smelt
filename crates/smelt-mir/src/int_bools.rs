//! Whether a Python `bool` is stored where an `int` is declared.
//!
//! `bool` is a subclass of `int`, so `flag: int = True` keeps the object `True`:
//! it prints `True` and is an instance of `bool`. Such a store is an explicit
//! cast ([`PrimitiveCastOp::BoolAtInt`]), or an operand handed to a slot of
//! another type, as the argument of a constructor is. A program that has one
//! carries `int`s able to hold a `bool`, and the questions only such an `int`
//! leaves open (`isinstance(n, bool)`, `type(n).__name__`, `int(n)`) are asked
//! when it runs. In every other program the static type answers them, and
//! [`settle`] writes the answers in.
//!
//! A `bool` also reaches an `int` through an `Any` (`n: int = value`), where
//! the program puts a `bool` into one and reads an `int` out of one.

use smelt_hir::{
    PrimitiveCastOp, PyInstanceTarget, Symbol, Type, TypeId, TypeInterner, bools_at_ints,
};

use crate::{
    Callee, Constant, GlobalProjection, LocalId, Mir, MirBody, MirFunction, Operand, Place, Rvalue,
    Statement, Terminator,
};

/// Whether some `int` of `mir` can hold a `bool`.
#[must_use]
pub fn int_holds_bool(mir: &Mir) -> bool {
    mir.bodies().any(|body| stores_bool(mir, body))
        || mir.bodies().any(|body| reads_dynamic_int(mir, body))
            && mir.bodies().any(|body| gives_dynamic_bool(mir, body))
}

/// Whether `body` reads an `int` out of a value whose type only the run knows.
fn reads_dynamic_int(mir: &Mir, body: MirBody<'_>) -> bool {
    values(body).any(|value| {
        matches!(value, Rvalue::PyValueRead { target, .. }
            if holds(&mir.types, *target, |ty| *ty == Type::PyInt))
    })
}

/// Whether `body` gives a `bool` to an `Any`, or to a parameter whose type the
/// callee leaves to its caller.
fn gives_dynamic_bool(mir: &Mir, body: MirBody<'_>) -> bool {
    flows(mir, body).into_iter().any(|(source, slot)| {
        holds(&mir.types, source, |ty| *ty == Type::Bool)
            && holds(&mir.types, slot, |ty| {
                matches!(ty, Type::PyValue | Type::TypeParam { .. })
            })
    })
}

/// Whether `body` stores a `bool` in an `int` slot, by itself or as a part of
/// the value stored (`pair: tuple[int, int] = flags()`).
fn stores_bool(mir: &Mir, body: MirBody<'_>) -> bool {
    values(body).any(|value| {
        matches!(
            value,
            Rvalue::PrimitiveCast {
                op: PrimitiveCastOp::BoolAtInt,
                ..
            }
        )
    }) || flows(mir, body)
        .into_iter()
        .any(|(source, slot)| bools_at_ints(&mir.types, source, slot))
}

/// Every value `body` computes, those of its terminators included.
fn values(body: MirBody<'_>) -> impl Iterator<Item = &Rvalue> {
    body.blocks.iter().flat_map(|block| {
        let carried = match &block.terminator {
            Some(Terminator::Call {
                callee: Callee::Op(value, _),
                ..
            }) => Some(&**value),
            _ => None,
        };
        block
            .statements
            .iter()
            .filter_map(Statement::value)
            .chain(carried)
    })
}

/// The type of every operand `body` hands to a typed slot, with that slot's
/// type: a plain store, a returned value, and the arguments of a call. The code
/// generator converts one to the other there. A display's items are converted
/// by the frontend, which knows the display's type.
fn flows(mir: &Mir, body: MirBody<'_>) -> Vec<(TypeId, TypeId)> {
    let mut found = Vec::new();
    let mut flow = |operand: &Operand, slot: TypeId| {
        found.extend(operand_ty(mir, body, operand).map(|source| (source, slot)));
    };
    for block in body.blocks {
        for statement in &block.statements {
            let (slot, value) = match statement {
                Statement::Assign { dest, value } => {
                    (body.local_decl(*dest).map(|decl| decl.ty), value)
                }
                Statement::AssignPlace { place, value } => (place_ty(mir, body, place), value),
                Statement::DictEntryUpdate { .. } | Statement::StorageLive(_) => continue,
            };
            if let (Some(ty), Rvalue::Use(operand)) = (slot, value) {
                flow(operand, ty);
            }
            if let Rvalue::GlobalSet {
                global,
                value: stored,
            } = value
                && let Some(variable) = mir.global(*global)
            {
                flow(stored, variable.ty);
            }
            if let Rvalue::UnionMethod {
                receiver,
                method,
                args,
                ..
            } = value
            {
                for callee in union_methods(mir, body, receiver, *method) {
                    for (arg, param) in args.iter().zip(param_types(callee).skip(1)) {
                        flow(arg, param);
                    }
                }
            }
        }
        let Some(Terminator::Call { callee, args, .. }) = &block.terminator else {
            continue;
        };
        let params: Vec<TypeId> = match callee {
            Callee::Static(id, _) | Callee::BaseInit(id) => mir
                .function(*id)
                .map(|function| param_types(function).collect()),
            Callee::Indirect(callable) => operand_ty(mir, body, callable)
                .and_then(|ty| mir.types.get(present(&mir.types, ty)))
                .and_then(|ty| {
                    let Type::Function(function) = ty else {
                        return None;
                    };
                    Some(function.params.clone())
                }),
            Callee::Builtin(_) | Callee::Op(..) => None,
        }
        .unwrap_or_default();
        for (arg, param) in args.iter().zip(params) {
            flow(arg, param);
        }
    }
    found
}

/// The declared types of the parameters of `function`.
fn param_types(function: &MirFunction) -> impl Iterator<Item = TypeId> {
    function
        .params
        .iter()
        .filter_map(|param| function.locals.get(param.index()))
        .map(|decl| decl.ty)
}

/// The methods a call of `method` on the union `receiver` may run.
fn union_methods<'mir>(
    mir: &'mir Mir,
    body: MirBody<'_>,
    receiver: &Operand,
    method: Symbol,
) -> Vec<&'mir MirFunction> {
    let Some(Type::Union(arms)) =
        operand_ty(mir, body, receiver).and_then(|ty| mir.types.get(present(&mir.types, ty)))
    else {
        return Vec::new();
    };
    arms.iter()
        .filter_map(|arm| match mir.types.get(*arm) {
            Some(Type::Class { name, .. }) => Some(*name),
            _ => None,
        })
        .flat_map(|class| mir.class_mro(class))
        .filter_map(|class| mir.class_named(class))
        .flat_map(|class| &class.methods)
        .filter_map(|id| mir.function(*id))
        .filter(|function| function.name == method)
        .collect()
}

/// The type of the value `operand` reads in `body`.
#[must_use]
pub fn operand_ty(mir: &Mir, body: MirBody<'_>, operand: &Operand) -> Option<TypeId> {
    match operand {
        Operand::Const(Constant::Bool(_)) => mir.types.lookup(&Type::Bool),
        Operand::Const(_) => None,
        Operand::Copy(place) | Operand::Move(place) => place_ty(mir, body, place),
    }
}

/// The declared type of the slot `place` names in `body`.
pub(crate) fn place_ty(mir: &Mir, body: MirBody<'_>, place: &Place) -> Option<TypeId> {
    let local = |base: LocalId| {
        body.local_decl(base)
            .map(|decl| present(&mir.types, decl.ty))
    };
    let global = |base: u32| mir.global(base).map(|found| present(&mir.types, found.ty));
    match place {
        Place::Local(base) => body.local_decl(*base).map(|decl| decl.ty),
        Place::Field { base, field } => field_ty(mir, local(*base)?, *field),
        Place::Index { base, .. } => element_ty(&mir.types, local(*base)?),
        Place::Global {
            base,
            projection: GlobalProjection::Field(field),
        } => field_ty(mir, global(*base)?, *field),
        Place::Global {
            base,
            projection: GlobalProjection::Index { .. },
        } => element_ty(&mir.types, global(*base)?),
    }
}

/// The declared type of `field` on the class or record type `record`. A record
/// held as a dictionary (`{ f: F }`) has the dictionary's values in its fields.
fn field_ty(mir: &Mir, record: TypeId, field: Symbol) -> Option<TypeId> {
    let held = mir.types.get(record)?;
    if let Type::Dict(_, value) = held {
        return Some(*value);
    }
    let Type::Class { name, .. } = held else {
        return None;
    };
    mir.class_mro(*name)
        .into_iter()
        .filter_map(|class| mir.class_named(class))
        .flat_map(|class| &class.fields)
        .chain(
            mir.interface_named(*name)
                .into_iter()
                .flat_map(|interface| &interface.fields),
        )
        .find(|candidate| candidate.name == field)
        .map(|found| found.ty)
}

/// The type of an element of the container type `container`.
fn element_ty(types: &TypeInterner, container: TypeId) -> Option<TypeId> {
    if let Type::List(item) | Type::Dict(_, item) = types.get(container)? {
        Some(*item)
    } else {
        None
    }
}

/// `ty` without its optional layers.
fn present(types: &TypeInterner, ty: TypeId) -> TypeId {
    match types.get(ty) {
        Some(Type::Optional(inner, _)) => present(types, *inner),
        _ => ty,
    }
}

/// Whether `ty` is, or has a part that is, a type `wanted` accepts.
fn holds(types: &TypeInterner, ty: TypeId, wanted: fn(&Type) -> bool) -> bool {
    types.get(ty).is_some_and(|found| {
        wanted(found) || found.children().any(|child| holds(types, child, wanted))
    })
}

/// Answers, in a program where no `int` holds a `bool`, the questions such an
/// `int` would leave to the run: none is an instance of `bool`, its class is
/// `int`, and `int(n)` is `n`. Returns whether anything changed.
pub(crate) fn settle(mir: &mut Mir) -> bool {
    if int_holds_bool(mir) {
        return false;
    }
    let types = &mir.types;
    let mut changed = false;
    let bodies = mir
        .functions
        .iter_mut()
        .map(|function| (&function.locals, &mut function.blocks))
        .chain(
            mir.closures
                .iter_mut()
                .map(|closure| (&closure.locals, &mut closure.blocks)),
        );
    for (locals, blocks) in bodies {
        for statement in blocks.iter_mut().flat_map(|block| &mut block.statements) {
            let Statement::Assign { value, .. } = statement else {
                continue;
            };
            let is_int = |operand: &Operand| {
                if let Operand::Const(constant) = operand {
                    return matches!(constant, Constant::PyInt(_));
                }
                operand
                    .local()
                    .and_then(|local| locals.get(local.index()))
                    .is_some_and(|decl| types.get(decl.ty) == Some(&Type::PyInt))
            };
            let answer = if let Rvalue::PyValueInstance {
                value: tested,
                targets,
            } = value
                && is_int(tested)
            {
                Operand::Const(Constant::Bool(targets.contains(&PyInstanceTarget::Int)))
            } else if let Rvalue::PyValueTypeName { value: named, .. } = value
                && is_int(named)
            {
                Operand::Const(Constant::String("int".to_owned()))
            } else if let Rvalue::PrimitiveCast {
                op: PrimitiveCastOp::ToInt,
                operand,
            } = value
                && is_int(operand)
            {
                operand.clone()
            } else {
                continue;
            };
            *value = Rvalue::Use(answer);
            changed = true;
        }
    }
    changed
}
