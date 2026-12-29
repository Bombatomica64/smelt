//! Records that keep the properties of a typed JSON decode, or of an object
//! literal, their type does not declare.
//!
//! `const p: Point = JSON.parse('{"x":1,"y":2,"z":3}')` is a `Point` that owns
//! `z` (TypeScript is structural). The strict decoder
//! (`emitter::json_decode`) builds `Point`'s concrete struct; the records
//! `smelt_mir::json_extras` lists (a whole-program fact: the records a typed
//! decode builds, closed under record-to-record copies and typed spreads) keep
//! the undeclared properties too:
//!
//! * a by-value record ([`ExtrasStorage::Field`]) has one hidden field,
//!   [`EXTRAS_FIELD`] of the runtime type `SmeltJsonExtras`
//!   (`smelt-runtime/src/runtime/json_extras.rs`): `None` (one word, no
//!   allocation) unless the decoded object had undeclared keys. Its erasure,
//!   `console.log`, deep equality, structured clone and conversions to
//!   another record list them after the declared fields;
//! * a live reference record ([`ExtrasStorage::OpenShape`],
//!   `emitter::live_view`) keeps them in its open shape, the side table that
//!   already holds what its erased views add, so its views (`Object.keys`,
//!   `for…in`, `JSON.stringify`, a spread through the erased path) list them
//!   in the object's own-key order.
//!
//! So do the records an object literal with such a property is built as
//! ([`literal_targets`]): `{ size: 3, extra: "x" } as Sized` owns `extra`.
//!
//! Requirements: for a value built by a typed decode, every construct that
//! enumerates own keys sees the undeclared ones, as Node does, and every
//! declared field keeps its concrete type (the extras hold the erased JSON
//! values only, which is what they are). A record outside the set emits
//! exactly what it did before.
//!
//! Limits: a by-value record lists the undeclared keys after its declared
//! ones (a record lists its declared keys in declaration order, as
//! `docs/design/optional-field-presence.md` states); a value recovered from
//! an erased slot into a record outside the set drops them.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible helpers are called from the struct emitters and the function emitter"
)]

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{Constant, Mir, Operand, Place, Rvalue, Statement};

use crate::emitter::EmitContext;
use crate::rust::RustExpr;

/// The Rust name of the hidden field of a by-value record. A `_smelt` name,
/// reserved for generated members (`names::escape`).
pub(crate) const EXTRAS_FIELD: &str = "_smelt_json_extras";

/// The runtime type of the field.
pub(crate) const EXTRAS_TYPE: &str = "SmeltJsonExtras";

/// Where a record keeps its undeclared properties.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExtrasStorage {
    /// A by-value struct: the hidden [`EXTRAS_FIELD`].
    Field,
    /// A live reference record: its open shape.
    OpenShape,
}

/// Whether the record named `name` keeps undeclared properties
/// (`smelt_mir::Mir::json_extras_records`).
pub(crate) fn keeps_extras(mir: &Mir, name: Symbol) -> bool {
    mir.json_extras_records
        .binary_search_by_key(&name.0, |record| record.0)
        .is_ok()
}

/// Where the record named `name` keeps its undeclared properties, if it does.
///
/// A callable shape (a function value carrying properties, never a decode
/// target) and a reference record that is not live (a getter-backed shape)
/// have no slot for them and keep none.
pub(crate) fn storage(mir: &Mir, context: &EmitContext, name: Symbol) -> Option<ExtrasStorage> {
    if !keeps_extras(mir, name)
        || mir
            .interface_named(name)
            .is_none_or(|interface| crate::classify::is_callable_shape(mir, interface))
    {
        return None;
    }
    if !context.is_reference_class(name) {
        Some(ExtrasStorage::Field)
    } else if context.is_live_record(name) {
        Some(ExtrasStorage::OpenShape)
    } else {
        None
    }
}

/// Where a value of type `ty` (a record, or an optional of one) keeps its
/// undeclared properties, if it does.
pub(crate) fn storage_of_type(
    mir: &Mir,
    context: &EmitContext,
    ty: TypeId,
) -> Option<ExtrasStorage> {
    match mir.types.get(ty) {
        Some(Type::Class { name, args }) if args.is_empty() => storage(mir, context, *name),
        _ => None,
    }
}

/// Whether the by-value record named `name` has the hidden field.
pub(crate) fn has_field(mir: &Mir, context: &EmitContext, name: Symbol) -> bool {
    storage(mir, context, name) == Some(ExtrasStorage::Field)
}

/// The struct field line declaring the hidden field.
pub(crate) fn field_declaration() -> String {
    format!("{EXTRAS_FIELD}: {EXTRAS_TYPE},")
}

/// The field initializer of a record built with no undeclared property.
pub(crate) fn empty_field_init() -> String {
    format!("{EXTRAS_FIELD}: ::std::default::Default::default()")
}

/// The field initializer of a record built with the undeclared properties
/// `extras` (a `SmeltJsonExtras` expression).
pub(crate) fn field_init(extras: &RustExpr) -> String {
    format!("{EXTRAS_FIELD}: {}", extras.delimited())
}

/// The source spellings of the record named `name`'s declared properties, as
/// a Rust `&[&str]` slice literal: what a `SmeltJsonExtras` constructor leaves
/// out.
pub(crate) fn declared_keys(mir: &Mir, name: Symbol) -> String {
    let keys = declared_names(mir, name)
        .iter()
        .map(|key| format!("{key:?}"))
        .collect::<Vec<_>>();
    format!("&[{}]", keys.join(", "))
}

/// The source spellings of the record named `name`'s declared properties.
fn declared_names(mir: &Mir, name: Symbol) -> Vec<&str> {
    mir.interface_named(name)
        .map_or_default(|interface| crate::classes::effective_interface_fields(mir, interface))
        .iter()
        .map(|field| {
            mir.names
                .get(field.name)
                .or_else(|| mir.symbols.get(field.name))
                .unwrap_or("field")
        })
        .collect()
}

/// The properties of an object literal that the record named `name` does not
/// declare, in source order; of a key written twice, the last value.
pub(crate) fn undeclared<'e>(
    mir: &Mir,
    name: Symbol,
    entries: &'e [(Operand, Operand)],
) -> Vec<(&'e str, &'e Operand)> {
    let declared = declared_names(mir, name);
    let mut found: Vec<(&str, &Operand)> = Vec::new();
    for (key, value) in entries {
        let Operand::Const(Constant::String(key)) = key else {
            continue;
        };
        if declared.contains(&key.as_str()) {
            continue;
        }
        match found
            .iter_mut()
            .find(|(written, _)| *written == key.as_str())
        {
            Some(slot) => slot.1 = value,
            None => found.push((key, value)),
        }
    }
    found
}

/// The record types a literal with a property they do not declare is built as.
///
/// `{ size: 3, extra: "x" } as Sized` is a `Sized` that owns `extra`, as one
/// `JSON.parse` gives is.
pub(crate) fn literal_targets(mir: &Mir) -> Vec<TypeId> {
    let functions = mir
        .functions
        .iter()
        .map(|function| (&function.blocks, &function.locals));
    let closures = mir
        .closures
        .iter()
        .map(|closure| (&closure.blocks, &closure.locals));
    let mut targets = Vec::new();
    for (blocks, locals) in functions.chain(closures) {
        for statement in blocks.iter().flat_map(|block| &block.statements) {
            let (Statement::Assign { dest, value }
            | Statement::AssignPlace {
                place: Place::Local(dest),
                value,
            }) = statement
            else {
                continue;
            };
            let Rvalue::Dict(entries) = value else {
                continue;
            };
            let Some(slot) = locals.get(dest.0 as usize).map(|local| local.ty) else {
                continue;
            };
            let built = smelt_hir::type_normalize::peel_optional(&mir.types, slot).0;
            if let Some(Type::Class { name, .. }) = mir.types.get(built)
                && !targets.contains(&built)
                && !undeclared(mir, *name, entries).is_empty()
            {
                targets.push(built);
            }
        }
    }
    targets
}

/// The undeclared properties `properties`, each a `(JsString, SmeltUnknown)`
/// expression.
pub(crate) fn of_entries(properties: &[String]) -> RustExpr {
    RustExpr::atom(format!(
        "{EXTRAS_TYPE}::from_entries([{}], &[])",
        properties.join(", ")
    ))
}

/// The undeclared properties (a `SmeltJsonExtras`) of `value`, a value of a
/// record type kept in `storage`.
pub(crate) fn extras_of(value: &RustExpr, storage: ExtrasStorage) -> RustExpr {
    match storage {
        ExtrasStorage::Field => {
            RustExpr::chain(format!("{}.{EXTRAS_FIELD}.clone()", value.tight()))
        }
        ExtrasStorage::OpenShape => RustExpr::atom(format!(
            "{EXTRAS_TYPE}::of_live({})",
            value.lent().delimited()
        )),
    }
}

/// `record`, a reference record just built, given the undeclared properties
/// `extras`.
pub(crate) fn adopt_into_live(record: &RustExpr, extras: &RustExpr) -> RustExpr {
    RustExpr::atom(format!(
        "{{ let smelt_record = {}; {}.adopt_into_live(&smelt_record); smelt_record }}",
        record.delimited(),
        extras.tight()
    ))
}
