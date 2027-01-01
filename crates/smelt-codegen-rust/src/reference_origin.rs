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
//! (`emitter::coercion::record_step`): a brand-new cell. Every write the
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

use crate::class_polymorphism::SubclassOrigin;
use crate::rust::RustExpr;

/// Stamp the typed reference handle `handle` as the origin of the erased object
/// built by `object_ctor`.
pub(crate) fn with_origin_expr(object_ctor: &str, handle: &RustExpr) -> RustExpr {
    let owned = handle.cloned_value();
    RustExpr::atom(object_ctor).postfix(format!(".smelt_with_origin({})", owned.delimited()))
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
    subclass_origins: &[SubclassOrigin],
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
    for SubclassOrigin {
        handle: subclass,
        upcast,
        is_checked,
    } in subclass_origins.iter().rev()
    {
        let origin = format!("{view}.smelt_origin::<{subclass}>()");
        fallback = if *is_checked {
            format!(
                "match {origin}.and_then(|smelt_subclass_origin| (&{upcast} as &dyn ::std::any::Any).downcast_ref().cloned()) {{ Some(smelt_kept) => smelt_kept, None => {fallback} }}"
            )
        } else {
            format!(
                "match {origin} {{ Some(smelt_subclass_origin) => {upcast}, None => {fallback} }}"
            )
        };
    }
    RustExpr::atom(format!(
        "match {view}.smelt_origin() {{ Some(smelt_origin) => smelt_origin, None => {fallback} }}"
    ))
}

/// The generated `bool` that says every function of an object came back as the
/// typed function its record stores.
const WHOLE: &str = "smelt_whole";

/// Whether a handle of the reference record `class` holds its cell behind a
/// trait (a view target, a polymorphic class), which answers it as `Rc<dyn Any>`.
fn lends_opaque_cell(context: &crate::emitter::EmitContext, class: smelt_hir::Symbol) -> bool {
    context.structural_views().is_target(class) || context.is_polymorphic_class(class)
}

/// The steps around the conversion of an erased object that may contain itself
/// to the reference record `class` (`crate::self_holding`,
/// `smelt-runtime/src/runtime/open_record.rs`).
pub(crate) struct OpenRecord<'a> {
    /// The program's emit context.
    pub(crate) context: &'a crate::emitter::EmitContext,
    /// The record converted to.
    pub(crate) class: smelt_hir::Symbol,
    /// Its Rust type.
    pub(crate) record_type: &'a str,
    /// The erased object's handle (an object or a record over its store).
    pub(crate) object: &'a str,
    /// Whether the record adopts the object (`emitter::live_view`).
    pub(crate) adopts: bool,
}

impl OpenRecord<'_> {
    /// The expression that opens the conversion: `Ok` of the open record, or
    /// `Err` of the record the object is already being converted to.
    pub(crate) fn open_text(&self) -> String {
        let object = self.object;
        let identify = if self.adopts {
            format!("{object}.store.adopter()")
        } else {
            "None".to_owned()
        };
        format!(
            "SmeltOpenRecord::<{}>::open({object}.id, {identify})",
            self.record_type
        )
    }

    /// The statement that gives `lent`, the empty record another visit of the
    /// object was answered, the fields in the cell `built`.
    fn fill_text(&self, lent: &str, built: &str) -> String {
        if lends_opaque_cell(self.context, self.class) {
            format!(
                "smelt_fill_lent_cell({lent}.0.clone().smelt_any(), &{built}, |smelt_lent, smelt_built| smelt_lent.swap(smelt_built));"
            )
        } else {
            format!("{lent}.0.swap(&{built});")
        }
    }

    /// The statement that ends the conversion with the finished `record`.
    fn close_text(&self, record: &str) -> String {
        if self.adopts {
            format!(
                "smelt_open.close_adopting(&{record}, &{}, |smelt_source, smelt_record| smelt_source.smelt_adopt(smelt_record));",
                self.object
            )
        } else {
            format!("smelt_open.close(&{record});")
        }
    }

    /// The record converted from the object: the open one, or a new one with
    /// the fields `inner`, a record of the handle type spelled `handle`.
    pub(crate) fn convert_expr(
        &self,
        mir: &smelt_mir::Mir,
        handle: &str,
        inner: &str,
    ) -> Result<RustExpr, crate::EmitError> {
        let kept = kept_strays(
            mir,
            self.context,
            self.class,
            "smelt_built",
            "&SmeltObject::from_unknown_record(smelt_record_map.clone())",
        )
        .unwrap_or_default();
        let built = crate::structural_views::cases::held_text(
            self.context,
            self.class,
            self.class,
            "smelt_cell",
        )?;
        Ok(RustExpr::atom(format!(
            "match {open} {{ Err(smelt_met) => smelt_met, Ok(smelt_open) => {{ let smelt_cell = {fresh}; let smelt_built = if let Some(smelt_lent) = smelt_open.lent() {{ {fill} smelt_lent }} else {{ {handle}({built}) }}; {kept} {close} smelt_built }} }}",
            open = self.open_text(),
            fresh = crate::record_cell::new_shared_cell(self.context, self.class, inner),
            fill = self.fill_text("smelt_lent", "smelt_cell"),
            close = self.close_text("smelt_built"),
        )))
    }
}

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
    let cell = if lends_opaque_cell(context, class) {
        format!("{record}.0.clone().smelt_any()")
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
    subclass_origins: &[SubclassOrigin],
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
    let converted_accessors = crate::emitter::record_coercion::accessor_conversions(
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
                accessor.write_call("smelt_result", context.strays().leaves(class, field.name))
            }
            None => crate::class_polymorphism::guard_field_place(
                mir,
                context,
                class,
                ("smelt_result.0", "smelt_result.0.borrow_mut()"),
                field.name,
                true,
            ),
        };
        // A property that is a getter there stays one.
        let accessor = converted_accessors.get(&field.name);
        if let Some(conversions) = accessor {
            let object = RustExpr::atom("&smelt_object");
            let getter = crate::accessor_prelude::of_object_expr(&object, key, conversions);
            let held;
            let slot = if view_accessors.is_some() {
                let cell = crate::accessor_prelude::own_cell_expr(
                    "smelt_result",
                    &crate::record_cell::cell_type(name, type_args),
                );
                held = format!(
                    "::std::cell::RefCell::borrow_mut(&{cell}).{}",
                    context.names().field_text(mir, field.name)
                );
                &held
            } else {
                &place
            };
            assigns.push(format!(
                "if let Some(smelt_live) = {} {{ {slot} = smelt_live; }} else {{",
                getter.delimited()
            ));
        }
        let close = accessor.map(|_| "}".to_owned());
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
            assigns.extend(close);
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
        let store = if view_accessors.is_none() && context.cell_fields().holds(class, field.name) {
            let stored = (field.name, &*converted);
            crate::record_cell::store(mir, context, class, "smelt_result.0", stored)
        } else {
            format!("{place} = {converted};")
        };
        assigns.push(format!(
            "if let Some(smelt_field) = {read} {{ {frame}{store} }}{absent}"
        ));
        assigns.extend(close);
    }
    writer.line("/// Recover this reference record from an erased value: the live instance");
    writer.line("/// when the value is an erasure of one, else a fresh object rebuilt from it.");
    writer.block(
        format!("impl{impl_generics} SmeltFromUnknown for {name}{type_args}"),
        |impl_writer| {
            impl_writer.line("const HOLDS_RECORD: bool = true;");
            let members = crate::emitter::record_coercion::builtin_member_keys(mir, fields);
            if members.is_none() {
                crate::emitter::record_coercion::write_refusal(impl_writer, context);
            }
            impl_writer.block("fn smelt_from_unknown(value: SmeltUnknown) -> Self", |fn_writer| {
                let carried = crate::emitter::python_value::takes_back_carried_text(context.demand());
                if !carried.is_empty() {
                    fn_writer.line(carried);
                }
                if let Some(keys) = members {
                    let source = crate::emitter::record_coercion::record_source_expr(context, name, "&value", &keys);
                    fn_writer.line(format!("let smelt_object = {source};"));
                } else {
                    fn_writer.line(format!("let SmeltUnknown::Object(smelt_object) = value else {{ smelt_throw_not_a_record({name:?}, &value) }};"));
                }
                fn_writer.line("if let Some(origin) = smelt_object.smelt_origin::<Self>() { return origin; }");
                // A polymorphic handle also takes back an erased instance of a
                // subclass, as the same object (`crate::class_polymorphism`).
                for SubclassOrigin { handle: subclass, upcast, is_checked } in subclass_origins {
                    // A generic view target is recovered at arguments only the
                    // running program knows (`crate::structural_views`).
                    let answer = if *is_checked || (view_accessors.is_some() && !type_args.is_empty()) {
                        format!("let smelt_view: Box<dyn ::std::any::Any> = Box::new({upcast}); if let Ok(smelt_view) = smelt_view.downcast::<Self>() {{ return *smelt_view; }}")
                    } else {
                        format!("return {upcast};")
                    };
                    fn_writer.line(format!(
                        "if let Some(smelt_subclass_origin) = smelt_object.smelt_origin::<{subclass}>() {{ {answer} }}"
                    ));
                }
                let open = context.is_self_holding_record(class).then_some(OpenRecord {
                    context,
                    class,
                    record_type: "Self",
                    object: "smelt_object",
                    adopts,
                });
                if let Some(opened) = &open {
                    fn_writer.line(format!("let smelt_open = match {} {{ Err(smelt_met) => return smelt_met, Ok(smelt_open) => smelt_open }};", opened.open_text()));
                }
                fn_writer.line("let smelt_result = Self::default();");
                if asks_whole {
                    fn_writer.line(format!("let mut {WHOLE} = true;"));
                }
                for assign in &assigns {
                    fn_writer.line(assign);
                }
                if let Some(opened) = &open {
                    let fill = opened.fill_text("smelt_lent", "smelt_cell");
                    let cell = if lends_opaque_cell(context, class) {
                        format!("if let Ok(smelt_cell) = smelt_result.0.clone().smelt_any().downcast::<{record_cell}>() {{ {fill} }}", record_cell = crate::record_cell::cell_type(name, type_args))
                    } else {
                        opened.fill_text("smelt_lent", "smelt_result.0")
                    };
                    fn_writer.line(format!("let smelt_result = if let Some(smelt_lent) = smelt_open.lent() {{ {cell} smelt_lent }} else {{ smelt_result }};"));
                }
                if let Some(kept) = kept_strays(mir, context, class, "smelt_result", "&smelt_object") {
                    fn_writer.line(kept);
                }
                if let Some(opened) = &open {
                    if asks_whole {
                        let apart = OpenRecord { adopts: false, ..*opened };
                        fn_writer.line(format!(
                            "if {WHOLE} {{ {} }} else {{ {} }}",
                            opened.close_text("smelt_result"),
                            apart.close_text("smelt_result")
                        ));
                    } else {
                        fn_writer.line(opened.close_text("smelt_result"));
                    }
                } else if asks_whole {
                    fn_writer.line(format!(
                        "if {WHOLE} {{ smelt_object.smelt_adopt(&smelt_result); }}"
                    ));
                } else if adopts {
                    fn_writer.line("smelt_object.smelt_adopt(&smelt_result);");
                }
                fn_writer.line("smelt_result");
            });
        },
    );
    Ok(())
}
