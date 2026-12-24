//! The live instance behind an erased view of a reference record.
//!
//! # The defect this closes
//!
//! A reference record (a class or object shape lifted to the
//! `Rc<RefCell<Inner>>` handle representation by `classify::reference_classes`)
//! is ONE JavaScript object: every handle on the cell is the same object. Its
//! erasure to `SmeltUnknown` (`IntoSmeltUnknown`, or the emitter's inline
//! `class_unknown_object_expr` adapter) builds an erased object carrying a
//! snapshot of its own-property fields, its prototype members and a stable id
//! derived from the cell address, so reads, method calls and `===` through the
//! erased value already behave. Narrowing that erased value BACK to the record
//! type, however, rebuilt the record from the snapshot
//! (`string_dict_record_adapter`): a brand-new cell. Every write the
//! recovered value then received landed on a copy nothing else could see.
//!
//! Hono's `compose` is the shape. Middleware is stored as `Function` in
//! `[[Function, unknown], Params][]`, so `handler(context, next)` erases the
//! `Context` into the call, and the erased adapter of each typed handler
//! `(c: Context, next) => ..` narrows it back to `Context` — a fresh one. The
//! handler's `c.res = ..`, `c.header(..)` and `c.set(..)` were lost to the
//! caller (`compose.test.ts`: `401`, `next() below`, `handler and
//! middlewares`).
//!
//! # The representation
//!
//! What a hand-porting team would write at that seam is a shared reference:
//! the erased value HOLDS the handle, and narrowing downcasts it back. That is
//! exactly this module. The erased object's field store — the `Rc` shared by
//! every handle on that erased object, including the `SmeltRecord` views
//! `smelt_shared_record` hands out — carries an `origin` slot holding a clone
//! of the typed handle as `Box<dyn Any>`:
//!
//! * erasing a reference record stamps its handle into the slot
//!   ([`with_origin_expr`]);
//! * narrowing an erased value to a reference record downcasts the slot to the
//!   target handle type first, and only rebuilds from the snapshot when the
//!   value did not come from an erasure of that type ([`restore_subclass_or_rebuild_expr`]).
//!
//! The slot is strong on purpose. A JavaScript reference keeps its object
//! alive, so an erased view must too: `const x: unknown = new C()` drops the
//! only typed handle at the erasure, and a weak slot (or a registry keyed by
//! id) would then have nothing to hand back. Holding it in the store rather
//! than in a thread-local registry also means the handle lives exactly as long
//! as some erased view of it does, with no table that only grows.
//!
//! # Why not a new `SmeltUnknown` variant
//!
//! The erased object must keep answering every existing object operation —
//! member reads, `for...in`, JSON, structural equality, `instanceof` through
//! `__smelt_class` — and all of those already speak `SmeltUnknown::Object`.
//! A separate variant holding `Rc<dyn Any>` would have to reimplement each of
//! them through reflection. The slot adds only what the snapshot cannot say:
//! WHICH live instance it stands for.
//!
//! # Pay-for-use
//!
//! A program with no reference record never erases one, so the slot and its
//! two accessors are emitted only when `classify::reference_classes` is
//! non-empty — or when the program erases a host value whose state is not a
//! record (`smelt_with_host_origin` in `lib.rs` stamps the same slot);
//! everything else keeps byte-identical output.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible helpers are shared with the prelude emitter and the emitter shards"
)]

use crate::rust::RustExpr;

/// Stamp `handle` (an expression yielding the typed reference handle) as the
/// origin of the erased object built by `object_ctor`.
pub(crate) fn with_origin_expr(object_ctor: &str, handle: &str) -> RustExpr {
    RustExpr::atom(object_ctor).postfix(format!(".smelt_with_origin({handle}.clone())"))
}

/// Recover a reference record from the record view `record`: the live handle
/// when the view came from an erasure of that record type, else `rebuild`.
///
/// The handle type is inferred from `rebuild`'s type — both arms of the match
/// must agree — so a generic record needs no spelled type arguments here.
///
/// A polymorphic record type also takes back an erased instance of a subclass
/// as the same object: each pair of `subclass_origins` is a subclass handle
/// type and the upcast of the recovered `smelt_subclass_origin`
/// (`crate::class_polymorphism::subclass_origins_at`); empty for every other
/// record type.
///
/// With `adopt` (a live record, see `emitter::live_view`) the rebuilt record
/// adopts the object behind the view, so the two are one object from then on.
pub(crate) fn restore_subclass_or_rebuild_expr(
    record: &RustExpr,
    rebuild: &RustExpr,
    subclass_origins: &[(String, String)],
    adopt: bool,
) -> RustExpr {
    let view = record.parenthesized_if_needed();
    let fresh = rebuild.delimited();
    let mut fallback = if adopt {
        format!(
            "{{ let smelt_rebuilt = {fresh}; {view}.smelt_adopt(&smelt_rebuilt); smelt_rebuilt }}"
        )
    } else {
        fresh.to_owned()
    };
    for (subclass, upcast) in subclass_origins.iter().rev() {
        fallback = format!(
            "match {view}.smelt_origin::<{subclass}>() {{ Some(smelt_subclass_origin) => {upcast}, None => {fallback} }}"
        );
    }
    RustExpr::atom(format!(
        "match {view}.smelt_origin() {{ Some(smelt_origin) => smelt_origin, None => {fallback} }}"
    ))
}

/// The generated `bool` that says every function of an object came back as the
/// typed function its record stores.
const WHOLE: &str = "smelt_whole";

/// The statement that keeps beside the cell of `record`, just built from the
/// erased `object`, each value its own type cannot hold where that type is only an
/// absence (`crate::absent_properties`); `None` when `class` has no such property.
fn kept_strays(
    mir: &smelt_mir::Mir,
    context: &crate::emitter::EmitContext,
    class: smelt_hir::Symbol,
    record: &str,
    object: &str,
) -> Option<String> {
    let absent = crate::stray_storage::absent_fields_text(mir, context.strays(), class)?;
    let cell = if context.structural_views().is_target(class) || context.is_polymorphic_class(class)
    {
        format!("::std::rc::Rc::clone(&{record}.0).smelt_any()")
    } else {
        format!("{record}.0.clone()")
    };
    Some(format!(
        "{{ let smelt_cell: ::std::rc::Rc<dyn ::std::any::Any> = {cell}; smelt_stray_keep(&smelt_cell, {object}, {absent}); }}"
    ))
}

/// `rebuild`, a record of type `class` built field by field from the erased
/// `object`, with what its fields cannot hold kept beside it ([`kept_strays`]).
pub(crate) fn keeping_strays(
    mir: &smelt_mir::Mir,
    context: &crate::emitter::EmitContext,
    class: smelt_hir::Symbol,
    rebuild: &RustExpr,
    object: &str,
) -> RustExpr {
    kept_strays(mir, context, class, "smelt_built", object).map_or_else(
        || rebuild.clone(),
        |kept| {
            RustExpr::atom(format!(
                "{{ let smelt_built = {rebuild}; {kept} smelt_built }}",
                rebuild = rebuild.delimited()
            ))
        },
    )
}

/// Emit `SmeltFromUnknown` for a reference record's handle type.
///
/// The inbound mirror of the reference erasure. Recovering a handle from a
/// field snapshot would mint a NEW cell, which is not narrowing but copying, so
/// the recovery hands back the live handle an erasure stamped through the origin
/// slot. Only a value that never was one of these instances (a literal, a JSON
/// value, a spread copy) is rebuilt — into a fresh cell, which is exactly what
/// that value is: a different object.
///
/// Every lifted type parameter is bounded by `SmeltFromUnknown`, so a record
/// without this impl cannot instantiate a generic at all; a class lifted to a
/// handle because it is compared by identity (`classify`) would otherwise stop
/// compiling in every generic helper it was passed to (es-toolkit's `meanBy`
/// spec over `Person[]`).
///
/// Fields are rebuilt under the same whitelist as the value-record recovery
/// (`field_recovers_from_unknown`), and callbacks are restored by their origin;
/// anything else keeps its `Default`.
///
/// `subclass_origins` pairs each subclass handle type a polymorphic handle can
/// recover (`Sub`) with the upcast of the recovered `smelt_subclass_origin` into `Self`.
///
/// For a `live` record (`emitter::live_view`) the rebuilt record then ADOPTS
/// the object it was read from: a plain erased object cast to the record type
/// is that record from then on, with one identity, shared writes and the
/// object's own key order.
///
/// `view_accessors` names the accessors of a view target
/// (`crate::structural_views`), whose rebuilt cell is written through them;
/// `class` is the record's own symbol (a class lending a field view writes
/// through its accessors, `crate::class_polymorphism::guard_field_place`).
#[expect(
    clippy::too_many_arguments,
    reason = "each argument is an independent fact about the record the caller already holds"
)]
pub(crate) fn emit_reference_from_smelt_unknown_impl(
    writer: &mut crate::rust::CodeWriter,
    mir: &smelt_mir::Mir,
    context: &crate::emitter::EmitContext,
    name: &str,
    impl_generics: &str,
    type_args: &str,
    fields: &[smelt_mir::MirField],
    subclass_origins: &[(String, String)],
    live: bool,
    view_accessors: Option<
        &std::collections::HashMap<smelt_hir::Symbol, crate::structural_views::AccessorNames>,
    >,
    class: smelt_hir::Symbol,
    scoped_type_params: &std::collections::HashSet<smelt_hir::Symbol>,
) -> Result<(), crate::EmitError> {
    let functions = crate::emitter::record_coercion::function_field_texts(
        mir,
        context,
        scoped_type_params,
        Some(class),
        fields,
    )?;
    let mut assigns = Vec::new();
    // A live record adopts the plain object it is rebuilt from (see
    // `emitter::live_view`), but only when every property was carried over:
    // a field left at its `Default` would otherwise replace, in every view of
    // that object, the value the object still holds. What a property typed only
    // `null` or `undefined` cannot hold is carried beside the cell
    // ([`kept_strays`]); a value that is no function has no place in a function
    // field, which only the running program knows ([`WHOLE`]).
    let adopts = live
        && fields.iter().all(|field| {
            !field.visibility.is_own_property()
                || crate::emitter::record_coercion::is_callback_field(mir, field.ty)
                || crate::emitter::record_coercion::field_recovers_from_unknown(
                    mir, context, field.ty,
                )
                || (context.strays().stores(class, field.name)
                    && smelt_mir::stray_properties::only_absence(&mir.types, field.ty).is_some())
        });
    let asks_whole = adopts
        && fields.iter().any(|field| {
            field.visibility.is_own_property()
                && crate::emitter::record_coercion::is_callback_field(mir, field.ty)
        });
    for field in fields {
        let presence = crate::presence_storage::is_presence_field(mir, class, field.name);
        let is_callback = crate::emitter::record_coercion::is_callback_field(mir, field.ty);
        if !field.visibility.is_own_property()
            || !(is_callback
                || crate::emitter::record_coercion::field_recovers_from_unknown(
                    mir, context, field.ty,
                ))
        {
            continue;
        }
        // Read the SOURCE spelling out of the erased object; write the
        // sanitized Rust field, as the value-record recovery does.
        let key = mir
            .names
            .get(field.name)
            .or_else(|| mir.symbols.get(field.name))
            .unwrap_or("field");
        let frame = if crate::emitter::record_coercion::type_holds_generated_record(mir, field.ty) {
            format!("let _smelt_conv_frame = smelt_conv_enter({name:?}, {key:?}); ")
        } else {
            String::new()
        };
        let absent =
            crate::emitter::record_coercion::missing_required_field_throw(mir, name, key, field.ty)
                .map_or_else(String::new, |throw| format!(" else {{ {throw}; }}"));
        // A view target writes its own cell through its accessors
        // (`crate::structural_views`).
        let place = match view_accessors.and_then(|accessors| accessors.get(&field.name)) {
            Some(accessor) => {
                accessor.write_call("result", context.strays().leaves(class, field.name))
            }
            None => crate::class_polymorphism::guard_field_place(
                mir,
                context,
                class,
                "result.0.borrow_mut()",
                field.name,
                true,
            ),
        };
        if is_callback {
            let mut restore = crate::rust::CodeWriter::new();
            if let Some(converted) = functions.get(&field.name) {
                crate::emitter::record_coercion::emit_function_field(
                    &mut restore,
                    mir,
                    "smelt_object",
                    &place,
                    key,
                    field.ty,
                    converted,
                    crate::emitter::record_coercion::CallbackStorage::of(
                        mir,
                        Some(class),
                        field.name,
                    ),
                    asks_whole.then_some(WHOLE),
                );
            }
            assigns.extend(restore.finish().lines().map(str::to_owned));
            if let Some(throw) = crate::emitter::record_coercion::missing_required_field_throw(
                mir, name, key, field.ty,
            ) {
                assigns.push(format!(
                    "if smelt_erased_member(&smelt_object, {key:?}).is_none() {{ {throw}; }}"
                ));
            }
            continue;
        }
        // A presence field keeps a present `undefined`, which the member read
        // answers as missing; its storage converts to `Present`.
        let read = if presence {
            format!("smelt_object.get({key:?})")
        } else {
            format!("smelt_erased_member(&smelt_object, {key:?})")
        };
        let converted = if crate::emitter::record_coercion::is_int32_property(mir, field.ty) {
            format!("SmeltFromUnknown::smelt_from_property(smelt_field, {key:?})")
        } else {
            "SmeltFromUnknown::smelt_from_unknown(smelt_field)".to_owned()
        };
        assigns.push(format!(
            "if let Some(smelt_field) = {read} {{ {frame}{place} = {converted}; }}{absent}"
        ));
    }
    writer.line("/// Recover this reference record from an erased value: the live instance");
    writer.line("/// when the value is an erasure of one, else a fresh object rebuilt from it.");
    writer.block(
        format!("impl{impl_generics} SmeltFromUnknown for {name}{type_args}"),
        |impl_writer| {
            impl_writer.line("const HOLDS_RECORD: bool = true;");
            impl_writer.block("fn smelt_from_unknown(value: SmeltUnknown) -> Self", |fn_writer| {
                let carried = crate::emitter::python_value::takes_back_carried_text(context.demand());
                if !carried.is_empty() {
                    fn_writer.line(carried);
                }
                fn_writer.line(format!("let SmeltUnknown::Object(smelt_object) = value.clone() else {{ smelt_throw_not_a_record({name:?}, &value) }};"));
                fn_writer.line("if let Some(origin) = smelt_object.smelt_origin::<Self>() { return origin; }");
                // A polymorphic handle also takes back an erased instance of a
                // subclass, as the same object (`crate::class_polymorphism`).
                for (subclass, upcast) in subclass_origins {
                    // A generic view target is recovered at arguments only the
                    // running program knows (`crate::structural_views`).
                    let answer = if view_accessors.is_some() && !type_args.is_empty() {
                        format!("let smelt_view: Box<dyn ::std::any::Any> = Box::new({upcast}); if let Ok(smelt_view) = smelt_view.downcast::<Self>() {{ return *smelt_view; }}")
                    } else {
                        format!("return {upcast};")
                    };
                    fn_writer.line(format!(
                        "if let Some(smelt_subclass_origin) = smelt_object.smelt_origin::<{subclass}>() {{ {answer} }}"
                    ));
                }
                fn_writer.line("let result = Self::default();");
                if asks_whole {
                    fn_writer.line(format!("let mut {WHOLE} = true;"));
                }
                for assign in &assigns {
                    fn_writer.line(assign);
                }
                if let Some(kept) = kept_strays(mir, context, class, "result", "&smelt_object") {
                    fn_writer.line(kept);
                }
                if adopts && asks_whole {
                    fn_writer.line(format!("if {WHOLE} {{ smelt_object.smelt_adopt(&result); }}"));
                } else if adopts {
                    fn_writer.line("smelt_object.smelt_adopt(&result);");
                }
                fn_writer.line("result");
            });
        },
    );
    Ok(())
}
