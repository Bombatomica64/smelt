//! Optional record fields stored with their key presence.
//!
//! JavaScript tells `{}` from `{ type: undefined }` only through constructs
//! that look at keys (`in`, `Object.keys`, a spread, `Object.hasOwn`,
//! `for…in`). An optional field is an `Option<T>`, which keeps the value and
//! not the key; the fields whose presence the program observes
//! (`smelt_mir::Mir::presence_fields`, a whole-program fact,
//! `smelt_mir::presence`) are stored as a `SmeltPresence<T>`
//! ([`PRESENCE_TYPE`]) instead, a three-state enum: `Absent`, `Present(None)`
//! (a present `undefined`), `Present(Some(value))`. See
//! `docs/design/optional-field-presence.md`.
//!
//! The field's VALUE type stays `Option<T>` (HIR and MIR type it `T |
//! undefined`), so every read sees an `Option<T>` place:
//!
//! * a read is [`read_place`] (`*field.value()`), absent and `undefined`
//!   reading alike, as a JavaScript read does;
//! * a write is [`write_place`] (`*field.value_mut()`), which makes the key
//!   present, as a JavaScript assignment does;
//! * construction from a literal spells [`present_expr`] for a key the
//!   literal writes and [`ABSENT`] for one it leaves out; a value that comes
//!   from a plain `Option` (another record's field, a default, an adapter)
//!   goes through [`from_option_expr`], whose empty value is absent, unless
//!   that field's key is always there ([`omits_empty`]);
//! * a key test is [`is_present_expr`], and erasure omits an absent key and
//!   keeps a present `undefined` one.
//!
//! Records whose optional fields no construct observes keep `Option<T>`.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible helpers are called from the emitter shards, outside this private module"
)]

use crate::rust::RustExpr;
use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{Mir, MirField};

/// The generated presence storage type.
pub(crate) const PRESENCE_TYPE: &str = "SmeltPresence";

/// The storage of an absent key.
pub(crate) const ABSENT: &str = "SmeltPresence::Absent";

/// The storage of a field of `owner` nothing has been written to: a class
/// instance owns the fields it declares, holding `undefined`; it lacks the `cause` its
/// built-in base did not write, as another record lacks the key.
pub(crate) fn unwritten(mir: &Mir, owner: Option<Symbol>, field: &MirField) -> &'static str {
    let owns =
        |name| crate::classes::find_class(mir, name).is_some() && !omits_empty(mir, name, field);
    if owner.is_some_and(owns) {
        "SmeltPresence::Present(None)"
    } else {
        ABSENT
    }
}

/// Whether field `field` of the record named `owner` stores its presence.
pub(crate) fn is_presence_field(mir: &Mir, owner: Symbol, field: Symbol) -> bool {
    mir.presence_fields
        .binary_search_by_key(&(owner.0, field.0), |(record, name)| (record.0, name.0))
        .is_ok()
}

/// Whether field `field` of a value of record type `ty` (or an optional of
/// one) stores its presence.
pub(crate) fn is_presence_field_of_type(mir: &Mir, ty: TypeId, field: Symbol) -> bool {
    match mir.types.get(ty) {
        Some(Type::Class { name, .. }) => is_presence_field(mir, *name, field),
        Some(Type::Optional(inner, _)) => is_presence_field_of_type(mir, *inner, field),
        _ => false,
    }
}

/// Whether some field of the record named `owner` stores its presence.
pub(crate) fn record_has_presence_fields(mir: &Mir, owner: Symbol) -> bool {
    let start = mir
        .presence_fields
        .partition_point(|(record, _)| record.0 < owner.0);
    mir.presence_fields
        .get(start)
        .is_some_and(|(record, _)| *record == owner)
}

/// The value type a presence field stores inside its `Option`: `T` of the
/// field's `T | undefined` type, or the type itself when it is not optional.
pub(crate) fn stored_value_type(mir: &Mir, field_ty: TypeId) -> TypeId {
    match mir.types.get(field_ty) {
        Some(Type::Optional(inner, smelt_hir::Absence::Undefined)) => *inner,
        _ => field_ty,
    }
}

/// The storage type text of a presence field whose stored value renders as
/// `value_ty_text` (see [`stored_value_type`]).
pub(crate) fn storage_type_text(value_ty_text: &str) -> String {
    format!("{PRESENCE_TYPE}<{value_ty_text}>")
}

/// The `Option<T>` place a read of the presence field `field_text` sees.
pub(crate) fn read_place(field_text: &RustExpr) -> RustExpr {
    RustExpr::atom(format!("(*{}.value())", field_text.tight()))
}

/// The `Option<T>` place a write of the presence field `field_text` stores
/// into; reaching it makes the key present.
pub(crate) fn write_place(field_text: &RustExpr) -> RustExpr {
    RustExpr::atom(format!("(*{}.value_mut())", field_text.tight()))
}

/// The storage of a key a literal writes, from its `Option<T>` value.
pub(crate) fn present_expr(value_text: &RustExpr) -> RustExpr {
    RustExpr::atom(format!(
        "{PRESENCE_TYPE}::Present({})",
        value_text.delimited()
    ))
}

/// Whether an empty value in `field` of the record named `owner`, stored as a
/// plain `Option`, means that the record lacks the key.
///
/// Only an optional property (`f?: T`) can be missing: `f: T | undefined` is a
/// key every value has, whatever it holds, and a value that lacks it all the
/// same makes the member optional (`TsTypeFacts::member_may_be_missing`). A
/// class instance owns the fields it declares, one no value was written to as
/// well. The `stack` and `cause` of an error are its built-in base's, which
/// lists neither.
pub(crate) fn omits_empty(mir: &Mir, owner: Symbol, field: &MirField) -> bool {
    if !matches!(mir.types.get(field.ty), Some(Type::Optional(..))) {
        return false;
    }
    crate::classes::find_class(mir, owner).map_or(field.optional, |class| {
        let name = mir
            .names
            .get(field.name)
            .or_else(|| mir.symbols.get(field.name));
        matches!(name, Some("stack" | "cause"))
            && smelt_mir::presence::has_built_in_base(mir, class)
    })
}

/// [`omits_empty`] for `field` of a value of record type `ty`.
pub(crate) fn omits_empty_of_type(mir: &Mir, ty: TypeId, field: &MirField) -> bool {
    match mir.types.get(ty) {
        Some(Type::Class { name, .. }) => omits_empty(mir, *name, field),
        _ => field.optional,
    }
}

/// The storage of a key whose value comes from a plain `Option<T>`, which
/// cannot tell absent from `undefined`: an empty value is absent.
pub(crate) fn from_option_expr(value_text: &RustExpr) -> RustExpr {
    RustExpr::atom(format!(
        "{PRESENCE_TYPE}::from_option({})",
        value_text.delimited()
    ))
}

/// The storage `storage_text` with its value converted: `converted` is the
/// conversion of an `Option` value bound as `smelt_held`. An absent key stays
/// absent.
pub(crate) fn mapped_text(storage_text: &str, converted: &str) -> String {
    format!(
        "match {storage_text} {{ {ABSENT} => {ABSENT}, {PRESENCE_TYPE}::Present(smelt_held) => {PRESENCE_TYPE}::Present({converted}) }}"
    )
}

/// Whether the record behind the presence field `field_text` carries the key.
pub(crate) fn is_present_expr(field_text: &RustExpr) -> RustExpr {
    field_text.postfix(".is_present()")
}
