//! Code generator for emitting Rust source code from the MIR.
//!
//! This crate provides functionality to transform a MIR (Middle Intermediate Representation)
//! into valid Rust source code, including struct definitions and function implementations.

#![expect(
    clippy::doc_markdown,
    reason = "codegen docs mention generated language tokens that are not fully marked up yet"
)]
#![expect(
    clippy::missing_errors_doc,
    reason = "public codegen entrypoint docs need a focused polish pass"
)]
#![expect(
    clippy::type_complexity,
    reason = "control-flow pattern recognizers currently return structured tuples"
)]
#![expect(
    clippy::format_push_string,
    reason = "Rust code emission is still written as direct string assembly"
)]
#![expect(
    clippy::too_many_arguments,
    reason = "structured codegen emitters pass explicit control-flow context"
)]
#![expect(
    clippy::too_many_lines,
    reason = "what stays long is one op table or one ordered rule list, which reads worse in pieces"
)]
#![expect(
    clippy::literal_string_with_formatting_args,
    reason = "generated Rust format strings intentionally contain braces"
)]
#![expect(
    clippy::unused_self,
    reason = "helper methods stay on the emitter for future shared state"
)]
#![expect(
    clippy::needless_pass_by_value,
    reason = "type lookup helpers accept owned HIR type values for call-site readability"
)]
#![expect(
    clippy::missing_const_for_fn,
    reason = "const qualification buys nothing here: emitter helpers only run at build time"
)]
#![expect(
    clippy::needless_pass_by_ref_mut,
    reason = "emitter entrypoints reserve mutability for incremental generation state"
)]
#![expect(
    clippy::match_same_arms,
    clippy::needless_question_mark,
    clippy::option_if_let_else,
    clippy::unnested_or_patterns,
    clippy::unnecessary_wraps,
    reason = "emission keeps one explicit branch per source case, which combinator rewrites would hide"
)]
#![cfg_attr(
    test,
    expect(
        clippy::manual_let_else,
        clippy::match_wild_err_arm,
        clippy::panic,
        reason = "codegen tests keep fixture setup compact and fail fast on invalid test inputs"
    )
)]

use smelt_mir::Mir;

pub(crate) mod absent_properties;
mod accessor_prelude;
mod added_properties;
mod argument_lists;
mod avx2;
pub(crate) mod base_init;
mod bigint_prelude;
pub(crate) mod bound_traits;
pub(crate) mod claimed_params;
pub(crate) mod class_equality;
pub(crate) mod class_getter_slots;
pub(crate) mod class_identity;
pub(crate) mod class_keys;
pub(crate) mod class_observation;
pub(crate) mod class_polymorphism;
pub(crate) mod class_proto;
pub(crate) mod class_upcasts;
pub(crate) mod class_widening;
pub(crate) mod classes;
pub(crate) mod classify;
pub(crate) mod closure_frame;
pub(crate) mod columns;
mod console_inspect_prelude;
mod constant_tables;
mod container_classes;
mod contract;
mod crate_builder;
mod crate_writer;
pub(crate) mod cycle_collection;
mod dataclass_equality;
mod declared_values;
pub(crate) mod deep_equality;
pub(crate) mod deps;
mod derive_impls;
pub(crate) mod destination_instances;
pub(crate) mod dict_adoption;
mod emitter;
mod enum_writer;
mod erased_list_alias;
mod error;
pub(crate) mod foreign_dictionaries;
mod function_arguments;
pub(crate) mod function_identity;
mod gates;
pub(crate) mod generic_bindings;
pub(crate) mod generic_elision;
pub(crate) mod generic_inspection;
pub(crate) mod generic_lifting;
mod given_values;
pub(crate) mod globals;
mod growing_instances;
mod implicit_generics;
pub(crate) mod int_enums;
pub(crate) mod item_use;
pub(crate) mod js_order;
pub(crate) mod json_extras;
pub(crate) mod json_typed;
pub(crate) mod lazy_view;
pub(crate) mod list_links;
pub(crate) mod loose_equality;
mod map_key_params;
pub(crate) mod missing_elements;
pub(crate) mod missing_flow;
mod module_map;
pub(crate) mod names;
pub(crate) mod new_objects;
mod object_text;
mod options;
mod packed_calls;
mod param_bounds;
pub(crate) mod param_scopes;
mod parted_containers;
pub(crate) mod place_types;
mod prepared;
mod presence_storage;
mod program_types;
pub(crate) mod protocol_objects;
mod py_int;
mod python_callables;
pub(crate) mod reachable_types;
mod record_cell;
pub(crate) mod record_identity;
pub(crate) mod record_keys;
mod record_storage;
pub(crate) mod reference_origin;
mod reference_storage;
mod reflection_prelude;
pub(crate) mod rewritten_elements;
pub(crate) mod runtime_demand;
pub(crate) mod runtime_prelude;
mod runtime_symbols_check;
pub mod rust;
pub(crate) mod self_holding;
pub(crate) mod shared_arms;
pub(crate) mod startup;
pub(crate) mod static_receiver;
pub(crate) mod stdlib;
mod stored_callables;
mod stored_params;
mod stored_shapes;
pub(crate) mod stray_storage;
pub(crate) mod structural_views;
pub(crate) mod test_plan;
pub(crate) mod thrown;
pub(crate) mod type_param_uses;
pub(crate) mod type_substitution;
mod typed_array_prelude;
pub(crate) mod union_arm_fit;
pub(crate) mod union_instances;
pub(crate) mod union_storage;
pub(crate) mod untyped_builds;
pub(crate) mod untyped_fields;
pub(crate) mod untyped_names;
pub(crate) mod untyped_records;
mod variant_enums;
pub(crate) mod view_retarget;
mod viewed_handles;

pub use argument_lists::settle_argument_lists;
pub use class_getter_slots::settle_class_getter_slots;
pub use columns::RefusedColumns;
pub use contract::{
    MODULE_SOURCE_HEADER, NULLISH_UNKNOWN_OR_UNDEFINED_FN, OPTIONAL_UNKNOWN_OR_UNDEFINED_FN,
    PRELUDE_END_MARKER, PYTHON_TESTED_READ_FN, PYTHON_VALUE_FROM_ERASED_FN,
    PYTHON_VALUE_INTO_ERASED_FN, PYTHON_VALUE_INTO_JS_FN, PYTHON_VALUE_READ_FN,
    PYTHON_VALUE_STORE_FN, PYTHON_VALUE_TYPE, RECORD_ADAPTER_HELPER_PREFIX,
    RECORD_CONVERSION_HELPER_PREFIX, RECORD_VIEW_HELPER_PREFIX, VALUE_ERASURE_HELPER_PREFIX,
    WIDENED_VIEW_MARKERS,
};
pub use crate_builder::{emit_program_source, emit_source, emit_source_with_allocator};
pub use crate_writer::{emit_crate, emit_crate_with_modules, emit_crate_with_modules_reporting};
pub use declared_values::settle_declared_values;
pub use destination_instances::settle_destination_instances;
pub use emitter::call_attribution::{
    CallAttribution, CallAttributions, CallKind, CallTarget, Cause, CauseStage,
    DestinationArgument, Implementation, ImplementationKind, Slot, StatedArgument, TypeArgument,
    TypeView,
};
pub use emitter::class_receivers::settle_class_receivers;
pub use emitter::erasure_view::{
    ErasedUse, ErasureView, LossStage, Lowered, Origin, PlannedSignature, UseKind,
};
pub use emitter::typedness::{KindCounts, Typedness, TypednessCounts, TypednessMeasurement};
/// Prelude helpers that alias an erased generic list into another erased slot.
///
/// The SmeltUnknown report classifies their call sites as a boundary; see
/// `erased_list_alias` for why.
pub use erased_list_alias::{ERASED_GENERIC_ARRAY_ALIAS_FN, ERASED_GENERIC_LIST_ALIAS_FN};
pub use error::EmitError;
pub(crate) use error::{compact_index, id_index};
pub use function_arguments::settle_function_arguments;
pub use implicit_generics::settle_implicit_generics;
pub use names::reserved::is_rust_keyword;
pub use options::{
    CrateKind, EmitOptions, GeneratedAllocator, PackageMetadata, ReleaseProfile, RustEdition,
};

pub use parted_containers::parted_classes;
pub use prepared::{
    OpenRecords, PlannedMir, PreparedProgram, SettledProgram, open_records, with_facts_of,
};
pub use runtime_prelude::runtimes_by_need;

/// Measure how much of optimized MIR reaches Rust typed.
///
/// Counts values, property reads and calls, each concrete, generic or erased,
/// per source file. Uses the emitter's own type rendering so it matches the
/// generated crate; see `emitter::typedness`.
///
/// # Errors
///
/// Propagates an [`EmitError`] from settling or rendering `mir`.
pub fn measure_typedness(mir: &Mir) -> Result<TypednessMeasurement, EmitError> {
    let settled = SettledProgram::of(mir)?;
    settled.prepare()?.measure_typedness()
}

/// Explain every call of optimized MIR: how typed its destination is, how
/// typed the implementation it enters is, and the first reason for each loss.
///
/// The calls [`measure_typedness`] counts carry the class it counts them
/// under, so the two reconcile. `erasures` are the decisions recorded before
/// emission (`smelt_hir::Crate::erasures` and the settle passes' records). See
/// `emitter::call_attribution`.
///
/// # Errors
///
/// Propagates an [`EmitError`] from settling or rendering `mir`.
pub fn attribute_calls(
    mir: &Mir,
    erasures: &[smelt_hir::ErasureRecord],
) -> Result<CallAttributions, EmitError> {
    let settled = SettledProgram::of(mir)?;
    settled.prepare()?.attribute_calls(erasures)
}

/// Per function, the list locals the Rust backend emits as a plain `Vec<T>`
/// rather than a shared `SmeltList<T>` (see `emitter::vec_list_locals`).
///
/// # Errors
///
/// Propagates an [`EmitError`] from settling `mir` for emission.
pub fn vec_list_locals(
    mir: &Mir,
) -> Result<
    std::collections::HashMap<smelt_mir::FuncId, std::collections::HashSet<smelt_mir::LocalId>>,
    EmitError,
> {
    let settled = SettledProgram::of(mir)?;
    let has_strays = settled.planned_views().views.has_wider_names();
    Ok(emitter::vec_list_locals_by_function(
        settled.mir(),
        has_strays,
    ))
}

/// The classes whose instances the Rust backend emits as handles: every holder of
/// one sees a write through it.
///
/// # Errors
///
/// Propagates an [`EmitError`] from settling `mir` for emission.
pub fn handle_classes(
    mir: &Mir,
) -> Result<std::collections::HashSet<smelt_hir::Symbol>, EmitError> {
    let settled = SettledProgram::of(mir)?;
    Ok(
        classify::reference_classes(settled.mir(), &settled.planned_views().views)
            .into_iter()
            .collect(),
    )
}

/// Tests for the code generator.
#[cfg(test)]
mod tests;
