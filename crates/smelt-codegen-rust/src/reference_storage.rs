//! Storage of reference records: the handle newtype over an `Rc` of the record's cell
//! (`crate::record_cell`), its inner record and the impls that keep identity on the handle.
#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible items are shared with the crate root and the emitter shards"
)]

use crate::rust::RustExpr;
use std::collections::{HashMap, HashSet};

use smelt_mir::{Mir, MirFunction};

use crate::classes::{
    InheritedStaticSlot, NominalStorage, class_impl_generics_text, class_name_text,
    class_type_args_text, class_type_params_text, effective_class_fields, effective_class_methods,
    inherited_static_slots, materialized_static_value, type_holds_function,
};
use crate::derive_impls::{
    emit_debug_impl_for_storage_type, emit_default_impl_for_storage_type,
    trait_where_clause_for_field_types,
};
use crate::emitter::record_absence::listed_param;
use crate::emitter::record_coercion::record_field_unknown_expr;
use crate::emitter::{self, EmitContext, FunctionEmitter};
use crate::rust::CodeWriter;
use crate::type_substitution::TypeSubstitution;
use crate::{EmitError, class_proto, classes, reference_origin};

/// Whether the handle type of the record `record` has a `Drop`: a handle that
/// releases a candidate root of the cycle collector, or keeps the closures of its
/// object alive. Rust moves no field out of such a value.
pub(crate) fn handle_has_drop(mir: &Mir, context: &EmitContext, record: smelt_hir::Symbol) -> bool {
    context.cycle_plan().is_root(record)
        || context.weak_receivers().has_weak_fields(record)
        || emitter::weak_receiver::holds_others_closures(mir, context, record)
}

/// Emit storage for a reference class as a handle newtype over an `Rc` of its cell.
///
/// A reference class `Name` becomes a thin handle `struct Name(Rc<NameShared>)`
/// whose fields live in the cell (`crate::record_cell`). Identity lives only in the
/// wrapper, so:
/// - `Clone` is hand-written as `Rc::clone` — a clone shares the SAME cell, which
///   is JavaScript reference-identity and the fix for the silent "mutate a
///   throwaway clone" miscompile;
/// - `Default`/`Debug` delegate through the cell;
/// - `IntoSmeltUnknown` (only when the crate crosses a dynamic boundary) borrows
///   the cell and projects the public fields into an object.
///
/// The cell carries the same concrete field types the value struct would
/// have used, so field access stays strongly typed; only identity concentrates
/// in the outer `Rc`.
pub(crate) fn emit_reference_class_storage(
    writer: &mut CodeWriter,
    mir: &Mir,
    context: &EmitContext,
    class: &smelt_mir::MirClass,
    needs_unknown: bool,
) -> Result<(), EmitError> {
    emit_reference_record_storage(
        writer,
        mir,
        context,
        &ReferenceRecordShape {
            name: class_name_text(context, class)?,
            type_params: class_type_params_text(mir, context, class)?,
            type_args: class_type_args_text(mir, context, class)?,
            impl_generics: class_impl_generics_text(mir, context, class)?,
            fields: effective_class_fields(mir, class),
            // A subclass statics frame flattens its base frame's static
            // fields as storage it never reads (its inherited statics are
            // accessors delegating to the base frame), so its erasure
            // projects only the statics it declares itself.
            // A method's callable slot is storage, not an own property: the
            // method is a prototype member (`__smelt_proto_entries`), so the
            // erased projection leaves it out, as the inline erasure does.
            projected_fields: if class.statics_of.is_some() {
                class.fields.clone()
            } else {
                let slots = classes::own_virtual_slot_names(mir, class);
                effective_class_fields(mir, class)
                    .into_iter()
                    .filter(|field| !slots.contains(&field.name))
                    .collect()
            },
            inherited_statics: inherited_static_slots(mir, class),
            static_fields: &class.static_fields,
            type_param_names: class.type_params.iter().map(|param| param.name).collect(),
            declared_name: class.name,
            has_proto_entries: class_proto::class_has_proto_entries(mir, context, class),
            has_field_setter: field_setter_host(mir, context, class).is_some(),
            layout: crate::class_polymorphism::class_layout(mir, context, class)?,
        },
        needs_unknown,
    )
}

/// Everything the reference (handle) representation needs about one record type.
///
/// A reference record is emitted identically whether the source spelled it as a
/// `class` or as an object *shape* (an `interface`, or an inline object type
/// literal lowered to a synthetic one). Both are JavaScript objects, so both need the same handle newtype
/// when a field is written after construction; only where the pieces come from
/// differs, which is what this struct hides.
pub(crate) struct ReferenceRecordShape<'a> {
    /// Generated Rust type name.
    pub(crate) name: String,
    /// Declaration-site generic list, e.g. `<T>`; empty when non-generic.
    pub(crate) type_params: String,
    /// Use-site generic list, e.g. `<T>`; empty when non-generic.
    pub(crate) type_args: String,
    /// `impl` generic list including bounds.
    pub(crate) impl_generics: String,
    /// Stored fields, heritage included, in declaration order.
    pub(crate) fields: Vec<smelt_mir::MirField>,
    /// The fields its erasure projects as own properties: [`Self::fields`],
    /// except for a statics frame (see `emit_reference_class_storage`).
    pub(crate) projected_fields: Vec<smelt_mir::MirField>,
    /// A subclass statics frame's inherited statics: its erasure projects
    /// each one the subclass has written as an own property, as JavaScript
    /// makes a write through the subclass an own property of it.
    pub(crate) inherited_statics: Vec<InheritedStaticSlot>,
    /// Materialized class-level fields; always empty for a shape.
    pub(crate) static_fields: &'a [smelt_mir::MirStaticField],
    /// Generic parameter symbols, for the lexical type-parameter scope.
    ///
    /// This is the FULL declared list: an elided parameter stays in lexical
    /// scope so a stray occurrence renders its name and fails loudly with
    /// `cannot find type`, rather than silently erasing to `SmeltUnknown`.
    /// What the emitted Rust declares is [`Self::declared_name`]'s carried
    /// subset (see `crate::generic_elision`).
    pub(crate) type_param_names: Vec<smelt_hir::Symbol>,
    /// Name symbol of the declaring class or interface, for the elision map.
    pub(crate) declared_name: smelt_hir::Symbol,
    /// Whether the type emits `__smelt_proto_entries` (see [`crate::class_proto`]).
    ///
    /// Only a `class` has method bodies to bind; an object *shape* has none, so
    /// it is always `false` there.
    pub(crate) has_proto_entries: bool,
    /// Whether the type emits the erased-view write-through setter (see
    /// `emitter::view_write_through`); always `false` for a shape.
    pub(crate) has_field_setter: bool,
    /// The polymorphic layout of a class in a polymorphic hierarchy (see
    /// [`crate::class_polymorphism`]); `None` for a shape and for every other
    /// class.
    pub(crate) layout: Option<crate::class_polymorphism::ClassLayout>,
}

/// Emit the handle newtype, inner record, and identity impls for one record type.
pub(crate) fn emit_reference_record_storage(
    writer: &mut CodeWriter,
    mir: &Mir,
    context: &EmitContext,
    shape: &ReferenceRecordShape<'_>,
    needs_unknown: bool,
) -> Result<(), EmitError> {
    let ReferenceRecordShape {
        name,
        type_params,
        type_args,
        impl_generics,
        fields,
        projected_fields,
        inherited_statics,
        static_fields,
        type_param_names,
        declared_name,
        has_proto_entries,
        has_field_setter,
        layout,
    } = shape;
    let inner_name = format!("{name}Inner");
    let polymorphic = layout.as_ref().is_some_and(|found| found.polymorphic);
    // A shape other records are viewed as: its handle holds a trait object
    // over whichever record the object was built as
    // (`crate::structural_views`).
    let view_target = layout.is_none() && context.structural_views().is_target(*declared_name);
    let wrapped_view =
        view_target && crate::structural_views::wrapped(context, *declared_name, needs_unknown);
    let nested_base_type = layout
        .as_ref()
        .and_then(|found| found.nested_base_type.clone());
    // The fields this level's inner record declares: a nested record keeps
    // its base's fields inside its base record (`crate::class_polymorphism`), and a field
    // with a `Cell` of its own is beside it (`crate::record_cell`).
    let level_fields: Vec<smelt_mir::MirField> = layout
        .as_ref()
        .map_or(fields.as_slice(), |found| found.level_fields.as_slice())
        .iter()
        .filter(|field| !context.cell_fields().holds(*declared_name, field.name))
        .cloned()
        .collect();
    // The runtime class tag (`crate::class_identity`), on a class that carries it.
    let identity = context
        .carries_class_identity(*declared_name)
        .then(|| crate::class_identity::identity_literal(mir, *declared_name));
    // The identity of the function the record was built from
    // (`crate::function_identity`).
    let function_token = context.carries_function_identity(*declared_name);
    // Fields holding a closure that captures this instance weakly
    // (`emitter::weak_receiver`): the handle exposes its cell to that capture,
    // and the erasure keeps the instance alive through those fields' values.
    let weak_fields: HashSet<smelt_hir::Symbol> = fields
        .iter()
        .filter(|field| {
            context
                .weak_receivers()
                .is_weak_field(*declared_name, field.name)
        })
        .map(|field| field.name)
        .collect();
    // The cycle collector (`crate::cycle_collection`): a plain handle on a
    // possible cycle reports its edges, and a root releases candidates.
    let collected =
        layout.is_none() && !view_target && context.cycle_plan().is_traced_record(*declared_name);
    let collected_root = collected && context.cycle_plan().is_root(*declared_name);
    let closed_view = view_target && context.structural_views().is_closed(*declared_name);
    // What the handle holds of a cell of the record itself.
    let own_cell = |cell: &str| {
        crate::structural_views::cases::held_text(context, *declared_name, *declared_name, cell)
    };
    if !weak_fields.is_empty() && closed_view {
        writer.line(emitter::weak_receiver::case_handle_impl_text(name));
    } else if !weak_fields.is_empty() {
        let cell = if polymorphic {
            format!(
                "dyn {}{type_args}",
                crate::class_polymorphism::cell_trait_name(name)
            )
        } else if view_target {
            format!(
                "dyn {}{type_args}",
                crate::structural_views::view_trait_name(name)
            )
        } else {
            crate::record_cell::cell_type(name, type_args)
        };
        writer.line(emitter::weak_receiver::handle_impl_text(
            name,
            impl_generics,
            type_args,
            &cell,
        ));
    }
    if let Some(check) = emitter::weak_receiver::drop_impl_text(
        mir,
        context,
        *declared_name,
        (name, type_params, type_args),
        collected_root,
    ) {
        writer.line(check);
        writer.blank_line();
    }
    let scoped_type_params = type_param_names.iter().copied().collect::<HashSet<_>>();
    let has_function_field = fields
        .iter()
        .any(|field| type_holds_function(mir, field.ty, NominalStorage::Opaque));
    let record_param_idents = context.type_param_elision().retain_carried(
        *declared_name,
        type_param_names
            .iter()
            .map(|param| {
                let ident = mir
                    .symbols
                    .get(*param)
                    .map(|param_name| crate::names::type_param(param_name).into_string())
                    .ok_or_else(|| EmitError::new("record type parameter has unknown symbol"))?;
                listed_param(mir, context, *declared_name, *param, ident)
            })
            .collect::<Result<Vec<_>, _>>()?,
    );
    let phantom_args = record_param_idents.join(", ");
    // The policy of a parameter's absent values is a parameter of its own.
    let viewed_param_idents: Vec<String> = record_param_idents
        .iter()
        .flat_map(|param| param.split(", ").map(str::to_owned))
        .collect();

    // The handle newtype. `#[derive(Clone)]` is intentionally NOT used: a derived
    // clone would require `Inner: Clone` and clone the cell contents. We hand-
    // write `Rc::clone` below so a clone shares identity.
    writer.line("#[allow(dead_code)]");
    if polymorphic {
        // Any instance of the class or of a subclass: one shared cell whose
        // concrete type is the constructed class (`crate::class_polymorphism`).
        writer.line(format!(
            "struct {name}{type_params}(::std::rc::Rc<dyn {}{type_args}>);",
            crate::class_polymorphism::cell_trait_name(name)
        ));
    } else if view_target {
        // Any object used as this shape: one shared cell whose concrete type
        // is the record it was built as (`crate::structural_views`).
        writer.line(format!(
            "struct {name}{type_params}({});",
            crate::structural_views::held_type_text(context, *declared_name, type_args)?
        ));
    } else {
        writer.line(format!(
            "struct {name}{type_params}(::std::rc::Rc<{}>);",
            crate::record_cell::cell_type(name, type_args)
        ));
    }

    crate::record_cell::emit_items(
        writer,
        mir,
        context,
        &crate::record_cell::Shape {
            record: *declared_name,
            name,
            generics: (type_params, type_args, impl_generics),
            scope: &scoped_type_params,
            prints: !has_function_field && type_param_names.is_empty(),
        },
        fields,
    )?;

    // The inner record. `Debug`/`Default` are derived only when the record is
    // NON-GENERIC and no callback field blocks the derives.
    //
    // A derive on a generic struct generates `impl<T: Debug> Debug` /
    // `impl<T: Default> Default` — its own bound and nothing more. That is not
    // enough whenever a field's type is another generated class, because those
    // carry the full generated bound set
    // (`Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static`, see
    // `class_impl_generics_text`). Hono's `SmartRouterInner<T>` holds a
    // `SmeltList<Router<T>>` and `NodeInner<T>` a `SmeltRecord<String, Node<T>>`,
    // so `derive(Default)` demanded `Router<T>: Default` with only `T: Default`
    // in scope: "the trait `Clone`/`Default`/`IntoSmeltUnknown`/
    // `SmeltFromUnknown` is not implemented for `T`" (H29).
    //
    // The bounds do NOT go on the struct declaration: a bounded declaration
    // propagates to every type that mentions it — starting with the handle
    // newtype whose field is `Rc<RefCell<Inner<T>>>` — and that cascade is why
    // the concrete-union emitter keeps its `pub enum` declaration bare and
    // hand-writes each impl with the bound set it needs. Same choice here, and
    // both hand-written impls already exist for the callback case.
    if !context.cell_fields().has_rest(*declared_name) {
        // Every field has a `Cell` of its own.
    } else if has_function_field || !type_params.is_empty() || identity.is_some() {
        writer.line("#[allow(dead_code)]");
        writer.block(
            format!("struct {inner_name}{type_params}"),
            |block_writer| {
                emit_reference_inner_fields(
                    block_writer,
                    mir,
                    context,
                    &level_fields,
                    nested_base_type.as_deref(),
                    &scoped_type_params,
                    &phantom_args,
                    identity.is_some(),
                    function_token,
                    *declared_name,
                );
                // A widened record's view slot (`crate::class_widening`).
                if context.is_widened_class(*declared_name) {
                    block_writer.line(format!(
                        "{}: {},",
                        crate::class_widening::VIEW_SLOT_FIELD,
                        crate::class_widening::view_slot_type(name, type_args)
                    ));
                }
            },
        );
        // Per-trait bounds. `Debug` names the struct and stops, so it needs no
        // bound at all. `Default` DOES take the full generated set
        // (`classes::GENERATED_TYPE_PARAM_BOUNDS`): its body constructs every
        // field's default explicitly, and a field default can reach another
        // generated class — Hono's `Hono_1Inner<E, S, BasePath, CurrentPath>`
        // defaults its `onError`/`notFound` slots to closures RETURNING
        // `Hono_1<E, S, BasePath, CurrentPath>`, so the body needs
        // `Hono_1: Default`, which is emitted with the full set. The
        // derive-equivalent `T: Default` cannot prove it, and no `where` clause
        // on a field's TYPE reaches it either, because the requirement comes
        // from the default EXPRESSION and not from the slot's `Rc<dyn Fn(..)>`
        // type. Since every generic item the crate emits carries the same set,
        // asking for it here cannot fail for an in-crate consumer, and a
        // parameter instantiated at a concrete generated type satisfies it by
        // construction.
        emit_default_impl_for_storage_type(
            writer,
            mir,
            context,
            Some(*declared_name),
            Some(*declared_name),
            &inner_name,
            impl_generics,
            type_args,
            &level_fields,
            &phantom_args,
            &scoped_type_params,
            identity.as_deref(),
            nested_base_type.is_some(),
            context.is_widened_class(*declared_name),
            function_token,
        )?;
        emit_debug_impl_for_storage_type(writer, &inner_name, type_params, type_args);
    } else {
        writer.line("#[derive(Debug, Default)]");
        writer.line("#[allow(dead_code)]");
        writer.block(
            format!("struct {inner_name}{type_params}"),
            |block_writer| {
                emit_reference_inner_fields(
                    block_writer,
                    mir,
                    context,
                    &level_fields,
                    nested_base_type.as_deref(),
                    &scoped_type_params,
                    &phantom_args,
                    false,
                    function_token,
                    *declared_name,
                );
            },
        );
    }

    if collected {
        writer.line(crate::cycle_collection::record_trace_impls(
            mir,
            context,
            (name, &inner_name),
            impl_generics,
            type_args,
            *declared_name,
            &level_fields,
        ));
        if collected_root && weak_fields.is_empty() {
            writer.line(crate::cycle_collection::root_drop_impl(name));
        }
    }

    // The polymorphic layout (`crate::class_polymorphism`): a nested record
    // answers its base's fields, a polymorphic class declares its cell trait,
    // and this class's concrete cell implements its own trait and every
    // polymorphic ancestor's.
    if let Some(class_layout) = layout {
        let inner_type = format!("{inner_name}{type_args}");
        if let Some(base_type) = &nested_base_type {
            writer.line(crate::class_polymorphism::deref_impls_text(
                type_params,
                &inner_type,
                base_type,
            ));
        }
        if class_layout.polymorphic {
            let Some(class) = classes::find_class(mir, *declared_name) else {
                return Err(EmitError::new("a polymorphic class is not declared"));
            };
            writer.line(crate::class_polymorphism::cell_trait_declaration(
                mir,
                context,
                class,
                type_params,
                type_args,
                needs_unknown,
            )?);
        }
        let turbofish = if type_args.is_empty() {
            String::new()
        } else {
            format!("::{type_args}")
        };
        let erase = needs_unknown.then(|| {
            format!(
                "{name}{turbofish}(self).{}()",
                crate::class_polymorphism::OWN_ERASURE_METHOD
            )
        });
        for cell_impl in &class_layout.cell_impls {
            if let Some(fields_impl) = &cell_impl.fields_impl {
                writer.line(fields_impl.clone());
            }
            writer.line(crate::class_polymorphism::cell_impl_text(
                cell_impl,
                impl_generics,
                &crate::record_cell::cell_type(name, type_args),
                &class_layout.class_name_literal,
                erase.as_deref(),
                context.is_widened_class(*declared_name),
            ));
        }
    }

    // The structural view (`crate::structural_views`): how this shape's own
    // cell and that of every record used as this shape answer it.
    if view_target {
        let field_types = fields
            .iter()
            .map(|field| {
                crate::structural_views::accessor_type_text(
                    mir,
                    context,
                    (*declared_name, field.name),
                    field.ty,
                    &scoped_type_params,
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        writer.line(crate::structural_views::view_text(
            mir,
            context,
            *declared_name,
            (fields, &field_types),
            needs_unknown,
        )?);
        if wrapped_view {
            writer.line(crate::view_retarget::items_text(
                mir,
                context,
                *declared_name,
                (fields, &field_types),
                &|field| crate::structural_views::guard_types(context, *declared_name, field),
            )?);
        }
    }
    // A widened class's converting view, per-field adapters and
    // `smelt_retarget` (`crate::class_widening`).
    if context.is_widened_class(*declared_name) {
        let Some(class) = classes::find_class(mir, *declared_name) else {
            return Err(EmitError::new("a widened class is not declared"));
        };
        let widened_fields = crate::class_widening::widened_fields(mir, context, class)?;
        let mut upcasts = Vec::new();
        let scoped: HashSet<smelt_hir::Symbol> =
            class.type_params.iter().map(|param| param.name).collect();
        for upper in crate::class_polymorphism::polymorphic_ancestors(
            mir,
            context.polymorphic_classes(),
            class.name,
        ) {
            let Some(upper_mir) = classes::find_class(mir, upper) else {
                continue;
            };
            let upper_type = context.names().type_name(upper)?.as_str().to_owned();
            upcasts.push((
                crate::class_polymorphism::upcast_method_name(&upper_type),
                upper_type,
                crate::class_polymorphism::ancestor_args_text(
                    mir, context, class.name, upper_mir, &scoped,
                )?,
            ));
        }
        let source_name = mir.symbols.get(*declared_name).unwrap_or(name);
        writer.line(crate::class_widening::widened_items_text(
            &crate::class_widening::WidenedClass {
                name,
                idents: &viewed_param_idents,
                impl_generics,
                type_args,
                source_name,
                polymorphic: layout
                    .as_ref()
                    .is_some_and(|found| !found.cell_impls.is_empty()),
                own_trait: polymorphic,
                upcasts,
                needs_unknown,
                has_proto_entries: *has_proto_entries,
                viewable: crate::class_widening::viewable_instantiations(
                    mir,
                    context,
                    *declared_name,
                )?,
            },
            &widened_fields,
        ));
    }

    // Hand-written identity `Clone`: share the SAME cell.
    writer.block(
        format!("impl{impl_generics} Clone for {name}{type_args}"),
        |impl_writer| {
            impl_writer.block("fn clone(&self) -> Self", |fn_writer| {
                fn_writer.line(format!(
                    "{name}({})",
                    crate::structural_views::cases::cloned_handle(context, *declared_name)
                ));
            });
        },
    );

    // Hand-written identity `PartialEq`: a reference class has JavaScript object
    // identity, so `==`/`===`/`toBe` compare whether two handles share the same
    // cell (`Rc::ptr_eq`), never the cell contents. A Python dataclass is the
    // exception: its generated `__eq__` compares the fields
    // (`crate::dataclass_equality`). This also avoids requiring
    // `Inner: PartialEq`, which a callback-storing inner record could not satisfy.
    let compare = |field: &smelt_mir::MirField| {
        let place = |handle: &str, guard: &str| {
            crate::record_cell::held_place(
                mir,
                context,
                *declared_name,
                (&format!("{handle}.0"), guard),
                field.name,
            )
        };
        let sides = (
            &*place("self", "smelt_left"),
            &*place("other", "smelt_right"),
        );
        crate::dataclass_equality::field_equality(mir, context, field, sides)
    };
    let asked = crate::dataclass_equality::method_equality(mir, context, *declared_name)?;
    let runs_method = asked.is_some();
    let contents = if asked.is_some() {
        asked
    } else if context.is_widened_class(*declared_name) || view_target {
        None
    } else {
        crate::dataclass_equality::contents_equality(mir, context, *declared_name, &compare)?
    };
    let compared = if contents.is_none() || runs_method {
        String::new()
    } else if polymorphic {
        crate::dataclass_equality::polymorphic_bounds(
            mir,
            context,
            *declared_name,
            &record_param_idents,
        )
    } else {
        let rust_type = |field: &smelt_mir::MirField| {
            FunctionEmitter::rust_type_with_scoped_type_params(
                mir,
                context,
                field.ty,
                &TypeSubstitution::lexical(&scoped_type_params),
            )
        };
        let compared_types = fields
            .iter()
            .map(rust_type)
            .collect::<Result<Vec<_>, _>>()?;
        trait_where_clause_for_field_types(&compared_types, "PartialEq")
    };
    writer.block(
        format!("impl{impl_generics} PartialEq for {name}{type_args}{compared}"),
        |impl_writer| {
            impl_writer.block("fn eq(&self, other: &Self) -> bool", |fn_writer| {
                if !runs_method && (context.is_widened_class(*declared_name) || wrapped_view) {
                    // A widened handle may be a placeholder over a view: the
                    // object is the cell the view roots at
                    // (`crate::class_widening`, `crate::view_retarget`).
                    fn_writer.line("::std::ptr::eq(self.smelt_identity(), other.smelt_identity())");
                } else if let Some(body) = &contents {
                    fn_writer.line(body.clone());
                } else if context.strays().stands_in(*declared_name) {
                    // One of them may stand in for the other
                    // (`crate::stray_storage::records`).
                    let cell = |handle: &str| {
                        crate::structural_views::cases::shared_cell(context, *declared_name, handle)
                    };
                    fn_writer.line(format!(
                        "smelt_record_identity(&{}) == smelt_record_identity(&{})",
                        cell("self"),
                        cell("other")
                    ));
                } else if closed_view {
                    fn_writer.line("self.0.smelt_address() == other.0.smelt_address()");
                } else if polymorphic || view_target {
                    // The address alone: a polymorphic handle's `Rc<dyn ..>`
                    // also carries a vtable, which is no part of identity.
                    fn_writer.line("::std::ptr::addr_eq(::std::rc::Rc::as_ptr(&self.0), ::std::rc::Rc::as_ptr(&other.0))");
                } else if function_token {
                    // Two records built from one function are that one
                    // function (`crate::function_identity`).
                    fn_writer.line(format!(
                        "::std::rc::Rc::ptr_eq(&self.0, &other.0) || {{ let smelt_left = self.0.borrow().{field}.key(); smelt_left.is_some() && smelt_left == other.0.borrow().{field}.key() }}",
                        field = crate::function_identity::FUNCTION_IDENTITY_FIELD
                    ));
                } else {
                    fn_writer.line("::std::rc::Rc::ptr_eq(&self.0, &other.0)");
                }
            });
        },
    );

    // A class keying a `Map` or held in a `Set` is found by identity there
    // (`classify::identity_keyed_classes`): the key equality is the identity
    // `PartialEq` above, and the hash is the cell's address, which every
    // handle equal under it shares (a widened handle compares through its
    // view's cell, so it keeps the linear scan).
    let is_member = context.is_keyed_class(*declared_name);
    if needs_unknown && is_member {
        writer.block(
            format!("impl{impl_generics} SmeltJsKeyEq for {name}{type_args}"),
            |impl_writer| {
                impl_writer.line(
                    "fn same_js_key(&self, other: &Self) -> bool { self.smelt_same_member(other) }",
                );
                let hash = crate::class_keys::key_hash_method(context);
                impl_writer.line(format!(
                    "fn js_key_hash(&self) -> Option<u64> {{ self.{hash}() }}"
                ));
            },
        );
    } else if needs_unknown
        && crate::classify::identity_keyed_classes(mir).contains(declared_name)
        && contents.is_none()
    {
        let hash = if context.is_widened_class(*declared_name) {
            "None"
        } else if wrapped_view {
            "Some(smelt_js_hash_one(&(self.smelt_identity() as usize)))"
        } else if closed_view {
            "Some(smelt_js_hash_one(&self.0.smelt_address()))"
        } else if function_token {
            // Two records built from one object are equal, so they hash as it.
            "Some(smelt_js_hash_one(&self.0.borrow()._smelt_function.key().unwrap_or(::std::rc::Rc::as_ptr(&self.0) as *const () as usize)))"
        } else {
            "Some(smelt_js_hash_one(&(::std::rc::Rc::as_ptr(&self.0) as *const () as usize)))"
        };
        writer.block(
            format!("impl{impl_generics} SmeltJsKeyEq for {name}{type_args}"),
            |impl_writer| {
                impl_writer.line("fn same_js_key(&self, other: &Self) -> bool { self == other }");
                impl_writer.line(format!("fn js_key_hash(&self) -> Option<u64> {{ {hash} }}"));
            },
        );
    }

    // `Default` wraps a defaulted inner record in a fresh cell.
    let default_cell = own_cell(&crate::record_cell::new_shared_cell(
        &crate::record_cell::default_literal(name),
    ))?;
    writer.block(
        format!("impl{impl_generics} Default for {name}{type_args}"),
        |impl_writer| {
            impl_writer.block("fn default() -> Self", |fn_writer| {
                fn_writer.line(format!("{name}({default_cell})"));
            });
        },
    );

    // `Debug` delegates through the cell to the inner record for a non-generic
    // class. A generic class's declared `T` bound does not include `Debug`, so a
    // delegating body would not satisfy `Inner<T>: Debug`; it falls back to a
    // non-exhaustive struct debug that needs no extra bound.
    writer.block(
        format!("impl{impl_generics} ::std::fmt::Debug for {name}{type_args}"),
        |impl_writer| {
            impl_writer.block(
                "fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result",
                |fn_writer| {
                    if view_target {
                        // The record the object was built as prints itself.
                        fn_writer.line("self.0.smelt_debug(formatter)");
                    } else if type_param_names.is_empty() {
                        fn_writer.line(
                            if layout.is_none() && context.cell_fields().splits(*declared_name) {
                                "::std::fmt::Debug::fmt(&*self.0, formatter)"
                            } else {
                                "::std::fmt::Debug::fmt(&*self.0.borrow(), formatter)"
                            },
                        );
                    } else {
                        fn_writer.line(format!(
                            "formatter.debug_struct({name:?}).finish_non_exhaustive()"
                        ));
                    }
                },
            );
        },
    );

    if !static_fields.is_empty() {
        writer.block(
            format!("impl{impl_generics} {name}{type_args}"),
            |impl_writer| {
                for field in *static_fields {
                    let field_name = context.names().field_text(mir, field.name);
                    let field_ty = FunctionEmitter::type_text_for_with_scoped_type_params(
                        mir,
                        context,
                        classes::static_accessor_ty(mir, field),
                        &TypeSubstitution::lexical(&scoped_type_params),
                    )
                    .unwrap_or_else(|_| "SmeltUnknown".to_owned());
                    // A mutable static's accessor reads its live storage; an
                    // inherited one asks its getter (`crate::classes`).
                    let value = if let Some(read) =
                        classes::inherited_static_read_text(mir, context, field)
                    {
                        RustExpr::chain(read)
                    } else {
                        field.global.map_or_else(
                            || {
                                materialized_static_value(
                                    field.value.as_ref(),
                                    mir.types.get(field.ty),
                                )
                            },
                            |global| RustExpr::chain(crate::globals::global_read_text(mir, global)),
                        )
                    };
                    impl_writer.block(
                        format!("fn __smelt_static_{field_name}() -> {field_ty}"),
                        |function_writer| function_writer.line(value),
                    );
                }
            },
        );
    }

    if needs_unknown && context.has_live_object(*declared_name) {
        let host = mir
            .functions
            .first()
            .ok_or_else(|| EmitError::new("a live record needs a function to render in"))?;
        writer.line(
            FunctionEmitter::for_record_item(mir, context, host, *declared_name)?
                .live_object_impl_text(*declared_name, name)?
                .trim_end(),
        );
    }
    if needs_unknown && emitter::live_view::is_live_record(mir, context, *declared_name) {
        // A live record erases to a view of itself and is recovered from one
        // (see `emitter::live_view`).
        let live_view = &format!(
            "SmeltUnknown::Object(SmeltObject::smelt_live_view({}, self))",
            crate::function_identity::reference_object_id(context, *declared_name, "self")
        );
        if view_target {
            // The handle may hold another record's cell, which erases as that
            // record (all of its properties, its own identity): the trait
            // dispatches to the concrete cell, and this shape's own live view
            // is the inherent method its own cell's erasure calls.
            writer.block(
                format!("impl{impl_generics} IntoSmeltUnknown for {name}{type_args}"),
                |impl_writer| {
                    impl_writer.line(format!(
                        "fn into_smelt_unknown(self) -> SmeltUnknown {{ {}.into_smelt_unknown_as_concrete() }}",
                        crate::structural_views::cases::held_by(mir, context, *declared_name, &RustExpr::bound("self")).tight()
                    ));
                    write_member_identity(impl_writer, mir, context, *declared_name);
                },
            );
            writer.block(
                format!("impl{impl_generics} {name}{type_args}"),
                |impl_writer| {
                    impl_writer.line("#[allow(dead_code)]");
                    impl_writer.block(
                        format!(
                            "fn {}(self) -> SmeltUnknown",
                            crate::structural_views::OWN_ERASURE_METHOD
                        ),
                        |fn_writer| fn_writer.line(live_view),
                    );
                },
            );
        } else {
            writer.block(
                format!("impl{impl_generics} IntoSmeltUnknown for {name}{type_args}"),
                |impl_writer| {
                    impl_writer.block("fn into_smelt_unknown(self) -> SmeltUnknown", |fn_writer| {
                        if !polymorphic && context.is_widened_class(*declared_name) {
                            fn_writer.line(
                                "if let Some(smelt_view) = self.smelt_view() { return smelt_view.smelt_erase(); }",
                            );
                        }
                        fn_writer.line(live_view);
                    });
                    write_member_identity(impl_writer, mir, context, *declared_name);
                    // `JSON.stringify` of the record writes its fields from
                    // its cell while its shape is closed (`crate::json_typed`).
                    if impl_generics.is_empty()
                        && let Some(method) = crate::json_typed::record_write_method(
                            mir,
                            context,
                            *declared_name,
                            crate::json_typed::JsonRecordStorage::Live,
                        )
                    {
                        for line in method.lines() {
                            impl_writer.line(line);
                        }
                    }
                },
            );
        }
        let mut subclass_origins = match (layout, classes::find_class(mir, *declared_name)) {
            (Some(class_layout), Some(class)) if class_layout.polymorphic => {
                crate::class_polymorphism::subclass_origins(mir, context, class)?
            }
            // A view target takes back the erased record it was a view of.
            _ if view_target => {
                crate::structural_views::implementor_origins(mir, context, *declared_name)?
            }
            _ => Vec::new(),
        };
        // A widened class takes back every instantiation the program names,
        // as the same object (`crate::class_widening`).
        if context.is_widened_class(*declared_name)
            && let Some(class) = classes::find_class(mir, *declared_name)
        {
            subclass_origins.extend(crate::class_widening::instantiation_origins(
                mir, context, class, "Self",
            )?);
        }
        reference_origin::emit_reference_from_smelt_unknown_impl(
            writer,
            mir,
            context,
            name,
            impl_generics,
            type_args,
            fields,
            &subclass_origins,
            true,
            view_target
                .then(|| {
                    crate::structural_views::accessor_names(mir, context, *declared_name, fields)
                })
                .as_ref(),
            *declared_name,
            &scoped_type_params,
        )?;
    } else if needs_unknown {
        let view_accessors = view_target
            .then(|| crate::structural_views::accessor_names(mir, context, *declared_name, fields));
        emit_reference_class_into_smelt_unknown_impl(
            writer,
            mir,
            context,
            *declared_name,
            name,
            impl_generics,
            type_args,
            projected_fields,
            inherited_statics,
            &weak_fields,
            *has_proto_entries,
            *has_field_setter,
            *has_field_setter
                && emitter::view_write_through::has_live_callable_fields(
                    mir,
                    context.program_reads_this(),
                    fields,
                ),
            polymorphic,
            view_accessors.as_ref(),
            &scoped_type_params,
        )?;
        // The inbound half restores the live handle (see `reference_origin`).
        let mut subclass_origins = match (layout, classes::find_class(mir, *declared_name)) {
            (Some(class_layout), Some(class)) if class_layout.polymorphic => {
                crate::class_polymorphism::subclass_origins(mir, context, class)?
            }
            _ if view_target => {
                crate::structural_views::implementor_origins(mir, context, *declared_name)?
            }
            _ => Vec::new(),
        };
        // A widened class takes back every instantiation the program names,
        // as the same object (`crate::class_widening`).
        if context.is_widened_class(*declared_name)
            && let Some(class) = classes::find_class(mir, *declared_name)
        {
            subclass_origins.extend(crate::class_widening::instantiation_origins(
                mir, context, class, "Self",
            )?);
        }
        reference_origin::emit_reference_from_smelt_unknown_impl(
            writer,
            mir,
            context,
            name,
            impl_generics,
            type_args,
            fields,
            &subclass_origins,
            false,
            view_accessors.as_ref(),
            *declared_name,
            &scoped_type_params,
        )?;
    }
    writer.blank_line();
    Ok(())
}

/// The function whose emitter renders a reference class's erased-view field
/// setter (see `emitter::view_write_through`), when the class gets one.
///
/// Any function of the class works — the setter only needs the class's type
/// parameters in its render scope — so the constructor is used, falling back
/// to the first method. `None` when the program has no erased property write
/// (the machinery is pay-for-use), when the class is not a reference class
/// (a by-value instance has no identity for a view to stand for), or when the
/// class has no function at all.
pub(crate) fn field_setter_host<'mir>(
    mir: &'mir Mir,
    context: &EmitContext,
    class: &smelt_mir::MirClass,
) -> Option<&'mir MirFunction> {
    // A live class is written through its view itself
    // (`emitter::live_view::live_classes`).
    if !context.erased_view_write_through()
        || !context.is_reference_class(class.name)
        || context.is_live_class(class.name)
    {
        return None;
    }
    class
        .constructor
        .into_iter()
        .chain(effective_class_methods(mir, class))
        .find_map(|function| mir.functions.get(usize::try_from(function.0).ok()?))
}

/// Emit the field lines of a reference class's inner record.
fn emit_reference_inner_fields(
    block_writer: &mut CodeWriter,
    mir: &Mir,
    context: &EmitContext,
    fields: &[smelt_mir::MirField],
    nested_base_type: Option<&str>,
    scoped_type_params: &HashSet<smelt_hir::Symbol>,
    phantom_args: &str,
    identity: bool,
    function_token: bool,
    declared_name: smelt_hir::Symbol,
) {
    // A nested record holds its base's record first
    // (`crate::class_polymorphism`).
    if let Some(base_type) = nested_base_type {
        block_writer.line(format!(
            "{}: {base_type},",
            crate::class_polymorphism::BASE_FIELD
        ));
    }
    for field in fields {
        let field_name = context.names().field(mir, field.name).into_string();
        // A field stored with its presence (`crate::presence_storage`).
        let presence = crate::presence_storage::is_presence_field(mir, declared_name, field.name);
        let value_ty = if presence {
            crate::presence_storage::stored_value_type(mir, field.ty)
        } else {
            field.ty
        };
        let value_ty_text = FunctionEmitter::type_text_for_with_scoped_type_params(
            mir,
            context,
            value_ty,
            &TypeSubstitution::lexical(scoped_type_params),
        )
        .unwrap_or_else(|_| "SmeltUnknown".to_owned());
        let field_ty = if presence {
            crate::presence_storage::storage_type_text(&value_ty_text)
        } else if crate::accessor_prelude::is_accessor_field(mir, declared_name, field.name) {
            // A getter-backed field (`crate::accessor_prelude`).
            crate::accessor_prelude::storage_type_text(&value_ty_text)
        } else {
            value_ty_text
        };
        block_writer.line(format!("{field_name}: {field_ty},"));
    }
    if !phantom_args.is_empty() {
        block_writer.line(format!(
            "_smelt_phantom: ::std::marker::PhantomData<({phantom_args})>,"
        ));
    }
    if identity {
        block_writer.line(crate::class_identity::field_declaration(false));
    }
    if function_token {
        block_writer.line(crate::function_identity::field_declaration(false));
    }
}

/// Writes how an instance compares and hashes as a member of a `Set`: by the
/// object it is.
///
/// The trait's own methods answer the same through an erased object built for
/// each instance compared. A widened class keeps them: the object is its
/// view's. So does a class compared by contents. A Python class that is a key
/// has the ones of its `__eq__` and `__hash__` (`crate::class_keys`).
fn write_member_identity(
    writer: &mut CodeWriter,
    mir: &Mir,
    context: &EmitContext,
    class: smelt_hir::Symbol,
) {
    // Its own object names a handle that shows no other one.
    if context
        .demand()
        .has(crate::runtime_demand::Need::ObjectIntegrity)
        && !context.is_widened_class(class)
    {
        writer.line(format!(
            "fn smelt_integrity_id(&self) -> Option<usize> {{ Some({}) }}",
            crate::function_identity::reference_object_id(context, class, "self")
        ));
    }
    if context.is_widened_class(class)
        || !crate::classify::identity_keyed_classes(mir).contains(&class)
        || context.is_keyed_class(class)
        || crate::dataclass_equality::may_compare_contents(mir, context, class)
    {
        return;
    }
    let own = crate::function_identity::reference_object_id(context, class, "self");
    let others = crate::function_identity::reference_object_id(context, class, "other");
    writer.line(format!(
        "fn smelt_same_member(&self, other: &Self) -> bool {{ let (smelt_own, smelt_other) = ({own}, {others}); smelt_own == smelt_other }}"
    ));
    writer.line(format!(
        "fn smelt_member_hash_key(&self) -> Option<u64> {{ Some(smelt_object_member_hash_key({own})) }}"
    ));
}

/// Emit `IntoSmeltUnknown` for a reference class by borrowing the shared cell.
///
/// Mirrors [`emit_record_into_smelt_unknown_impl`] but projects the public
/// fields out of `self.0.borrow()` rather than owned struct fields.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "each flag is an independent fact about the class the caller already holds"
)]
fn emit_reference_class_into_smelt_unknown_impl(
    writer: &mut CodeWriter,
    mir: &Mir,
    context: &EmitContext,
    class: smelt_hir::Symbol,
    name: &str,
    impl_generics: &str,
    type_args: &str,
    fields: &[smelt_mir::MirField],
    inherited_statics: &[InheritedStaticSlot],
    weak_fields: &HashSet<smelt_hir::Symbol>,
    has_proto_entries: bool,
    has_field_setter: bool,
    has_live_reads: bool,
    polymorphic: bool,
    view_accessors: Option<&HashMap<smelt_hir::Symbol, crate::structural_views::AccessorNames>>,
    scoped_type_params: &HashSet<smelt_hir::Symbol>,
) -> Result<(), EmitError> {
    let strays = context.strays().stores_any(class);
    let member_methods = crate::class_keys::member_methods(mir, context, class)?;
    let has_own_methods = classes::find_class(mir, class)
        .is_some_and(|item| class_proto::class_has_own_methods(mir, item));
    // A polymorphic handle may hold an instance of a subclass, which erases as
    // that subclass (its own fields, its own class marker): the trait impl
    // dispatches to the concrete cell, and this class's own projection becomes
    // the inherent method its own cell's `into_smelt_unknown_as_concrete` calls
    // (`crate::class_polymorphism`).
    // A view target's handle may hold another record's cell, which erases as
    // that record (`crate::structural_views`).
    let (impl_header, fn_header) = if polymorphic || view_accessors.is_some() {
        writer.block(
            format!("impl{impl_generics} IntoSmeltUnknown for {name}{type_args}"),
            |impl_writer| {
                if let Some(methods) = &member_methods {
                    impl_writer.line(methods.clone());
                }
                impl_writer.line(format!(
                        "fn into_smelt_unknown(self) -> SmeltUnknown {{ {}.into_smelt_unknown_as_concrete() }}",
                        crate::structural_views::cases::held_by(mir, context, class, &RustExpr::bound("self")).tight()
                    ));
                write_member_identity(impl_writer, mir, context, class);
            },
        );
        (
            format!("impl{impl_generics} {name}{type_args}"),
            format!(
                "fn {}(self) -> SmeltUnknown",
                if view_accessors.is_some() {
                    crate::structural_views::OWN_ERASURE_METHOD
                } else {
                    crate::class_polymorphism::PROJECTED_ERASURE_METHOD
                }
            ),
        )
    } else {
        (
            format!("impl{impl_generics} IntoSmeltUnknown for {name}{type_args}"),
            "fn into_smelt_unknown(self) -> SmeltUnknown".to_owned(),
        )
    };
    let live = match mir.functions.first() {
        Some(host) if context.is_live_class(class) => Some(
            FunctionEmitter::for_generated_item(mir, context, host, scoped_type_params.clone())?
                .live_class_erasure_text(class)?,
        ),
        _ => None,
    };
    let class_value = classes::find_class(mir, class)
        .is_some_and(|found| found.statics_of.is_some())
        .then(|| FunctionEmitter::frame_erasure_text(mir, context, class))
        .transpose()?;
    let slot_reads =
        emitter::record_coercion::slot_reads(mir, context, scoped_type_params, class, fields)?;
    let converted_accessors = emitter::record_coercion::accessor_conversions(
        mir,
        context,
        scoped_type_params,
        Some(class),
        fields,
    )?;
    let is_inherent = polymorphic || view_accessors.is_some();
    // Genuine dynamic boundary: this impl IS the typed-to-erased crossing, so
    // `smelt-unknown-report` counts its body as a boundary, not as erasure.
    writer.block(
        impl_header,
        |impl_writer| {
            if let Some(methods) = member_methods.as_ref().filter(|_| !is_inherent) {
                impl_writer.line(methods.clone());
            }
            impl_writer.block(fn_header, |fn_writer| {
                // A placeholder erases as the object it views
                // (`crate::class_widening`).
                if !polymorphic && context.is_widened_class(class) {
                    fn_writer.line(
                        "if let Some(smelt_view) = self.smelt_view() { return smelt_view.smelt_erase(); }",
                    );
                }
                if let Some(erased) = live.as_ref().or(class_value.as_ref()) {
                    fn_writer.line(erased);
                    return;
                }
                // One shared cell is one JavaScript object, so the erased id is
                // derived from the cell address rather than minted fresh; see
                // `smelt_reference_object_identity` in the prelude.
                fn_writer.line(format!(
                    "let __smelt_id = {};",
                    crate::function_identity::reference_object_id(context, class, "self")
                ));
                // The prototype members are collected BEFORE the cell is
                // borrowed: each adapter clones the handle, and taking the
                // `Ref` first would not conflict but reads worse than keeping
                // the two phases separate.
                if has_proto_entries {
                    fn_writer.line(format!(
                        "let __smelt_proto = self.{method}();",
                        method = class_proto::PROTO_ENTRIES_METHOD,
                    ));
                }
                fn_writer.line(
                    "if let Some(__smelt_open) = smelt_open_reference_view(__smelt_id) { return SmeltUnknown::Object(__smelt_open); }",
                );
                fn_writer.line(format!(
                    "let __smelt_view = {};",
                    reference_origin::with_origin_expr("SmeltObject::with_id(__smelt_id, Vec::<(String, SmeltUnknown)>::new())", &RustExpr::path("self")).delimited()
                ));
                fn_writer.line("smelt_begin_reference_view(__smelt_id, &__smelt_view);");
                let is_accessor = |field: &smelt_mir::MirField| {
                    crate::accessor_prelude::is_accessor_field(mir, class, field.name)
                };
                let keeps_getter = fields
                    .iter()
                    .any(|field| field.visibility.is_own_property() && is_accessor(field));
                // A view target reads its cell through its accessors; one a
                // view may leave a value beside (`crate::stray_storage`), or that
                // keeps a getter, reads the fields themselves.
                let own_fields = strays || keeps_getter;
                if own_fields && view_accessors.is_some() {
                    fn_writer.line(format!(
                        "let __smelt_own = {}.smelt_any().downcast::<{record_cell}>().expect(\"a record erases its own cell\");",
                        crate::structural_views::cases::cloned_handle(context, class), record_cell = crate::record_cell::cell_type(name, type_args)));
                }
                let cell_borrow = if own_fields && view_accessors.is_some() {
                    Some("__smelt_own.borrow()")
                } else if view_accessors.is_none() {
                    Some("self.0.borrow()")
                } else {
                    None
                };
                let cell = if view_accessors.is_some() { "__smelt_own" } else { "self.0" };
                let hold_cell = cell_borrow
                    .filter(|_| context.cell_fields().has_rest(class))
                    .map(|borrow| format!("let __smelt_inner = {borrow};"));
                if let Some(hold) = &hold_cell {
                    fn_writer.line(hold);
                }
                let own_accessors = view_accessors.filter(|_| !own_fields);
                fn_writer.line(
                    "let mut __smelt_entries: Vec<(String, SmeltUnknown)> = Vec::from([",
                );
                for field in fields {
                    if !field.visibility.is_own_property() {
                        continue;
                    }
                    // The erased key is the SOURCE spelling (`mir.names`), the
                    // Rust field is the sanitized one: `onRead` must read back
                    // as `"onRead"` from an erased view, not as `"on_read"`.
                    let key = mir
                        .names
                        .get(field.name)
                        .or_else(|| mir.symbols.get(field.name))
                        .unwrap_or("field");
                    // A field a subclass redeclares narrower is stored, and so
                    // read here, at its declaring level's type.
                    let stored_ty = crate::class_polymorphism::redeclared_field_storage(
                        mir,
                        context,
                        class,
                        field.name,
                    )
                    .unwrap_or(field.ty);
                    let place = match own_accessors.and_then(|names| names.get(&field.name)) {
                        Some(accessors) => format!("(*{})", accessors.read_call("self")),
                        None => crate::class_polymorphism::guard_field_place(
                            mir,
                            context,
                            class,
                            (cell, "__smelt_inner"),
                            field.name,
                            false,
                        ),
                    };
                    // An accessor stays one, which every read of the erased
                    // object runs (`crate::accessor_prelude`).
                    if let Some(conversions) = converted_accessors.get(&field.name) {
                        let property = crate::accessor_prelude::erased_property_expr(
                            &RustExpr::path(place).cloned_value(),
                            &conversions.erase,
                            crate::accessor_prelude::may_have_setter(mir, field.name)
                                .then_some(&conversions.recover),
                        );
                        fn_writer.line(format!("({key:?}.to_owned(), {}),", property.delimited()));
                        continue;
                    }
                    let presence =
                        crate::presence_storage::is_presence_field(mir, class, field.name);
                    let answered = if own_accessors.is_none()
                        && context.cell_fields().holds(class, field.name)
                    {
                        RustExpr::path(place).owned()
                    } else if presence {
                        crate::presence_storage::read_place(&RustExpr::path(place)).cloned_value()
                    } else {
                        RustExpr::path(place).cloned_value()
                    };
                    // A callback field erases to a callable that keeps the typed
                    // function as its origin, as in the value-record view.
                    let read = match slot_reads.get(&field.name) {
                        Some(adapted) => RustExpr::atom(format!(
                            "{{ let smelt_slot = {read}; {adapted} }}",
                            read = answered.delimited(),
                            adapted = adapted.delimited()
                        )),
                        None => answered,
                    };
                    let value = emitter::record_coercion::erased_function_field_expr(
                        mir,
                        context,
                        scoped_type_params,
                        &read,
                        stored_ty,
                    )
                    .map_or_else(|| record_field_unknown_expr(mir, &read, stored_ty), Ok)
                    .unwrap_or_else(|_| RustExpr::atom("SmeltUnknown::Null"));
                    // A closure capturing this instance weakly must hold it
                    // strongly once it is reachable from an erased view.
                    let value = if weak_fields.contains(&field.name) {
                        format!("smelt_keep_receiver_alive({value}, &self)", value = value.delimited())
                    } else {
                        value.into_string()
                    };
                    fn_writer.line(format!("({key:?}.to_owned(), {value}),"));
                }
                fn_writer.line("]);");
                for slot in inherited_statics {
                    let key = mir.names.get(slot.name).or_else(|| mir.symbols.get(slot.name)).unwrap_or("field");
                    let held = |field| {
                        crate::record_cell::held_place(
                            mir,
                            context,
                            class,
                            ("self.0", "__smelt_inner"),
                            field,
                        )
                    };
                    let own = held(slot.own);
                    let value = record_field_unknown_expr(
                        mir,
                        &RustExpr::path(held(slot.shadow)).cloned_value(),
                        slot.shadow_ty,
                    )
                    .unwrap_or_else(|_| RustExpr::atom("SmeltUnknown::Undefined"));
                    fn_writer.line(format!(
                        "if {own} {{ __smelt_entries.push(({key:?}.to_owned(), {value})); }}",
                        value = value.delimited()
                    ));
                }
                // As in the value-record view: an optional field holding `None`
                // has no key at all, which `Object.keys`, `in` and spread observe.
                let declared = mir.interfaces.iter().find(|interface| interface.name == class);
                for field in fields {
                    // A field stored with its presence, or as an accessor, drops its key exactly
                    // when the record lacks it.
                    if field.visibility.is_own_property()
                        && (crate::presence_storage::is_presence_field(mir, class, field.name)
                            || declared.is_some()
                                && is_accessor(field)
                                && crate::accessor_prelude::holds_undefined(mir, field.ty))
                    {
                        let key = mir.names.get(field.name).or_else(|| mir.symbols.get(field.name)).unwrap_or("field");
                        // A view target reads its cell through its accessors.
                        let storage = match own_accessors.and_then(|names| names.get(&field.name)) {
                            Some(accessors) => accessors.read_call("self"),
                            None => format!("__smelt_inner.{}", context.names().field(mir, field.name)),
                        };
                        fn_writer.line(format!(
                            "if !{storage}.is_present() {{ __smelt_entries.retain(|(smelt_key, _)| smelt_key != {key:?}); }}"
                        ));
                        continue;
                    }
                    if field.visibility.is_own_property()
                        && declared.is_some()
                        && crate::presence_storage::omits_empty(mir, class, field)
                    {
                        let key = mir.names.get(field.name).or_else(|| mir.symbols.get(field.name)).unwrap_or("field");
                        fn_writer.line(format!(
                            "__smelt_entries.retain(|(smelt_key, smelt_value)| !(smelt_key == {key:?} && matches!(smelt_value, SmeltUnknown::Undefined)));"
                        ));
                    }
                }
                if strays {
                    fn_writer.line(format!(
                        "smelt_stray_overlay({}, &mut __smelt_entries);",
                        crate::structural_views::cases::address_text(context, class, "self")
                    ));
                }
                // The class the instance was constructed as, as the inline
                // erasure (`emitter::coercion::erase`, `class_marker`) stamps
                // it: `instanceof`, `constructor` and `getPrototypeOf` of the
                // erased value read it, so the two erasure paths must agree.
                // A statics frame is the class value, not an instance.
                if let Some(found) = classes::find_class(mir, class)
                    && found.statics_of.is_none()
                {
                    let tag = if context.carries_class_identity(class) {
                        format!(
                            "__smelt_inner.{}.into()",
                            crate::class_identity::CLASS_IDENTITY_FIELD
                        )
                    } else {
                        format!(
                            "{}.into()",
                            crate::class_identity::identity_literal(mir, class)
                        )
                    };
                    fn_writer.line(format!(
                        "__smelt_entries.push(({:?}.to_owned(), SmeltUnknown::String({tag})));",
                        smelt_stdlib::runtime_symbols::markers::SMELT_CLASS
                    ));
                }
                // Own-property methods take their field's place among the
                // own keys (`class_proto::class_own_methods_method`).
                if has_own_methods {
                    fn_writer.line(format!(
                        "smelt_insert_own_methods(&mut __smelt_entries, self.{method}());",
                        method = class_proto::OWN_METHODS_METHOD,
                    ));
                }
                if has_proto_entries {
                    fn_writer.line("__smelt_entries.extend(__smelt_proto);");
                }
                // A property write through this view reaches the instance
                // (see `emitter::view_write_through`).
                if has_field_setter {
                    fn_writer.line(emitter::view_write_through::erased_view_entry_expr(&RustExpr::path("self"), "__smelt_entries", has_live_reads));
                }
                // The erased view holds the live handle, so narrowing it back
                // yields this instance (see `reference_origin`).
                fn_writer.line("smelt_finish_reference_view(__smelt_id, __smelt_view, __smelt_entries)");
            });
            if !polymorphic && view_accessors.is_none() {
                write_member_identity(impl_writer, mir, context, class);
            }
        },
    );
    Ok(())
}
