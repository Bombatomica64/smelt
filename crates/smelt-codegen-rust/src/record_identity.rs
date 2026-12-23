//! The record types a program compares by identity.
//!
//! `a === b` on two objects asks whether they are the SAME object, and so do
//! `Object.is`, a `switch` over objects, and the searches `indexOf`,
//! `lastIndexOf` and `includes`. A by-value struct has no identity to answer
//! with: the emitter could only fold the comparison to `false` (even for
//! `de.options === de.options`) or compare the fields, which finds an equal
//! object that is another one. A record type that reaches such an operation is
//! therefore a shared handle (`crate::classify::reference_classes`), whose cell
//! address is the identity.
//!
//! The question is asked of the operand's TYPE, read off the MIR operation, so
//! where the operand is read from (a local, a field, an element, a capture)
//! and whether the record sits behind an optional or in a union arm do not
//! matter. An operand compared with a value that cannot be an object
//! (`c === null`, `x === "none"`) is tested for its presence or kind, not for
//! which object it is, and lifts nothing.
//!
//! Records that key a `Map` or a `Set` are found by their collection's type
//! (`crate::classify::identity_keyed_classes`).
//!
//! # Generic code
//!
//! `same<T>(l: T, r: T) { return l === r; }` compares whatever its callers
//! bind to `T`. So a type parameter that reaches such an operation, or keys a
//! collection, is followed to the type arguments of every use of the item that
//! declares it, and from there through the type parameters of generic callers.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-private helper, called from `classify`"
)]

use std::collections::HashSet;

use smelt_hir::{BinOp, Language, Symbol, Type, TypeId};
use smelt_hir::{TypeArgumentValue, TypeArguments};
use smelt_mir::{BasicBlock, Callee, LocalDecl, LocalId, Mir, Operand, Place, Rvalue, Terminator};

use crate::classify::{is_record_type_symbol, record_field_type, strip_optionals};
use crate::function_identity::{block_operations, identity_operands};
use crate::generic_inspection::absent_only_locals;

/// How deep optionals and unions nest before the scan stops.
const MAX_DEPTH: usize = 8;

/// What the program compares by identity.
#[derive(Default)]
struct Compared {
    /// The record types.
    records: HashSet<Symbol>,
    /// The type parameters, standing for what their uses bind them to.
    params: HashSet<Symbol>,
}

/// The record types whose instances some body compares by identity.
pub(crate) fn identity_compared_records(mir: &Mir) -> HashSet<Symbol> {
    let mut compared = Compared::default();
    for (locals, blocks, language) in bodies(mir) {
        collect_body(mir, locals, blocks, language, &mut compared);
    }
    let held = held_types(mir);
    #[expect(
        clippy::iter_over_hash_type,
        reason = "the parameters are collected into a set"
    )]
    for ty in &held {
        if let Some(Type::JsMap(key, _) | Type::Set(key)) = mir.types.get(*ty)
            && let Some(Type::TypeParam { name }) = mir.types.get(strip_optionals(mir, *key))
        {
            compared.params.insert(*name);
        }
    }
    if !compared.params.is_empty() {
        follow_type_parameters(mir, &held, &mut compared);
    }
    compared.records
}

/// Every body of the program: its locals, its blocks and its language.
fn bodies(mir: &Mir) -> impl Iterator<Item = (&[LocalDecl], &[BasicBlock], Language)> {
    let functions = mir.functions.iter().map(|function| {
        (
            function.locals.as_slice(),
            function.blocks.as_slice(),
            function.language,
        )
    });
    functions.chain(mir.closures.iter().map(|closure| {
        (
            closure.locals.as_slice(),
            closure.blocks.as_slice(),
            closure.language,
        )
    }))
}

/// The types the values of the program have: those of every body's locals, with
/// what they hold. A type only an annotation or a type-level computation names
/// has no value to compare.
fn held_types(mir: &Mir) -> HashSet<TypeId> {
    let mut held = HashSet::new();
    let mut pending: Vec<TypeId> = bodies(mir)
        .flat_map(|(locals, _, _)| locals.iter().map(|local| local.ty))
        .collect();
    while let Some(ty) = pending.pop() {
        if held.insert(ty)
            && let Some(known) = mir.types.get(ty)
        {
            pending.extend(known.children());
        }
    }
    held
}

/// Add what the compared type parameters are bound to, until no use binds one
/// to a type that is not known yet.
fn follow_type_parameters(mir: &Mir, held: &HashSet<TypeId>, compared: &mut Compared) {
    let bindings = type_parameter_bindings(mir, held);
    loop {
        let known = compared.params.len();
        for (param, bound) in &bindings {
            if compared.params.contains(param) {
                collect_records(mir, *bound, 0, compared);
            }
        }
        if compared.params.len() == known {
            return;
        }
    }
}

/// Each type parameter with a type some use binds it to: a call's type
/// arguments, and those of a value of a generic class or shape.
fn type_parameter_bindings(mir: &Mir, held: &HashSet<TypeId>) -> Vec<(Symbol, TypeId)> {
    let mut bindings = Vec::new();
    for (_, blocks, _) in bodies(mir) {
        for block in blocks {
            if let Some(Terminator::Call {
                callee: Callee::Static(_, TypeArguments::Each(arguments)),
                ..
            }) = &block.terminator
            {
                bindings.extend(arguments.iter().filter_map(|argument| {
                    if let TypeArgumentValue::Resolved(ty) = argument.value {
                        Some((argument.param, ty))
                    } else {
                        None
                    }
                }));
            }
        }
    }
    #[expect(clippy::iter_over_hash_type, reason = "the bindings are read as a set")]
    for ty in held {
        let Some(Type::Class { name, args }) = mir.types.get(*ty) else {
            continue;
        };
        let params = mir.class_named(*name).map_or_else(
            || {
                mir.interfaces
                    .iter()
                    .find(|interface| interface.name == *name)
                    .map(|interface| interface.type_params.as_slice())
            },
            |class| Some(class.type_params.as_slice()),
        );
        let names = params.unwrap_or_default().iter().map(|param| param.name);
        bindings.extend(names.zip(args.iter().copied()));
    }
    bindings
}

/// Add what one body compares by identity.
fn collect_body(
    mir: &Mir,
    locals: &[LocalDecl],
    blocks: &[BasicBlock],
    language: Language,
    compared: &mut Compared,
) {
    // `value === undefined` with `value: T` compares two locals of type `T`,
    // one of which only ever holds the absent value.
    let absent = absent_only_locals(locals, blocks);
    let object_type = |operand: &Operand| {
        if operand
            .local()
            .is_some_and(|local| absent.contains_key(&local))
        {
            return None;
        }
        operand_type(mir, locals, operand)
    };
    for operation in blocks.iter().flat_map(block_operations) {
        if !compares_identity(operation, language) {
            continue;
        }
        let Some([left, right]) = identity_operands(operation) else {
            continue;
        };
        // A search compares its item with the list's elements.
        let compared_left = if matches!(operation, Rvalue::Binary { .. }) {
            object_type(left)
        } else {
            object_type(left).and_then(|list| element_type(mir, list))
        };
        let (Some(left_ty), Some(right_ty)) = (compared_left, object_type(right)) else {
            continue;
        };
        if may_hold_object(mir, left_ty, 0) && may_hold_object(mir, right_ty, 0) {
            collect_records(mir, left_ty, 0, compared);
            collect_records(mir, right_ty, 0, compared);
        }
    }
}

/// Whether `operation` tells two objects apart by which object they are.
///
/// Python's `in`, `index` and `==` ask the objects' own `__eq__` instead; its
/// `is` is [`BinOp::StrictEq`], as `Object.is` is.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "single-shape recogniser: only an equality and a list search compare objects"
)]
fn compares_identity(operation: &Rvalue, language: Language) -> bool {
    match operation {
        Rvalue::Binary { op, .. } => matches!(
            op,
            BinOp::StrictEq
                | BinOp::StrictNotEq
                | BinOp::JsStrictEq
                | BinOp::JsStrictNotEq
                | BinOp::JsLooseEq
                | BinOp::JsLooseNotEq
        ),
        Rvalue::ListContains { .. } | Rvalue::ListSearch { .. } => language == Language::TypeScript,
        _ => false,
    }
}

/// The type `operand` reads at, through the field or element it names.
fn operand_type(mir: &Mir, locals: &[LocalDecl], operand: &Operand) -> Option<TypeId> {
    let local_type = |local: LocalId| {
        locals
            .get(usize::try_from(local.0).ok()?)
            .map(|decl| decl.ty)
    };
    match operand.place()? {
        Place::Local(local) => local_type(*local),
        Place::Field { base, field } => {
            let base_ty = strip_optionals(mir, local_type(*base)?);
            match mir.types.get(base_ty) {
                Some(Type::Class { name, .. }) => record_field_type(mir, *name, *field),
                _ => element_type(mir, base_ty),
            }
        }
        Place::Index { base, .. } => element_type(mir, local_type(*base)?),
        Place::Global { .. } => None,
    }
}

/// The type of what a list, a dictionary or a homogeneous part of a tuple
/// holds.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "single-shape recogniser: no other type is a container of one element type"
)]
fn element_type(mir: &Mir, container: TypeId) -> Option<TypeId> {
    match mir.types.get(strip_optionals(mir, container))? {
        Type::List(item) | Type::Set(item) => Some(*item),
        Type::Dict(_, value) | Type::JsMap(_, value) => Some(*value),
        _ => None,
    }
}

/// Whether a value of type `ty` can be an object, as opposed to a primitive
/// or an absent value.
fn may_hold_object(mir: &Mir, ty: TypeId, depth: usize) -> bool {
    match mir.types.get(ty) {
        Some(Type::Optional(inner, _)) => {
            depth < MAX_DEPTH && may_hold_object(mir, *inner, depth.saturating_add(1))
        }
        Some(Type::Union(arms)) => {
            depth < MAX_DEPTH
                && arms
                    .iter()
                    .any(|arm| may_hold_object(mir, *arm, depth.saturating_add(1)))
        }
        Some(
            Type::None(_)
            | Type::Bool
            | Type::Int
            | Type::PyInt
            | Type::FixedInt(_)
            | Type::Float
            | Type::String
            | Type::PyStr
            | Type::BigInt
            | Type::Symbol
            | Type::Never,
        )
        | None => false,
        Some(_) => true,
    }
}

/// Add the record types and type parameters a value of type `ty` can be an
/// instance of.
fn collect_records(mir: &Mir, ty: TypeId, depth: usize, compared: &mut Compared) {
    if depth > MAX_DEPTH {
        return;
    }
    match mir.types.get(ty) {
        Some(Type::Optional(inner, _)) => {
            collect_records(mir, *inner, depth.saturating_add(1), compared);
        }
        Some(Type::Union(arms)) => {
            for arm in arms {
                collect_records(mir, *arm, depth.saturating_add(1), compared);
            }
        }
        Some(Type::Class { name, .. }) if is_record_type_symbol(mir, *name) => {
            compared.records.insert(*name);
        }
        Some(Type::TypeParam { name }) => {
            compared.params.insert(*name);
        }
        _ => {}
    }
}
