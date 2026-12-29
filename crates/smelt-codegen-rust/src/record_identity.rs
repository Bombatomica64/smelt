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
//! # Erased operands
//!
//! `const x: unknown = rows[0]; x === y` compares the row, though `x` has no
//! record type: an object reaches an erased local at the type of the value put
//! there. So an erased operand is followed back to those values, the ones its
//! body assigns to it and, for a parameter, the arguments of the program's
//! direct calls. What reached it through an erased container or an indirect
//! call has no type to read, and lifts nothing here.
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

use std::collections::{HashMap, HashSet};

use smelt_hir::{BinOp, Language, Symbol, Type, TypeId};
use smelt_hir::{TypeArgumentValue, TypeArguments};
use smelt_mir::{
    BasicBlock, Callee, LocalDecl, LocalId, Mir, Operand, Place, Rvalue, Statement, Terminator,
};

use crate::classify::{is_record_type_symbol, property_read_type, strip_optionals};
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
    /// The locals of an erased type, each with the body that declares it (its
    /// index in [`bodies`]), standing for the values put into them.
    erased: Vec<(usize, LocalId)>,
    /// Whether two Python values of no static type are told apart, which may be
    /// instances of any class.
    any_class: bool,
}

/// The record types a set of types may hold, and its type parameters.
#[derive(Default)]
pub(crate) struct IdentityTypes {
    /// The record types.
    pub(crate) records: HashSet<Symbol>,
    /// The type parameters, standing for what their uses bind them to.
    params: HashSet<Symbol>,
}

impl IdentityTypes {
    /// Add the records a value of type `ty` may be.
    pub(crate) fn collect(&mut self, mir: &Mir, ty: TypeId) {
        let mut found = Compared::default();
        collect_records(mir, ty, 0, &mut found);
        self.records.extend(found.records);
        self.params.extend(found.params);
    }

    /// Add what the type parameters are bound to.
    pub(crate) fn follow_type_parameters(&mut self, mir: &Mir) {
        if self.params.is_empty() {
            return;
        }
        let mut found = Compared {
            params: std::mem::take(&mut self.params),
            ..Compared::default()
        };
        follow_type_parameters(mir, &held_types(mir), &mut found);
        self.records.extend(found.records);
        self.params = found.params;
    }
}

/// The record types whose instances some body compares by identity.
pub(crate) fn identity_compared_records(mir: &Mir) -> HashSet<Symbol> {
    let mut compared = Compared::default();
    for (body, (locals, blocks, language)) in bodies(mir).enumerate() {
        collect_body(mir, (body, locals), blocks, language, &mut compared);
    }
    follow_erased_locals(mir, &mut compared);
    if compared.any_class {
        let classes = mir.classes.iter();
        // A member of an `Enum` is the only one that equals it.
        let told_apart = classes.filter(|class| !crate::class_equality::is_enum(class));
        compared.records.extend(
            told_apart
                .map(|class| class.name)
                .filter(|name| is_record_type_symbol(mir, *name)),
        );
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
pub(crate) fn bodies(mir: &Mir) -> impl Iterator<Item = (&[LocalDecl], &[BasicBlock], Language)> {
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

/// Add the record types of the values put into the compared erased locals.
///
/// A generic record is left out: its erased view is a snapshot whatever its
/// representation (`crate::emitter::live_view`), so a handle would share
/// nothing there.
fn follow_erased_locals(mir: &Mir, compared: &mut Compared) {
    if compared.erased.is_empty() {
        return;
    }
    let bodies: Vec<_> = bodies(mir).collect();
    let mut arguments: HashMap<usize, Vec<(usize, &[Operand])>> = HashMap::new();
    for (body, (_, blocks, _)) in bodies.iter().enumerate() {
        for block in *blocks {
            if let Some(Terminator::Call {
                callee: Callee::Static(function, _),
                args,
                ..
            }) = &block.terminator
                && let Ok(called) = usize::try_from(function.0)
            {
                arguments.entry(called).or_default().push((body, args));
            }
        }
    }
    let mut followed = HashSet::new();
    while let Some((body, local)) = compared.erased.pop() {
        if !followed.insert((body, local)) {
            continue;
        }
        let Some((_, blocks, _)) = bodies.get(body) else {
            continue;
        };
        let mut sources: Vec<(usize, &Operand)> = blocks
            .iter()
            .flat_map(|block| &block.statements)
            .filter_map(|statement| {
                if let Statement::Assign {
                    dest,
                    value: Rvalue::Use(operand),
                } = statement
                    && *dest == local
                {
                    Some((body, operand))
                } else {
                    None
                }
            })
            .collect();
        // The functions come first in `bodies`, each at its own id.
        if let Some(parameter) = mir
            .functions
            .get(body)
            .and_then(|function| function.params.iter().position(|param| *param == local))
            && let Some(calls) = arguments.get(&body)
        {
            sources.extend(
                calls
                    .iter()
                    .filter_map(|(caller, args)| Some((*caller, args.get(parameter)?))),
            );
        }
        for (source_body, operand) in sources {
            let Some(ty) = bodies
                .get(source_body)
                .and_then(|(locals, _, _)| operand_type(mir, locals, operand))
            else {
                continue;
            };
            if is_erased(mir, ty) {
                compared
                    .erased
                    .extend(operand.local().map(|source| (source_body, source)));
            } else {
                let mut found = Compared::default();
                collect_records(mir, ty, 0, &mut found);
                compared.params.extend(found.params);
                compared.records.extend(
                    found
                        .records
                        .into_iter()
                        .filter(|name| !is_generic(mir, *name)),
                );
            }
        }
    }
}

/// Whether a value of type `ty` is held erased.
pub(crate) fn is_erased(mir: &Mir, ty: TypeId) -> bool {
    matches!(mir.types.get(strip_optionals(mir, ty)), Some(Type::Unknown))
}

/// Whether the record type `name` declares type parameters.
fn is_generic(mir: &Mir, name: Symbol) -> bool {
    mir.class_named(name).map_or_else(
        || {
            mir.interfaces
                .iter()
                .any(|interface| interface.name == name && !interface.type_params.is_empty())
        },
        |class| !class.type_params.is_empty(),
    )
}

/// Add what one body, the `body`th of [`bodies`], compares by identity.
fn collect_body(
    mir: &Mir,
    (body, locals): (usize, &[LocalDecl]),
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
            compared.any_class |= [left_ty, right_ty]
                .into_iter()
                .all(|ty| matches!(mir.types.get(strip_optionals(mir, ty)), Some(Type::PyValue)));
            for operand in [left, right] {
                if let Some(local) = operand.local()
                    && operand_type(mir, locals, operand).is_some_and(|ty| is_erased(mir, ty))
                {
                    compared.erased.push((body, local));
                }
            }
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

/// The type `operand` reads at, through the property or element it names.
pub(crate) fn operand_type(mir: &Mir, locals: &[LocalDecl], operand: &Operand) -> Option<TypeId> {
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
                Some(Type::Class { name, .. }) => property_read_type(mir, *name, *field),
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
pub(crate) fn element_type(mir: &Mir, container: TypeId) -> Option<TypeId> {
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
            | Type::Variants(_)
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
