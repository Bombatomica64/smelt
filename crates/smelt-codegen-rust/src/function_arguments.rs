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

use smelt_hir::{Symbol, Type, TypeId, TypeInterner};
use smelt_mir::{
    BasicBlock, BodyOwner, LocalDecl, LocalId, LocalInit, LocalKind, Mir, MirBodyMut, Operand,
    Place, Read, ReadMut, Rvalue, Statement,
};

use crate::generic_bindings::substitute_existing_type;
use crate::generic_lifting::holds_bare_function;
use crate::place_types::{owner_ty, place_ty};
use crate::structural_views::record_type_params;

/// Give every class and interface of `mir` instantiated at a type that holds a
/// function the erased value there instead.
pub fn settle_function_arguments(mir: &mut Mir) {
    let held = function_arguments(mir);
    if held.is_empty() {
        return;
    }
    let owners = generic_owners(mir);
    let members = member_reads(mir);
    let erased = mir.types.intern(Type::Unknown);
    for args in heritage_arguments_mut(mir, &owners) {
        for arg in args {
            if held.contains(arg) {
                *arg = erased;
            }
        }
    }
    let mut memo = HashMap::new();
    mir.map_types(|types, ty| settle_in(types, ty, (&owners, &held), &mut memo));
    let settled: Vec<MemberRead> = members
        .into_iter()
        .map(|read| MemberRead {
            ty: settle_in(&mut mir.types, read.ty, (&owners, &held), &mut memo),
            ..read
        })
        .collect();
    mir.types.retire(&memo);
    read_members_first(mir, settled);
}

/// One member an operation reads in place: the body, the block, the statement
/// (or the terminator, for none), the member and the type it has there.
struct MemberRead {
    /// The body that reads it.
    owner: BodyOwner,
    /// The block of the body.
    block: usize,
    /// The statement, or `None` for the block's terminator.
    statement: Option<usize>,
    /// The member read.
    place: Place,
    /// The type of the member.
    ty: TypeId,
}

/// The members the bodies of `mir` read in place, in program order. A member
/// only copied to a local is not one: the local has its own type already.
fn member_reads(mir: &Mir) -> Vec<MemberRead> {
    let mut found = Vec::new();
    for body in mir.bodies() {
        for (block, own) in body.blocks.iter().enumerate() {
            let mut note = |statement: Option<usize>, operand: &Operand| {
                if let Some(place @ (Place::Field { .. } | Place::Global { .. })) = operand.place()
                    && let Some(ty) = member_ty(mir, body.locals, place)
                {
                    found.push(MemberRead {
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

/// Read each of `members` whose slot is erased now into a temporary of the type
/// it had, before the operation that takes it.
fn read_members_first(mir: &mut Mir, members: Vec<MemberRead>) {
    let changed: Vec<MemberRead> = members
        .into_iter()
        .filter(|read| {
            let is_erased = |ty: TypeId| mir.types.get(ty) == Some(&Type::Unknown);
            !is_erased(read.ty)
                && mir
                    .body(read.owner)
                    .and_then(|body| member_ty(mir, body.locals, &read.place))
                    .is_some_and(is_erased)
        })
        .collect();
    // The last first: a statement put before another moves those after it.
    for read in changed.into_iter().rev() {
        let body = match read.owner {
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
        };
        if let Some(MirBodyMut { locals, blocks, .. }) = body {
            read_member_first(locals, blocks, &read);
        }
    }
}

/// Put the read of `member` into a temporary before the operation that takes it.
fn read_member_first(locals: &mut Vec<LocalDecl>, blocks: &mut [BasicBlock], member: &MemberRead) {
    let (Some(block), Some(span), Ok(next)) = (
        blocks.get_mut(member.block),
        locals.first().map(|decl| decl.span),
        u32::try_from(locals.len()),
    ) else {
        return;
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
    // Two operands of one operation can be the same member.
    if !taken {
        return;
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
    if function_arguments(mir).is_empty() {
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

/// The type arguments of the program's own classes and interfaces that hold a
/// function.
fn function_arguments(mir: &Mir) -> HashSet<TypeId> {
    let owners = generic_owners(mir);
    if owners.is_empty() {
        return HashSet::new();
    }
    let mut seen = HashSet::new();
    let bases = mir
        .classes
        .iter()
        .filter(|class| class.base.is_some_and(|base| owners.contains(&base)))
        .flat_map(|class| &class.base_args);
    let parents = mir
        .interfaces
        .iter()
        .flat_map(|interface| &interface.extends)
        .filter(|heritage| owners.contains(&heritage.parent))
        .flat_map(|heritage| &heritage.args);
    let mut held: HashSet<TypeId> = bases
        .chain(parents)
        .copied()
        .filter(|arg| holds_bare_function(mir, *arg))
        .collect();
    mir.visit_types(&mut |root| {
        let mut pending = vec![root];
        while let Some(ty) = pending.pop() {
            if !seen.insert(ty) {
                continue;
            }
            let Some(kind) = mir.types.get(ty) else {
                continue;
            };
            pending.extend(kind.children());
            if let Type::Class { name, args } = kind
                && owners.contains(name)
            {
                held.extend(args.iter().filter(|arg| holds_bare_function(mir, **arg)));
            }
        }
    });
    held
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
