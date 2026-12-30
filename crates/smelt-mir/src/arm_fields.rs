//! Which narrowings of a union only serve to read one field.
//!
//! `if (event.kind === "paid") total += event.amount` narrows `event` to one
//! arm of its union, or to several, and reads a field there:
//!
//! ```text
//! %4 = cast %1 as Paid
//! %5 = add %3, %4.amount
//! ```
//!
//! A hand port matches on the union by reference and takes the field out of
//! the arm; it makes no second record. This module says for which narrowings
//! that is the same program. Both who counts the copies ([`crate::sharing`])
//! and who writes the Rust ask it, so a value that is only narrowed this way
//! is lent and not held.
//!
//! # The rule
//!
//! The narrowed record is a temporary, assigned once and read once, that no
//! closure sees, and what is read of it is a field that every admitted arm
//! declares. The field is taken where the narrowing was, so nothing that runs
//! between the two can change it: the record would have been copied there, and
//! the copy's field is the same copy of the field.
//!
//! An arm that is an instance of a class, or a handle, is left out: the field is
//! behind it. So is a field whose read does more than copy it: a getter, one that
//! may be missing, a function that is called on its record.

use std::collections::{HashMap, HashSet};

use smelt_hir::{Symbol, Type, TypeId};

use crate::flow_graph::liveness::private_locals;
use crate::{BodyOwner, LocalId, Mir, MirBody, Operand, Place, Rvalue, Statement};

/// A narrowing that only serves to read one field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArmField {
    /// The local that is narrowed.
    pub source: LocalId,
    /// The type it is narrowed to: an arm of its union, or several.
    pub target: TypeId,
    /// The field that is read.
    pub field: Symbol,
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
    let mut reads = |operand: &Operand| {
        if let Some(Place::Field { base, field }) = operand.place()
            && let Some(&(source, target)) = casts.get(base)
            && once.contains(base)
            && private.contains(*base)
            && body.local_decl(*base).is_some_and(|decl| decl.ty == target)
            && let Some(arms) = union_of(source)
            && arms_store(mir, handles, arms, target, *field)
        {
            let read = ArmField {
                source,
                target,
                field: *field,
            };
            found.insert(*base, read);
        }
    };
    for value in statements().filter_map(Statement::value) {
        value.reads(&mut reads);
    }
    for terminator in body.blocks.iter().filter_map(|it| it.terminator.as_ref()) {
        terminator.reads(&mut reads);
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

/// Whether every arm that `target` admits is a plain record that stores `field`, and
/// `target` is some of `arms` and not all.
fn arms_store(
    mir: &Mir,
    handles: &HashSet<Symbol>,
    arms: &[TypeId],
    target: TypeId,
    field: Symbol,
) -> bool {
    let admitted = match mir.types.get(target) {
        Some(Type::Union(admitted)) => admitted.as_slice(),
        _ => std::slice::from_ref(&target),
    };
    admitted.len() < arms.len()
        && admitted
            .iter()
            .all(|arm| arms.contains(arm) && stores(mir, handles, *arm, field))
}

/// Whether `arm` is a plain record out of which `field` is copied on its own.
fn stores(mir: &Mir, handles: &HashSet<Symbol>, arm: TypeId, field: Symbol) -> bool {
    let Some(Type::Class { name, .. }) = mir.types.get(arm) else {
        return false;
    };
    let own = (*name, field);
    if mir.has_class(*name)
        || handles.contains(name)
        || mir.presence_fields.contains(&own)
        || mir.accessor_fields.contains(&own)
    {
        return false;
    }
    let record = mir.interface_named(*name);
    let declared = record.and_then(|it| it.fields.iter().rfind(|known| known.name == field));
    declared.is_some_and(|known| !matches!(mir.types.get(known.ty), Some(Type::Function(_)) | None))
}
