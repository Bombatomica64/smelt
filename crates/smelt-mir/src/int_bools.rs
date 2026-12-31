//! Whether a Python `bool`, or a member of an `IntEnum`, is stored where an `int` is
//! declared.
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
//! A member of an `IntEnum` in an `int` slot is the same: it is still that member
//! there ([`PrimitiveCastOp::MemberAtInt`]).
//!
//! A `bool` also reaches an `int` through an `Any` (`n: int = value`), where
//! the program puts a `bool` into one and reads an `int` out of one.

use smelt_hir::{
    PrimitiveCastOp, PyEnumData, PyInstanceTarget, Symbol, Type, TypeId, TypeInterner,
    bools_at_ints, parts_at_ints,
};

use crate::{
    Callee, Constant, GlobalProjection, LocalId, Mir, MirBody, MirClass, MirClassProtocol,
    MirField, MirFunction, Operand, Place, Rvalue, Statement, Terminator,
};

/// Whether some `int` of `mir` can hold a `bool`.
#[must_use]
pub fn int_holds_bool(mir: &Mir) -> bool {
    mir.bodies().any(|body| stores_bool(mir, body))
        || mir.bodies().any(|body| reads_dynamic_int(mir, body))
            && mir
                .bodies()
                .any(|body| gives_dynamic(mir, body, &|ty| mir.types.get(ty) == Some(&Type::Bool)))
}

/// Whether some `int` of `mir` can hold a member of an `IntEnum`.
///
/// One can where a member is stored there, by a cast ([`PrimitiveCastOp::MemberAtInt`]) or as a part of a value, or
/// goes into an `Any` in a program that reads an `int` out of one.
#[must_use]
pub fn int_holds_member(mir: &Mir) -> bool {
    let is_member = |ty: TypeId| is_int_member(mir, ty);
    if !mir.classes.iter().any(is_int_enum) {
        return false;
    }
    let stored = |(source, slot)| {
        parts_at_ints(&mir.types, (source, slot), &is_member)
            || calls_put_at_ints(mir, (source, slot), &is_member)
    };
    mir.bodies()
        .any(|body| flows(mir, body).into_iter().any(stored))
        || mir.bodies().any(|body| reads_dynamic_int(mir, body))
            && mir
                .bodies()
                .any(|body| gives_dynamic(mir, body, &is_member))
        || mir.bodies().flat_map(values).any(|value| {
            matches!(
                value,
                Rvalue::PrimitiveCast {
                    op: PrimitiveCastOp::MemberAtInt,
                    ..
                }
            )
        })
}

/// Whether the members of `class` are `int`s too.
fn is_int_enum(class: &MirClass) -> bool {
    class.protocols.iter().any(|protocol| {
        matches!(
            protocol,
            MirClassProtocol::PyEnum {
                also: Some(PyEnumData::Int)
            }
        )
    })
}

/// Whether `ty` is an `Enum` whose members are `int`s too.
fn is_int_member(mir: &Mir, ty: TypeId) -> bool {
    matches!(mir.types.get(ty), Some(Type::Class { name, .. })
        if mir.class_named(*name).is_some_and(is_int_enum))
}

/// Whether calling a function of the first of `ends` through a slot of the second
/// puts a value `is_narrower` names where an `int` is declared: its result in the
/// slot's, or an argument for the slot in a parameter of the function.
fn calls_put_at_ints(
    mir: &Mir,
    (source, slot): (TypeId, TypeId),
    is_narrower: &dyn Fn(TypeId) -> bool,
) -> bool {
    let types = &mir.types;
    let (Some(Type::Function(given)), Some(Type::Function(wanted))) = (
        types.get(present(types, source)),
        types.get(present(types, slot)),
    ) else {
        return false;
    };
    let at =
        |ends| parts_at_ints(types, ends, is_narrower) || calls_put_at_ints(mir, ends, is_narrower);
    at((given.return_ty, wanted.return_ty))
        || wanted
            .params
            .iter()
            .zip(&given.params)
            .any(|(argument, param)| at((*argument, *param)))
}

/// Whether `body` reads an `int` out of a value whose type only the run knows.
fn reads_dynamic_int(mir: &Mir, body: MirBody<'_>) -> bool {
    values(body).any(|value| {
        matches!(value, Rvalue::PyValueRead { target, .. }
            if holds(&mir.types, *target, &|ty| mir.types.get(ty) == Some(&Type::PyInt)))
    })
}

/// Whether `body` gives a value of a type `is_narrower` names to an `Any`, or to a
/// parameter whose type the callee leaves to its caller.
fn gives_dynamic(mir: &Mir, body: MirBody<'_>, is_narrower: &dyn Fn(TypeId) -> bool) -> bool {
    let types = &mir.types;
    let is_dynamic =
        |ty: TypeId| matches!(types.get(ty), Some(Type::PyValue | Type::TypeParam { .. }));
    flows(mir, body)
        .into_iter()
        .any(|(source, slot)| holds(types, source, is_narrower) && holds(types, slot, &is_dynamic))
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
        let local = |dest: LocalId| body.local_decl(dest).map(|decl| decl.ty);
        let stored = block
            .statements
            .iter()
            .filter_map(|statement| match statement {
                Statement::Assign { dest, value } => Some((local(*dest), value)),
                Statement::AssignPlace { place, value } => {
                    Some((place_ty(mir, body, place), value))
                }
                Statement::DictEntryUpdate { .. } | Statement::StorageLive(_) => None,
            });
        // One that can fail, inside a `try`, ends its block.
        let fallible = match &block.terminator {
            Some(Terminator::Call {
                callee: Callee::Op(value, _),
                dest,
                ..
            }) => Some((local(*dest), &**value)),
            _ => None,
        };
        // Such a store reads the value at the type of its slot first. A cast beside
        // other statements is the number an operator computes with, which is not kept.
        if let Some((_, Rvalue::UnknownCast { value, target })) = fallible {
            flow(value, *target);
        }
        for (slot, value) in stored.chain(fallible) {
            if let (Some(ty), Rvalue::Use(operand)) = (slot, value) {
                flow(operand, ty);
            }
            for (item, ty) in slot.into_iter().flat_map(|ty| displayed(mir, value, ty)) {
                flow(item, ty);
            }
            if let Rvalue::GlobalSet {
                global,
                value: given,
            } = value
                && let Some(variable) = mir.global(*global)
            {
                flow(given, variable.ty);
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

/// The items of a display `value` of the type `made`, each with the type of its
/// place in it; none for any other value.
fn displayed<'mir>(mir: &Mir, value: &'mir Rvalue, made: TypeId) -> Vec<(&'mir Operand, TypeId)> {
    match (value, mir.types.get(present(&mir.types, made))) {
        (Rvalue::List(items), Some(&Type::List(item)))
        | (Rvalue::Set(items), Some(&Type::Set(item))) => {
            items.iter().map(|each| (each, item)).collect()
        }
        (Rvalue::Tuple(items), Some(Type::Tuple(places))) => {
            items.iter().zip(places.iter().copied()).collect()
        }
        (Rvalue::Dict(entries), Some(&Type::Dict(key, item))) => entries
            .iter()
            .flat_map(|(name, held)| [(name, key), (held, item)])
            .collect(),
        _ => Vec::new(),
    }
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
pub(crate) fn field_ty(mir: &Mir, record: TypeId, field: Symbol) -> Option<TypeId> {
    let held = mir.types.get(record)?;
    if let Type::Dict(_, value) = held {
        return Some(*value);
    }
    let Type::Class { name, .. } = held else {
        return None;
    };
    declared_field(mir, *name, field).map(|found| found.ty)
}

/// The declaration of `field` in the class or interface `record`, or in what it
/// inherits.
pub(crate) fn declared_field(mir: &Mir, record: Symbol, field: Symbol) -> Option<&MirField> {
    let stated = mir.interface_named(record).into_iter();
    mir.class_mro(record)
        .into_iter()
        .filter_map(|class| mir.class_named(class))
        .flat_map(|class| &class.fields)
        .chain(stated.flat_map(|interface| &interface.fields))
        .find(|candidate| candidate.name == field)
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
fn holds(types: &TypeInterner, ty: TypeId, wanted: &dyn Fn(TypeId) -> bool) -> bool {
    wanted(ty)
        || types
            .get(ty)
            .is_some_and(|found| found.children().any(|child| holds(types, child, wanted)))
}

/// Answers, in a program where no `int` holds a `bool` or a member of an `Enum`,
/// the questions such an `int` would leave to the run: none is an instance of
/// `bool` or of the `Enum`, its class is `int`, and `int(n)` is `n`. Returns
/// whether anything changed.
pub(crate) fn settle(mir: &mut Mir) -> bool {
    if int_holds_bool(mir) || int_holds_member(mir) {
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
