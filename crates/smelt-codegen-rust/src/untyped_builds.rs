//! The records an object without a static type is read as.
//!
//! ```ts
//! const raw: any = { value: 1, size: 2 };
//! const p: { size: number } = raw;
//! ```
//!
//! `p` is the object of `raw`: it owns `value`, and lists it first. A record
//! struct has no place for either fact, so these records are stored by reference
//! (`crate::classify`), where the cell's open shape keeps both
//! (`smelt-runtime/src/runtime/live_view.rs`). A typed spread or a
//! `structuredClone` of one builds a record that owns the same properties in the
//! same order, so the records they build are among them.
//!
//! A getter of the object runs at each read of the record's property, which is stored
//! as an accessor for it ([`getter_slots`]).
//!
//! A record with type parameters is not here: one read at another type argument is
//! built again, which moves the properties of a struct and would copy those of a cell.
//!
//! What `JSON.parse` builds at a declared type is not here: its decoder keeps what
//! the type does not declare itself (`crate::json_extras`).
#![expect(
    clippy::redundant_pub_crate,
    reason = "the scan is shared by the classification and the settling of a program"
)]

use std::collections::{BTreeSet, HashSet};

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{
    BasicBlock, Callee, FuncId, LocalDecl, Mir, MirBody, MirFunction, Operand, Rvalue, Statement,
    Terminator,
};

/// How far type walks recurse.
const MAX_DEPTH: usize = 16;

/// The records of `mir` built from an object without a static type, sorted by
/// symbol id.
pub(crate) fn records(mir: &Mir) -> Vec<Symbol> {
    let mut slots = BTreeSet::new();
    crate::classify::for_each_value_flow_into_parts(mir, |source, slot| {
        if holds_untyped(mir, source, 0) {
            slots.insert(slot.0);
        }
    });
    // `raw as Plain`: an assertion reads the object at its target in place. The
    // same cast takes the arm a test left of a union, which has a type already.
    let functions = mir
        .functions
        .iter()
        .map(|function| (&function.blocks, &function.locals));
    let closures = mir
        .closures
        .iter()
        .map(|closure| (&closure.blocks, &closure.locals));
    for (blocks, locals) in functions.chain(closures) {
        for value in blocks.iter().flat_map(computed) {
            if let Rvalue::UnknownCast {
                value: cast,
                target,
            } = value
                && casts_untyped(mir, locals, cast)
            {
                slots.insert(target.0);
            }
        }
    }
    slots.extend(answered_by_type_parameters(mir).iter().map(|slot| slot.0));
    let targets = slots.into_iter().map(TypeId).collect::<Vec<_>>();
    let mut records = smelt_mir::json_extras::records_built_as(mir, &targets);
    records.retain(|name| {
        mir.interface_named(*name).is_some_and(|interface| {
            interface.type_params.is_empty() && !crate::classify::is_callable_shape(mir, interface)
        })
    });
    records
}

/// Where a call puts what a function returns as one of its type parameters, when the
/// function made that object without a type.
///
/// ```ts
/// function pickBy<T extends object>(o: T, keep: (v: T[keyof T]) => boolean): Partial<T>
/// ```
///
/// `Partial<T>` is a `T` in the one compiled body, which makes the object without a type.
/// `function first<T>(items: T[]): T` hands on an object that has one.
fn answered_by_type_parameters(mir: &Mir) -> Vec<TypeId> {
    let mut making = HashSet::new();
    let mut handing: Vec<&MirFunction> = Vec::new();
    for function in &mir.functions {
        if !matches!(
            mir.types.get(function.return_ty),
            Some(Type::TypeParam { .. })
        ) {
            continue;
        }
        if makes_its_answer(mir, function) {
            making.insert(function.id);
        } else {
            handing.push(function);
        }
    }
    let answers = |making: &HashSet<FuncId>, body: MirBody<'_>| -> Vec<TypeId> {
        let made = body.blocks.iter().filter_map(|block| {
            let Some(Terminator::Call {
                callee: Callee::Static(called, _),
                dest,
                ..
            }) = &block.terminator
            else {
                return None;
            };
            making.contains(called).then_some(*dest)
        });
        made.filter_map(|dest| Some(body.local_decl(dest)?.ty))
            .collect()
    };
    // A function that hands on the answer of one that makes it is one too.
    loop {
        let found = making.len();
        handing.retain(|function| {
            let is_handed = answers(&making, function.as_mir_body()).contains(&function.return_ty);
            if is_handed {
                making.insert(function.id);
            }
            !is_handed
        });
        if making.len() == found {
            break;
        }
    }
    mir.bodies()
        .flat_map(|body| answers(&making, body))
        .collect()
}

/// Whether `function` reads an object without a type as what it returns.
fn makes_its_answer(mir: &Mir, function: &MirFunction) -> bool {
    let (blocks, locals) = (&function.blocks, &function.locals);
    let mut makes = blocks.iter().flat_map(computed).any(|value| {
        matches!(value, Rvalue::UnknownCast { value: cast, target }
            if *target == function.return_ty && casts_untyped(mir, locals, cast))
    });
    crate::classify::for_each_value_flow_in(
        mir,
        (locals, blocks),
        function.return_ty,
        |source, slot, _| makes |= slot == function.return_ty && holds_untyped(mir, source, 0),
    );
    makes
}

/// Whether an assertion on `value` reads an object without a type.
fn casts_untyped(mir: &Mir, locals: &[LocalDecl], value: &Operand) -> bool {
    crate::place_types::operand_ty(mir, locals, value)
        .is_none_or(|source| holds_untyped(mir, source, 0))
}

/// The properties of the records [`records`] names that need [`getter_slots`]; none, at
/// no cost, in a program without a getter.
pub(crate) fn getters_of_untyped(mir: &Mir) -> Vec<(Symbol, Symbol)> {
    if mir.declared_getters.is_empty() {
        return Vec::new();
    }
    getter_slots(mir, &records(mir))
}

/// The properties of `records` that the object one of them is read from may have a
/// getter for, which are not stored as accessors yet.
///
/// JavaScript runs `get id() { .. }` of an untyped object at each read of `item.id`, so
/// the record keeps the getter and not the value it gave once
/// (`crate::accessor_prelude`).
pub(crate) fn getter_slots(mir: &Mir, records: &[Symbol]) -> Vec<(Symbol, Symbol)> {
    if mir.declared_getters.is_empty() {
        return Vec::new();
    }
    let may_be_getter = smelt_mir::getters::untyped_getters(mir);
    records
        .iter()
        .filter_map(|record| mir.interface_named(*record))
        .flat_map(|interface| {
            crate::classes::effective_interface_fields(mir, interface)
                .into_iter()
                .map(|field| (interface.name, field.name))
        })
        .filter(|slot| may_be_getter(slot.0, slot.1) && !mir.accessor_fields.contains(slot))
        .collect()
}

/// The values the block computes. One that can throw inside a `try` is the
/// block's terminator.
fn computed(block: &BasicBlock) -> impl Iterator<Item = &Rvalue> {
    let guarded = match &block.terminator {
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
        .chain(guarded)
}

/// Whether a value of type `ty` holds one without a static type: itself, or
/// through a container or a union arm.
fn holds_untyped(mir: &Mir, ty: TypeId, depth: usize) -> bool {
    let holds = |inner: TypeId| holds_untyped(mir, inner, depth.saturating_add(1));
    depth < MAX_DEPTH
        && match mir.types.get(ty) {
            Some(Type::Unknown) => true,
            Some(
                Type::List(item)
                | Type::Set(item)
                | Type::Optional(item, _)
                | Type::Dict(_, item)
                | Type::JsMap(_, item),
            ) => holds(*item),
            Some(Type::Tuple(items) | Type::Union(items)) => items.iter().copied().any(holds),
            _ => false,
        }
}
