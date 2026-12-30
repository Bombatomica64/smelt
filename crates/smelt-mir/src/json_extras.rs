//! Which records keep the properties of a typed JSON decode that their type
//! does not declare: a whole-program fact.
//!
//! TypeScript is structural, so `const p: Point = JSON.parse('{"x":1,"y":2,"z":3}')`
//! is valid and `p` still owns `z`: `JSON.stringify(p)` prints it, a spread
//! copies it, `Object.keys` lists it, `toEqual` compares it. The strict decoder
//! (`smelt-codegen-rust`, `emitter::json_decode`) builds `Point`'s concrete
//! struct, which has no slot for `z`. The records listed here carry one: a
//! hidden `SmeltJsonExtras` field on a by-value record, the open shape of a
//! reference record (see `docs/json-entry-decoding.md`).
//!
//! The set is:
//!
//! - every record a typed decode builds: the plain (non-class) interfaces
//!   reachable from a decode target through its fields, elements, union arms, tuple items and dictionary values ([`decode_targets`] are the
//!   targets: a `JSON.parse` with a declared target, and a `json()` body read
//!   the frontend typed `Promise<T>`);
//! - closed under the copies that keep an object's own keys: a record value
//!   converted to another record type (an assignment, a call argument, a
//!   returned value) and a typed spread `{ ...src }` (`Rvalue::RecordSpread`'s
//!   `sources`). The destination record joins the set, and so do the records
//!   its fields are converted to from the source's same-named fields.
//!
//! Requirements: a record that can hold a value built by a typed decode, or
//! copied from one, is in the set (otherwise the undeclared keys are dropped
//! at that point); a program with no typed decode has an empty set, so its
//! output does not change. Over-approximation only costs a hidden empty
//! field.

use std::collections::BTreeSet;

use smelt_hir::{Symbol, Type, TypeId};

use crate::type_arguments::substitute_late;
use crate::{BasicBlock, Callee, LocalDecl, Mir, Operand, Place, Rvalue, Statement, Terminator};

/// How far type walks recurse.
const MAX_DEPTH: usize = 16;

/// One function or closure body: its blocks and its locals.
type Body<'a> = (&'a [BasicBlock], &'a [LocalDecl]);

/// A record's declared fields, as `(name, type)`.
type RecordFields = Vec<(Symbol, TypeId)>;

/// Every target type a typed decode builds: the declared target of each
/// `JSON.parse` that has one, and `T` of each `json()` body read the
/// frontend retyped `Promise<T>`; sorted by type id, without repeats.
#[must_use]
pub fn decode_targets(mir: &Mir) -> Vec<TypeId> {
    let mut targets = Vec::new();
    for (blocks, locals) in bodies(mir) {
        for block in blocks {
            if let Some(Terminator::Call {
                callee: Callee::Op(op, _),
                ..
            }) = &block.terminator
                && let Rvalue::JsonParse {
                    target: Some(target),
                    ..
                } = &**op
                && !targets.contains(target)
            {
                targets.push(*target);
            }
            for statement in &block.statements {
                let Statement::Assign {
                    dest,
                    value:
                        Rvalue::ResponseOp {
                            op: smelt_hir::ResponseOp::Json,
                            ..
                        }
                        | Rvalue::RequestOp {
                            op: smelt_hir::RequestOp::Json,
                            ..
                        },
                } = statement
                else {
                    continue;
                };
                let Some(local) = usize::try_from(dest.0)
                    .ok()
                    .and_then(|index| locals.get(index))
                else {
                    continue;
                };
                if let Some(Type::Future(target)) = mir.types.get(local.ty)
                    && !targets.contains(target)
                {
                    targets.push(*target);
                }
            }
        }
    }
    targets.sort_by_key(|target| target.0);
    targets
}

/// The records that keep undeclared properties (see the module docs), sorted
/// by symbol id.
#[must_use]
pub fn extras_records(mir: &Mir) -> Vec<Symbol> {
    records_built_as(mir, &decode_targets(mir))
}

/// The records an object read at one of the types `targets` is built as, closed
/// under the copies that keep an object's own keys (see the module docs), sorted
/// by symbol id.
#[must_use]
pub fn records_built_as(mir: &Mir, targets: &[TypeId]) -> Vec<Symbol> {
    if targets.is_empty() {
        return Vec::new();
    }
    let mut found = BTreeSet::new();
    for target in targets {
        collect_built(mir, *target, &mut found, 0);
    }
    // Close the set under record-to-record copies; each round only adds.
    loop {
        let before = found.len();
        for (blocks, locals) in bodies(mir) {
            for block in blocks {
                visit_copies(mir, locals, block, &mut found);
            }
        }
        for function in &mir.functions {
            for block in &function.blocks {
                if let Some(Terminator::Return(operand)) = &block.terminator
                    && let Some(source) = operand_ty(mir, &function.locals, operand)
                {
                    flow(mir, source, function.return_ty, &mut found, 0);
                }
            }
        }
        for closure in &mir.closures {
            for block in &closure.blocks {
                if let Some(Terminator::Return(operand)) = &block.terminator
                    && let Some(source) = operand_ty(mir, &closure.locals, operand)
                {
                    flow(mir, source, closure.return_ty, &mut found, 0);
                }
            }
        }
        if found.len() == before {
            break;
        }
    }
    found.into_iter().map(Symbol).collect()
}

/// Every function and closure body, as its blocks and locals.
fn bodies(mir: &Mir) -> impl Iterator<Item = Body<'_>> {
    mir.functions
        .iter()
        .map(|function| (function.blocks.as_slice(), function.locals.as_slice()))
        .chain(
            mir.closures
                .iter()
                .map(|closure| (closure.blocks.as_slice(), closure.locals.as_slice())),
        )
}

/// Record the plain interface records a decode into `ty` builds.
fn collect_built(mir: &Mir, ty: TypeId, found: &mut BTreeSet<u32>, depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    match mir.types.get(ty) {
        Some(Type::List(item) | Type::Optional(item, _) | Type::Dict(_, item)) => {
            collect_built(mir, *item, found, depth.saturating_add(1));
        }
        Some(Type::Tuple(items) | Type::Union(items)) => {
            for item in items {
                collect_built(mir, *item, found, depth.saturating_add(1));
            }
        }
        Some(Type::Class { name, .. }) => {
            let Some(fields) = plain_record_fields(mir, ty) else {
                return;
            };
            if found.insert(name.0) {
                for field_ty in fields.iter().map(|(_, field_ty)| *field_ty) {
                    collect_built(mir, field_ty, found, depth.saturating_add(1));
                }
            }
        }
        _ => {}
    }
}

/// The declared fields `(name, type)` of `ty` when it names a plain record a
/// decoder or a copy builds as a struct: an interface that is not a class. Those of
/// a generic one have the types they have at its type arguments.
fn plain_record_fields(mir: &Mir, ty: TypeId) -> Option<RecordFields> {
    let Some(Type::Class { name, args }) = mir.types.get(ty) else {
        return None;
    };
    if mir.has_class(*name) {
        return None;
    }
    let interface = mir.interface_named(*name)?;
    let params = interface.type_params.iter().map(|param| param.name);
    let arguments = params.zip(args.iter().copied()).collect();
    Some(
        interface
            .fields
            .iter()
            .map(|field| {
                (
                    field.name,
                    substitute_late(&mir.types, field.ty, &arguments),
                )
            })
            .collect(),
    )
}

/// Follow one statement or terminator that copies a value into a slot of
/// another type.
fn visit_copies(mir: &Mir, locals: &[LocalDecl], block: &BasicBlock, found: &mut BTreeSet<u32>) {
    for statement in &block.statements {
        let (Statement::Assign { dest, value }
        | Statement::AssignPlace {
            place: Place::Local(dest),
            value,
        }) = statement
        else {
            continue;
        };
        let Some(dest_ty) = local_ty(locals, *dest) else {
            continue;
        };
        // A plain copy, or a typed spread from each of its sources.
        let copied: &[Operand] = if let Rvalue::Use(operand) = value {
            std::slice::from_ref(operand)
        } else if let Rvalue::RecordSpread { sources, .. } = value {
            sources
        } else {
            &[]
        };
        for operand in copied {
            if let Some(source_ty) = operand_ty(mir, locals, operand) {
                flow(mir, source_ty, dest_ty, found, 0);
            }
        }
    }
    if let Some(Terminator::Call {
        callee: Callee::Static(function, _),
        args,
        ..
    }) = &block.terminator
        && let Some(callee) = mir.function(*function)
    {
        for (arg, param) in args.iter().zip(&callee.params) {
            if let (Some(source), Some(param_ty)) = (
                operand_ty(mir, locals, arg),
                local_ty(&callee.locals, *param),
            ) {
                flow(mir, source, param_ty, found, 0);
            }
        }
    }
}

/// A value of type `source` copied into a slot of type `dest`: when a record
/// `source` names keeps undeclared properties, so do the records `dest`
/// names, and the records their fields are converted to.
fn flow(mir: &Mir, source: TypeId, dest: TypeId, found: &mut BTreeSet<u32>, depth: usize) {
    if source == dest || depth > MAX_DEPTH {
        return;
    }
    let mut sources = Vec::new();
    shallow_records(mir, source, &mut sources, 0);
    let carried = sources
        .iter()
        .filter(|ty| matches!(mir.types.get(**ty), Some(Type::Class { name, .. }) if found.contains(&name.0)))
        .copied()
        .collect::<Vec<_>>();
    if carried.is_empty() {
        return;
    }
    let mut dests = Vec::new();
    shallow_records(mir, dest, &mut dests, 0);
    for dest_record in dests {
        let Some(Type::Class { name, .. }) = mir.types.get(dest_record) else {
            continue;
        };
        let Some(dest_fields) = plain_record_fields(mir, dest_record) else {
            continue;
        };
        let added = found.insert(name.0);
        if !added {
            continue;
        }
        for source_record in &carried {
            let Some(source_fields) = plain_record_fields(mir, *source_record) else {
                continue;
            };
            for (field, dest_ty) in &dest_fields {
                if let Some((_, held_ty)) = source_fields.iter().find(|(held, _)| held == field) {
                    flow(mir, *held_ty, *dest_ty, found, depth.saturating_add(1));
                }
            }
        }
    }
}

/// The record types `ty` holds directly: itself, or behind optionals,
/// lists, union arms, tuple items and dictionary values.
fn shallow_records(mir: &Mir, ty: TypeId, out: &mut Vec<TypeId>, depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    match mir.types.get(ty) {
        Some(Type::List(item) | Type::Optional(item, _) | Type::Dict(_, item)) => {
            shallow_records(mir, *item, out, depth.saturating_add(1));
        }
        Some(Type::Tuple(items) | Type::Union(items)) => {
            for item in items {
                shallow_records(mir, *item, out, depth.saturating_add(1));
            }
        }
        Some(Type::Class { .. }) if !out.contains(&ty) => out.push(ty),
        _ => {}
    }
}

/// The type of `operand` in a body with `locals`.
fn operand_ty(mir: &Mir, locals: &[LocalDecl], operand: &Operand) -> Option<TypeId> {
    match operand {
        Operand::Copy(place) | Operand::Move(place) => match place {
            Place::Local(local) => local_ty(locals, *local),
            Place::Field { base, field } => {
                let mut base_ty = local_ty(locals, *base)?;
                while let Some(Type::Optional(inner, _)) = mir.types.get(base_ty) {
                    base_ty = *inner;
                }
                plain_record_fields(mir, base_ty)?
                    .into_iter()
                    .find(|(name, _)| name == field)
                    .map(|(_, ty)| ty)
            }
            Place::Index { .. } | Place::Global { .. } => None,
        },
        Operand::Const(_) => None,
    }
}

/// The declared type of `local`.
fn local_ty(locals: &[LocalDecl], local: crate::LocalId) -> Option<TypeId> {
    usize::try_from(local.0)
        .ok()
        .and_then(|index| locals.get(index))
        .map(|decl| decl.ty)
}
