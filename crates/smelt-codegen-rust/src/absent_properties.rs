//! Properties whose type is only an absence, on records an erased value reaches.
//!
//! ```ts
//! interface Done { value: number; error?: undefined }
//! const answer: any = { value: 1, error: "late" };
//! const done: Done = answer;
//! ```
//!
//! TypeScript lets an `any` in, and the object then holds an `error` that no Rust
//! value of the field's type (`Option<()>`) is. Such a property is stray-capable
//! (`crate::stray_storage`): the conversion keeps the value beside the object, so
//! `done.value`, `Object.keys(done)` and `JSON.stringify(done)` answer what
//! JavaScript does, and a read of `done.error` throws. A conversion by itself
//! never does.
//!
//! # Which records
//!
//! Those with such a property that one operation of the program handles beside an
//! erased value, in either direction: the object may be built from that value, or
//! be written through it. "Beside" looks through containers, optionals, unions,
//! function signatures and the properties of records, since each of them is
//! converted with its parts. A call that names the record as a type argument
//! counts when some generic function converts an erased value to its own type
//! parameter.
//!
//! The answer is a superset of the conversions the generated program makes, and
//! costs a record its by-value storage. A record no erased value reaches keeps it.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible items are shared with the class classifier and the stray storage"
)]

use std::collections::{HashMap, HashSet};

use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{Symbol, Type, TypeArgumentValue, TypeId};
use smelt_mir::stray_properties::only_absence;
use smelt_mir::{Callee, LocalDecl, Mir, Operand, Place, Rvalue, Statement, Terminator};

use crate::classify::{declared_local_type, for_each_operand_flow, record_field_type};
use crate::structural_views::view_source_fields;

/// The properties of `mir` that may be left holding a value though their type is
/// only an absence, by record.
pub(crate) fn kept_absences(mir: &Mir) -> HashMap<Symbol, Vec<Symbol>> {
    let mut declared = absent_properties(mir);
    if declared.is_empty() {
        return declared;
    }
    let reached = Reached::of(mir);
    declared.retain(|record, _| reached.records.contains(record));
    declared
}

/// The records one operation of the program handles beside an erased value: an
/// object of one may have any property.
pub(crate) fn erased_records(mir: &Mir) -> HashSet<Symbol> {
    Reached::of(mir).records
}

/// The records a dictionary is handed to or that are handed to one: their objects
/// may have any property a dictionary has.
pub(crate) fn dictionary_records(mir: &Mir) -> HashSet<Symbol> {
    let mut found = HashSet::new();
    crate::classify::for_each_value_flow_into_parts(mir, |source, slot| {
        let of = |ty| mir.types.get(peel_optional(&mir.types, ty).0);
        if let (Some(Type::Class { name, .. }), Some(Type::Dict(..)))
        | (Some(Type::Dict(..)), Some(Type::Class { name, .. })) = (of(source), of(slot))
        {
            found.insert(*name);
        }
    });
    found
}

/// Every property whose type is only an absence, by the record declaring it.
fn absent_properties(mir: &Mir) -> HashMap<Symbol, Vec<Symbol>> {
    let interfaces = mir.interfaces.iter().map(|interface| interface.name);
    let classes = mir.classes.iter().map(|class| class.name);
    interfaces
        .chain(classes)
        .filter_map(|record| {
            let absent: Vec<Symbol> = view_source_fields(mir, record)?
                .into_iter()
                .filter(|field| only_absence(&mir.types, field.ty).is_some())
                .map(|field| field.name)
                .collect();
            (!absent.is_empty()).then_some((record, absent))
        })
        .collect()
}

/// The records an erased value reaches.
struct Reached<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// The types already looked through.
    seen: HashSet<TypeId>,
    /// The records found in them.
    records: HashSet<Symbol>,
}

impl<'mir> Reached<'mir> {
    /// Those of `mir`.
    fn of(mir: &'mir Mir) -> Self {
        let mut reached = Self {
            mir,
            seen: HashSet::new(),
            records: HashSet::new(),
        };
        let mut converts_to_param = false;
        let mut arguments = Vec::new();
        for (locals, blocks, return_ty) in bodies(mir) {
            let mut beside = |types: &[TypeId]| {
                if types.iter().any(|ty| holds(mir, *ty, is_erased)) {
                    converts_to_param |= types.iter().any(|ty| holds(mir, *ty, is_param));
                    for ty in types {
                        reached.add(*ty);
                    }
                }
            };
            for_each_operand_flow(
                mir,
                (locals, blocks),
                return_ty,
                true,
                |operand, slot, _| {
                    let mut types = operand_types(mir, locals, operand);
                    if !types.is_empty() {
                        types.push(slot);
                        beside(&types);
                    }
                },
            );
            for block in blocks {
                for statement in &block.statements {
                    beside(&statement_types(mir, locals, statement));
                }
                beside(&terminator_types(mir, locals, block.terminator.as_ref()));
                arguments.extend(type_arguments(mir, locals, block.terminator.as_ref()));
            }
        }
        if converts_to_param {
            for ty in arguments {
                reached.add(ty);
            }
        }
        reached
    }

    /// Adds the records a value of type `ty` holds, at any depth.
    fn add(&mut self, ty: TypeId) {
        let mut pending = vec![ty];
        while let Some(next) = pending.pop() {
            if !self.seen.insert(next) {
                continue;
            }
            let Some(found) = self.mir.types.get(next) else {
                continue;
            };
            pending.extend(found.children());
            if let Type::Class { name, .. } = found
                && self.records.insert(*name)
            {
                let fields = view_source_fields(self.mir, *name);
                pending.extend(fields.into_iter().flatten().map(|field| field.ty));
            }
        }
    }
}

/// The locals, blocks and return type of every body of `mir`.
fn bodies(mir: &Mir) -> impl Iterator<Item = (&[LocalDecl], &[smelt_mir::BasicBlock], TypeId)> {
    let functions = mir.functions.iter().map(|function| {
        (
            function.locals.as_slice(),
            function.blocks.as_slice(),
            function.return_ty,
        )
    });
    functions.chain(mir.closures.iter().map(|closure| {
        (
            closure.locals.as_slice(),
            closure.blocks.as_slice(),
            closure.return_ty,
        )
    }))
}

/// Whether `ty` or a type written in it is one `is` answers for. A record's
/// properties are not looked into.
fn holds(mir: &Mir, ty: TypeId, is: fn(&Type) -> bool) -> bool {
    mir.types
        .get(ty)
        .is_some_and(|found| is(found) || found.children().any(|part| holds(mir, part, is)))
}

/// Whether `ty` is the erased carrier.
const fn is_erased(ty: &Type) -> bool {
    matches!(ty, Type::Unknown)
}

/// Whether `ty` is a type parameter.
const fn is_param(ty: &Type) -> bool {
    matches!(ty, Type::TypeParam { .. })
}

/// The types of the value `operand` reads; none for a constant.
fn operand_types(mir: &Mir, locals: &[LocalDecl], operand: &Operand) -> Vec<TypeId> {
    let (Operand::Copy(place) | Operand::Move(place)) = operand else {
        return Vec::new();
    };
    place_types(mir, locals, place)
}

/// The types of what `place` holds: for a property of a union, what it is in each
/// arm. An element stands for its container, which mentions it.
fn place_types(mir: &Mir, locals: &[LocalDecl], place: &Place) -> Vec<TypeId> {
    let held = match place {
        Place::Local(local)
        | Place::Index { base: local, .. }
        | Place::Field { base: local, .. } => declared_local_type(locals, *local),
        Place::Global { base, .. } => global_type(mir, *base),
    };
    let (Some(ty), Place::Field { field, .. }) = (held, place) else {
        return held.into_iter().collect();
    };
    let present = peel_optional(&mir.types, ty).0;
    let arms = match mir.types.get(present) {
        Some(Type::Union(arms)) => arms.clone(),
        _ => vec![present],
    };
    arms.into_iter()
        .map(|arm| match mir.types.get(arm) {
            Some(Type::Class { name, .. }) => record_field_type(mir, *name, *field).unwrap_or(arm),
            _ => arm,
        })
        .collect()
}

/// The type of the module-level binding `global`.
fn global_type(mir: &Mir, global: u32) -> Option<TypeId> {
    let index = usize::try_from(global).ok()?;
    mir.globals.get(index).map(|found| found.ty)
}

/// The types of what `statement` reads and what it makes of it. A literal is
/// not one operation: each of its values lands in a slot of its own
/// ([`for_each_operand_flow`]).
fn statement_types(mir: &Mir, locals: &[LocalDecl], statement: &Statement) -> Vec<TypeId> {
    let (mut types, value) = match statement {
        Statement::Assign {
            value: Rvalue::Struct { .. } | Rvalue::Dict(_) | Rvalue::List(_),
            ..
        }
        | Statement::StorageLive(_) => return Vec::new(),
        Statement::Assign { dest, value } => {
            (place_types(mir, locals, &Place::Local(*dest)), Some(value))
        }
        Statement::AssignPlace { place, value } => (place_types(mir, locals, place), Some(value)),
        Statement::DictEntryUpdate { base, .. } => {
            (place_types(mir, locals, &Place::Local(*base)), None)
        }
    };
    if let Some(Rvalue::GlobalGet { global }) = value {
        types.extend(global_type(mir, *global));
    }
    if let Some(read) = value {
        read.reads(|operand| types.extend(operand_types(mir, locals, operand)));
    }
    types
}

/// The types of what an operation run as a call, an await or the like reads and
/// answers. The arguments of a call of a body flow into its parameters
/// ([`for_each_operand_flow`]), so only what it answers is one here.
fn terminator_types(
    mir: &Mir,
    locals: &[LocalDecl],
    terminator: Option<&Terminator>,
) -> Vec<TypeId> {
    let mut types = Vec::new();
    match terminator {
        Some(Terminator::Call {
            callee, args, dest, ..
        }) => {
            types.extend(declared_local_type(locals, *dest));
            match callee {
                Callee::Static(function, _) | Callee::BaseInit(function) => {
                    types.extend(mir.function(*function).map(|target| target.return_ty));
                }
                Callee::Indirect(operand) => {
                    let held = operand_types(mir, locals, operand);
                    types.extend(held.into_iter().map(|ty| {
                        match mir.types.get(peel_optional(&mir.types, ty).0) {
                            Some(Type::Function(function)) => function.return_ty,
                            _ => ty,
                        }
                    }));
                }
                Callee::Builtin(_) => {
                    types.extend(args.iter().flat_map(|arg| operand_types(mir, locals, arg)));
                }
                Callee::Op(value, _) => {
                    value.reads(|operand| types.extend(operand_types(mir, locals, operand)));
                }
            }
        }
        Some(Terminator::Await { future, dest, .. }) => {
            types.extend(declared_local_type(locals, *dest));
            types.extend(operand_types(mir, locals, future));
        }
        _ => {}
    }
    types
}

/// The types a call gives the type parameters of its callee. Where one is not
/// stated it is a type the call answers or is given, or a part of one.
fn type_arguments(mir: &Mir, locals: &[LocalDecl], terminator: Option<&Terminator>) -> Vec<TypeId> {
    let Some(Terminator::Call {
        callee: Callee::Static(function, stated),
        args,
        dest,
        ..
    }) = terminator
    else {
        return Vec::new();
    };
    let params = mir.function(*function).map(|target| &target.type_params);
    let mut types = Vec::new();
    for param in params.into_iter().flatten() {
        if let Some(TypeArgumentValue::Resolved(ty)) = stated.of(param.name) {
            types.push(ty);
        } else {
            types.extend(declared_local_type(locals, *dest));
            types.extend(args.iter().flat_map(|arg| operand_types(mir, locals, arg)));
        }
    }
    types
}
