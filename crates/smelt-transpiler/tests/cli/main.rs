//! The `smelt` command-line tests: each module drives the built `smelt` binary
//! (or the library behind it) over one area of the language or the CLI.
//!
//! One test binary holds them all, one module per area: a separate binary per
//! area linked the whole transpiler (with the `ty` and TypeScript checker
//! stacks) again for each of ~26 areas. Run one area with its module path as
//! the filter:
//!
//! ```sh
//! cargo test -p smelt-transpiler --test cli hir_cli_core_tests::
//! ```
//!
//! `scripts/parity.sh cli` runs them against a `smelt` that is already built.
//!
//! The parity suites and the cross-language ones (`hir_cli_cross_language_tests`,
//! `cross_language_matrix_tests`) stay separate binaries.

#[path = "../common/mod.rs"]
mod common;

mod array_copy_cli_tests;
mod assertion_parity_tests;
mod build_profile_cli_tests;
mod call_attribution_cli_tests;
mod check_cli_tests;
mod class_hierarchy_cli_tests;
mod class_members_cli_tests;
mod columns_cli_tests;
mod deferred_index_cli_tests;
mod dynamic_semantics_cli_tests;
mod erasure_cli_tests;
mod erasure_origins_cli_tests;
mod generated_build_slot_tests;
mod generic_lifting_cli_tests;
mod hir_cli_core_tests;
mod hir_cli_typescript_tests;
mod inferred_generic_cli_tests;
mod literal_record_cli_tests;
mod name_resolution_cli_tests;
mod null_undefined_cli_tests;
mod prerequisite_gate_tests;
mod probe_diagnostics_tests;
mod project_cli_tests;
mod project_folder_cli_tests;
mod property_key_cli_tests;
mod record_view_cli_tests;
mod record_view_copies_cli_tests;
mod rendered_name_cli_tests;
mod representation_plan_cli_tests;
mod sharing_cli_tests;
mod stray_read_cli_tests;
mod stub_cli_tests;
mod ts7_parity_cli_tests;
mod type_gate_cli_tests;
mod typed_package_tests;
mod typedness_cli_tests;
mod upcast_view_cli_tests;
