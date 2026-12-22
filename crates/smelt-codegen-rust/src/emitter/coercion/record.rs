//! Record-shaped coercion: a generated record's crossings to and from the
//! erased carrier, field by field.

use crate::rust::RustExpr;
use std::collections::HashSet;

use smelt_hir::{Type, TypeId};
use smelt_mir::Mir;

use crate::emitter::{EmitContext, FunctionEmitter};
use crate::rust::{self, CodeWriter, erased_string};
use crate::thrown::ERROR_BOX;
use crate::type_substitution::TypeSubstitution;
use crate::{EmitError, accessor_prelude};

/// Emits `IntoSmeltUnknown` for a generated record storage type.
///
/// Some lowered object operations temporarily recover string-keyed object
/// shapes from typed class/interface records. The implementation keeps that
/// conversion available without requiring every call site to know the concrete
/// record type that produced the object.
#[expect(
    clippy::too_many_arguments,
    reason = "the record impl needs its emission context and lexical type parameters beside the existing record facts"
)]
pub(crate) fn emit_record_into_smelt_unknown_impl(
    writer: &mut CodeWriter,
    mir: &Mir,
    context: &EmitContext,
    accessor_owner: Option<smelt_hir::Symbol>,
    scoped_type_params: &HashSet<smelt_hir::Symbol>,
    name: &str,
    impl_generics: &str,
    type_args: &str,
    fields: &[smelt_mir::MirField],
    decode_facts: &[smelt_hir::FieldDecodeFacts],
    identity: Option<smelt_hir::Symbol>,
) -> Result<(), EmitError> {
    // Genuine dynamic boundary: this impl IS the typed-to-erased crossing, so
    // `smelt-unknown-report` counts its body as a boundary, not as erasure.
    writer.block(
        format!("impl{impl_generics} IntoSmeltUnknown for {name}{type_args}"),
        |impl_writer| {
            impl_writer.block("fn into_smelt_unknown(self) -> SmeltUnknown", |fn_writer| {
                // An interface field that may be absent (`p?: T`) and holds
                // `None` IS absent: the erased object has no such key, which
                // is what an object spread, `in` and `Object.keys` observe. A
                // spread of `{ ...defaults, ...options }` used to copy an
                // `undefined` over every default the caller left out.
                let is_presence = |field: &smelt_mir::MirField| {
                    accessor_owner.is_some_and(|owner| {
                        crate::presence_storage::is_presence_field(mir, owner, field.name)
                    })
                };
                // A field stored with its presence omits its key exactly when
                // the record lacks it; a present `undefined` stays.
                let presence_keys = fields
                    .iter()
                    .filter(|field| field.visibility.is_own_property() && is_presence(field))
                    .map(|field| {
                        let key = mir
                            .names
                            .get(field.name)
                            .or_else(|| mir.symbols.get(field.name))
                            .unwrap_or("field")
                            .to_owned();
                        (key, context.names().field(mir, field.name).into_string())
                    })
                    .collect::<Vec<_>>();
                for (index, (_, field_name)) in presence_keys.iter().enumerate() {
                    fn_writer.line(format!(
                        "let smelt_present_{index} = self.{field_name}.is_present();"
                    ));
                }
                let absent_keys = fields
                    .iter()
                    .filter(|field| {
                        !is_presence(field)
                            && field.visibility.is_own_property()
                            && matches!(mir.types.get(field.ty), Some(Type::Optional(..)))
                            && decode_facts
                                .iter()
                                .any(|facts| facts.name == field.name && facts.may_be_absent)
                    })
                    .map(|field| {
                        mir.names
                            .get(field.name)
                            .or_else(|| mir.symbols.get(field.name))
                            .unwrap_or("field")
                            .to_owned()
                    })
                    .collect::<Vec<_>>();
                if !absent_keys.is_empty() {
                    fn_writer.line(format!(
                        "let smelt_absent_keys: [&str; {}] = {:?};",
                        absent_keys.len(),
                        absent_keys
                    ));
                }
                // A class instance keeps its methods across the erasure seam
                // (`__smelt_proto:<name>`, `crate::class_proto`), as the inline
                // erasure (`erase_record_expr`) gives them: an instance erased
                // through this impl (a list element, a map value) is the same
                // object to a dynamic reader such as `JSON.stringify`'s
                // `toJSON` step.
                let proto_entries = identity
                    .and_then(|class| crate::classes::find_class(mir, class))
                    .is_some_and(|class| crate::class_proto::class_has_proto_entries(mir, context, class));
                if proto_entries {
                    fn_writer.line(format!(
                        "let smelt_proto_entries = self.{}();",
                        crate::class_proto::PROTO_ENTRIES_METHOD
                    ));
                }
                let chain_proto = if proto_entries {
                    ".chain(smelt_proto_entries)"
                } else {
                    ""
                };
                // A record that keeps undeclared properties
                // (`crate::json_extras`) lists them after its declared ones.
                let json_extras = accessor_owner
                    .is_some_and(|owner| crate::json_extras::has_field(mir, context, owner));
                if json_extras {
                    fn_writer.line(format!(
                        "let smelt_extras = self.{};",
                        crate::json_extras::EXTRAS_FIELD
                    ));
                }
                let open = if json_extras { "let smelt_erased = " } else { "" };
                fn_writer.line(format!(
                    "{open}SmeltUnknown::Object(SmeltObject::new(Vec::<(String, _)>::from(["
                ));
                for field in fields {
                    if !field.visibility.is_own_property() {
                        continue;
                    }
                    // The erased key is the SOURCE spelling (`mir.names`), the
                    // Rust field is the sanitized one: `onRead` must read back
                    // as `"onRead"` from an erased view, not as `"on_read"`.
                    let field_name = context.names().field(mir, field.name).into_string();
                    let key = mir
                        .names
                        .get(field.name)
                        .or_else(|| mir.symbols.get(field.name))
                        .unwrap_or("field");
                    // A field declared `p: T | null` (it admits `null` and can
                    // never be absent) holds `null` when its `Option` is empty,
                    // and its erased view says so: `JSON.stringify` prints
                    // `"p":null` rather than omitting the key.
                    let absent_is_null = matches!(
                        mir.types.get(field.ty),
                        Some(Type::Optional(_, smelt_hir::Absence::Null))
                    ) || decode_facts.iter().any(|facts| {
                        facts.name == field.name && facts.admits_null && !facts.may_be_absent
                    });
                    // An accessor is read by running its getter now: the erased
                    // view holds the value the property answers at erase time.
                    let field_source = if is_presence(field) {
                        RustExpr::atom(format!("{}.into_value()", RustExpr::path(format!("self.{field_name}")).tight()))
                    } else if accessor_owner
                        .is_some_and(|owner| accessor_prelude::is_accessor_field(mir, owner, field.name))
                    {
                        RustExpr::atom(format!("({})", accessor_prelude::read_expr(&RustExpr::from(format!("self.{field_name}"))).delimited()))
                    } else {
                        RustExpr::path(format!("self.{field_name}"))
                    };
                    let value = match mir.types.get(field.ty) {
                        Some(Type::Optional(inner, _)) if absent_is_null => {
                            record_field_unknown_expr(mir, &RustExpr::path("smelt_present"), *inner).map(|present| {
                                format!(
                                    "{field_source}.map_or(SmeltUnknown::Null, |smelt_present| {present})", field_source = field_source.tight(), present = present.delimited()
                                )
                            })
                        }
                        _ => erased_function_field_expr(
                            mir,
                            context,
                            scoped_type_params,
                            &field_source,
                            field.ty,
                        )
                        .map_or_else(
                            || record_field_unknown_expr(mir, &field_source, field.ty),
                            Ok,
                        ).map(RustExpr::into_string),
                    }
                    .unwrap_or_else(|_| "SmeltUnknown::Null".to_owned());
                    fn_writer.line(format!("({key:?}.to_owned(), {value}),"));
                }
                // A class carrying its runtime tag names the class it was
                // constructed as (`crate::class_identity`), as the inline
                // erasure does.
                if identity.is_some_and(|class| context.carries_class_identity(class)) {
                    fn_writer.line(format!(
                        "(\"{}\".to_owned(), SmeltUnknown::String(self.{}.into())),",
                        smelt_stdlib::runtime_symbols::markers::SMELT_CLASS,
                        crate::class_identity::CLASS_IDENTITY_FIELD
                    ));
                }
                let presence_tests = presence_keys
                    .iter()
                    .enumerate()
                    .map(|(index, (key, _))| format!("!(smelt_key.as_str() == {key:?} && !smelt_present_{index})"))
                    .collect::<Vec<_>>();
                let presence_filter =
                    presence_tests.iter().fold(String::new(), |mut filter, test| {
                        filter.push_str(" && ");
                        filter.push_str(test);
                        filter
                    });
                let close = if json_extras { ";" } else { "" };
                if absent_keys.is_empty() && presence_keys.is_empty() && !proto_entries {
                    fn_writer.line(format!("]))){close}"));
                } else if absent_keys.is_empty() && presence_keys.is_empty() {
                    fn_writer.line(format!("]).into_iter(){chain_proto}.collect::<Vec<_>>())){close}"));
                } else if absent_keys.is_empty() {
                    fn_writer.line(format!("]).into_iter().filter(|(smelt_key, _)| {}){chain_proto}.collect::<Vec<_>>())){close}", presence_tests.join(" && ")));
                } else {
                    fn_writer.line(format!("]).into_iter().filter(|(smelt_key, smelt_value)| !(matches!(smelt_value, SmeltUnknown::Undefined) && smelt_absent_keys.contains(&smelt_key.as_str())){presence_filter}){chain_proto}.collect::<Vec<_>>())){close}"));
                }
                if json_extras {
                    fn_writer.line("if let SmeltUnknown::Object(smelt_object) = &smelt_erased { for (smelt_key, smelt_value) in smelt_extras.into_entries() { smelt_object.insert(smelt_key, smelt_value); } }");
                    fn_writer.line("smelt_erased");
                }
            });
            // `JSON.stringify` of the record writes its fields directly
            // (`crate::json_typed`), when its JSON text is its fields'.
            if let Some(method) = json_write_method(mir, context, accessor_owner.or(identity), accessor_owner, impl_generics) {
                for line in method.lines() {
                    impl_writer.line(line);
                }
            }
        },
    );
    Ok(())
}

/// The typed `smelt_json_write` override of the non-generic record `owner`,
/// when the program writes JSON and every field it writes is typed
/// (`crate::json_typed`); `None` keeps the trait's erased default.
fn json_write_method(
    mir: &Mir,
    context: &EmitContext,
    owner: Option<smelt_hir::Symbol>,
    extras_owner: Option<smelt_hir::Symbol>,
    impl_generics: &str,
) -> Option<String> {
    let record = owner?;
    // A live record's override is emitted with its live view
    // (`crate::reference_storage`), which reads the fields through its cell.
    if !impl_generics.is_empty() || context.is_reference_class(record) {
        return None;
    }
    // The erasure lists undeclared properties for the record it keeps them
    // for (`accessor_owner` there), and so does the writer.
    let extras = extras_owner
        .is_some_and(|extras_record| crate::json_extras::has_field(mir, context, extras_record))
        .then_some(crate::json_extras::EXTRAS_FIELD);
    crate::json_typed::record_write_method(
        mir,
        context,
        record,
        crate::json_typed::JsonRecordStorage::Value {
            json_extras: extras,
        },
    )
}

/// Whether a value of `ty` can be rebuilt from its erased `SmeltUnknown` view.
///
/// The whitelist behind [`emit_record_from_smelt_unknown_impl`]. Recoverable
/// shapes are the primitives, the erased carrier itself, the generated
/// containers, and generated records/unions (which emit their own
/// `SmeltFromUnknown`). Everything else keeps the record's `Default`: callbacks,
/// futures and generators have no inbound impl in the prelude, and runtime
/// builtin classes (a compiled `RegExp` among them, even though the prelude does
/// emit `SmeltFromUnknown for SmeltRegExp`) are left out of this whitelist
/// because the program does not generate them.
pub(crate) fn type_supports_from_unknown(mir: &Mir, context: &EmitContext, ty: TypeId) -> bool {
    rebuilds_from_unknown(mir, context, ty, Recovery::Plain)
}

/// Whether a value of `ty` comes back from its erasure as the SAME value: the
/// element test of a live container view (a list, dictionary, `Map` or `Set`
/// whose erased form reads and writes the typed store, `erase::list_erases_live`).
///
/// [`type_supports_from_unknown`] plus every reference record (a class or
/// object shape stored as `Rc<RefCell<..>>`, non-generic or instantiated
/// with arguments that themselves round trip). Such a record erases to a view
/// keyed by its cell (a live record's `SmeltLiveObject` view, or a class's
/// origin-stamped object) and its `SmeltFromUnknown` impl
/// (`reference_origin::emit_reference_from_smelt_unknown_impl`, emitted for
/// every reference record of a program that carries the erased runtime) hands
/// that cell back; a plain object written through the view is rebuilt into a
/// fresh cell, which is the different object JavaScript has there. So a
/// `Point[]` handed to `any` is the caller's array: `xs[0] = { .. }` and
/// `xs.push(p)` through the erased handle land in the typed list, and
/// `xs[0] === p` holds.
///
/// The record-field whitelist keeps reference records out (a field rebuilt
/// from an erased object would fork the cell it was read from), which is why
/// this is a separate question.
pub(crate) fn type_round_trips_unknown(mir: &Mir, context: &EmitContext, ty: TypeId) -> bool {
    rebuilds_from_unknown(mir, context, ty, Recovery::RoundTrip)
}

/// Whether a record FIELD of type `ty` is restored when its record is rebuilt
/// from an erased object (`SmeltFromUnknown` of a generated record).
///
/// Everything that round trips, plus the host values the runtime gives an
/// inbound impl (`Date`, `RegExp`, `Map`, ..) and a class the program does not
/// generate at all, whose storage is the carrier itself (`Error`). A field left
/// out keeps its `Default`, which loses the value: a class instance recovered
/// as a generic's `T` had an epoch date, an empty pattern and a hollow nested
/// instance. A nested reference record hands its live cell back through the
/// origin its erasure stamped, so restoring it does not fork it.
pub(crate) fn field_recovers_from_unknown(mir: &Mir, context: &EmitContext, ty: TypeId) -> bool {
    rebuilds_from_unknown(mir, context, ty, Recovery::Field)
}

/// Whether a record field of type `ty`, stored as the record's scope
/// (`scoped_type_params`) renders it, is rebuilt from an erased value: a type
/// [`field_recovers_from_unknown`] admits, or one the record stores as the
/// erased carrier itself, alone or in an `Option` or a list (a literal union,
/// an erased generic), whose value is the erased value as it is.
pub(crate) fn field_storage_recovers(
    mir: &Mir,
    context: &EmitContext,
    ty: TypeId,
    scoped_type_params: &HashSet<smelt_hir::Symbol>,
) -> bool {
    if field_recovers_from_unknown(mir, context, ty) {
        return true;
    }
    let Ok(rendered) = FunctionEmitter::rust_type_with_scoped_type_params(
        mir,
        context,
        ty,
        &TypeSubstitution::lexical(scoped_type_params),
    ) else {
        return false;
    };
    let mut text = rendered.as_str();
    loop {
        if let Some(inner) = text
            .strip_prefix("Option<")
            .or_else(|| text.strip_prefix("SmeltList<"))
            .and_then(|rest| rest.strip_suffix('>'))
        {
            text = inner;
        } else {
            return text == "SmeltUnknown";
        }
    }
}

/// Which values [`rebuilds_from_unknown`] admits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Recovery {
    /// Values holding no reference record ([`type_supports_from_unknown`]).
    Plain,
    /// Reference records too ([`type_round_trips_unknown`]).
    RoundTrip,
    /// Host values too ([`field_recovers_from_unknown`]).
    Field,
}

/// Whether the storage of a class this program does not generate implements
/// `SmeltFromUnknown`: the carrier itself (a class no table knows, `Error`),
/// and the modeled host values an object literal or a class instance holds.
/// The list is closed so a host type added later opts in.
fn host_class_recovers(mir: &Mir, name: smelt_hir::Symbol) -> bool {
    use smelt_stdlib::StdlibClass;
    matches!(
        crate::stdlib::stdlib_class_of_class_symbol(mir, name),
        None | Some(
            StdlibClass::Date
                | StdlibClass::RegExp
                | StdlibClass::Match
                | StdlibClass::Headers
                | StdlibClass::Url
                | StdlibClass::UrlSearchParams
                | StdlibClass::FormData
                | StdlibClass::Request
                | StdlibClass::Response
                | StdlibClass::Blob
                | StdlibClass::File
                | StdlibClass::TypedArray
                | StdlibClass::ArrayBuffer
                | StdlibClass::DataView
        )
    )
}

/// The one recursion behind [`type_supports_from_unknown`],
/// [`type_round_trips_unknown`] and [`field_recovers_from_unknown`].
fn rebuilds_from_unknown(mir: &Mir, context: &EmitContext, ty: TypeId, mode: Recovery) -> bool {
    let recurse = |inner: TypeId| rebuilds_from_unknown(mir, context, inner, mode);
    match mir.types.get(ty) {
        Some(
            Type::Bool
            | Type::Int
            | Type::Float
            | Type::String
            | Type::PyStr
            | Type::Unknown
            | Type::TypeParam { .. },
        ) => true,
        Some(Type::Symbol | Type::BigInt) => mode == Recovery::Field,
        // A class is recoverable only when *this* program generates it, because
        // that is what emits `SmeltFromUnknown`. `Type::Class` also names
        // runtime builtins, which this program does not generate, so they are
        // excluded.
        //
        // A *reference* class is generated too, as an `Rc<RefCell<Inner>>`
        // newtype by `emit_reference_class_storage`, and carries an inbound
        // impl as well (`reference_origin::emit_reference_from_smelt_unknown_impl`,
        // which restores the live handle an erasure stamped), so it satisfies
        // the generated `SmeltFromUnknown` type-parameter bound. This whitelist
        // still leaves it out: it decides where the EMITTER reaches for the
        // impl (record fields, prototype-method parameters).
        Some(Type::Class { name, args }) => {
            let name = *name;
            let generated = mir.has_class(name) || mir.has_interface(name);
            if context.is_reference_class(name) {
                mode != Recovery::Plain && generated && args.iter().all(|arg| recurse(*arg))
            } else {
                generated || (mode == Recovery::Field && host_class_recovers(mir, name))
            }
        }
        Some(Type::List(item) | Type::Set(item) | Type::Optional(item, _)) => recurse(*item),
        Some(Type::Dict(key, value) | Type::JsMap(key, value)) => recurse(*key) && recurse(*value),
        Some(Type::Tuple(items) | Type::Union(items)) => items.iter().all(|item| recurse(*item)),
        _ => false,
    }
}

/// Emits `SmeltFromUnknown` for a generated record storage type.
///
/// The inbound mirror of [`emit_record_into_smelt_unknown_impl`]. Every lifted
/// type parameter is bounded by `SmeltFromUnknown`, so a class that lacks the
/// impl cannot be used as a generic argument at all: es-toolkit's `meanBy`/
/// `medianBy` specs call generic helpers with `Person[]` and failed with "the
/// trait bound `Person: SmeltFromUnknown` is not satisfied". Only the outbound
/// half was ever emitted, which is why concrete class values could flow out to
/// erased code but never back.
///
/// The recovery is total rather than fallible: a non-object input, a missing
/// key, or a field the projection skips all fall back to `Default`, which every
/// generated record derives. Private fields are not part of the erased object
/// view, so they take that default too.
#[expect(
    clippy::too_many_arguments,
    reason = "the impl needs the record's presence owner beside its existing facts"
)]
pub(crate) fn emit_record_from_smelt_unknown_impl(
    writer: &mut CodeWriter,
    mir: &Mir,
    context: &EmitContext,
    name: &str,
    impl_generics: &str,
    type_args: &str,
    fields: &[smelt_mir::MirField],
    scoped_type_params: &HashSet<smelt_hir::Symbol>,
    identity: Option<smelt_hir::Symbol>,
    presence_owner: Option<smelt_hir::Symbol>,
) -> Result<(), EmitError> {
    writer.block(
        format!("impl{impl_generics} SmeltFromUnknown for {name}{type_args}"),
        |impl_writer| {
            impl_writer.line("const HOLDS_RECORD: bool = true;");
            impl_writer.block(
                "fn smelt_from_unknown(value: SmeltUnknown) -> Self",
                |fn_writer| {
                    fn_writer.line("let mut result = Self::default();");
                    let record_text = name.to_owned();
                    fn_writer.block("if let SmeltUnknown::Object(object) = value.clone()", |body| {
                        // The object's own keys the record type does not
                        // declare stay the record's (`crate::json_extras`).
                        if let Some(owner) = presence_owner
                            .filter(|owner| crate::json_extras::has_field(mir, context, *owner))
                        {
                            body.line(format!(
                                "result.{} = {}::undeclared(&object, {});",
                                crate::json_extras::EXTRAS_FIELD,
                                crate::json_extras::EXTRAS_TYPE,
                                crate::json_extras::declared_keys(mir, owner)
                            ));
                        }
                        // The erased instance's marker names the class it was
                        // constructed as (`crate::class_identity`).
                        if let Some(class) = identity.filter(|class| context.carries_class_identity(*class)) {
                            body.line(format!(
                                "result.{} = {};",
                                crate::class_identity::CLASS_IDENTITY_FIELD,
                                crate::class_identity::identity_from_marker_expr(
                                    mir,
                                    class,
                                    &format!("object.get(\"{}\")", smelt_stdlib::runtime_symbols::markers::SMELT_CLASS),
                                )
                            ));
                        }
                        for field in fields {
                            // A `#private` field travels under a method-prefixed
                            // key: enumeration skips it and `value["#x"]` misses,
                            // as in JavaScript.
                            let hidden = !field.visibility.is_own_property();
                            // Only rebuild fields whose type can actually be
                            // recovered. This is a whitelist rather than a
                            // blacklist: a field the erased view cannot restore
                            // (a callback handle, a compiled regex) keeps its
                            // `Default`, and a type added later has to opt in
                            // rather than silently emit a call to a
                            // `SmeltFromUnknown` impl that does not exist.
                            let field_name =
                                context.names().field(mir, field.name).into_string();
                            let key = mir
                                .names
                                .get(field.name)
                                .or_else(|| mir.symbols.get(field.name))
                                .unwrap_or("field");
                            let presence = presence_owner.is_some_and(|owner| {
                                crate::presence_storage::is_presence_field(mir, owner, field.name)
                            });
                            if is_callback_field(mir, field.ty) {
                                if hidden {
                                    continue;
                                }
                                emit_function_field_origin_restore(
                                    body,
                                    mir,
                                    context,
                                    scoped_type_params,
                                    "object",
                                    &format!("result.{field_name}"),
                                    key,
                                    field.ty,
                                    presence,
                                    presence_owner.or(identity),
                                    &record_text,
                                );
                                if let Some(throw) = missing_required_field_throw(mir, &record_text, key, field.ty) {
                                    body.block(format!("if smelt_erased_member(&object, {key:?}).is_none()"), |absent| {
                                        absent.line(format!("{throw};"));
                                    });
                                }
                                continue;
                            }
                            // Read the SOURCE spelling out of the erased object;
                            // write the sanitized Rust field. See the outbound
                            // impl above.
                            let read = if hidden {
                                let hidden_key = format!("{}{key}", crate::class_proto::METHOD_KEY_PREFIX);
                                format!("object.get({hidden_key:?})")
                            } else if presence_owner.is_some_and(|owner| {
                                crate::presence_storage::is_presence_field(mir, owner, field.name)
                            }) {
                                // A presence field keeps a present `undefined`,
                                // which the member read answers as missing.
                                format!("object.get({key:?})")
                            } else {
                                format!("smelt_erased_member(&object, {key:?})")
                            };
                            if !field_storage_recovers(mir, context, field.ty, scoped_type_params) {
                                if !matches!(mir.types.get(field.ty), Some(Type::None(_))) {
                                    body.line(unrecoverable_field_guard(&read, &record_text, key));
                                }
                                continue;
                            }
                            body.block(
                                format!("if let Some(smelt_field) = {read}"),
                                |assign| {
                                    let converted = if type_holds_generated_record(mir, field.ty) {
                                        format!(
                                            "{{ let _smelt_conv_frame = smelt_conv_enter({record_text:?}, {key:?}); SmeltFromUnknown::smelt_from_unknown(smelt_field) }}"
                                        )
                                    } else {
                                        "SmeltFromUnknown::smelt_from_unknown(smelt_field)".to_owned()
                                    };
                                    // A key the erased object carries is present,
                                    // even when it holds `undefined`.
                                    if presence_owner.is_some_and(|owner| {
                                        crate::presence_storage::is_presence_field(mir, owner, field.name)
                                    }) {
                                        assign.line(format!("result.{field_name} = SmeltPresence::Present({converted});"));
                                    } else {
                                        assign.line(format!("result.{field_name} = {converted};"));
                                    }
                                },
                            );
                            // A clone of an instance does not get its `#private` fields, and that is
                            // only observable if one is read, so absence is not a shape mismatch
                            // (es-toolkit's `cloneDeep` spec reads the clone's other members).
                            if let Some(throw) = missing_required_field_throw(mir, &record_text, key, field.ty).filter(|_| !hidden) {
                                body.block("else", |absent| absent.line(format!("{throw};")));
                            }
                        }
                    });
                    // `else` of the object test: the value is not a record.
                    fn_writer.block("else", |absent| {
                        absent.line(format!("smelt_throw_not_a_record({name:?}, &value);"));
                    });
                    fn_writer.line("result");
                },
            );
        },
    );
    Ok(())
}

/// Whether a record field holds a callback ([`emit_function_field_origin_restore`]
/// restores it): a function type, or an optional one.
pub(crate) fn is_callback_field(mir: &Mir, ty: TypeId) -> bool {
    match mir.types.get(ty) {
        Some(Type::Function(_)) => true,
        Some(Type::Optional(inner, _)) => {
            matches!(mir.types.get(*inner), Some(Type::Function(_)))
        }
        _ => false,
    }
}

/// Restores a function-typed record field from an erased object, by identity.
///
/// A record that crosses an erased boundary and comes back (an options bag
/// passed as a generic `T`, then `Object.assign(this, options)`) carries its
/// callable members as erased functions. Leaving the field at its `Default`
/// replaces a live method with a no-op: Hono's `basePath()`/`route()` build a
/// clone whose `router` came back through here, and every route added to the
/// clone went into a router whose `add` did nothing, so mounted routes 404'd.
///
/// The erasure of a typed callback registers that callback as the erased
/// function's origin (`smelt_register_function_origin`), so the field is
/// restored to the SAME typed `Rc` — the identity JavaScript preserves — when
/// the origin has the field's exact type. A function that never had a typed
/// origin of this type (a static method on an erased class value, a function
/// built by erased code) is adapted to the field's type, its arguments erased
/// and its result recovered per call (`FunctionEmitter::extract_rendered`):
/// leaving the field at its `Default` answered a fabricated value
/// (`h.make().id` was `0`, a default `Config`) where JavaScript calls the
/// function.
///
/// The adapter is spelled at the field's declared type, so it applies when
/// the record `owner` stores the field at that type: a field inherited from a
/// generic base is stored at the base's ABI (see below), and keeps the origin
/// restore alone.
///
/// `presence` says the field keeps its key presence
/// (`crate::presence_storage`): a present key then stays present, whatever it
/// holds.
pub(crate) fn emit_function_field_origin_restore(
    body: &mut CodeWriter,
    mir: &Mir,
    context: &EmitContext,
    scoped_type_params: &HashSet<smelt_hir::Symbol>,
    object: &str,
    place: &str,
    key: &str,
    field_ty: TypeId,
    presence: bool,
    owner: Option<smelt_hir::Symbol>,
    record: &str,
) {
    // `fn?: () => T` stores the same typed `Rc`, optionally.
    let (function_ty, restored) = match mir.types.get(field_ty) {
        Some(Type::Optional(inner, _)) if presence => {
            (*inner, "SmeltPresence::Present(Some(smelt_origin))")
        }
        Some(Type::Optional(inner, _)) => (*inner, "Some(smelt_origin)"),
        _ => (field_ty, "smelt_origin"),
    };
    let Ok(field_ty_rendered) = FunctionEmitter::rust_type_with_scoped_type_params(
        mir,
        context,
        function_ty,
        &TypeSubstitution::lexical(scoped_type_params),
    ) else {
        return;
    };
    // Origins are recorded only for typed `Rc` callables (the erasure in
    // `emitter/coercion.rs`), so a field spelled any other way (an erased
    // `SmeltErasedFunction`) has no origin to find: a value there is not
    // replaced by the `Default`, it fails the conversion.
    let adapter = owner
        .filter(|owner| stores_fields_at_declared_types(mir, *owner))
        .and_then(|_| mir.functions.first())
        // The adapter is spelled inside the record's `impl<..>`, so the host
        // renders in exactly that item's type-parameter scope.
        .and_then(|host| {
            FunctionEmitter::for_generated_item(mir, context, host, scoped_type_params.clone()).ok()
        })
        .and_then(|host| {
            host.extract_rendered(
                &RustExpr::path("smelt_field.clone()"),
                function_ty,
                &crate::emitter::RenderScope::lexical(scoped_type_params.clone()),
            )
            .ok()
        });
    if field_ty_rendered.shape() != rust::RustShape::Callable {
        match &adapter {
            // The erased-rest spelling (`SmeltErasedFunction`) wraps the
            // erased function itself.
            Some(adapter) => body.block(
                format!("if let Some(smelt_field) = {object}.get({key:?})"),
                |assign| {
                    if presence {
                        assign.line(format!("{place} = SmeltPresence::Present(None);"));
                    }
                    assign.line(format!(
                        "if !matches!(smelt_field, SmeltUnknown::Undefined | SmeltUnknown::Null) {{ let smelt_origin = {}; {place} = {restored}; }}",
                        adapter.delimited()
                    ));
                },
            ),
            None => body.line(unrecoverable_field_guard(
                &format!("{object}.get({key:?})"),
                record,
                key,
            )),
        }
        return;
    }

    body.block(format!("if let Some(smelt_field) = {object}.get({key:?})"), |assign| {
        if presence {
            assign.line(format!("{place} = SmeltPresence::Present(None);"));
        }
        // The adapter reads the field again when no origin answers.
        let scrutinee = "smelt_field.clone()";
        assign.line(format!(
            "let smelt_function = match {scrutinee} {{ SmeltUnknown::Function(smelt_function) => Some(smelt_function), SmeltUnknown::Object(smelt_object) => match smelt_object.get(\"__smelt_call\") {{ Some(SmeltUnknown::Function(smelt_function)) => Some(smelt_function), _ => None }}, _ => None }};",
        ));
        // The storage place names the callable's type: a field inherited from a
        // generic base is stored at the base's ABI (`Fn(&f64)` for `Fn(&T)`),
        // not at the type this record declares it with.
        assign.line(format!(
            "if let Some(smelt_origin) = smelt_function.and_then(|smelt_function| smelt_restore_function_origin(&smelt_function)) {{ {place} = {restored}; }}"
        ));
        match &adapter {
            Some(adapter) => assign.line(format!(
                "else if !matches!(smelt_field, SmeltUnknown::Undefined | SmeltUnknown::Null) {{ let smelt_origin = {}; {place} = {restored}; }}",
                adapter.delimited()
            )),
            // A function with no origin of the stored type cannot be
            // adapted at the stored ABI: it fails the conversion rather than
            // leaving the field's `Default` to answer its calls.
            None => assign.line(format!(
                "else if !matches!(smelt_field, SmeltUnknown::Undefined | SmeltUnknown::Null) {{ smelt_throw_unrecoverable_record_field({record:?}, {key:?}); }}"
            )),
        }
    });
}

/// The statement that throws when the erased object `object` holds a value
/// under `key` (read by `read`) that the record `record`'s field cannot be
/// rebuilt from: a nullish value is the field's absence, anything else would
/// be replaced by the field type's `Default`, a value the object never held.
pub(crate) fn unrecoverable_field_guard(read: &str, record: &str, key: &str) -> String {
    format!(
        "if {read}.is_some_and(|smelt_held| !matches!(smelt_held, SmeltUnknown::Undefined | SmeltUnknown::Null)) {{ smelt_throw_unrecoverable_record_field({record:?}, {key:?}); }}"
    )
}

/// Whether the record `owner` stores every field at the type it declares:
/// an object shape, or a class no level of whose base chain instantiates a
/// generic base (whose fields are stored at the base's own ABI). A class's
/// own type parameters are in scope where its fields are rebuilt.
fn stores_fields_at_declared_types(mir: &Mir, owner: smelt_hir::Symbol) -> bool {
    let mut current = crate::classes::find_class(mir, owner);
    let mut seen = HashSet::new();
    while let Some(class) = current {
        if !seen.insert(class.name) || !class.base_args.is_empty() {
            return false;
        }
        current = class
            .base
            .and_then(|base| crate::classes::find_class(mir, base));
    }
    true
}

/// Whether converting a value of `ty` may convert a record this program
/// generates, and so whether its conversion is worth a step on the error path.
pub(crate) fn type_holds_generated_record(mir: &Mir, ty: TypeId) -> bool {
    match mir.types.get(ty) {
        Some(Type::Class { name, .. }) => mir.has_class(*name) || mir.has_interface(*name),
        Some(
            Type::List(item)
            | Type::Optional(item, _)
            | Type::Set(item)
            | Type::Dict(_, item)
            | Type::JsMap(_, item),
        ) => type_holds_generated_record(mir, *item),
        Some(Type::Tuple(items) | Type::Union(items)) => items
            .iter()
            .any(|item| type_holds_generated_record(mir, *item)),
        _ => false,
    }
}

/// The call that throws for a required field absent from an erased object, or
/// `None` when `ty` can hold the absence (an optional, erased, generic or
/// nullable field), which then keeps its own absent spelling.
///
/// A deliberate divergence from JavaScript, which misbehaves only if the field
/// is read: the conversion is where a value stops matching its declared type,
/// so it fails there, naming the type and path like the typed `JSON.parse`
/// decoder does, rather than inventing the field's default.
pub(crate) fn missing_required_field_throw(
    mir: &Mir,
    record: &str,
    field: &str,
    ty: TypeId,
) -> Option<String> {
    // The call slot of a callable record is not a source property; a call of
    // an absent one throws instead (`smelt_not_callable_slot`).
    if field == "__smelt_call" {
        return None;
    }
    let holds_absence = |candidate: TypeId| {
        matches!(
            mir.types.get(candidate),
            Some(
                Type::Optional(..)
                    | Type::Unknown
                    | Type::TypeParam { .. }
                    | Type::None(_)
                    | Type::Never
            ) | None
        )
    };
    let can_be_absent = holds_absence(ty)
        || matches!(mir.types.get(ty), Some(Type::Union(members)) if members.iter().any(|member| holds_absence(*member)));
    (!can_be_absent).then(|| {
        let expected = crate::emitter::json_decode::ts_type_text(mir, ty);
        format!("smelt_throw_missing_record_field({expected:?}, {record:?}, {field:?})")
    })
}

/// Recovers a value of type `ty` from a `SmeltUnknown` expression.
///
/// The mirror of [`record_field_unknown_expr`], and it exists for the same
/// reason: a Rust TUPLE of an arity without an emitted `SmeltFromUnknown` impl has none, so the blanket
/// `SmeltFromUnknown::smelt_from_unknown(…)` an erased adapter reaches for does
/// not compile against a tuple parameter. `RegExpRouter#add`'s
/// `HandlerWithMetadata<T> = [T, Record<string, number>]` parameter reported
/// "the trait `SmeltFromUnknown` is not implemented for
/// `(T, SmeltRecord<String, f64>)`".
///
/// A tuple is recovered ELEMENT-WISE from the erased array it was written as,
/// recursing so a tuple of tuples works too. Everything else keeps the blanket
/// impl, which is what its type provides.
///
/// The `panic!` on a non-array matches the spelling the emitter's other
/// tuple-extraction sites already use, rather than inventing a second answer for
/// the same impossible input.
pub(crate) fn record_field_from_unknown_expr(
    mir: &Mir,
    value_text: &RustExpr,
    ty: TypeId,
) -> Result<RustExpr, EmitError> {
    let Some(Type::Tuple(items)) = mir.types.get(ty) else {
        return Ok(RustExpr::atom(format!(
            "SmeltFromUnknown::smelt_from_unknown({value_text})",
            value_text = value_text.delimited()
        )));
    };
    let elements = items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            record_field_from_unknown_expr(
                mir,
                &RustExpr::chain(format!(
                    "smelt_tuple_values.get({index}).cloned().unwrap_or(SmeltUnknown::Undefined)"
                )),
                *item,
            )
        })
        .collect::<Result<Vec<_>, _>>()?
        .join(", ");
    Ok(RustExpr::atom(format!(
        "(if let SmeltUnknown::Array(smelt_tuple_values) = {value_text} {{ ({elements}) }} else {{ panic!(\"unknown is not tuple\") }})",
        value_text = value_text.delimited()
    )))
}

/// Erases a FUNCTION-typed record field (`p: (a: A) => R` or `p?: ..`) to a
/// callable `SmeltUnknown`, or `None` for a signature this adapter declines.
///
/// [`record_field_unknown_expr`] spells a function field `SmeltUnknown::Null`
/// because it has no emitter to render the adapter. The erased view of an
/// interface struct then lost its methods: Hono's `Object.assign(this, rest)`
/// copied a `Router` through such a view, and the router it read back had a
/// `match` that answered `null` for every request. The adapter converts each
/// argument with `SmeltFromUnknown` (its target type is inferred from the
/// callable itself, so the interface's own type parameters need no
/// rendering), erases the result with `IntoSmeltUnknown`, and registers the
/// typed callable as its origin so converting back yields that same callable.
///
/// A parameter the rendered signature borrows (`&T`) gets a reference to the
/// converted value. Declined: rest, async and mutable-parameter signatures, an
/// `impl` or `&mut` in the rendered type, and a parameter type that cannot be
/// produced from an erased value.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "single-shape recogniser: only `Type::Optional` wraps the function type"
)]
pub(crate) fn erased_function_field_expr(
    mir: &Mir,
    context: &EmitContext,
    scoped_type_params: &HashSet<smelt_hir::Symbol>,
    value_text: &RustExpr,
    ty: TypeId,
) -> Option<RustExpr> {
    let (optional, function_ty) = match mir.types.get(ty)? {
        Type::Optional(inner, _) => (true, *inner),
        _ => (false, ty),
    };
    let Type::Function(function) = mir.types.get(function_ty)? else {
        return None;
    };
    if function.rest.is_some() || function.is_async || !function.mutable_params.is_empty() {
        return None;
    }
    let rendered = FunctionEmitter::rust_type_with_scoped_type_params(
        mir,
        context,
        function_ty,
        &TypeSubstitution::lexical(scoped_type_params),
    )
    .ok()?;
    if rendered.shape() != rust::RustShape::Callable {
        return None;
    }
    if !function
        .params
        .iter()
        .all(|param| type_supports_from_unknown(mir, context, *param))
    {
        return None;
    }
    let emitter = FunctionEmitter::type_renderer(mir, context, function_ty).ok()?;
    let borrowed = function
        .params
        .iter()
        .enumerate()
        .map(|(index, param)| emitter.callback_param_is_shared_reference(function, index, *param))
        .collect::<Vec<_>>();
    let args = borrowed
        .iter()
        .enumerate()
        .map(|(index, borrowed)| {
            let reference = if *borrowed { "&" } else { "" };
            format!(
                "{reference}SmeltFromUnknown::smelt_from_unknown(smelt_args.get({index}).cloned().unwrap_or(SmeltUnknown::Undefined))"
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let call = if function.may_throw {
        format!("(smelt_function_value)({args})?")
    } else {
        format!("(smelt_function_value)({args})")
    };
    // A result holding functions (`() => { match: (v) => boolean }`) has no
    // blanket `IntoSmeltUnknown`: it erases by its type, its function values
    // through their own adapters. Any other result keeps the blanket
    // conversion, which also covers a result spelled with the record's own
    // type parameters (`T: IntoSmeltUnknown`), which this renderer has no scope
    // for.
    let returned = if type_holds_function(mir, function.return_ty) {
        let result = emitter
            .erase_rendered(&RustExpr::path("smelt_result"), function.return_ty)
            .ok()?;
        format!(
            "{{ let smelt_result = {call}; Ok::<SmeltUnknown, {ERROR_BOX}>({result}) }}",
            result = result.delimited()
        )
    } else {
        format!("Ok::<SmeltUnknown, {ERROR_BOX}>(({call}).into_smelt_unknown())")
    };
    let adapter = |callable: &str| {
        format!(
            "{{ let smelt_function_value: {rendered} = {callable}; let smelt_function_origin = smelt_function_value.clone(); let smelt_erased_function: ::std::rc::Rc<dyn Fn(Vec<SmeltUnknown>) -> Result<SmeltUnknown, {ERROR_BOX}>> = ::std::rc::Rc::new(move |smelt_args: Vec<SmeltUnknown>| {returned}); smelt_register_function_origin(&smelt_erased_function, smelt_function_origin); SmeltUnknown::Function(smelt_erased_function) }}"
        )
    };
    Some(if optional {
        value_text.postfix(format!(
            ".map_or(SmeltUnknown::Undefined, |smelt_present| {})",
            adapter("smelt_present")
        ))
    } else {
        RustExpr::from(adapter(&format!(
            "{value_text}",
            value_text = value_text.cloned_value().tight()
        )))
    })
}

/// Whether a value of `ty` holds a function anywhere inside it.
fn type_holds_function(mir: &Mir, ty: TypeId) -> bool {
    let mut pending = vec![ty];
    let mut seen = HashSet::new();
    while let Some(current) = pending.pop() {
        if !seen.insert(current) {
            continue;
        }
        match mir.types.get(current) {
            Some(Type::Function(_)) => return true,
            Some(other) => pending.extend(other.children()),
            None => {}
        }
    }
    false
}

/// Renders a generated record field as a `SmeltUnknown` expression.
pub(crate) fn record_field_unknown_expr(
    mir: &Mir,
    value_text: &RustExpr,
    ty: TypeId,
) -> Result<RustExpr, EmitError> {
    Ok(match mir.types.get(ty) {
        // A mapped type is stored and rendered as its base.
        Some(Type::Mapped(base)) => record_field_unknown_expr(mir, value_text, *base)?,
        Some(
            Type::Unknown | Type::IndexedAccess { .. } | Type::Union(_) | Type::TypeParam { .. },
        ) => RustExpr::atom(format!(
            "({value_text}).into_smelt_unknown()",
            value_text = value_text.delimited()
        )),
        Some(
            Type::None(_)
            | Type::Never
            | Type::Future(_)
            | Type::Generator { .. }
            | Type::GeneratorResult { .. },
        )
        | None => RustExpr::atom("SmeltUnknown::Null"),
        Some(Type::Bool) => RustExpr::atom(format!(
            "SmeltUnknown::Bool({value_text})",
            value_text = value_text.delimited()
        )),
        Some(Type::Int | Type::FixedInt(_) | Type::Float) => RustExpr::atom(format!(
            "SmeltUnknown::Number({value_text} as f64)",
            value_text = value_text.as_cast_operand()
        )),
        Some(Type::PyInt) => RustExpr::atom(format!(
            "({value_text}).clone().into_smelt_unknown()",
            value_text = value_text.delimited()
        )),
        Some(Type::BigInt) => RustExpr::atom(format!(
            "SmeltUnknown::BigInt(({value_text}).clone())",
            value_text = value_text.delimited()
        )),
        Some(Type::Symbol) => RustExpr::atom(format!(
            "({value_text}).clone().into_smelt_unknown()",
            value_text = value_text.delimited()
        )),
        Some(Type::PropKey) => RustExpr::atom(format!(
            "({value_text}).to_unknown()",
            value_text = value_text.delimited()
        )),
        Some(Type::String | Type::PyStr) => erased_string(value_text),
        Some(Type::Optional(inner, absence)) => {
            let inner_text =
                record_field_unknown_expr(mir, &RustExpr::path("smelt_value"), *inner)?;
            value_text.postfix(format!(
                ".map_or({absent}, |smelt_value| {inner_text})",
                absent = erased_absent(*absence),
                inner_text = inner_text.delimited()
            ))
        }
        Some(Type::List(item) | Type::Set(item)) => {
            let item_text = record_field_unknown_expr(mir, &RustExpr::path("smelt_value"), *item)?;
            RustExpr::atom(format!(
                "SmeltUnknown::Array({value_text}.into_iter().map(|smelt_value| {item_text}).collect())",
                value_text = value_text.tight(),
                item_text = item_text.delimited()
            ))
        }
        Some(Type::Dict(key, item))
            if matches!(mir.types.get(*key), Some(Type::String | Type::PyStr)) =>
        {
            let item_text = record_field_unknown_expr(mir, &RustExpr::path("smelt_value"), *item)?;
            RustExpr::atom(format!(
                "SmeltUnknown::Object(SmeltObject::new({value_text}.into_iter().map(|(smelt_key, smelt_value)| (smelt_key, {item_text})).collect()))",
                value_text = value_text.tight(),
                item_text = item_text.delimited()
            ))
        }
        // A tuple erases ELEMENT-WISE to a JS array, like every other structural
        // shape above it. It was grouped with the shapes that have an
        // `IntoSmeltUnknown` impl, but a Rust tuple has none — the prototype
        // carrier for `RegExpRouter#buildAllMatchers`, whose return type is
        // `[RegExp, HandlerParamsSet<T>[][], …]`, asked for
        // `(value).into_smelt_unknown()` and got "no method named
        // `into_smelt_unknown` found for tuple" (H29, second half).
        //
        // The value is bound once: `value_text` is an arbitrary expression here,
        // and indexing it per element would evaluate it once per element.
        Some(Type::Tuple(items)) => {
            let elements = items
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    record_field_unknown_expr(
                        mir,
                        &RustExpr::chain(format!("smelt_tuple.{index}")).indexed_place(),
                        *item,
                    )
                })
                .collect::<Result<Vec<_>, _>>()?
                .join(", ");
            RustExpr::atom(format!(
                "{{ let smelt_tuple = {value_text}; SmeltUnknown::Array(vec![{elements}].into()) }}",
                value_text = value_text.delimited()
            ))
        }
        Some(Type::Dict(_, _) | Type::JsMap(_, _) | Type::Class { .. }) => RustExpr::atom(format!(
            "({value_text}).into_smelt_unknown()",
            value_text = value_text.delimited()
        )),
        Some(Type::Function(_)) => RustExpr::atom("SmeltUnknown::Null"),
    })
}

/// The erased value of an optional's `None`: the absent value its type admits
/// (`SmeltUnknown::Null` for a `T | null`, `SmeltUnknown::Undefined`
/// otherwise), so `typeof`, `===` and printing on the erased value answer as
/// the source would.
const fn erased_absent(absence: smelt_hir::Absence) -> &'static str {
    match absence {
        smelt_hir::Absence::Undefined => "SmeltUnknown::Undefined",
        smelt_hir::Absence::Null => "SmeltUnknown::Null",
    }
}
