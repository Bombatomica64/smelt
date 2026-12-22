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
    clippy::manual_let_else,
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
        clippy::match_wild_err_arm,
        clippy::panic,
        reason = "codegen tests keep fixture setup compact and fail fast on invalid test inputs"
    )
)]

use smelt_mir::Mir;

mod accessor_prelude;
mod argument_lists;
pub(crate) mod base_init;
mod bigint_prelude;
pub(crate) mod bound_traits;
pub(crate) mod class_getter_slots;
pub(crate) mod class_identity;
pub(crate) mod class_polymorphism;
pub(crate) mod class_proto;
pub(crate) mod class_widening;
pub(crate) mod classes;
pub(crate) mod classify;
pub(crate) mod closure_frame;
mod console_inspect_prelude;
mod contract;
mod crate_builder;
mod crate_writer;
pub(crate) mod cycle_collection;
pub(crate) mod deep_equality;
pub(crate) mod deps;
mod derive_impls;
pub(crate) mod dict_adoption;
mod emitter;
mod erased_list_alias;
mod error;
pub(crate) mod function_identity;
mod gates;
pub(crate) mod generic_bindings;
pub(crate) mod generic_elision;
pub(crate) mod generic_inspection;
pub(crate) mod generic_lifting;
pub(crate) mod globals;
mod implicit_generics;
pub(crate) mod json_extras;
pub(crate) mod json_typed;
pub(crate) mod lazy_view;
pub(crate) mod list_links;
pub(crate) mod loose_equality;
mod module_map;
pub(crate) mod names;
mod options;
mod presence_storage;
mod program_types;
mod py_int;
pub(crate) mod reachable_types;
pub(crate) mod reference_origin;
mod reference_storage;
mod reflection_prelude;
pub(crate) mod runtime_demand;
pub(crate) mod runtime_prelude;
mod runtime_symbols_check;
pub mod rust;
pub(crate) mod startup;
pub(crate) mod static_receiver;
pub(crate) mod stdlib;
pub(crate) mod structural_views;
pub(crate) mod test_plan;
pub(crate) mod thrown;
pub(crate) mod type_substitution;
mod typed_array_prelude;
pub(crate) mod union_storage;

pub use argument_lists::settle_argument_lists;
pub use class_getter_slots::settle_class_getter_slots;
pub use contract::{
    MODULE_SOURCE_HEADER, NULLISH_UNKNOWN_OR_UNDEFINED_FN, OPTIONAL_UNKNOWN_OR_UNDEFINED_FN,
    PRELUDE_END_MARKER, RECORD_ADAPTER_HELPER_PREFIX, RECORD_CONVERSION_HELPER_PREFIX,
    WIDENED_VIEW_MARKERS,
};
pub use crate_builder::{emit_source, emit_source_with_allocator};
pub use crate_writer::{emit_crate, emit_crate_with_modules, emit_crate_with_modules_reporting};
pub use emitter::call_attribution::{
    CallAttribution, CallAttributions, CallKind, CallTarget, Cause, CauseStage, Implementation,
    ImplementationKind, Slot, TypeArgument, TypeView,
};
pub use emitter::typedness::{KindCounts, Typedness, TypednessCounts, TypednessMeasurement};
/// Prelude helpers that alias an erased generic list into another erased slot.
///
/// The SmeltUnknown report classifies their call sites as a boundary; see
/// `erased_list_alias` for why.
pub use erased_list_alias::{ERASED_GENERIC_ARRAY_ALIAS_FN, ERASED_GENERIC_LIST_ALIAS_FN};
pub use error::EmitError;
pub(crate) use error::{compact_index, id_index};
pub use implicit_generics::settle_implicit_generics;
pub use names::reserved::is_rust_keyword;
pub use options::{
    CrateKind, EmitOptions, GeneratedAllocator, PackageMetadata, ReleaseProfile, RustEdition,
};

/// Measure how much of optimized MIR reaches Rust typed.
///
/// Counts values, property reads and calls, each concrete, generic or erased,
/// per source file. Uses the emitter's own type rendering so it matches the
/// generated crate; see `emitter::typedness`.
pub fn measure_typedness(mir: &Mir) -> Result<TypednessMeasurement, EmitError> {
    let settled_mir = settled(mir)?;
    emitter::typedness::measure(&settled_mir)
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
    // Asking how a call would be instantiated can intern a type the program
    // does not spell, which emission would then find: work on a copy.
    let settled_mir = settled(mir)?.into_owned();
    emitter::call_attribution::attribute(&settled_mir, erasures)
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
    let settled_mir = settled(mir)?;
    Ok(emitter::vec_list_locals_by_function(&settled_mir))
}

/// `mir` ready for emission: its implicit type parameters and argument lists
/// settled (`implicit_generics`) and its class getter slots stored as
/// accessors (`class_getter_slots`). Borrowed when the transpiler already
/// settled them (`settle_implicit_generics`, `settle_argument_lists`,
/// `settle_class_getter_slots`), a settled copy otherwise, so codegen's own
/// callers emit the same program.
///
/// # Errors
///
/// Propagates an [`EmitError`] from the argument-list settle pass.
pub(crate) fn settled(mir: &Mir) -> Result<std::borrow::Cow<'_, Mir>, EmitError> {
    Ok(match implicit_generics::settled(mir)? {
        std::borrow::Cow::Borrowed(implicit) => class_getter_slots::settled(implicit),
        std::borrow::Cow::Owned(mut copy) => {
            settle_class_getter_slots(&mut copy);
            std::borrow::Cow::Owned(copy)
        }
    })
}

/// Tests for the code generator.
#[cfg(test)]
mod tests;
