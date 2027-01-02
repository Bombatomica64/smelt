//! Record-shaped coercion: a generated record's crossings to and from the
//! erased carrier, field by field.

use crate::emitter::SMELT_CALL;
use crate::rust::RustExpr;
use std::collections::{HashMap, HashSet};

use smelt_hir::{Step, Type, TypeId};
use smelt_mir::Mir;

use crate::emitter::{EmitContext, FunctionEmitter, taken_arguments};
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
    writer.line(
        crate::class_keys::key_by_erasure(impl_generics, &format!("{name}{type_args}"), "")
            .trim_end(),
    );
    if let Some(class) = identity
        && let Some(erased) = error_instance_erasure(mir, context, scoped_type_params, class)?
    {
        writer.block(
            format!("impl{impl_generics} IntoSmeltUnknown for {name}{type_args}"),
            |impl_writer| {
                impl_writer.block("fn into_smelt_unknown(self) -> SmeltUnknown", |fn_writer| {
                    fn_writer.line(erased);
                });
                if let Some(method) =
                    json_write_method(mir, context, identity, accessor_owner, impl_generics)
                {
                    for line in method.lines() {
                        impl_writer.line(line);
                    }
                }
            },
        );
        return Ok(());
    }
    let accessors = accessor_conversions(mir, context, scoped_type_params, accessor_owner, fields)?;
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
                let is_accessor = |field: &smelt_mir::MirField| {
                    accessor_owner
                        .is_some_and(|owner| accessor_prelude::is_accessor_field(mir, owner, field.name))
                };
                let is_presence = |field: &smelt_mir::MirField| {
                    accessor_owner.is_some_and(|owner| {
                        crate::presence_storage::is_presence_field(mir, owner, field.name)
                    })
                };
                // A field stored with its presence, or as an accessor, omits
                // its key exactly when the record lacks it; a present
                // `undefined` stays.
                let keeps_presence = |field: &smelt_mir::MirField| {
                    is_presence(field)
                        || is_accessor(field) && accessor_prelude::holds_undefined(mir, field.ty)
                };
                let presence_keys = fields
                    .iter()
                    .filter(|field| field.visibility.is_own_property() && keeps_presence(field))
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
                        !keeps_presence(field)
                            && field.visibility.is_own_property()
                            && matches!(mir.types.get(field.ty), Some(Type::Optional(..)))
                            && field.optional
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
                    // An accessor stays one, which every read of the erased
                    // object runs.
                    if let Some(conversions) = accessors.get(&field.name) {
                        let property = accessor_prelude::erased_property_expr(
                            &RustExpr::path(format!("self.{field_name}")),
                            &conversions.erase,
                            accessor_prelude::may_have_setter(mir, field.name)
                                .then_some(&conversions.recover),
                        );
                        fn_writer.line(format!("({key:?}.to_owned(), {}),", property.delimited()));
                        continue;
                    }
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
                    let field_source = if is_presence(field) {
                        RustExpr::atom(format!("{}.into_value()", RustExpr::path(format!("self.{field_name}")).tight()))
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
                // The object names the class it was constructed as, as the
                // inline erasure does (`emitter::coercion::erase`): an upcast
                // keeps it in the runtime tag (`crate::class_identity`), any
                // other instance is of the class its type names. A statics
                // frame is the class value, not an instance.
                if let Some(class) = identity.and_then(|class| crate::classes::find_class(mir, class))
                    && class.statics_of.is_none()
                {
                    let tag = if context.carries_class_identity(class.name) {
                        format!("self.{}", crate::class_identity::CLASS_IDENTITY_FIELD)
                    } else {
                        crate::class_identity::identity_literal(mir, class.name)
                    };
                    fn_writer.line(format!(
                        "(\"{}\".to_owned(), SmeltUnknown::String({tag}.into())),",
                        smelt_stdlib::runtime_symbols::markers::SMELT_CLASS,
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

/// The erased form of `self`, an instance of a class derived from `Error`, or
/// `None` for any other class.
///
/// Such an object says what `Error` makes of it: its `message` and `stack` are
/// not enumerable, and it is `instanceof` `Error`. The inline erasure states
/// both, so every way of erasing the instance uses that one.
fn error_instance_erasure(
    mir: &Mir,
    context: &EmitContext,
    scoped_type_params: &HashSet<smelt_hir::Symbol>,
    class: smelt_hir::Symbol,
) -> Result<Option<RustExpr>, EmitError> {
    let (Some(host), Some(ty)) = (
        mir.functions.first(),
        crate::classes::class_self_type(mir, class),
    ) else {
        return Ok(None);
    };
    let emitter =
        FunctionEmitter::for_generated_item(mir, context, host, scoped_type_params.clone())?;
    if emitter.error_base_name(class).is_none() {
        return Ok(None);
    }
    emitter
        .concrete_class_unknown_object_expr(&RustExpr::path("self"), ty)
        .map(Some)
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
/// `xs[0] === p` holds. Host values (`Date`, `RegExp`, `Map`, ..) recover the
/// same way: each is a shared handle its erased view keeps.
///
/// The record-field whitelist keeps reference records out (a field rebuilt
/// from an erased object would fork the cell it was read from), which is why
/// this is a separate question.
pub(crate) fn type_round_trips_unknown(mir: &Mir, context: &EmitContext, ty: TypeId) -> bool {
    type_round_trips_with(mir, context, ty, context.linked_functions())
}

/// [`type_round_trips_unknown`] when the program converts the function types
/// `functions` both ways (`crate::list_links::SettledLinks`): a function comes
/// back as the typed callable its erasure recorded.
pub(crate) fn type_round_trips_with(
    mir: &Mir,
    context: &EmitContext,
    ty: TypeId,
    functions: &HashSet<TypeId>,
) -> bool {
    rebuilds_from_unknown(mir, context, ty, Recovery::RoundTrip(functions))
}

/// Whether a record FIELD of type `ty` is restored when its record is rebuilt
/// from an erased object (`SmeltFromUnknown` of a generated record).
///
/// Everything that round trips, a container of functions included. A function
/// itself is restored by [`emit_function_field`]. A field left out keeps its
/// `Default`, which loses the value: a class instance recovered
/// as a generic's `T` had an epoch date, an empty pattern and a hollow nested
/// instance. A nested reference record hands its live cell back through the
/// origin its erasure stamped, so restoring it does not fork it.
pub(crate) fn field_recovers_from_unknown(mir: &Mir, context: &EmitContext, ty: TypeId) -> bool {
    type_round_trips_unknown(mir, context, ty)
}

/// Which values [`rebuilds_from_unknown`] admits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Recovery<'functions> {
    /// Values holding no reference record ([`type_supports_from_unknown`]).
    Plain,
    /// Reference records and host values too, and the functions of this set
    /// ([`type_round_trips_with`], [`field_recovers_from_unknown`]).
    RoundTrip(&'functions HashSet<TypeId>),
}

/// Whether the storage of a class this program does not generate implements
/// `SmeltFromUnknown`: the carrier itself (a class no table knows),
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
                | StdlibClass::Error
                | StdlibClass::AbortController
                | StdlibClass::AbortSignal
        )
    )
}

/// The one question behind [`type_supports_from_unknown`],
/// [`type_round_trips_unknown`] and [`field_recovers_from_unknown`].
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "a walk names the types it is about"
)]
fn rebuilds_from_unknown(mir: &Mir, context: &EmitContext, ty: TypeId, mode: Recovery<'_>) -> bool {
    let cannot = |part: TypeId, kind: &Type| match kind {
        Type::Bool
        | Type::Int
        | Type::FixedInt(smelt_hir::IntWidth::I32)
        | Type::Float
        | Type::Variants(_)
        | Type::String
        | Type::PyStr
        | Type::Unknown
        | Type::TypeParam { .. } => Step::Past,
        Type::Symbol | Type::BigInt | Type::PyInt => Step::found(mode == Recovery::Plain),
        // An erased promise is the same promise, seen at its own type.
        Type::Future(_) if mode == Recovery::Plain => Step::Found,
        Type::Future(settled) if matches!(mir.types.get(*settled), Some(Type::None(_))) => {
            Step::Past
        }
        Type::Function(_) => Step::found(
            !matches!(mode, Recovery::RoundTrip(functions) if functions.contains(&part)),
        ),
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
        Type::Class { name, .. } => {
            let name = *name;
            let generated = mir.has_class(name) || mir.has_interface(name);
            // Stored as the carrier itself (`Function`, `Error`): nothing to
            // convert either way.
            if mode != Recovery::Plain && crate::classes::class_name_renders_erased(mir, name) {
                Step::Past
            } else if context.is_reference_class(name) {
                Step::found_or_into(mode == Recovery::Plain || !generated)
            } else {
                Step::found(
                    !generated && (mode == Recovery::Plain || !host_class_recovers(mir, name)),
                )
            }
        }
        // A union without an enum is stored as the erased value it comes from.
        Type::Union(_) if !context.is_stored_union(mir, part) => Step::Past,
        Type::Future(_)
        | Type::List(_)
        | Type::Set(_)
        | Type::Optional(..)
        | Type::Dict(..)
        | Type::JsMap(..)
        | Type::Tuple(_)
        | Type::Union(_) => Step::Into,
        _ => Step::Found,
    };
    !mir.types.search(ty, cannot)
}

/// Write, in the `SmeltFromUnknown` impl of a type without `undefined`, that converting it
/// throws: a property that may hold any value is asked first whether its type has one.
pub(crate) fn write_refusal(writer: &mut CodeWriter, context: &EmitContext) {
    if context.demand().has(crate::runtime_demand::Need::Strays) {
        writer.line("const REFUSES_UNDEFINED: bool = true;");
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
    let functions = function_field_texts(mir, context, scoped_type_params, identity, fields)?;
    let accessors = accessor_conversions(mir, context, scoped_type_params, presence_owner, fields)?;
    writer.block(
        format!("impl{impl_generics} SmeltFromUnknown for {name}{type_args}"),
        |impl_writer| {
            impl_writer.line("const HOLDS_RECORD: bool = true;");
            if builtin_member_keys(mir, fields).is_none() {
                write_refusal(impl_writer, context);
            }
            impl_writer.block(
                "fn smelt_from_unknown(value: SmeltUnknown) -> Self",
                |fn_writer| {
                    let carried = crate::emitter::python_value::takes_back_carried_text(context.demand());
                    if !carried.is_empty() {
                        fn_writer.line(carried);
                    }
                    fn_writer.line("let mut result = Self::default();");
                    let record_text = name.to_owned();
                    // A value that is not an object is one of these records only when
                    // it has the members (`builtin_member_keys`).
                    let keys = builtin_member_keys(mir, fields);
                    let head = if keys.is_some() { "" } else { "if let SmeltUnknown::Object(object) = &value" };
                    fn_writer.block(head, |body| {
                        if let Some(members) = &keys {
                            // No program name is in scope here for `object` to hide.
                            body.line(["let object = ", &record_source_expr(context, &record_text, "&value", members), ";"].concat());
                        }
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
                            let fill = |filled: &mut CodeWriter| {
                            if is_callback_field(mir, field.ty) {
                                if hidden {
                                    return;
                                }
                                if let Some(converted) = functions.get(&field.name) {
                                    emit_function_field(
                                        filled,
                                        mir,
                                        "object",
                                        &format!("result.{field_name}"),
                                        key,
                                        field.ty,
                                        converted,
                                        CallbackStorage::of(mir, presence_owner, field.name),
                                        None,
                                    );
                                }
                                if let Some(throw) = missing_required_field_throw(mir, &record_text, key, field.ty) {
                                    filled.block(format!("if smelt_erased_member(&object, {key:?}).is_none()"), |absent| {
                                        absent.line(format!("{throw};"));
                                    });
                                }
                                return;
                            }
                            if !field_recovers_from_unknown(mir, context, field.ty) {
                                return;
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
                            filled.block(
                                format!("if let Some(smelt_field) = {read}"),
                                |assign| {
                                    let converted = if type_holds_generated_record(mir, field.ty) {
                                        format!(
                                            "{{ let _smelt_conv_frame = smelt_conv_enter({record_text:?}, {key:?}); SmeltFromUnknown::smelt_from_unknown(smelt_field) }}"
                                        )
                                    } else if is_int32_property(mir, field.ty) {
                                        format!("SmeltFromUnknown::smelt_from_property(smelt_field, {key:?})")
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
                                filled.block("else", |absent| absent.line(format!("{throw};")));
                            }
                            };
                            // A property that is a getter there stays one.
                            if let Some(conversions) = accessors.get(&field.name) {
                                let object = RustExpr::atom("&object");
                                let live = accessor_prelude::of_object_expr(&object, key, conversions);
                                body.block(format!("if let Some(smelt_live) = {}", live.delimited()), |held| {
                                    held.line(format!("result.{field_name} = smelt_live;"));
                                });
                                body.block("else", fill);
                            } else {
                                fill(body);
                            }
                        }
                    });
                    if keys.is_none() {
                        fn_writer.block("else", |absent| {
                            absent.line(format!("smelt_throw_not_a_record({name:?}, &value);"));
                        });
                    }
                    fn_writer.line("result");
                },
            );
        },
    );
    Ok(())
}

/// The members a conversion to a record with `fields` reads off a value that is
/// not an object, or `None` when no such value is one of these records: every
/// required member has to be one that a string, an array, a number, a function
/// or a promise has, and at least one member has to be (`{ length: number }`,
/// not `{ id: number }`). A record with a call slot is a function, whose other
/// members are its own properties.
pub(crate) fn builtin_member_keys<'mir>(
    mir: &'mir Mir,
    fields: &[smelt_mir::MirField],
) -> Option<Vec<&'mir str>> {
    // A private field makes the class nominal: only its own instances fit.
    if !fields
        .iter()
        .all(|field| matches!(field.visibility, smelt_hir::Visibility::Public))
    {
        return None;
    }
    let members = fields
        .iter()
        .map(|field| {
            let key = mir
                .names
                .get(field.name)
                .or_else(|| mir.symbols.get(field.name))?;
            // Only a member that may be `undefined` may be missing.
            let required = !matches!(
                mir.types.get(field.ty),
                Some(Type::Optional(_, smelt_hir::Absence::Undefined))
            );
            Some((key, required))
        })
        .collect::<Option<Vec<_>>>()?;
    let is_a_record_of = |has: &dyn Fn(&str) -> bool| {
        members.iter().any(|(key, _)| has(key))
            && members.iter().all(|(key, required)| !required || has(key))
    };
    (members.iter().any(|(key, _)| *key == SMELT_CALL)
        || smelt_stdlib::BUILTIN_VALUE_KINDS
            .iter()
            .any(|kind| is_a_record_of(&|key| kind.has_member(key))))
    .then(|| members.iter().map(|(key, _)| *key).collect())
}

/// The erased object the record type `record` with the members `keys`
/// ([`builtin_member_keys`]) is converted from, given `value`, a reference to the
/// erased value: the object itself, or the members JavaScript reads off any
/// other value (`smelt_record_source`).
pub(crate) fn record_source_expr(
    context: &EmitContext,
    record: &str,
    value: &str,
    keys: &[&str],
) -> String {
    context.note_emitted_need(crate::runtime_demand::Need::BuiltinRecord);
    format!("smelt_record_source({record:?}, {value}, &{keys:?})")
}

/// The conversions of each accessor field among `fields`, those of the record
/// `owner`, by name.
pub(crate) fn accessor_conversions(
    mir: &Mir,
    context: &EmitContext,
    scoped_type_params: &HashSet<smelt_hir::Symbol>,
    owner: Option<smelt_hir::Symbol>,
    fields: &[smelt_mir::MirField],
) -> Result<HashMap<smelt_hir::Symbol, accessor_prelude::AccessorConversions>, EmitError> {
    let Some(record) = owner else {
        return Ok(HashMap::new());
    };
    fields
        .iter()
        .filter(|field| field.visibility.is_own_property())
        .filter(|field| accessor_prelude::is_accessor_field(mir, record, field.name))
        .map(|field| {
            let conversions = accessor_prelude::AccessorConversions {
                value_ty: FunctionEmitter::rust_type_with_scoped_type_params(
                    mir,
                    context,
                    field.ty,
                    &TypeSubstitution::lexical(scoped_type_params),
                )?
                .to_string(),
                erase: erased_accessor_value(mir, context, scoped_type_params, record, field),
                recover: recovered_accessor_value(mir, context, scoped_type_params, field)?,
            };
            Ok((field.name, conversions))
        })
        .collect()
}

/// The erased form of `smelt_value`, a value of the accessor field `field` of the
/// record `owner`.
fn erased_accessor_value(
    mir: &Mir,
    context: &EmitContext,
    scoped_type_params: &HashSet<smelt_hir::Symbol>,
    owner: smelt_hir::Symbol,
    field: &smelt_mir::MirField,
) -> RustExpr {
    let value = RustExpr::bound("smelt_value");
    let declares_null = mir
        .interfaces
        .iter()
        .filter(|interface| interface.name == owner)
        .flat_map(|interface| &interface.decode_facts)
        .any(|facts| facts.name == field.name && facts.admits_null && !facts.may_be_absent);
    let erased = match mir.types.get(field.ty) {
        Some(&Type::Optional(inner, absence))
            if declares_null || absence == smelt_hir::Absence::Null =>
        {
            let present = RustExpr::path("smelt_present");
            record_field_unknown_expr(mir, &present, inner).map(|erased| {
                value.postfix(format!(
                    ".map_or(SmeltUnknown::Null, |smelt_present| {})",
                    erased.delimited()
                ))
            })
        }
        _ => erased_function_field_expr(mir, context, scoped_type_params, &value, field.ty)
            .map_or_else(|| record_field_unknown_expr(mir, &value, field.ty), Ok),
    };
    erased.unwrap_or_else(|_| RustExpr::atom("SmeltUnknown::Null"))
}

/// The value of the accessor field `field` that the erased `smelt_value` stands
/// for. A type no erased value converts to refuses it.
fn recovered_accessor_value(
    mir: &Mir,
    context: &EmitContext,
    scoped_type_params: &HashSet<smelt_hir::Symbol>,
    field: &smelt_mir::MirField,
) -> Result<RustExpr, EmitError> {
    let key = mir
        .names
        .get(field.name)
        .or_else(|| mir.symbols.get(field.name))
        .unwrap_or("field");
    if let Some(converted) = function_field_text(mir, context, scoped_type_params, None, field)? {
        let function = match mir.types.get(field.ty) {
            Some(Type::Optional(..)) => format!(
                "if smelt_unknown_is_nullish(&smelt_field) {{ None }} else {{ Some({converted}) }}"
            ),
            _ => converted,
        };
        return Ok(RustExpr::atom(format!(
            "{{ let smelt_field = smelt_value; {function} }}"
        )));
    }
    Ok(RustExpr::atom(
        if !field_recovers_from_unknown(mir, context, field.ty) {
            format!(
                "{{ drop(smelt_value); smelt_throw_builtin_error(\"TypeError\", {:?}.to_owned()) }}",
                format!("{key} cannot be read from an untyped value")
            )
        } else if is_int32_property(mir, field.ty) {
            format!("SmeltFromUnknown::smelt_from_property(smelt_value, {key:?})")
        } else {
            "SmeltFromUnknown::smelt_from_unknown(smelt_value)".to_owned()
        },
    ))
}

/// Whether a record field holds a callback ([`emit_function_field`]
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

/// How a record stores a callback field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CallbackStorage {
    /// The function itself, or an `Option` of it.
    Plain,
    /// With its key presence (`crate::presence_storage`).
    Presence,
    /// As an accessor (`crate::accessor_prelude`).
    Accessor,
}

impl CallbackStorage {
    /// The storage of field `field` of the record `owner`.
    pub(crate) fn of(
        mir: &Mir,
        owner: Option<smelt_hir::Symbol>,
        field: smelt_hir::Symbol,
    ) -> Self {
        match owner {
            Some(record) if accessor_prelude::is_accessor_field(mir, record, field) => {
                Self::Accessor
            }
            Some(record) if crate::presence_storage::is_presence_field(mir, record, field) => {
                Self::Presence
            }
            _ => Self::Plain,
        }
    }
}

/// The text of the typed callable a function-typed record field gets from the
/// erased value `smelt_field`, `None` for a field that holds no function.
///
/// A record that comes back from an erased object (`v as T`, an options bag
/// passed as a generic `T`) must hold the functions that object holds. This is
/// the conversion of every other place that reads a function at a type
/// ([`FunctionEmitter::extract_rendered`]): the typed function the erased one was
/// made from, else an adapter that calls it. A value that is no function becomes
/// one that throws when called, as in JavaScript.
///
/// `class` is the record's own symbol. A field inherited from a generic base is
/// stored at the base's ABI (`Fn(&f64)` for `Fn(&T)`), so it is converted at the
/// type the base declares.
pub(crate) fn function_field_text(
    mir: &Mir,
    context: &EmitContext,
    scoped_type_params: &HashSet<smelt_hir::Symbol>,
    class: Option<smelt_hir::Symbol>,
    field: &smelt_mir::MirField,
) -> Result<Option<String>, EmitError> {
    if !is_callback_field(mir, field.ty) {
        return Ok(None);
    }
    let host = mir
        .functions
        .first()
        .ok_or_else(|| EmitError::new("a function field needs a function to render in"))?;
    let emitter =
        FunctionEmitter::for_generated_item(mir, context, host, scoped_type_params.clone())?;
    let value = RustExpr::path("smelt_field").given_up();
    let present = |ty: TypeId| match mir.types.get(ty) {
        Some(Type::Optional(inner, _)) => *inner,
        _ => ty,
    };
    // A slot a subclass redeclares is stored at the type of the class that has it.
    let stored_ty = class
        .and_then(|own| {
            crate::class_polymorphism::redeclared_field_storage(mir, context, own, field.name)
        })
        .unwrap_or(field.ty);
    let inherited = class.and_then(|own| {
        let storing = emitter.nested_slot_level(own, field.name);
        crate::classes::inherited_generic_slot(mir, own, storing, field.name)
    });
    let converted = emitter.rendering_a_decided_type(|| match inherited {
        Some((declared, arguments))
            if let Some(Type::Function(function)) = mir.types.get(present(declared)) =>
        {
            let mut bindings = crate::generic_bindings::CalleeTypeParamBindings::unbound(
                arguments.keys().copied(),
            );
            for (param, argument) in arguments {
                bindings.state(param, argument);
            }
            emitter.extract_function_with_bindings(&value, present(declared), function, &bindings)
        }
        _ => match mir.types.get(present(stored_ty)) {
            Some(Type::Function(function))
                if matches!(
                    mir.types.get(function.return_ty),
                    Some(Type::Generator { .. } | Type::GeneratorResult { .. })
                ) =>
            {
                emitter.restored_function(&value, present(stored_ty), function)
            }
            _ => emitter.extract_rendered(&value, present(stored_ty), &emitter.render_scope()),
        },
    })?;
    Ok(Some(converted.into_string()))
}

/// The function fields of `class` that it stores at a generic base's ABI, each with
/// `smelt_slot`, the stored function, as the field's type says
/// (`emitter::record_slot_abi`).
pub(crate) fn slot_reads(
    mir: &Mir,
    context: &EmitContext,
    scoped_type_params: &HashSet<smelt_hir::Symbol>,
    class: smelt_hir::Symbol,
    fields: &[smelt_mir::MirField],
) -> Result<HashMap<smelt_hir::Symbol, RustExpr>, EmitError> {
    let mut reads = HashMap::new();
    let (Some(record), Some(host)) = (
        crate::classes::class_self_type(mir, class),
        mir.functions.first(),
    ) else {
        return Ok(reads);
    };
    let emitter =
        FunctionEmitter::for_generated_item(mir, context, host, scoped_type_params.clone())?;
    let stored = RustExpr::path("smelt_slot");
    for field in fields
        .iter()
        .filter(|field| is_callback_field(mir, field.ty))
    {
        if let Some(read) = emitter.record_slot_read_at_substituted_abi(&stored, record, field)? {
            reads.insert(field.name, read);
        }
    }
    Ok(reads)
}

/// [`function_field_text`] of each of `fields` that has one, by name.
pub(crate) fn function_field_texts(
    mir: &Mir,
    context: &EmitContext,
    scoped_type_params: &HashSet<smelt_hir::Symbol>,
    class: Option<smelt_hir::Symbol>,
    fields: &[smelt_mir::MirField],
) -> Result<HashMap<smelt_hir::Symbol, String>, EmitError> {
    let mut texts = HashMap::new();
    for field in fields
        .iter()
        .filter(|field| field.visibility.is_own_property())
    {
        if let Some(text) = function_field_text(mir, context, scoped_type_params, class, field)? {
            texts.insert(field.name, text);
        }
    }
    Ok(texts)
}

/// Fills a function-typed record field from an erased object with `converted`,
/// what [`function_field_text`] answers for it.
///
/// `storage` is how the record stores the field; a present key of a field
/// that keeps its key presence stays present, whatever it holds.
///
/// `whole` names a `bool` of the generated body that is cleared when the object
/// holds a value here that the field does not take.
pub(crate) fn emit_function_field(
    body: &mut CodeWriter,
    mir: &Mir,
    object: &str,
    place: &str,
    key: &str,
    field_ty: TypeId,
    converted: &str,
    storage: CallbackStorage,
    whole: Option<&str>,
) {
    let value = match mir.types.get(field_ty) {
        Some(Type::Optional(..)) => format!("Some({converted})"),
        _ => converted.to_owned(),
    };
    let filled = match (storage, mir.types.get(field_ty)) {
        (CallbackStorage::Presence, Some(Type::Optional(..))) => {
            format!("SmeltPresence::Present({value})")
        }
        (CallbackStorage::Accessor, _) => format!("SmeltAccessor::constant({value})"),
        (CallbackStorage::Plain | CallbackStorage::Presence, _) => value,
    };
    body.block(format!("if let Some(smelt_field) = {object}.get({key:?})"), |assign| {
        if storage == CallbackStorage::Presence {
            assign.line(format!("{place} = SmeltPresence::Present(None);"));
        }
        assign.block("if !smelt_unknown_is_nullish(&smelt_field)", |held| {
            if let Some(flag) = whole {
                held.line(format!(
                    "if !(matches!(smelt_field, SmeltUnknown::Function(_)) || matches!(&smelt_field, SmeltUnknown::Object(smelt_object) if smelt_object.contains_key({SMELT_CALL:?}))) {{ {flag} = false; }}"
                ));
            }
            held.line(format!("{place} = {filled};"));
        });
    });
}

/// Whether converting a value of `ty` may convert a record this program
/// generates, and so whether its conversion is worth a step on the error path.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "a walk names the types it is about"
)]
pub(crate) fn type_holds_generated_record(mir: &Mir, ty: TypeId) -> bool {
    mir.types.search(ty, |_, kind| match kind {
        Type::Class { name, .. } => Step::found(mir.has_class(*name) || mir.has_interface(*name)),
        Type::Dict(_, item) | Type::JsMap(_, item) => Step::Each(vec![*item]),
        Type::List(_) | Type::Optional(..) | Type::Set(_) | Type::Tuple(_) | Type::Union(_) => {
            Step::Into
        }
        _ => Step::Past,
    })
}

/// Whether a property of type `ty` holds an `int32`, absent or not: the error
/// of reading any other number there names the property.
pub(crate) fn is_int32_property(mir: &Mir, ty: TypeId) -> bool {
    let held = smelt_hir::type_normalize::peel_optional(&mir.types, ty).0;
    mir.types.get(held) == Some(&Type::FixedInt(smelt_hir::IntWidth::I32))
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
    is_required_field(mir, field, ty).then(|| missing_field_throw(mir, record, field, ty))
}

/// [`missing_required_field_throw`] of a field that is required.
pub(crate) fn missing_field_throw(mir: &Mir, record: &str, field: &str, ty: TypeId) -> String {
    let expected = crate::emitter::json_decode::ts_type_text(mir, ty);
    format!("smelt_throw_missing_record_field({expected:?}, {record:?}, {field:?})")
}

/// Whether the field `field` of type `ty` has no value for its own absence.
pub(crate) fn is_required_field(mir: &Mir, field: &str, ty: TypeId) -> bool {
    // The call slot of a callable record is not a source property; a call of
    // an absent one throws instead (`smelt_not_callable_slot`).
    if field == "__smelt_call" {
        return false;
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
    !holds_absence(ty)
        && !matches!(mir.types.get(ty), Some(Type::Union(members)) if members.iter().any(|member| holds_absence(*member)))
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
///
/// A `T | null | undefined` keeps its two absences apart, which the impl of `Option` can't.
pub(crate) fn record_field_from_unknown_expr(
    mir: &Mir,
    value_text: &RustExpr,
    ty: TypeId,
) -> Result<RustExpr, EmitError> {
    if let (base, true, true) = smelt_hir::type_normalize::peel_optional(&mir.types, ty) {
        let held = record_field_from_unknown_expr(mir, &RustExpr::path("smelt_value"), base)?;
        return Ok(RustExpr::atom(format!(
            "match smelt_unknown_absences({value_text}) {{ None => None, Some(None) => Some(None), Some(Some(smelt_value)) => Some(Some({held})) }}",
            value_text = value_text.delimited(),
            held = held.delimited()
        )));
    }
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
                ))
                .owned(),
                *item,
            )
        })
        .collect::<Result<Vec<_>, _>>()?
        .join(", ");
    // `(x)` is `x`: a tuple of one element ends in a comma.
    let comma = if items.len() == 1 { "," } else { "" };
    Ok(RustExpr::atom(format!(
        "(if let SmeltUnknown::Array(smelt_tuple_values) = {value_text} {{ ({elements}{comma}) }} else {{ panic!(\"unknown is not tuple\") }})",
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
/// The adapter is linked to that callable: the two are one JavaScript function,
/// so `===` and a deep comparison through the view find them equal.
///
/// A parameter the rendered signature borrows (`&T`) gets a reference to the
/// converted value, one it writes to (`&mut T`) the converted value itself.
/// A rest parameter gets the arguments from its place on, each converted, and an
/// async function answers its future, erased as the promise it is.
/// Declined: a rest parameter that is no list, an `impl` in the rendered type,
/// and a parameter type that cannot be produced from an erased value.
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
    if let Some(container) =
        erased_function_container_expr(mir, context, scoped_type_params, value_text, ty)
    {
        return Some(container);
    }
    let (optional, function_ty) = match mir.types.get(ty)? {
        Type::Optional(inner, _) => (true, *inner),
        _ => (false, ty),
    };
    let Type::Function(function) = mir.types.get(function_ty)? else {
        return None;
    };
    // A call gives a rest parameter every argument from its place on.
    let rest_item = |index: usize, param: TypeId| match mir.types.get(param) {
        Some(Type::List(item)) if function.rest == Some(index) => Some(*item),
        _ => None,
    };
    if function.rest.is_some_and(|index| {
        function
            .params
            .get(index)
            .is_none_or(|param| rest_item(index, *param).is_none())
    }) {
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
    // A record comes in as the object the caller holds, as it does to a method called
    // through an erased value.
    let no_functions = HashSet::new();
    if !function
        .params
        .iter()
        .all(|param| type_round_trips_with(mir, context, *param, &no_functions))
    {
        return None;
    }
    let emitter = FunctionEmitter::type_renderer(mir, context, function_ty).ok()?;
    let args = function
        .params
        .iter()
        .enumerate()
        .map(|(index, param)| {
            let reference = if emitter.param_passed_by_mut_ref(function, index) {
                "&mut "
            } else if emitter.callback_param_is_shared_reference(function, index, *param) {
                "&"
            } else {
                ""
            };
            if rest_item(index, *param).is_some() {
                return format!(
                    "{reference}{}.map(SmeltFromUnknown::smelt_from_unknown).collect()",
                    taken_arguments::REMAINING
                );
            }
            format!(
                "{reference}SmeltFromUnknown::smelt_from_unknown({})",
                taken_arguments::given_or_undefined(index).delimited()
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
    let taken = function.rest.unwrap_or(function.params.len());
    let body = taken_arguments::taking(taken, RustExpr::atom(returned)).into_string();
    let length = function
        .required_params
        .unwrap_or_else(|| function.rest.unwrap_or(function.params.len()));
    emitter
        .context
        .note_emitted_need(crate::runtime_demand::Need::ErasedCallable);
    let adapter = |callable: &str| {
        format!(
            "smelt_erase_callable({callable}, {length}.0, |smelt_function_value: {rendered}| ::std::rc::Rc::new(move |smelt_args: Vec<SmeltUnknown>| {body}))"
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

/// The erased form of a field that is a container of functions
/// (`hooks: Map<string, Handler>`): what the container is at `unknown`
/// anywhere else. Where the program shares its containers with erased calls it
/// is a live view of the field, as a method called through an erased value gets
/// and keeps it.
fn erased_function_container_expr(
    mir: &Mir,
    context: &EmitContext,
    scoped_type_params: &HashSet<smelt_hir::Symbol>,
    value_text: &RustExpr,
    ty: TypeId,
) -> Option<RustExpr> {
    if !super::super::is_container_of_functions(mir, ty, context.linked_functions()) {
        return None;
    }
    if context
        .demand()
        .has(crate::runtime_demand::Need::ArgumentAliases)
    {
        // Only the container has an erased form of its own to share.
        return Some(match super::super::absent_erasure(mir, ty) {
            Some(absent) => value_text.postfix(format!(
                ".map_or({absent}, |smelt_present| smelt_present.smelt_shared_erasure())"
            )),
            None => value_text.postfix(".smelt_shared_erasure()"),
        });
    }
    let host = mir.functions.first()?;
    let emitter =
        FunctionEmitter::for_generated_item(mir, context, host, scoped_type_params.clone()).ok()?;
    emitter.erase_rendered(value_text, ty).ok()
}

/// Whether a value of `ty` holds a function anywhere inside it.
pub(crate) fn type_holds_function(mir: &Mir, ty: TypeId) -> bool {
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
            Type::Unknown
            | Type::IndexedAccess { .. }
            | Type::Union(_)
            | Type::Variants(_)
            | Type::TypeParam { .. },
        ) => RustExpr::atom(format!(
            "({value_text}).into_smelt_unknown()",
            value_text = value_text.delimited()
        )),
        Some(Type::None(_) | Type::Never) | None => RustExpr::atom("SmeltUnknown::Null"),
        // A promise and a generator stay the objects they are: what they settle
        // with and yield is converted when it comes.
        Some(Type::Future(settled)) => RustExpr::atom(format!(
            "SmeltUnknown::Promise({}.smelt_promise_with(move |smelt_value| {}))",
            value_text.tight(),
            handed_out_unknown_expr(mir, *settled)?.delimited()
        )),
        Some(Type::Generator {
            yield_ty,
            return_ty,
            ..
        }) => value_text.postfix(format!(
            ".into_erased(smelt_sent_value, smelt_sent_value, move |smelt_value| {}, move |smelt_value| {})",
            handed_out_unknown_expr(mir, *yield_ty)?.delimited(),
            handed_out_unknown_expr(mir, *return_ty)?.delimited()
        )),
        Some(Type::GeneratorResult {
            yield_ty,
            return_ty,
        }) => iterator_result_object(
            value_text,
            &handed_out_unknown_expr(mir, *yield_ty)?,
            &handed_out_unknown_expr(mir, *return_ty)?,
        ),
        Some(Type::PyValue) => crate::emitter::python_value::erased_field(value_text),
        Some(Type::Bool) => RustExpr::atom(format!(
            "SmeltUnknown::Bool({value_text})",
            value_text = value_text.delimited()
        )),
        Some(Type::Int | Type::FixedInt(_) | Type::Float) => RustExpr::atom(format!(
            "SmeltUnknown::Number({value_text} as f64)",
            value_text = value_text.as_cast_operand()
        )),
        Some(Type::PyInt) => RustExpr::atom(format!(
            "{value_text}.into_smelt_unknown()",
            value_text = value_text.cloned_value().tight()
        )),
        Some(Type::BigInt) => RustExpr::atom(format!(
            "SmeltUnknown::BigInt({value_text})",
            value_text = value_text.cloned_value().delimited()
        )),
        Some(Type::Symbol) => RustExpr::atom(format!(
            "{value_text}.into_smelt_unknown()",
            value_text = value_text.cloned_value().tight()
        )),
        Some(Type::PropKey) => RustExpr::atom(format!(
            "({value_text}).to_unknown()",
            value_text = value_text.delimited()
        )),
        Some(Type::String | Type::PyStr) => erased_string(value_text),
        Some(Type::Optional(inner, absence)) => {
            let inner_text =
                record_field_unknown_expr(mir, &RustExpr::bound("smelt_value"), *inner)?;
            value_text.postfix(format!(
                ".map_or({absent}, |smelt_value| {inner_text})",
                absent = erased_absent(*absence),
                inner_text = inner_text.delimited()
            ))
        }
        // A set stays the set it is: same identity, still a `Set`.
        Some(Type::Set(item)) => {
            let item_text = record_field_unknown_expr(mir, &RustExpr::path("smelt_value"), *item)?;
            RustExpr::atom(format!(
                "{value_text}.into_smelt_unknown_with(&|smelt_value| {item_text})",
                value_text = value_text.tight(),
                item_text = item_text.delimited()
            ))
        }
        Some(Type::List(item)) => {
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
        // A function no adapter crosses the boundary for: the field is still
        // there, and a call through the erased object fails.
        Some(Type::Function(_)) if !crate::stdlib::is_python(mir) => {
            RustExpr::atom("smelt_unbridged_member(\"this function\")")
        }
        Some(Type::Function(_)) => RustExpr::atom("SmeltUnknown::Null"),
    })
}

/// The erased form of the `smelt_value` that a promise settles with or a generator hands
/// out, a `ty`: nothing is `undefined` there in JavaScript.
fn handed_out_unknown_expr(mir: &Mir, ty: TypeId) -> Result<RustExpr, EmitError> {
    match mir.types.get(ty).and_then(Type::bare_absence) {
        Some(absence) if !crate::stdlib::is_python(mir) => Ok(RustExpr::atom(format!(
            "{{ let _ = smelt_value; {} }}",
            erased_absent(absence)
        ))),
        _ => record_field_unknown_expr(mir, &RustExpr::bound("smelt_value"), ty),
    }
}

/// The `{ value, done }` object JavaScript hands out for the iterator result `result`,
/// with the erased form of the `smelt_value` of each of its two kinds.
pub(crate) fn iterator_result_object(
    result: &RustExpr,
    yielded: &RustExpr,
    returned: &RustExpr,
) -> RustExpr {
    let object = |value: &RustExpr, done: bool| {
        format!(
            "SmeltUnknown::Object(SmeltObject::new(Vec::from([(\"value\".to_owned(), {value}), (\"done\".to_owned(), SmeltUnknown::Bool({done}))])))",
            value = value.delimited()
        )
    };
    RustExpr::atom(format!(
        "match {} {{ SmeltGeneratorResult::Yielded(smelt_value) => {}, SmeltGeneratorResult::Complete(smelt_value) => {} }}",
        result.delimited(),
        object(yielded, false),
        object(returned, true)
    ))
}

/// The erased value of an optional's `None`: the absent value its type admits
/// (`SmeltUnknown::Null` for a `T | null`, `SmeltUnknown::Undefined`
/// otherwise), so `typeof`, `===` and printing on the erased value answer as
/// the source would.
const fn erased_absent(absence: smelt_hir::Absence) -> &'static str {
    match absence {
        smelt_hir::Absence::Undefined => "SmeltUnknown::Undefined",
        smelt_hir::Absence::Null | smelt_hir::Absence::Declined => "SmeltUnknown::Null",
    }
}
