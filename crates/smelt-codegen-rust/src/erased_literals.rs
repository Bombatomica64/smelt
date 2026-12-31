//! Record literals built for a function that erases its type parameters.
//!
//! ```ts
//! function clear<T>(box: Box<T>, items: T[]): void { box.value = items[items.length]!; }
//! clear({ value: "a" }, ["a"]);
//! ```
//!
//! The checker calls the literal a `Box<string>`. Where the generic decision erases `T`,
//! the function takes a `Box<unknown>`, which is another Rust type. No one but the call has
//! the object, so a hand port builds it at the type the function takes. That is decided
//! here, for a variable that only a record literal is assigned to and only the call reads.
//!
//! The decision comes first, so a program with such a literal is planned again as it is
//! now. An object that the caller reads too keeps its type.
#![expect(
    clippy::redundant_pub_crate,
    reason = "a private module's items take `pub(crate)`: `unreachable_pub` asks for it"
)]

use std::collections::{HashMap, HashSet};

use smelt_hir::{Symbol, Type, TypeId, TypeInterner};
use smelt_mir::{
    BodyOwner, Callee, LocalId, Mir, MirBody, MirFunction, Operand, Place, Rvalue, Terminator,
};

use crate::generic_bindings::visit_type_params;

/// A literal to build at the type of the slot it is given to.
struct Literal {
    /// The body that builds it.
    owner: BodyOwner,
    /// The variable that holds it.
    local: LocalId,
    /// The type of the slot, which names only erased type parameters.
    slot: TypeId,
}

/// `mir` with each such literal at the type its function takes, where `erases` says
/// whether a function erases one of its type parameters. `None` when there is none.
pub(crate) fn retyped(mir: &Mir, erases: &impl Fn(&MirFunction, Symbol) -> bool) -> Option<Mir> {
    let found: Vec<Literal> = mir
        .bodies()
        .flat_map(|body| literals(mir, body, erases))
        .collect();
    if found.is_empty() {
        return None;
    }
    let mut copy = mir.clone();
    let types: HashMap<(BodyOwner, LocalId), TypeId> = found
        .into_iter()
        .map(|literal| {
            let ty = erased(&mut copy.types, literal.slot);
            ((literal.owner, literal.local), ty)
        })
        .collect();
    for body in copy.bodies_mut() {
        for (index, decl) in (0..).zip(body.locals.iter_mut()) {
            if let Some(ty) = types.get(&(body.owner, LocalId(index))) {
                decl.ty = *ty;
            }
        }
    }
    Some(copy)
}

/// `ty` with the erased value for each type parameter of the program.
fn erased(types: &mut TypeInterner, ty: TypeId) -> TypeId {
    let mapped = match types.get(ty).cloned() {
        Some(Type::TypeParam { name }) if !name.is_own_param() => Some(Type::Unknown),
        Some(kind) => kind.try_map_children(|part| Some(erased(types, part))),
        None => None,
    };
    mapped.map_or(ty, |kind| types.intern(kind))
}

/// Those `body` gives to a function.
fn literals(
    mir: &Mir,
    body: MirBody<'_>,
    erases: &impl Fn(&MirFunction, Symbol) -> bool,
) -> Vec<Literal> {
    let mut given = Vec::new();
    for block in body.blocks {
        let Some(Terminator::Call {
            callee: Callee::Static(id, _),
            args,
            ..
        }) = &block.terminator
        else {
            continue;
        };
        let Some(function) = mir.function(*id) else {
            continue;
        };
        for (param, arg) in function.params.iter().zip(args) {
            if let Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) = arg
                && let Some(held) = body.local_decl(*local)
                && let Some(slot) = function.as_mir_body().local_decl(*param)
                && is_erased_record(mir, (held.ty, slot.ty), &|name| erases(function, name))
            {
                given.push(Literal {
                    owner: body.owner,
                    local: *local,
                    slot: slot.ty,
                });
            }
        }
    }
    if !given.is_empty() {
        let built = built_for_one_use(body);
        given.retain(|literal| built.contains(&literal.local));
    }
    given
}

/// Whether `held` and `slot` are one record at different type arguments, those of `slot`
/// naming type parameters for each of which `is_erased` holds.
fn is_erased_record(
    mir: &Mir,
    (held, slot): (TypeId, TypeId),
    is_erased: &impl Fn(Symbol) -> bool,
) -> bool {
    let (Some(Type::Class { name: from, .. }), Some(Type::Class { name: to, .. })) =
        (mir.types.get(held), mir.types.get(slot))
    else {
        return false;
    };
    from == to
        && held != slot
        && visit_type_params(mir, slot, &mut |_| true)
        && !visit_type_params(mir, slot, &mut |name| !is_erased(name))
}

/// The variables of `body` that are assigned once, by a record literal, and read once.
fn built_for_one_use(body: MirBody<'_>) -> HashSet<LocalId> {
    let mut built = HashSet::new();
    let mut assigned: HashMap<LocalId, usize> = HashMap::new();
    let mut read: HashMap<LocalId, usize> = HashMap::new();
    let count = |of: &mut HashMap<LocalId, usize>, local| {
        let times = of.entry(local).or_default();
        *times = times.saturating_add(1);
    };
    let mut count_read = |local| count(&mut read, local);
    for block in body.blocks {
        for statement in &block.statements {
            statement.read_locals(&mut count_read);
            if let Some(dest) = statement.defs() {
                count(&mut assigned, dest);
                if matches!(statement.value(), Some(Rvalue::Dict(_))) {
                    built.insert(dest);
                }
            }
        }
        if let Some(terminator) = &block.terminator {
            terminator.reads(|operand| operand.read_locals(&mut count_read));
            if let Some(dest) = terminator.defs() {
                count(&mut assigned, dest);
            }
        }
    }
    built.retain(|local| {
        assigned.get(local) == Some(&1)
            && read.get(local) == Some(&1)
            && !body.params.contains(local)
    });
    built
}
