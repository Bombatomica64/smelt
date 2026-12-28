//! Classes and interfaces instantiated at a type that holds a function.
//!
//! # The rule
//!
//! `new Emitter<() => void>()` gives the type parameter of a class a function.
//! A Rust closure handle, `Rc<dyn Fn()>`, has none of the traits the parameters
//! of generated items are bounded by (`Default`, `IntoSmeltUnknown`,
//! `SmeltFromUnknown`), so `Emitter<Rc<dyn Fn()>>` has no methods. A type
//! argument of a class or an interface that holds one ([`holds_bare_function`])
//! is therefore the erased value, for that instance only: `Emitter<number>`
//! beside it keeps its type.
//!
//! A member of such an instance that is a container, `Map<string, T>`, then holds
//! erased values. The same container is a `Map<string, () => void>` to the rest of
//! the program, which reads it, gives it a name and hands it to functions. Two
//! Rust types cannot be one map, so every container of that type holds erased
//! values, wherever the program has it ([`member_containers`]). What an operation
//! takes out of one is converted to the function there.
//!
//! This is what a generic function does when a call gives it a function. The
//! program's types say it once, before anything is planned, so the declaration,
//! the constructor call, each member and each annotation name the same instance.
//!
//! # Requirements
//!
//! Behavior: the function read back from the object is the one put into it, and
//! an absent one stays the `null` or the `undefined` it was. What an operation
//! does to a member's value it does to the one the object holds:
//! `box.held.set(k, f)` on a `Box<Map<string, F>>` reads the map, at the type
//! the program gives it, and writes to that map.
//!
//! [`settle_function_arguments`] rewrites the types; a program with no such
//! instance keeps its exact emission.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the pass is shared with the settled program"
)]

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use smelt_hir::{Absence, ListCallbackOp, Symbol, Type, TypeId, TypeInterner};
use smelt_mir::{
    BasicBlock, BlockId, BodyOwner, Callee, GlobalProjection, LocalDecl, LocalId, LocalInit,
    LocalKind, Mir, MirBodyMut, Operand, Place, Read, ReadMut, Rvalue, Statement, Terminator,
};

use crate::generic_bindings::substitute_existing_type;
use crate::generic_lifting::holds_bare_function;
use crate::place_types::{owner_ty, place_ty};
use crate::structural_views::record_type_params;

/// Give every class and interface of `mir` instantiated at a type that holds a
/// function the erased value there instead.
pub fn settle_function_arguments(mir: &mut Mir) {
    let owners = generic_owners(mir);
    let held = function_arguments(mir, &owners);
    if held.is_empty() {
        return;
    }
    let operands = operand_reads(mir);
    let told = instances(mir, &owners, &held);
    let erased = mir.types.intern(Type::Unknown);
    let own_types = mir.types.all().len();
    for args in heritage_arguments_mut(mir, &owners) {
        for arg in args {
            if held.contains(arg) {
                *arg = erased;
            }
        }
    }
    let mut memo = HashMap::new();
    mir.map_types(|types, ty| settle_in(types, ty, (&owners, &held), &mut memo));
    let containers = member_containers(mir, told, own_types, &mut |types, ty| {
        settle_in(types, ty, (&owners, &held), &mut memo)
    });
    let mut settled = HashMap::new();
    mir.map_types(|types, ty| {
        *settled
            .entry(ty)
            .or_insert_with(|| replaced(types, ty, &containers))
    });
    let settled_reads: Vec<OperandRead> = operands
        .into_iter()
        .map(|read| OperandRead {
            ty: settle_in(&mut mir.types, read.ty, (&owners, &held), &mut memo),
            ..read
        })
        .collect();
    mir.types.retire(&memo);
    settle_operand_reads(mir, settled_reads, &containers);
    // The reads were compared at the types the program told. Nothing holds one
    // any more, nor one this pass only interned to pair it with another.
    for index in 0..mir.types.all().len() {
        if let Ok(ty) = u32::try_from(index).map(TypeId) {
            settled
                .entry(ty)
                .or_insert_with(|| replaced(&mut mir.types, ty, &containers));
        }
    }
    mir.types.retire(&settled);
}

/// The instances of the records in `owners` with an argument in `held`: the
/// program's own name for each, and the arguments it has.
fn instances(
    mir: &Mir,
    owners: &HashSet<Symbol>,
    held: &HashSet<TypeId>,
) -> Vec<(Symbol, Vec<TypeId>)> {
    let mut found: Vec<(Symbol, Vec<TypeId>)> = Vec::new();
    for ty in mir.types.all().iter().cloned().chain(heritage(mir, owners)) {
        if let Type::Class { name, args } = ty
            && owners.contains(&name)
            && args.iter().any(|arg| held.contains(arg))
            && !found.contains(&(name, args.clone()))
        {
            found.push((name, args));
        }
    }
    found
}

/// Note the instances this pass made of `told`, intern the types their members
/// have there, and answer the type each container among them has now by the one
/// the program knows it by.
///
/// `T | string` at a function is the generic enum at the erased value, and does
/// not dissolve as it does where the program itself says `unknown`. The first
/// `own_types` types are the program's own; `settle` is what a type becomes.
fn member_containers(
    mir: &mut Mir,
    told: Vec<(Symbol, Vec<TypeId>)>,
    own_types: usize,
    settle: &mut dyn FnMut(&mut TypeInterner, TypeId) -> TypeId,
) -> HashMap<TypeId, TypeId> {
    let mut slots = HashMap::new();
    for (name, args) in told {
        let own = mir.types.intern(Type::Class {
            name,
            args: args.clone(),
        });
        let instance = settle(&mut mir.types, own);
        let Some(Type::Class { args: stored, .. }) = mir.types.get(instance).cloned() else {
            continue;
        };
        if usize::try_from(instance.0).is_ok_and(|index| index >= own_types)
            && !mir.function_instances.contains(&instance)
        {
            mir.function_instances.push(instance);
        }
        let params = record_type_params(mir, name);
        let known: HashMap<Symbol, TypeId> = params.iter().copied().zip(args).collect();
        let held: HashMap<Symbol, TypeId> = params.into_iter().zip(stored).collect();
        for member in member_types(mir, name) {
            let types = &mut mir.types;
            let program = instantiate(types, member, &known);
            let told_ty = settle(types, program);
            let storage = instantiate(types, member, &held);
            let stored_ty = settle(types, storage);
            pair_types(types, told_ty, stored_ty, &mut slots);
        }
    }
    slots.retain(|told_ty, stored| {
        matches!(
            (mir.types.get(*told_ty), mir.types.get(*stored)),
            (Some(Type::List(_)), Some(Type::List(_)))
                | (Some(Type::Set(_)), Some(Type::Set(_)))
                | (Some(Type::Dict(..)), Some(Type::Dict(..)))
                | (Some(Type::JsMap(..)), Some(Type::JsMap(..)))
        )
    });
    slots
}

/// `ty` with each parameter `given` has a type for replaced, interned.
fn instantiate(types: &mut TypeInterner, ty: TypeId, given: &HashMap<Symbol, TypeId>) -> TypeId {
    let Some(kind) = types.get(ty).cloned() else {
        return ty;
    };
    if let Type::TypeParam { name } = &kind {
        return given.get(name).copied().unwrap_or(ty);
    }
    match kind.try_map_children(|child| Some(instantiate(types, child, given))) {
        Some(changed) if changed != kind => types.intern(changed),
        _ => ty,
    }
}

/// One place an operation reads as it stands: the body, the block, the statement
/// (or the terminator, for none), the place and the type it has there.
struct OperandRead {
    /// The body that reads it.
    owner: BodyOwner,
    /// The block of the body.
    block: usize,
    /// The statement, or `None` for the block's terminator.
    statement: Option<usize>,
    /// The place read.
    place: Place,
    /// Its type.
    ty: TypeId,
}

/// The places the bodies of `mir` read in place, in program order. One only
/// copied to a local is not among them: the local has its own type already.
fn operand_reads(mir: &Mir) -> Vec<OperandRead> {
    let mut found = Vec::new();
    for body in mir.bodies() {
        for (block, own) in body.blocks.iter().enumerate() {
            let mut note = |statement: Option<usize>, operand: &Operand| {
                if let Some(place) = operand.place()
                    && let Some(ty) = read_ty(mir, body.locals, place)
                {
                    found.push(OperandRead {
                        owner: body.owner,
                        block,
                        statement,
                        place: place.clone(),
                        ty,
                    });
                }
            };
            for (at, statement) in own.statements.iter().enumerate() {
                if matches!(
                    statement,
                    Statement::Assign {
                        value: Rvalue::Use(_),
                        ..
                    }
                ) {
                    continue;
                }
                statement.reads(|read| {
                    if let Read::Operand(operand) = read {
                        note(Some(at), operand);
                    }
                });
            }
            if let Some(terminator) = &own.terminator {
                terminator.reads(|operand| note(None, operand));
            }
        }
    }
    found
}

/// The type an operation reads `place` at: that of the local, or of the member
/// at the instance that holds it.
fn read_ty(mir: &Mir, locals: &[LocalDecl], place: &Place) -> Option<TypeId> {
    match place {
        Place::Field { .. }
        | Place::Global {
            projection: GlobalProjection::Field(_),
            ..
        } => member_ty(mir, locals, place),
        Place::Local(_) | Place::Index { .. } | Place::Global { .. } => {
            place_ty(mir, locals, place)
        }
    }
}

/// The type of the member `place` names at the instance that holds it.
fn member_ty(mir: &Mir, locals: &[LocalDecl], place: &Place) -> Option<TypeId> {
    let owner = owner_ty(mir, locals, place)?;
    let declared = place_ty(mir, locals, place)?;
    let Some(Type::Class { name, args }) = mir.types.get(owner) else {
        return None;
    };
    let given = record_type_params(mir, *name)
        .into_iter()
        .zip(args.iter().copied())
        .collect();
    Some(substitute_existing_type(mir, declared, &given))
}

/// Give each operation that reads one of `members` in place the types the member
/// has now ([`read_member_first`], [`answer_in_place`]). `containers` are the
/// types this pass gave another storage.
fn settle_operand_reads(
    mir: &mut Mir,
    members: Vec<OperandRead>,
    containers: &HashMap<TypeId, TypeId>,
) {
    // Statements put before the operation that is settled last.
    let mut before = 0_usize;
    let mut last = None;
    // The last first: a statement put beside another moves those after it.
    for read in members.into_iter().rev() {
        let operation = (read.owner, read.block, read.statement);
        if last != Some(operation) {
            before = 0;
            last = Some(operation);
        }
        let Some(stored) = mir
            .body(read.owner)
            .and_then(|body| read_ty(mir, body.locals, &read.place))
        else {
            continue;
        };
        if stored == read.ty {
            continue;
        }
        let moved = OperandRead {
            statement: read.statement.map(|at| at.saturating_add(before)),
            ..read
        };
        if is_erased_value(&mir.types, stored) {
            let whole = OperandRead {
                ty: replaced(&mut mir.types, moved.ty, containers),
                ..moved
            };
            if let Some(MirBodyMut { locals, blocks, .. }) = body_mut(mir, whole.owner)
                && read_member_first(locals, blocks, &whole)
            {
                before = before.saturating_add(1);
            }
        } else {
            answer_in_place(mir, &moved, stored);
        }
    }
}

/// Whether `ty` is the erased value, or a union that has it as an arm.
fn is_erased_value(types: &TypeInterner, ty: TypeId) -> bool {
    match types.get(ty) {
        Some(Type::Union(arms)) => arms
            .iter()
            .any(|arm| types.get(*arm) == Some(&Type::Unknown)),
        kind => kind == Some(&Type::Unknown),
    }
}

/// Let an operation on `member`, a container of type `stored` now, answer what
/// the container holds: `m.get(k)` on a `Map<string, F>` stored as one of erased
/// values is an erased value, converted to the `F | undefined` of the program
/// after it.
fn answer_in_place(mir: &mut Mir, member: &OperandRead, stored: TypeId) {
    let Some((dest, operation)) = answered_by(mir, member) else {
        return;
    };
    let slot = mir
        .types
        .get(stored)
        .and_then(|kind| found_part(&mir.types, kind))
        .filter(|_| may_find_nothing(operation));
    let Some((told, span)) = mir.body(member.owner).and_then(|body| {
        let decl = body.locals.get(usize::try_from(dest.0).ok()?)?;
        Some((decl.ty, decl.span))
    }) else {
        return;
    };
    let mut slots = HashMap::new();
    pair_types(&mir.types, member.ty, stored, &mut slots);
    let answered = match slot {
        Some(held) if slots.values().any(|own| *own == held) => {
            mir.types.intern(Type::Optional(held, Absence::Undefined))
        }
        _ => replaced(&mut mir.types, told, &slots),
    };
    if answered == told {
        return;
    }
    let Some(MirBodyMut { locals, blocks, .. }) = body_mut(mir, member.owner) else {
        return;
    };
    let Ok(next) = u32::try_from(locals.len()) else {
        return;
    };
    let value = LocalId(next);
    locals.push(LocalDecl {
        ty: answered,
        kind: LocalKind::Temp,
        span,
        init: LocalInit::Definite,
    });
    let converted = Statement::Assign {
        dest,
        value: Rvalue::Use(Operand::Copy(Place::Local(value))),
    };
    answer_into(blocks, member, value, answered, converted);
}

/// The local the operation that reads `member` answers into, and the operation.
fn answered_by<'mir>(mir: &'mir Mir, member: &OperandRead) -> Option<(LocalId, &'mir Rvalue)> {
    let block = mir.body(member.owner)?.blocks.get(member.block)?;
    if let Some(at) = member.statement {
        let Statement::Assign { dest, value } = block.statements.get(at)? else {
            return None;
        };
        return Some((*dest, value));
    }
    let Terminator::Call {
        callee: Callee::Op(operation, _),
        dest,
        ..
    } = block.terminator.as_ref()?
    else {
        return None;
    };
    Some((*dest, operation))
}

/// Whether `operation` answers a part of its container or, where it finds none,
/// `undefined`: the absence is the operation's own, beside any the part has.
const fn may_find_nothing(operation: &Rvalue) -> bool {
    matches!(
        operation,
        Rvalue::OptionalIndex { .. }
            | Rvalue::DictGet { default: None, .. }
            | Rvalue::ListPop { .. }
            | Rvalue::ListShift { .. }
            | Rvalue::ListCallback {
                op: ListCallbackOp::Find | ListCallbackOp::FindLast,
                ..
            }
    )
}

/// The part of the container `kind` a search of it finds.
fn found_part(types: &TypeInterner, kind: &Type) -> Option<TypeId> {
    if let Type::Optional(inner, _) = kind {
        return found_part(types, types.get(*inner)?);
    }
    let (Type::List(part) | Type::Dict(_, part) | Type::JsMap(_, part)) = kind else {
        return None;
    };
    Some(*part)
}

/// Give the operation that reads `member` the local `value`, of type `answered`,
/// for its answer, and run `converted` once it has one.
///
/// An operation that ends its block, because what it throws has a handler, is
/// followed by a block of its own: others may enter the one it went on to.
fn answer_into(
    blocks: &mut Vec<BasicBlock>,
    member: &OperandRead,
    value: LocalId,
    answered: TypeId,
    converted: Statement,
) {
    let after = blocks
        .iter()
        .map(|block| block.id.0)
        .max()
        .map_or(0, |last| last.saturating_add(1));
    let Some(block) = blocks.get_mut(member.block) else {
        return;
    };
    if let Some(at) = member.statement {
        if let Some(Statement::Assign { dest, .. }) = block.statements.get_mut(at) {
            *dest = value;
        }
        block.statements.insert(at.saturating_add(1), converted);
        return;
    }
    let Some(Terminator::Call {
        callee: Callee::Op(_, rendered),
        dest,
        target,
        ..
    }) = &mut block.terminator
    else {
        return;
    };
    let span = block.span;
    *dest = value;
    if rendered.is_some() {
        *rendered = Some(answered);
    }
    let next = std::mem::replace(target, BlockId(after));
    blocks.push(BasicBlock {
        id: BlockId(after),
        statements: vec![converted],
        terminator: Some(Terminator::Goto(next)),
        method_walk: false,
        span,
    });
}

/// Add to `slots` each part of `told` that `stored` has another type for.
fn pair_types(
    types: &TypeInterner,
    told: TypeId,
    stored: TypeId,
    slots: &mut HashMap<TypeId, TypeId>,
) {
    if told == stored || slots.insert(told, stored).is_some() {
        return;
    }
    let (Some(own), Some(held)) = (types.get(told), types.get(stored)) else {
        return;
    };
    // The arms of a union stand in an order of their own.
    if matches!(own, Type::Union(_)) || std::mem::discriminant(own) != std::mem::discriminant(held)
    {
        return;
    }
    for (part, slot) in own.children().zip(held.children()) {
        pair_types(types, part, slot, slots);
    }
}

/// `ty` with each type in `slots` replaced, interned.
fn replaced(types: &mut TypeInterner, ty: TypeId, slots: &HashMap<TypeId, TypeId>) -> TypeId {
    if let Some(slot) = slots.get(&ty) {
        return *slot;
    }
    let Some(kind) = types.get(ty).cloned() else {
        return ty;
    };
    match kind.try_map_children(|child| Some(replaced(types, child, slots))) {
        Some(changed) if changed != kind => types.intern(changed),
        _ => ty,
    }
}

/// The body `owner` of `mir`.
fn body_mut(mir: &mut Mir, owner: BodyOwner) -> Option<MirBodyMut<'_>> {
    match owner {
        BodyOwner::Function(id) => mir
            .functions
            .iter_mut()
            .find(|function| function.id == id)
            .map(smelt_mir::MirFunction::as_mir_body_mut),
        BodyOwner::Closure(id) => mir
            .closures
            .iter_mut()
            .find(|closure| closure.id == id)
            .map(smelt_mir::MirClosure::as_mir_body_mut),
    }
}

/// Put the read of `member` into a temporary before the operation that takes it.
///
/// Answers whether it did: two operands of one operation can be the same member.
fn read_member_first(
    locals: &mut Vec<LocalDecl>,
    blocks: &mut [BasicBlock],
    member: &OperandRead,
) -> bool {
    let (Some(block), Some(span), Ok(next)) = (
        blocks.get_mut(member.block),
        locals.first().map(|decl| decl.span),
        u32::try_from(locals.len()),
    ) else {
        return false;
    };
    let value = LocalId(next);
    let mut taken = false;
    let mut take = |operand: &mut Operand| {
        if operand.place() == Some(&member.place) {
            *operand = Operand::Copy(Place::Local(value));
            taken = true;
        }
    };
    let position = member.statement.unwrap_or(block.statements.len());
    if member.statement.is_none() {
        if let Some(terminator) = &mut block.terminator {
            terminator.reads_mut(&mut take);
        }
    } else if let Some(statement) = block.statements.get_mut(position) {
        statement.reads_mut(|read| {
            if let ReadMut::Operand(operand) = read {
                take(operand);
            }
        });
    }
    if !taken {
        return false;
    }
    locals.push(LocalDecl {
        ty: member.ty,
        kind: LocalKind::Temp,
        span,
        init: LocalInit::Definite,
    });
    block.statements.insert(
        position,
        Statement::Assign {
            dest: value,
            value: Rvalue::Use(Operand::Copy(member.place.clone())),
        },
    );
    true
}

/// The bases in `owners` the classes and interfaces of `mir` have, as types.
fn heritage(mir: &Mir, owners: &HashSet<Symbol>) -> Vec<Type> {
    let classes = mir
        .classes
        .iter()
        .filter_map(|class| Some((class.base?, &class.base_args)));
    let interfaces = mir
        .interfaces
        .iter()
        .flat_map(|interface| &interface.extends)
        .map(|heritage| (heritage.parent, &heritage.args));
    classes
        .chain(interfaces)
        .filter(|(name, _)| owners.contains(name))
        .map(|(name, args)| Type::Class {
            name,
            args: args.clone(),
        })
        .collect()
}

/// The arguments each class and interface of `mir` gives a base in `owners`.
fn heritage_arguments_mut<'mir>(
    mir: &'mir mut Mir,
    owners: &'mir HashSet<Symbol>,
) -> impl Iterator<Item = &'mir mut Vec<TypeId>> {
    let classes = mir
        .classes
        .iter_mut()
        .filter(|class| class.base.is_some_and(|base| owners.contains(&base)))
        .map(|class| &mut class.base_args);
    let interfaces = mir
        .interfaces
        .iter_mut()
        .flat_map(|interface| &mut interface.extends)
        .filter(|heritage| owners.contains(&heritage.parent))
        .map(|heritage| &mut heritage.args);
    classes.chain(interfaces)
}

/// `mir` as [`settle_function_arguments`] leaves it: borrowed when it has no
/// such instance.
pub(crate) fn settled(mir: &Mir) -> Cow<'_, Mir> {
    if function_arguments(mir, &generic_owners(mir)).is_empty() {
        return Cow::Borrowed(mir);
    }
    let mut copy = mir.clone();
    settle_function_arguments(&mut copy);
    Cow::Owned(copy)
}

/// The classes and interfaces of `mir` that declare type parameters.
fn generic_owners(mir: &Mir) -> HashSet<Symbol> {
    let classes = mir
        .classes
        .iter()
        .filter(|class| !class.type_params.is_empty())
        .map(|class| class.name);
    let interfaces = mir
        .interfaces
        .iter()
        .filter(|interface| !interface.type_params.is_empty())
        .map(|interface| interface.name);
    classes.chain(interfaces).collect()
}

/// The type arguments of the records in `owners` that hold a function.
fn function_arguments(mir: &Mir, owners: &HashSet<Symbol>) -> HashSet<TypeId> {
    let mut held = HashSet::new();
    if owners.is_empty() {
        return held;
    }
    let mut note = |args: &[TypeId]| {
        held.extend(args.iter().filter(|arg| holds_bare_function(mir, **arg)));
    };
    for parent in heritage(mir, owners) {
        if let Type::Class { args, .. } = parent {
            note(&args);
        }
    }
    let mut seen = HashSet::new();
    mir.visit_types(&mut |root| {
        let mut pending = vec![root];
        while let Some(ty) = pending.pop() {
            let Some(kind) = mir.types.get(ty).filter(|_| seen.insert(ty)) else {
                continue;
            };
            pending.extend(kind.children());
            if let Type::Class { name, args } = kind
                && owners.contains(name)
            {
                note(args);
            }
        }
    });
    held
}

/// The types of the fields and the signatures of the record `name`.
fn member_types(mir: &Mir, name: Symbol) -> Vec<TypeId> {
    let mut found = Vec::new();
    for class in mir.classes.iter().filter(|class| class.name == name) {
        found.extend(class.fields.iter().map(|field| field.ty));
        let functions = class
            .methods
            .iter()
            .chain(&class.constructor)
            .filter_map(|id| mir.function(*id));
        for function in functions {
            found.push(function.return_ty);
            found.extend(
                function
                    .params
                    .iter()
                    .filter_map(|param| function.locals.get(usize::try_from(param.0).ok()?))
                    .map(|param| param.ty),
            );
        }
    }
    for interface in mir.interfaces.iter().filter(|record| record.name == name) {
        found.extend(interface.fields.iter().map(|field| field.ty));
        for method in &interface.methods {
            found.push(method.return_ty);
            found.extend(method.params.iter().map(|param| param.ty));
        }
    }
    found
}

/// `ty` with the arguments in `held` of each class in `owners` it mentions
/// erased, interned.
fn settle_in(
    types: &mut TypeInterner,
    ty: TypeId,
    (owners, held): (&HashSet<Symbol>, &HashSet<TypeId>),
    memo: &mut HashMap<TypeId, TypeId>,
) -> TypeId {
    if let Some(done) = memo.get(&ty) {
        return *done;
    }
    let Some(kind) = types.get(ty).cloned() else {
        return ty;
    };
    let owned = matches!(&kind, Type::Class { name, .. } if owners.contains(name));
    let mapped = kind.try_map_children(|child| {
        Some(if owned && held.contains(&child) {
            types.intern(Type::Unknown)
        } else {
            settle_in(types, child, (owners, held), memo)
        })
    });
    let rewritten = match mapped {
        Some(changed) if changed != kind => types.intern(changed),
        _ => ty,
    };
    memo.insert(ty, rewritten);
    rewritten
}
