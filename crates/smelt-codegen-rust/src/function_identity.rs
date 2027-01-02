//! Function identity on records built from a function value (design decision
//! C1, `docs/design/record-identity.md` §5).
//!
//! # The rule
//!
//! TypeScript accepts a function where an object type of `Function.prototype`
//! members is expected:
//!
//! ```ts
//! interface Named { name: string; length: number }
//! function hello(a: number, b: number): number { return a + b; }
//! const n: Named = hello;
//! n === hello;                 // true: one object
//! ```
//!
//! The emitter builds the record from the function's own `name` and `length`
//! (`emitter::function_name::function_record_expr`), so the record is a second
//! Rust value. To keep `===` and `Object.is` agreeing with JavaScript, such a
//! record carries a hidden token ([`FUNCTION_IDENTITY_FIELD`], runtime type
//! `SmeltFunctionToken`) holding the identity key of the function it was built
//! from:
//!
//! * the function side keeps its exact representation (a plain `Rc<dyn Fn>`,
//!   a borrowed `&dyn Fn`, a function item's shared value): its key is the one
//!   two function values already compare by (`Rc::as_ptr`);
//! * the record's identity is the token's key when a function built it, and
//!   the record's own identity otherwise. `record === fn`, `fn === record` and
//!   `record === record` compare those identities, so two records built from
//!   one function are equal and a record built from a function equals it;
//! * the token pins the function's allocation with a `Weak` (no strong handle,
//!   so no `Rc` cycle and no captured value kept alive), so a record that
//!   outlives every other handle on its function never matches a later
//!   function allocated at the reused address.
//!
//! # Records built from a class instance
//!
//! A class instance at an interface slot is rebuilt as the interface's record
//! (`emitter::coercion::record_adapter`: data fields, method closures bound to
//! the instance, getter accessors over it, `crate::class_getter_slots`). The
//! record IS the instance in JavaScript (`const s: Store = inst; s === inst`),
//! so an interface record some value flow converts a class instance into
//! carries the same token, keyed by the instance's cell address and pinning
//! it weakly. `record === instance` and two records built from one instance
//! compare equal (`emitter::function_identity_eq`). Unlike a function's
//! record, such a record may be generic: the token's type names no parameter.
//!
//! # Pay for use
//!
//! Only the records some MIR statement converts a function value into carry
//! the token ([`token_records`]): a program that never wraps a function emits
//! exactly what it emitted before. The token is not an own property (keys,
//! JSON, inspection and deep equality never see it). An erased record does not
//! carry it, but has the object id of what it was built from
//! ([`reference_object_id`]), so two erased views of one instance are one
//! object, and a getter that answers its own instance is erased once.
//!
//! # Limits
//!
//! * A property written through the record is not read back through the bare
//!   function, and the other way round (C1's documented limit).
//! * Only non-generic interface records carry the token: a class type or a
//!   generic record a function is converted to keeps the record's own
//!   identity, as before.
//! * A record built from a borrowed function parameter (`&dyn Fn`) keys it by
//!   address with no pin: no `Rc` handle is in reach there.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible helpers are called from the struct emitters and the function emitter"
)]

use std::collections::HashSet;

use crate::emitter::EmitContext;
use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{
    BasicBlock, Callee, Constant, LocalDecl, Mir, Operand, Place, Rvalue, Statement, Terminator,
};

/// The Rust name of the hidden function-identity field.
///
/// A `_smelt` name, reserved for generated members (`names::escape`), and
/// never an own property: no enumeration, JSON or inspection view lists it.
pub(crate) const FUNCTION_IDENTITY_FIELD: &str = "_smelt_function";

/// The runtime type of the field.
pub(crate) const FUNCTION_TOKEN_TYPE: &str = "SmeltFunctionToken";

/// The struct field line declaring the token. A record that derives serde
/// skips it: the token is not an own property.
pub(crate) fn field_declaration(serde: bool) -> String {
    let skip = if serde { "#[serde(skip)] " } else { "" };
    format!("{skip}{FUNCTION_IDENTITY_FIELD}: {FUNCTION_TOKEN_TYPE},")
}

/// The object id of the reference record `record` held by `handle`: the one id
/// every handle on the object, and every erased view of it, answers.
pub(crate) fn reference_object_id(context: &EmitContext, record: Symbol, handle: &str) -> String {
    if context.carries_function_identity(record) {
        // Bound by a `let`, so the borrow ends before the handle is moved.
        format!(
            "{{ let smelt_cell = &{handle}.0; let smelt_id = smelt_cell.borrow().{FUNCTION_IDENTITY_FIELD}.object_id_or(smelt_cell); smelt_id }}"
        )
    } else {
        format!(
            "smelt_reference_object_identity(&{})",
            crate::structural_views::cases::shared_cell(context, record, handle)
        )
    }
}

/// The records whose values carry the function-identity token: every
/// non-generic interface record of `Function.prototype`-compatible shape that
/// some statement converts a function value into (an assignment, a call
/// argument, a returned value).
pub(crate) fn token_records(mir: &Mir) -> HashSet<Symbol> {
    let mut found = function_records(mir).records;
    found.extend(instance_token_records(mir));
    found
}

/// Whether some record with a `name` is built from a function whose name only
/// the run time knows: an element of a list, a value that may be absent.
pub(crate) fn records_take_registered_names(mir: &Mir) -> bool {
    function_records(mir).registered_names
}

/// The records a program builds from function values.
#[derive(Default)]
struct FunctionRecords {
    /// Their types.
    records: HashSet<Symbol>,
    /// See [`records_take_registered_names`].
    registered_names: bool,
}

/// Every record some statement converts a function value into.
fn function_records(mir: &Mir) -> FunctionRecords {
    let mut found = FunctionRecords::default();
    let mut visit = |locals: &[LocalDecl], blocks: &[BasicBlock], return_ty: TypeId| {
        for block in blocks {
            for statement in &block.statements {
                let (dest, value) = if let Statement::Assign { dest, value } = statement {
                    (*dest, value)
                } else if let Statement::AssignPlace {
                    place: Place::Local(dest),
                    value,
                } = statement
                {
                    (*dest, value)
                } else {
                    continue;
                };
                let Some(dest_ty) = local_ty(locals, dest) else {
                    continue;
                };
                if let Rvalue::Use(operand) = value {
                    note(mir, &mut found, (locals, blocks), operand, dest_ty);
                } else if let Rvalue::List(items) = value
                    && let Some(Type::List(item_ty)) = mir.types.get(dest_ty)
                {
                    // A list literal's elements convert to its element type.
                    for item in items {
                        note(mir, &mut found, (locals, blocks), item, *item_ty);
                    }
                }
            }
            match &block.terminator {
                Some(Terminator::Call {
                    callee: Callee::Static(function, _),
                    args,
                    ..
                }) => {
                    let Some(callee) = mir.function(*function) else {
                        continue;
                    };
                    for (arg, param) in args.iter().zip(&callee.params) {
                        if let Some(param_ty) = local_ty(&callee.locals, *param) {
                            note(mir, &mut found, (locals, blocks), arg, param_ty);
                        }
                    }
                }
                Some(Terminator::Return(operand)) => {
                    note(mir, &mut found, (locals, blocks), operand, return_ty);
                }
                _ => {}
            }
        }
    };
    for function in &mir.functions {
        visit(&function.locals, &function.blocks, function.return_ty);
    }
    for closure in &mir.closures {
        visit(&closure.locals, &closure.blocks, closure.return_ty);
    }
    found
}

/// The interface records some value flow converts a class instance into
/// (`class_getter_slots::for_each_instance_into_interface`): the record the structural adapter builds
/// from the instance stands for that instance, so it carries the instance's
/// identity as its token (see "Records built from a class instance" in the
/// module docs).
fn instance_token_records(mir: &Mir) -> HashSet<Symbol> {
    let mut found = HashSet::new();
    crate::class_getter_slots::for_each_instance_into_interface(mir, |_class, record| {
        if mir.interfaces.iter().any(|interface| {
            interface.name == record && !crate::classify::is_callable_shape(mir, interface)
        }) {
            found.insert(record);
        }
    });
    found
}

/// Record `dest_ty`'s record when `operand` holds a function value and the
/// record is one a function converts into, either of them through optional
/// layers.
fn note(
    mir: &Mir,
    found: &mut FunctionRecords,
    (locals, blocks): (&[LocalDecl], &[BasicBlock]),
    operand: &Operand,
    dest_ty: TypeId,
) {
    let present = |ty| smelt_hir::type_normalize::peel_optional(&mir.types, ty).0;
    let Some(Type::Class { name, args }) = mir.types.get(present(dest_ty)) else {
        return;
    };
    if !args.is_empty() {
        return;
    }
    let holds_function = operand_ty(mir, locals, operand)
        .is_some_and(|ty| matches!(mir.types.get(present(ty)), Some(Type::Function(_))));
    if !holds_function || !is_function_shaped_record(mir, *name) {
        return;
    }
    found.records.insert(*name);
    found.registered_names |= has_name_field(mir, *name) && !is_one_closure(blocks, operand);
}

/// Whether the record `name` has a `name` of its own to fill.
fn has_name_field(mir: &Mir, name: Symbol) -> bool {
    mir.interfaces
        .iter()
        .filter(|interface| interface.name == name)
        .flat_map(|interface| crate::classes::effective_interface_fields(mir, interface))
        .any(|field| {
            let source = mir
                .names
                .get(field.name)
                .or_else(|| mir.symbols.get(field.name));
            source == Some("name")
        })
}

/// Whether `operand` is a local that only closure definitions are written to,
/// whose name the emitter reads off the definition.
fn is_one_closure(blocks: &[BasicBlock], operand: &Operand) -> bool {
    let Some(Place::Local(local)) = operand.place() else {
        return false;
    };
    let mut writes = blocks
        .iter()
        .flat_map(|block| &block.statements)
        .filter_map(|statement| {
            if let Statement::Assign { dest, value }
            | Statement::AssignPlace {
                place: Place::Local(dest),
                value,
            } = statement
                && dest == local
            {
                Some(value)
            } else {
                None
            }
        })
        .peekable();
    writes.peek().is_some() && writes.all(|value| matches!(value, Rvalue::Closure { .. }))
}

/// Whether `name` is a non-generic interface record whose members a function
/// value supplies: `name: string`, `length: number`, or optional members
/// (the shapes `function_record_expr` builds).
fn is_function_shaped_record(mir: &Mir, name: Symbol) -> bool {
    let Some(interface) = mir
        .interfaces
        .iter()
        .find(|interface| interface.name == name)
    else {
        return false;
    };
    if !interface.type_params.is_empty()
        || !interface.methods.is_empty()
        || crate::classify::is_callable_shape(mir, interface)
    {
        return false;
    }
    let fields = crate::classes::effective_interface_fields(mir, interface);
    !fields.is_empty()
        && fields.iter().all(|field| {
            let source = mir
                .names
                .get(field.name)
                .or_else(|| mir.symbols.get(field.name));
            matches!(
                (source, mir.types.get(field.ty)),
                (_, Some(Type::Optional(..)))
                    | (Some("name"), Some(Type::String))
                    | (Some("length"), Some(Type::Float | Type::Int))
            )
        })
}

/// The declared type of local `local`.
fn local_ty(locals: &[LocalDecl], local: smelt_mir::LocalId) -> Option<TypeId> {
    locals
        .get(usize::try_from(local.0).ok()?)
        .map(|decl| decl.ty)
}

/// The type `operand` reads: a local's, or a list element's.
fn operand_ty(mir: &Mir, locals: &[LocalDecl], operand: &Operand) -> Option<TypeId> {
    let place = operand.place()?;
    if let Place::Local(local) = place {
        return local_ty(locals, *local);
    }
    if let Place::Index { base, .. } = place
        && let Some(Type::List(item)) = mir.types.get(local_ty(locals, *base)?)
    {
        return Some(*item);
    }
    None
}

/// Whether the program compares function values that may be held in more than
/// one representation, which only the identity registry can answer.
///
/// A function handed to a slot of another callable type (one whose type says
/// it cannot raise, one with other parameters) is wrapped in an adapter, and
/// the adapter is still the same function: `checked in steps` must find it.
/// Two allocations are told to be one function by the identity links
/// (`Need::FunctionIdentity`). While the program's functions all have one type, no adapter
/// between two of them exists and the pointer alone is the answer, so such a
/// program does not carry the links for its comparisons.
///
/// Both sides have to hold a function: `handler is None` and
/// `handler === undefined` ask whether there is one, not which one it is.
pub(crate) fn compares_adapted_functions(
    mir: &Mir,
    reachable: &crate::reachable_types::ReachableTypes,
) -> bool {
    let callable_types = reachable
        .ids()
        .filter(|id| matches!(mir.types.get(*id), Some(Type::Function(_))))
        .take(2)
        .count();
    if callable_types < 2 {
        return false;
    }
    let compares = |locals: &[LocalDecl], blocks: &[BasicBlock]| {
        blocks.iter().any(|block| {
            block_operations(block)
                .filter_map(identity_operands)
                .any(|operands| {
                    operands.into_iter().all(|operand| {
                        compared_type(mir, locals, operand).is_some_and(|ty| {
                            // A Python slot of no static type may hold one.
                            matches!(mir.types.get(ty), Some(Type::PyValue))
                                || crate::classes::type_holds_function(
                                    mir,
                                    ty,
                                    crate::classes::NominalStorage::Opaque,
                                )
                        })
                    })
                })
        })
    };
    mir.functions
        .iter()
        .any(|function| compares(&function.locals, &function.blocks))
        || mir
            .closures
            .iter()
            .any(|closure| compares(&closure.locals, &closure.blocks))
}

/// The operations of `block`: the values its statements compute and the one
/// its terminator runs because it can raise.
pub(crate) fn block_operations(block: &BasicBlock) -> impl Iterator<Item = &Rvalue> {
    let raising = match &block.terminator {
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
        .chain(raising)
}

/// The operands `value` tests against each other, or `None` when it is not an
/// equality or a search, or tests against an absent literal (`=== undefined`,
/// `is None`), which no function is. A set and a dict keyed by functions carry
/// the registry for their keys already.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "single-shape recogniser: only an equality and a list or tuple search compare values"
)]
pub(crate) fn identity_operands(value: &Rvalue) -> Option<[&Operand; 2]> {
    let operands = match value {
        Rvalue::Binary { op, lhs, rhs } if op.is_equality() => Some([lhs, rhs]),
        Rvalue::ListContains { list, item }
        | Rvalue::ListCount { list, item }
        | Rvalue::ListIndex { list, item, .. }
        | Rvalue::ListRemove { list, item }
        | Rvalue::ListSearch { list, item, .. } => Some([list, item]),
        Rvalue::TupleContains { tuple, item } => Some([tuple, item]),
        _ => None,
    };
    operands.filter(|pair| {
        !pair.iter().any(|operand| {
            matches!(
                operand,
                Operand::Const(Constant::Undefined | Constant::None | Constant::Declined)
            )
        })
    })
}

/// The key `value` looks up in a set or a dict, or `None` when it is no such
/// lookup: one more value found by identity when it is a function.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "single-shape recogniser: only a set or dict lookup by key finds a value by its key"
)]
pub(crate) fn looked_up_key(value: &Rvalue) -> Option<&Operand> {
    match value {
        Rvalue::SetContains { item: key, .. }
        | Rvalue::SetRemove { item: key, .. }
        | Rvalue::DictContainsKey { key, .. }
        | Rvalue::EnumeratedKeyKept { key, .. }
        | Rvalue::DictRemoveKey { key, .. }
        | Rvalue::DictGet { key, .. }
        | Rvalue::DictSetDefault { key, .. }
        | Rvalue::DictPop { key, .. }
        | Rvalue::PythonDictRead { key, .. } => Some(key),
        _ => None,
    }
}

/// The type a compared operand reads, through the field or element it names.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "single-shape recogniser: only a class or record has declared fields"
)]
fn compared_type(mir: &Mir, locals: &[LocalDecl], operand: &Operand) -> Option<TypeId> {
    match operand.place()? {
        Place::Local(local) => local_ty(locals, *local),
        Place::Field { base, field } => {
            let base_ty = local_ty(locals, *base)?;
            match mir.types.get(base_ty)? {
                Type::Class { name, .. } => crate::classify::property_read_type(mir, *name, *field),
                _ => Some(base_ty),
            }
        }
        Place::Index { base, .. } => local_ty(locals, *base),
        Place::Global { .. } => None,
    }
}
