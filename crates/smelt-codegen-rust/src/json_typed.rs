//! `JSON.stringify` of a statically typed value, written without erasing it.
//!
//! `JSON.stringify(todo)` used to erase its argument first: every field of a
//! generated record was copied into a `SmeltObject` (string keys re-encoded,
//! every value boxed in `SmeltUnknown`) and the erased object was then written
//! as JSON text. A hand port writes the record's text from its fields, as a
//! `serde::Serialize` impl would. This module is that, for the shapes whose
//! JSON text follows from their static type.
//!
//! # The rule
//!
//! The writer is one method of the trait every value that crosses into the
//! erased carrier already implements, `IntoSmeltUnknown::smelt_json_write`
//! (runtime item `smelt_json_write_erased`). Its DEFAULT is the erased path, exactly:
//! the value is erased and written by the same `smelt_json_write` an erased
//! `JSON.stringify` uses. The runtime overrides it for the scalars, strings,
//! `Option`, `SmeltList` and pairs, and this module emits the override for
//! every generated record [`record_json_fields`] accepts: a by-value record,
//! and a live record (`emitter::live_view`, an object shape held in a shared
//! cell), which writes its fields from its cell while its key set is the
//! declaration's and hands itself to the erased writer once a view opened its
//! shape (`smelt_live_is_open`: a property added, deleted, reordered, or
//! overwritten with a value of another type). So:
//!
//! * a `JSON.stringify(value)` site whose value type [`writes_json`] accepts
//!   calls `smelt_json_text(&value)`: the value writes itself, field by field,
//!   strings straight from their UTF-16 code units;
//! * a type parameter `T` reaches the override through the trait bound every
//!   generated type parameter already carries, so a generic
//!   `JSON.stringify(object: T)` monomorphizes to the typed writer at a typed
//!   `T` and to the erased one at `SmeltUnknown`;
//! * any other value keeps the erased path, at the site or (inside a typed
//!   container) through the default method.
//!
//! # Behavioral and type-preservation requirements
//!
//! * Behavior: for every value routed here the text is byte-identical to the
//!   erased path's (which is ECMA-262's, checked against Node by the end-to-end
//!   corpus): the override writes what the type's own `into_smelt_unknown`
//!   would have erased, in the same order. A record's keys come in declaration
//!   order, as its erasure lists them, followed by its undeclared properties
//!   (`crate::json_extras`) in insertion order; an `undefined` property is
//!   omitted and a `T | null` one written as `null` by the same rule the
//!   record's erasure applies (`absent_is_null` below).
//! * Types: the value is not erased. A record is read through its own fields
//!   and a list through its typed buffer; only what was already a
//!   `SmeltUnknown` (an undeclared property, a source `unknown`) is written
//!   through the erased writer.
//!
//! # What stays on the erased path (a record is then not given the override)
//!
//! A shape whose JSON text depends on more than its declared fields: a record
//! with a key that spells an array index (JavaScript lists those first), an
//! accessor field, a presence-tracked field that may hold `null`, a field holding a function (its own
//! erasure rule), a class carrying prototype methods (a `toJSON` among them
//! would answer instead), a class whose base chain leaves the program, a
//! reference class or view record (a view target's handle may hold another
//! record's cell), and a generic record.
//!
//! A reference record can be cyclic, which a by-value one cannot. Neither
//! writer detects a cycle (the erased one recurses as deeply), so a cyclic
//! live record behaves as it did on the erased path. An undeclared property that spells an array
//! index sends that one record value back to the erased path at run time.
#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible helpers are shared with the record and emitter shards"
)]

use std::collections::HashSet;

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{Mir, MirField};

use crate::emitter::EmitContext;
use crate::runtime_demand::Need;

/// One own property of a record, as its typed JSON writer writes it.
pub(crate) struct JsonField {
    /// The JavaScript key (the SOURCE spelling).
    pub key: String,
    /// The Rust field identifier.
    pub rust_name: String,
    /// The field has a `Cell` of its own (`crate::record_cell`).
    pub own_cell: Option<String>,
    /// The field's type.
    pub ty: TypeId,
    /// The field holds `null` when its `Option` is empty, and the record's
    /// erasure writes that `null` rather than omitting the key.
    pub nullable: bool,
    /// The field stores its key presence (`crate::presence_storage`). An
    /// absent key and a present `undefined` both write nothing, so the writer
    /// reads only its value.
    pub presence: bool,
}

/// Where a value sits in the text being written. A `T | null` value is
/// written as `null` only where the writer knows the absence is `null`: at
/// the call (the emitter reads the type), as a record field (the field says
/// so) and as an array element (`undefined` there is `null` too).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum JsonPosition {
    /// The value `JSON.stringify` is called with.
    Top,
    /// A declared property of a record.
    Field,
    /// An array or tuple element.
    Element,
}

/// Whether a `JSON.stringify` of a value of `ty` (at `position`) writes
/// through `IntoSmeltUnknown::smelt_json_write` and is byte-identical to the
/// erased path there. See the module docs.
pub(crate) fn writes_json(
    mir: &Mir,
    context: &EmitContext,
    ty: TypeId,
    position: JsonPosition,
) -> bool {
    writes_json_in(mir, context, ty, position, &mut HashSet::new())
}

/// [`writes_json`] with the set of records this query has met. A recursive
/// record writes typed when the rest of its structure does: the impls recurse
/// the same way. Each is judged once: every part must write typed, so a record
/// that does not has already made the whole query a no.
fn writes_json_in(
    mir: &Mir,
    context: &EmitContext,
    ty: TypeId,
    position: JsonPosition,
    judged: &mut HashSet<TypeId>,
) -> bool {
    if !context.demand().has(Need::JsonTyped) || context.demand().has(Need::PrototypeToJson) {
        return false;
    }
    match mir.types.get(ty) {
        Some(
            Type::Bool
            | Type::Float
            | Type::FixedInt(smelt_hir::IntWidth::I32)
            | Type::String
            | Type::Variants(_)
            | Type::Unknown,
        ) => true,
        // A type parameter is written by whatever it is bound to, through the
        // trait bound every generated parameter carries. Only the called-with
        // value may be one: a generic record keeps its erasure.
        Some(Type::TypeParam { .. }) => position == JsonPosition::Top,
        // `None` writes nothing (an `undefined`). Every position here knows
        // what a `T | null` writes when empty: the call site reads the type,
        // a record field is nullable by its own rule, and an array writes
        // `null` for `undefined` too. A position that does not (an object
        // VALUE of a dictionary, a union arm) must reject `Absence::Null`.
        Some(Type::Optional(inner, _)) => {
            !matches!(
                mir.types.get(*inner),
                Some(Type::Optional(..) | Type::None(_))
            ) && writes_json_in(mir, context, *inner, position, judged)
        }
        Some(Type::List(item)) => {
            context.demand().has(Need::SmeltList)
                && writes_json_in(mir, context, *item, JsonPosition::Element, judged)
        }
        Some(Type::Tuple(items)) => {
            (1..=2).contains(&items.len())
                && items
                    .iter()
                    .all(|item| writes_json_in(mir, context, *item, JsonPosition::Element, judged))
        }
        Some(Type::Class { name, args }) if args.is_empty() => {
            if !judged.insert(ty) {
                return true;
            }
            record_json_fields(mir, context, *name).is_some_and(|fields| {
                fields.iter().all(|field| {
                    writes_json_in(mir, context, field.ty, JsonPosition::Field, judged)
                })
            })
        }
        _ => false,
    }
}

/// A record's effective fields and its decode facts, for a program class or
/// interface `owner` that is stored by value.
fn record_fields(
    mir: &Mir,
    owner: Symbol,
) -> Option<(Vec<MirField>, Vec<smelt_hir::FieldDecodeFacts>)> {
    if let Some(class) = crate::classes::find_class(mir, owner) {
        return Some((
            crate::classes::effective_class_fields(mir, class),
            Vec::new(),
        ));
    }
    let interface = mir
        .interfaces
        .iter()
        .find(|interface| interface.name == owner)?;
    Some((
        crate::classes::effective_interface_fields(mir, interface),
        interface.decode_facts.clone(),
    ))
}

/// The own properties the typed JSON writer of record `owner` writes, in
/// order, or `None` when the record keeps the erased path (see the module
/// docs). The record impl and the call-site predicate both ask this, so they
/// cannot disagree.
pub(crate) fn record_json_fields(
    mir: &Mir,
    context: &EmitContext,
    owner: Symbol,
) -> Option<Vec<JsonField>> {
    let source = mir.symbols.get(owner)?;
    if smelt_stdlib::typescript_stdlib_class(source)
        .is_some_and(smelt_stdlib::StdlibClass::has_concrete_runtime_type)
    {
        return None;
    }
    // A live record (`emitter::live_view`) writes its declared fields while
    // its key set is the declaration's, and through its erased view once a
    // view opened its shape (the writer asks at run time, see
    // [`record_write_method_text`]). Any other reference record, and a view
    // target (whose handle may hold another record's cell), keeps the erased
    // path.
    if (context.is_reference_class(owner) && !context.is_live_record(owner))
        || context.structural_views().is_target(owner)
    {
        return None;
    }
    if let Some(class) = crate::classes::find_class(mir, owner) {
        if !class.type_params.is_empty()
            || crate::class_proto::class_has_proto_entries(mir, context, class)
            || !base_chain_is_local(mir, class)
        {
            return None;
        }
    } else {
        let interface = mir
            .interfaces
            .iter()
            .find(|interface| interface.name == owner)?;
        if !interface.type_params.is_empty() {
            return None;
        }
    }
    let (fields, decode_facts) = record_fields(mir, owner)?;
    let mut written = Vec::new();
    for field in fields
        .iter()
        .filter(|field| field.visibility.is_own_property())
    {
        let key = mir
            .names
            .get(field.name)
            .or_else(|| mir.symbols.get(field.name))?
            .to_owned();
        let presence = crate::presence_storage::is_presence_field(mir, owner, field.name);
        if crate::accessor_prelude::is_accessor_field(mir, owner, field.name)
            || crate::classes::type_holds_function(
                mir,
                field.ty,
                crate::classes::NominalStorage::Followed,
            )
            || array_index_key(&key).is_some()
            || key.starts_with("__smelt")
        {
            return None;
        }
        // The rule of the record's erasure (`emit_record_into_smelt_unknown_impl`).
        let nullable = matches!(
            mir.types.get(field.ty),
            Some(Type::Optional(_, smelt_hir::Absence::Null))
        ) || decode_facts
            .iter()
            .any(|facts| facts.name == field.name && facts.admits_null && !facts.may_be_absent);
        if nullable && (presence || !matches!(mir.types.get(field.ty), Some(Type::Optional(..)))) {
            return None;
        }
        written.push(JsonField {
            key,
            rust_name: context.names().field(mir, field.name).into_string(),
            own_cell: context.cell_fields().path(
                owner,
                field.name,
                &context.names().field_text(mir, field.name),
            ),
            // A nullable field writes its present value through its own impl.
            ty: match mir.types.get(field.ty) {
                Some(Type::Optional(inner, _)) if nullable => *inner,
                _ => field.ty,
            },
            nullable,
            presence,
        });
    }
    Some(written)
}

/// The typed `smelt_json_write` override of the non-generic record `owner`
/// stored as `storage`, when the program demands the typed writer and every
/// field it writes is typed ([`record_json_fields`], [`writes_json`]); `None`
/// keeps the trait's erased default. The record impls and the call-site
/// predicate ask the same two questions, so they cannot disagree.
pub(crate) fn record_write_method(
    mir: &Mir,
    context: &EmitContext,
    owner: Symbol,
    storage: JsonRecordStorage<'_>,
) -> Option<String> {
    // The override's trait method exists only when the program demands the
    // typed writer; a record with no fields passes the field check vacuously.
    if !context.demand().has(Need::JsonTyped) || context.demand().has(Need::PrototypeToJson) {
        return None;
    }
    let fields = record_json_fields(mir, context, owner)?;
    if !fields
        .iter()
        .all(|field| writes_json(mir, context, field.ty, JsonPosition::Field))
    {
        return None;
    }
    Some(record_write_method_text(&fields, storage))
}

/// The array index a source key spells in its canonical form, which JavaScript's
/// own-key order moves ahead of every other key.
pub(crate) fn array_index_key(key: &str) -> Option<u32> {
    let canonical =
        key == "0" || (!key.starts_with('0') && key.bytes().all(|byte| byte.is_ascii_digit()));
    key.parse()
        .ok()
        .filter(|index| canonical && *index != u32::MAX)
}

/// Whether every base of `class` is a class this program declares.
fn base_chain_is_local(mir: &Mir, class: &smelt_mir::MirClass) -> bool {
    let mut current = class;
    for _ in 0..=mir.classes.len() {
        let Some(base) = current.base else {
            return true;
        };
        let Some(next) = crate::classes::find_class(mir, base) else {
            return false;
        };
        current = next;
    }
    false
}

/// `QuoteJSONString(key)` followed by the colon, as a Rust string literal's
/// contents would hold it: the text a record writes before a property value.
fn quoted_key(key: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::from("\"");
    for unit in key.chars() {
        match unit {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            control if u32::from(control) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(control));
            }
            other => out.push(other),
        }
    }
    out.push_str("\":");
    out
}

/// How a record whose `smelt_json_write` override is generated stores its
/// fields, which decides where the writer reads them and when it must hand
/// the record to its erased view instead.
#[derive(Clone, Copy)]
pub(crate) enum JsonRecordStorage<'a> {
    /// A by-value struct, with the name of its extras field (its undeclared
    /// properties) when it has one.
    Value {
        /// The extras field (`crate::json_extras`), if any.
        json_extras: Option<&'a str>,
    },
    /// A live record (`Name(Rc<RefCell<NameInner>>)`, `emitter::live_view`):
    /// read through one borrow of its cell, and written through its erased
    /// view once a view has opened its shape (added, deleted or reordered a
    /// property, or overwritten one with a value of another type), which its
    /// fields no longer describe. That view is what the erased path writes.
    Live,
}

/// The `smelt_json_write` override of a record: each written field in order,
/// then its undeclared properties. A by-value record whose extras hold an
/// array-index key, and a live record with an open shape, are written through
/// their erasure instead (JavaScript's key order, the object's own keys).
pub(crate) fn record_write_method_text(
    fields: &[JsonField],
    storage: JsonRecordStorage<'_>,
) -> String {
    let mut text = String::from(
        "fn smelt_json_write(&self, smelt_key: SmeltJsonKey<'_>, out: &mut String) -> Result<bool, &'static str> {\n",
    );
    let json_extras = match storage {
        JsonRecordStorage::Value { json_extras } => json_extras,
        JsonRecordStorage::Live => None,
    };
    let receiver = match storage {
        JsonRecordStorage::Value { .. } => "self",
        JsonRecordStorage::Live => "smelt_inner",
    };
    match (storage, json_extras) {
        (JsonRecordStorage::Live, _) => text.push_str(
            "    if smelt_live_is_open(&self.0) { return smelt_json_write_erased(smelt_key, self.clone().into_smelt_unknown(), out); }\n    let _ = smelt_key;\n",
        ),
        (JsonRecordStorage::Value { .. }, Some(extras)) => text.push_str(&format!(
            "    if self.{extras}.entries().iter().any(|(smelt_extra, _)| smelt_extra.smelt_array_index().is_some()) {{ return smelt_json_write_erased(smelt_key, self.clone().into_smelt_unknown(), out); }}\n"
        )),
        (JsonRecordStorage::Value { .. }, None) => text.push_str("    let _ = smelt_key;\n"),
    }
    if matches!(storage, JsonRecordStorage::Live)
        && !fields.iter().all(|field| field.own_cell.is_some())
    {
        text.push_str("    let smelt_inner = self.0.borrow();\n");
    }
    text.push_str("    out.push('{');\n    let mut smelt_first = true;\n");
    for field in fields {
        let helper = if field.nullable {
            "smelt_json_field_nullable"
        } else {
            "smelt_json_field"
        };
        let place = if let Some(own) = &field.own_cell {
            format!("&self.0.{own}.get()")
        } else if field.presence {
            format!("{receiver}.{}.value()", field.rust_name)
        } else {
            format!("&{receiver}.{}", field.rust_name)
        };
        text.push_str(&format!(
            "    {helper}(out, &mut smelt_first, {quoted:?}, {key:?}, {place})?;\n",
            quoted = quoted_key(&field.key),
            key = field.key,
        ));
    }
    if let Some(extras) = json_extras {
        text.push_str(&format!(
            "    for (smelt_extra, smelt_value) in self.{extras}.entries() {{ smelt_json_entry(out, &mut smelt_first, smelt_extra, smelt_value)?; }}\n"
        ));
    } else {
        text.push_str("    let _ = &mut smelt_first;\n");
    }
    text.push_str("    out.push('}');\n    Ok(true)\n}\n");
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Keys JavaScript orders first are exactly the canonical array indices.
    #[test]
    fn array_index_keys_are_the_canonical_ones() {
        for key in ["0", "1", "42", "4294967294"] {
            assert!(array_index_key(key).is_some(), "{key}");
        }
        for key in ["", "01", "-1", "1.0", "4294967295", "id", "1a"] {
            assert!(array_index_key(key).is_none(), "{key}");
        }
    }

    /// A key is quoted as `QuoteJSONString` does, followed by the colon.
    #[test]
    fn keys_are_quoted_as_json() {
        assert_eq!(quoted_key("createdAt"), "\"createdAt\":");
        assert_eq!(quoted_key("a\"b\\c\n"), "\"a\\\"b\\\\c\\n\":");
        assert_eq!(quoted_key("\u{1}é"), "\"\\u0001é\":");
    }

    /// A record writes each field through its own helper, a `T | null` one
    /// through the nullable helper, then its undeclared properties.
    #[test]
    fn record_method_writes_fields_in_order() {
        let text = record_write_method_text(
            &[
                JsonField {
                    key: "id".to_owned(),
                    rust_name: "id".to_owned(),
                    own_cell: None,
                    ty: TypeId(0),
                    nullable: false,
                    presence: false,
                },
                JsonField {
                    key: "note".to_owned(),
                    rust_name: "note".to_owned(),
                    own_cell: None,
                    ty: TypeId(0),
                    nullable: true,
                    presence: false,
                },
            ],
            JsonRecordStorage::Value {
                json_extras: Some("_smelt_json_extras"),
            },
        );
        assert!(
            text.contains(
                "smelt_json_field(out, &mut smelt_first, \"\\\"id\\\":\", \"id\", &self.id)?;"
            ),
            "{text}"
        );
        assert!(text.contains("smelt_json_field_nullable(out, &mut smelt_first, \"\\\"note\\\":\", \"note\", &self.note)?;"), "{text}");
        assert!(text.contains("smelt_json_entry(out"), "{text}");
        assert!(text.find("\"id\"") < text.find("\"note\""), "{text}");
    }
}
