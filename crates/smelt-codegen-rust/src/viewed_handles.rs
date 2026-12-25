//! Which handles of a widened class at known type arguments may be views.
//!
//! A `Some<number | string>` read off an erased value as a `Some<number>` stays the
//! same object, so the `Some<number>` handle is a view of it
//! ([`crate::class_widening`]) and its fields are read through accessors. In a
//! program where no conversion ends at `Some<number>`, no handle of that type is a
//! view, and its fields are read directly.
//!
//! The question is answered from the safe side: a type is left out only when every
//! place of the program that holds a value of it is a local that gets it from a
//! constructor or from a value of that very type. Whatever this module does not
//! recognise (an element, a field, the answer of a method, a closure's parameter, a
//! binding no assignment writes) may be the end of a conversion.

#![expect(
    clippy::redundant_pub_crate,
    reason = "asked by the emission context and the widened classes"
)]

use std::collections::HashSet;

use smelt_hir::{CaptureMode, Symbol, Type, TypeId};
use smelt_mir::int_bools::operand_ty;
use smelt_mir::{
    BodyOwner, Callee, FuncId, HirOrigin, LocalId, Mir, MirBody, MirGlobalInit, Operand, Rvalue,
    Statement, Terminator,
};

use crate::generic_bindings::collect_type_param_occurrences;
use crate::reachable_types::{ReachableTypes, instantiated_field_types};

/// The type of the value itself, less its optionals.
fn held(mir: &Mir, mut ty: TypeId) -> TypeId {
    while let Some(Type::Optional(inner, _)) = mir.types.get(ty) {
        ty = *inner;
    }
    ty
}

/// The class types whose handles may be views (see the module docs), out of those of
/// the classes in `widened`.
pub(crate) fn viewed_handles(mir: &Mir, widened: &HashSet<Symbol>) -> HashSet<TypeId> {
    let mut viewed = HashSet::new();
    if widened.is_empty() {
        return viewed;
    }
    // A conversion in generic code (`value as Some<T>`) ends at whatever its caller
    // instantiates it at.
    let mut generic: HashSet<Symbol> = HashSet::new();
    let mut view = |ty: TypeId| {
        let object = held(mir, ty);
        if let Some(Type::Class { name, .. }) = mir.types.get(object)
            && widened.contains(name)
        {
            viewed.insert(object);
            let mut params = HashSet::new();
            collect_type_param_occurrences(mir, object, &mut params);
            if !params.is_empty() {
                generic.insert(*name);
            }
        }
    };
    // Inside another type, a value is converted with the one that holds it.
    for ty in ReachableTypes::of(mir).ids() {
        match mir.types.get(ty) {
            Some(Type::Optional(..)) | None => {}
            Some(Type::Class { name, args }) => {
                args.iter().copied().for_each(&mut view);
                instantiated_field_types(mir, *name, args)
                    .into_iter()
                    .for_each(&mut view);
            }
            Some(other) => other.children().for_each(&mut view),
        }
    }
    for class in &mir.classes {
        class.fields.iter().for_each(|field| view(field.ty));
    }
    for shape in &mir.interfaces {
        shape.fields.iter().for_each(|field| view(field.ty));
    }
    for global in &mir.globals {
        // What a statement stores into it is a flow, below.
        if let MirGlobalInit::Call(id) = &global.init
            && mir.function(*id).map(|init| held(mir, init.return_ty)) != Some(held(mir, global.ty))
        {
            view(global.ty);
        }
    }
    for body in mir.bodies() {
        converted_locals(mir, body).into_iter().for_each(&mut view);
    }
    crate::classify::for_each_value_flow_into_parts(mir, |source, slot| {
        if held(mir, source) != held(mir, slot) {
            view(slot);
        }
    });
    for (index, ty) in mir.types.all().iter().enumerate() {
        if let (Type::Class { name, .. }, Ok(id)) = (ty, u32::try_from(index))
            && generic.contains(name)
        {
            viewed.insert(TypeId(id));
        }
    }
    viewed
}

/// Where a local gets a value from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    /// An object built here, or no object (`null`).
    Built,
    /// The value of another local of the same type.
    Local(LocalId),
    /// Another value of the same type.
    SameType,
    /// Any other value, which may be converted on the way.
    Converted,
}

/// Every value the locals of `body` get.
fn sources(mir: &Mir, body: MirBody<'_>) -> Vec<(LocalId, Source)> {
    let same = |dest: LocalId, source: Option<TypeId>| {
        body.local_decl(dest).map(|decl| held(mir, decl.ty)) == source.map(|own| held(mir, own))
    };
    let assigned = |dest: LocalId, value: &Rvalue| {
        if matches!(
            value,
            Rvalue::Use(Operand::Const(_)) | Rvalue::Struct { .. }
        ) {
            Source::Built
        } else if let Rvalue::Use(operand) = value
            && same(dest, operand_ty(mir, body, operand))
        {
            operand.local().map_or(Source::SameType, Source::Local)
        } else if let Rvalue::GlobalGet { global } = value
            && let Ok(index) = usize::try_from(*global)
            && same(dest, mir.globals.get(index).map(|slot| slot.ty))
        {
            Source::SameType
        } else {
            Source::Converted
        }
    };
    let answered = |dest: LocalId, callee: &Callee| {
        if let Callee::Op(value, _) = callee {
            return assigned(dest, value);
        }
        let Callee::Static(id, _) = callee else {
            return Source::Converted;
        };
        let Some(function) = mir.function(*id) else {
            return Source::Converted;
        };
        if matches!(function.origin, HirOrigin::ClassConstructor { .. }) {
            Source::Built
        } else if matches!(function.origin, HirOrigin::Body(_))
            && same(dest, Some(function.return_ty))
        {
            Source::SameType
        } else {
            Source::Converted
        }
    };
    let origin = match body.owner {
        BodyOwner::Function(id) => mir.function(id).map(|function| &function.origin),
        BodyOwner::Closure(_) => None,
    };
    let mut found = Vec::new();
    for (index, param) in body.params.iter().enumerate() {
        // An erased call or a function value converts what it hands a member or a
        // closure. The arguments of a plain function are flows of its callers, and
        // `this` is the object the member was found on.
        let kept = match origin {
            Some(HirOrigin::Body(_)) => true,
            Some(HirOrigin::ClassMethod { .. }) => index == 0,
            _ => false,
        };
        let source = if kept {
            Source::SameType
        } else {
            Source::Converted
        };
        found.push((*param, source));
    }
    for capture in body.captures {
        // `captured_types` compares it with what the closure captures.
        found.extend(capture.target_local.map(|local| (local, Source::SameType)));
    }
    for block in body.blocks {
        for statement in &block.statements {
            if let (Some(dest), Some(value)) = (statement.assigned_local(), statement.value()) {
                found.push((dest, assigned(dest, value)));
            } else {
                found.extend(statement.defs().map(|local| (local, Source::Converted)));
            }
        }
        if let Some(Terminator::Call { callee, dest, .. }) = &block.terminator {
            found.push((*dest, answered(*dest, callee)));
        } else if let Some(other) = &block.terminator {
            found.extend(other.defs().map(|local| (local, Source::Converted)));
        }
    }
    found
}

/// The types of the locals of `body` that may get their value from a conversion.
fn converted_locals(mir: &Mir, body: MirBody<'_>) -> Vec<TypeId> {
    let mut types = captured_types(mir, body);
    let mut kept: HashSet<LocalId> = HashSet::new();
    let mut converted: HashSet<LocalId> = HashSet::new();
    for (local, source) in sources(mir, body) {
        if source == Source::Converted {
            converted.insert(local);
        } else {
            kept.insert(local);
        }
    }
    types.extend(
        locals(body)
            .filter(|(local, _)| converted.contains(local) || !kept.contains(local))
            .map(|(_, ty)| ty),
    );
    types
}

/// Every local of `body` with its type.
fn locals(body: MirBody<'_>) -> impl Iterator<Item = (LocalId, TypeId)> {
    body.locals
        .iter()
        .enumerate()
        .filter_map(|(index, decl)| Some((LocalId(u32::try_from(index).ok()?), decl.ty)))
}

/// The locals of the types in `viewed` that only ever hold an object the function
/// itself built: never a view, whatever the other handles of the type hold
/// (`const p = new Parser<number>()` beside a `wide as Parser<number>`).
pub(crate) fn built_handles(mir: &Mir, viewed: &HashSet<TypeId>) -> HashSet<(FuncId, LocalId)> {
    let mut built = HashSet::new();
    if viewed.is_empty() {
        return built;
    }
    for function in &mir.functions {
        let body = function.as_mir_body();
        let handles: Vec<LocalId> = locals(body)
            .filter(|(_, ty)| viewed.contains(&held(mir, *ty)))
            .map(|(local, _)| local)
            .collect();
        if handles.is_empty() {
            continue;
        }
        let found = sources(mir, body);
        let assigned: HashSet<LocalId> = found.iter().map(|(local, _)| *local).collect();
        let shared = assigned_by_closures(mir, body);
        let mut own: HashSet<LocalId> = handles
            .into_iter()
            .filter(|local| assigned.contains(local) && !shared.contains(local))
            .collect();
        loop {
            let before = own.len();
            for (local, source) in &found {
                let keeps = match source {
                    Source::Built => true,
                    Source::Local(from) => own.contains(from),
                    Source::SameType | Source::Converted => false,
                };
                if !keeps {
                    own.remove(local);
                }
            }
            if own.len() == before {
                break;
            }
        }
        built.extend(own.into_iter().map(|local| (function.id, local)));
    }
    built
}

/// The locals of `body` that a closure it builds assigns, itself or in a closure of
/// its own.
fn assigned_by_closures(mir: &Mir, body: MirBody<'_>) -> HashSet<LocalId> {
    let mut shared = HashSet::new();
    let statements = body.blocks.iter().flat_map(|block| &block.statements);
    for value in statements.filter_map(Statement::value) {
        let Rvalue::Closure { id, .. } = value else {
            continue;
        };
        let Some(closure) = mir.closure(*id).map(smelt_mir::MirClosure::as_mir_body) else {
            continue;
        };
        let assigned = closure.view().assignment_counts();
        let inner = assigned_by_closures(mir, closure);
        shared.extend(closure.captures.iter().filter_map(|capture| {
            let target = capture.target_local?;
            (capture.mode == CaptureMode::ByMut
                || assigned.contains_key(&target)
                || inner.contains(&target))
            .then_some(capture.source_local)
        }));
    }
    shared
}

/// The types at which the closures `body` builds hold a value captured at another.
fn captured_types(mir: &Mir, body: MirBody<'_>) -> Vec<TypeId> {
    let mut types = Vec::new();
    let assigned = body.blocks.iter().flat_map(|block| &block.statements);
    for value in assigned.filter_map(Statement::value) {
        let Rvalue::Closure { id, captures } = value else {
            continue;
        };
        let Some(closure) = mir.closure(*id).map(smelt_mir::MirClosure::as_mir_body) else {
            continue;
        };
        for (capture, source) in closure.captures.iter().zip(captures) {
            let seen = capture
                .target_local
                .and_then(|local| closure.local_decl(local))
                .map_or(capture.ty, |decl| decl.ty);
            if operand_ty(mir, body, source).map(|ty| held(mir, ty)) != Some(held(mir, seen)) {
                types.push(seen);
            }
        }
    }
    types
}
