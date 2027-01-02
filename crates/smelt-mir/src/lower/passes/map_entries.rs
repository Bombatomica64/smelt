//! The reads of a typed `Map` that may find an entry of another type.
//!
//! ```ts
//! const ages = new Map<string, number>();
//! const wide: Map<string, unknown> = ages;
//! wide.set("ada", "x");
//! ages.get("ada");
//! ```
//!
//! The `get` finds a text, which no `number` is: its conversion throws a `TypeError`,
//! and inside a `try` needs the handler's edge ([`super::null_checks`]). Nothing else
//! throws for such an entry: a walk converts it or passes over it.
//!
//! A `set` of a `Map` takes values of the map's own type, so the entry comes through
//! another name of the map. That is a `Map` of another type, or a value that is no
//! `Map` to the compiler and whose `set` the program reads: by its name, or by a key
//! that may be it. A program with neither has no such entry. One with either is taken
//! to have them, in any of its maps.
//!
//! The runtime decides the same where the entry is read. That both agree is checked by
//! the `map_read_edge_tests` of the code generator.

use smelt_hir::{Symbol, Type, TypeId};

use super::super::erased_receivers::ErasedReceivers;
use super::wide_reads::{Conversion, ConversionAt};
use crate::int_bools::operand_ty;
use crate::stray_properties::{PropertyKey, called_operation, receiver_types};
use crate::{BodyOwner, Mir, MirBody, Operand, Place, Read, Rvalue, Statement};

/// The method that gives a `Map` an entry.
const STORES: &str = "set";

/// The method that answers one.
const READS: &str = "get";

/// Whether some `Map` of `mir` may hold an entry its type does not allow.
pub(super) fn may_be_foreign(mir: &Mir) -> bool {
    let mut maps = mir
        .types
        .all()
        .iter()
        .filter(|ty| matches!(ty, Type::JsMap(..)));
    let Some(first) = maps.next() else {
        return false;
    };
    maps.any(|other| other != first) || sets_entries_untyped(mir)
}

/// Whether `mir` may give a `Map` an entry by the `set` of a value that is no `Map` to
/// the compiler.
#[must_use]
pub fn sets_entries_untyped(mir: &Mir) -> bool {
    let erased = ErasedReceivers::of_mir(mir);
    mir.bodies().any(|body| reads_set(mir, body, &erased))
}

/// The positions of the body `owner` that read an entry of a `Map` at its type, except
/// those that are calls.
pub(super) fn reads(mir: &Mir, owner: BodyOwner) -> Vec<ConversionAt> {
    let Some(body) = mir.body(owner) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for block in body.blocks {
        for (position, statement) in block.statements.iter().enumerate() {
            if let Statement::Assign { value, .. } = statement
                && entry_read(mir, value).is_some_and(|map| converts_entries(mir, body, map))
            {
                found.push((block.id, position, Conversion::Operation));
            }
        }
    }
    found
}

/// The `Map` that `operation` may be the `get` of.
pub(super) fn entry_read<'mir>(mir: &Mir, operation: &'mir Rvalue) -> Option<&'mir Operand> {
    if let Rvalue::DictGet { dict, .. } = operation {
        return Some(dict);
    }
    // `m?.get(k)`.
    if let Rvalue::OptionalMethod {
        receiver, method, ..
    } = operation
        && is_called(mir, *method, READS)
    {
        return Some(receiver);
    }
    None
}

/// Whether `operand` holds a `Map` whose type does not allow every entry. One whose type
/// nothing says is taken for such a map.
fn converts_entries(mir: &Mir, body: MirBody<'_>, operand: &Operand) -> bool {
    operand_ty(mir, body, operand).is_none_or(|ty| {
        receiver_types(&mir.types, ty).into_iter().any(|held| {
            matches!(mir.types.get(held), Some(Type::JsMap(_, value))
                    if mir.types.get(*value) != Some(&Type::Unknown))
        })
    })
}

/// Whether the source calls the member `name` `text`.
fn is_called(mir: &Mir, name: Symbol, text: &str) -> bool {
    mir.names.get(name).or_else(|| mir.symbols.get(name)) == Some(text)
}

/// Whether `body` reads the `set` of something that is no `Map` to the compiler, for
/// which a `set` is an operation ([`Rvalue::DictSet`]).
fn reads_set(mir: &Mir, body: MirBody<'_>, erased: &ErasedReceivers) -> bool {
    let is_set = |name| is_called(mir, name, STORES);
    // A key names a method only of a value without a static type.
    let is_indexed = |object: TypeId, key: PropertyKey<'_>| {
        let is_named = match key {
            PropertyKey::Field(name) => return is_set(name),
            PropertyKey::Named(text) => text == STORES,
            PropertyKey::Computed => true,
        };
        is_named
            && receiver_types(&mir.types, object)
                .into_iter()
                .any(|arm| erased.member_read_can_throw(&mir.types, arm))
    };
    let in_operand = |operand: &Operand| {
        std::iter::successors(operand.place(), |place| match place {
            Place::Index { index, .. } => index.place(),
            Place::Local(_) | Place::Field { .. } | Place::Global { .. } => None,
        })
        .filter_map(|place| PropertyKey::of_place(mir, body, place))
        .any(|(object, key)| is_indexed(object, key))
    };
    let in_operation = |operation: &Rvalue| {
        if let Rvalue::OptionalIndex {
            receiver, index, ..
        } = operation
        {
            return receiver
                .local()
                .and_then(|local| body.local_decl(local))
                .is_none_or(|decl| is_indexed(decl.ty, PropertyKey::of_index(index)));
        }
        member_named(operation).is_some_and(is_set)
    };
    body.blocks.iter().any(|block| {
        let values = block.statements.iter().filter_map(Statement::value);
        let mut found = values.chain(called_operation(block)).any(in_operation);
        for statement in &block.statements {
            statement.reads(|read| {
                if let Read::Operand(operand) = read {
                    found |= in_operand(operand);
                }
            });
        }
        if let Some(terminator) = &block.terminator {
            terminator.reads(|operand| found |= in_operand(operand));
        }
        found
    })
}

/// The member `operation` reads or calls by its name.
const fn member_named(operation: &Rvalue) -> Option<Symbol> {
    if let Rvalue::OptionalField { field: name, .. }
    | Rvalue::BoundField { field: name, .. }
    | Rvalue::OptionalMethod { method: name, .. }
    | Rvalue::UnionMethod { method: name, .. }
    | Rvalue::BoundMethod { method: name, .. } = operation
    {
        Some(*name)
    } else {
        None
    }
}
