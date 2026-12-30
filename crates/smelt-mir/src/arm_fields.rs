//! Which narrowings of a union only serve to read one plain field.
//!
//! `if (event.kind === "paid") total += event.amount` narrows `event` to one
//! arm of its union and reads a number there:
//!
//! ```text
//! %4 = cast %1 as Paid
//! %5 = add %3, %4.amount
//! ```
//!
//! A hand port matches on the union by reference and takes the number out of
//! the arm; it makes no second record. This module says for which narrowings
//! that is the same program. Both who counts the copies ([`crate::sharing`])
//! and who writes the Rust ask it, so a value that is only narrowed this way
//! is lent and not held.
//!
//! # The rule
//!
//! The narrowed record is a temporary, assigned once and read once, that no
//! closure sees, and what is read of it is a field that every admitted arm
//! declares with the same type, a text, a number or a boolean. The field is
//! taken where the narrowing was, so nothing that runs between the two can
//! change it.
//!
//! An arm that is an instance of a class, or a handle, is left out: the field is
//! behind it.

use std::collections::{HashMap, HashSet};

use smelt_hir::{Symbol, Type, TypeId};

use crate::flow_graph::liveness::private_locals;
use crate::{BodyOwner, LocalId, Mir, MirBody, Place, Rvalue, Statement};

/// A narrowing that only serves to read one field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArmField {
    /// The local that is narrowed.
    pub source: LocalId,
    /// The type it is narrowed to: an arm of its union, or several.
    pub target: TypeId,
    /// The field that is read.
    pub field: Symbol,
    /// The type of the field on every one of those arms.
    pub ty: TypeId,
}

/// A local, and the type it is narrowed to.
type Narrowed = (LocalId, TypeId);

/// The narrowings of one body that only serve to read a field, each by the
/// temporary it is assigned to.
pub type BodyArmFields = HashMap<LocalId, ArmField>;

/// The narrowings of a program that only serve to read a field; see the module
/// docs.
#[derive(Debug, Clone, Default)]
pub struct ArmFields {
    /// Per body, each such temporary.
    fields: HashMap<BodyOwner, BodyArmFields>,
}

impl ArmFields {
    /// Find them in every function and closure of `mir`, whose classes `handles`
    /// have handles for instances.
    #[must_use]
    pub fn compute(mir: &Mir, handles: &HashSet<Symbol>) -> Self {
        let fields = mir
            .bodies()
            .filter_map(|body| {
                let found = in_body(mir, handles, body);
                (!found.is_empty()).then_some((body.owner, found))
            })
            .collect();
        Self { fields }
    }

    /// Those of `body`.
    #[must_use]
    pub fn of(&self, body: BodyOwner) -> Option<&BodyArmFields> {
        self.fields.get(&body)
    }
}

/// The narrowings of `body` that only serve to read a field.
fn in_body(mir: &Mir, handles: &HashSet<Symbol>, body: MirBody<'_>) -> BodyArmFields {
    let statements = || body.blocks.iter().flat_map(|block| &block.statements);
    let mut found = BodyArmFields::new();
    let casts: HashMap<LocalId, Narrowed> = statements().filter_map(narrowing).collect();
    if casts.is_empty() {
        return found;
    }
    let once = body.view().single_use_temps();
    let captures: Vec<LocalId> = body
        .captures
        .iter()
        .filter_map(|capture| capture.target_local)
        .collect();
    let private = private_locals(body.blocks, body.locals.len(), &captures);
    let union_of = |local: LocalId| {
        if let Type::Union(arms) = mir.types.get(body.local_decl(local)?.ty)? {
            Some(arms.as_slice())
        } else {
            None
        }
    };
    for value in statements().filter_map(reader) {
        value.reads(|operand| {
            if let Some(Place::Field { base, field }) = operand.place()
                && let Some(&(source, target)) = casts.get(base)
                && once.contains(base)
                && private.contains(*base)
                && body.local_decl(*base).is_some_and(|decl| decl.ty == target)
                && let Some(arms) = union_of(source)
                && let Some(ty) = field_of_arms(mir, handles, arms, target, *field)
            {
                let read = ArmField {
                    source,
                    target,
                    field: *field,
                    ty,
                };
                found.insert(*base, read);
            }
        });
    }
    found
}

/// The temporary, the local and the type of a statement that takes a local at
/// another type.
fn narrowing(statement: &Statement) -> Option<(LocalId, Narrowed)> {
    if let Statement::Assign {
        dest,
        value: Rvalue::UnknownCast { value, target },
    } = statement
    {
        Some((*dest, (value.local()?, *target)))
    } else {
        None
    }
}

/// The operation of `statement`, if it takes a field of its operands as a plain
/// value.
fn reader(statement: &Statement) -> Option<&Rvalue> {
    let (Statement::Assign { value, .. }
    | Statement::AssignPlace {
        place: Place::Local(_),
        value,
    }) = statement
    else {
        return None;
    };
    matches!(
        value,
        Rvalue::Binary { .. } | Rvalue::Struct { .. } | Rvalue::Dict(_) | Rvalue::Use(_)
    )
    .then_some(value)
}

/// The type of `field` on every arm that `target` admits, if `target` is some of
/// `arms` and not all, each a plain record.
fn field_of_arms(
    mir: &Mir,
    handles: &HashSet<Symbol>,
    arms: &[TypeId],
    target: TypeId,
    field: Symbol,
) -> Option<TypeId> {
    let admitted = if let Type::Union(admitted) = mir.types.get(target)? {
        admitted.as_slice()
    } else {
        std::slice::from_ref(&target)
    };
    if admitted.len() >= arms.len() || !admitted.iter().all(|arm| arms.contains(arm)) {
        return None;
    }
    let mut types = admitted
        .iter()
        .map(|arm| plain_field(mir, handles, *arm, field));
    let ty = types.next()??;
    types.all(|other| other == Some(ty)).then_some(ty)
}

/// The type of `field` on the plain record `arm`, if it is copied out on its own.
fn plain_field(mir: &Mir, handles: &HashSet<Symbol>, arm: TypeId, field: Symbol) -> Option<TypeId> {
    let Type::Class { name, args } = mir.types.get(arm)? else {
        return None;
    };
    if !args.is_empty()
        || mir.has_class(*name)
        || handles.contains(name)
        || mir.presence_fields.contains(&(*name, field))
    {
        return None;
    }
    let fields = &mir.interface_named(*name)?.fields;
    let ty = fields.iter().rfind(|own| own.name == field)?.ty;
    matches!(
        mir.types.get(ty),
        Some(Type::String | Type::Float | Type::Bool)
    )
    .then_some(ty)
}
