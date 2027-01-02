//! TypeScript frontend for the Smelt compiler.
//!
//! This module provides parsing and lowering of TypeScript code into the Smelt HIR (High-level
//! Intermediate Representation). It handles type annotations, classes, interfaces, functions,
//! and various control flow constructs.

#![cfg_attr(not(test), deny(clippy::iter_over_hash_type))]
#![expect(
    clippy::too_many_lines,
    reason = "TypeScript lowering is still organized around large AST match functions"
)]
#![expect(
    clippy::too_many_arguments,
    reason = "class and function lowering currently pass explicit context instead of builder structs"
)]
#![expect(
    clippy::type_complexity,
    reason = "Oxc AST types are verbose and will be wrapped by local aliases in a later cleanup"
)]
#![expect(
    clippy::missing_const_for_fn,
    reason = "utility const qualification will be handled after behavior cleanup"
)]
#![expect(
    clippy::must_use_candidate,
    reason = "frontend helpers are mostly internal and will get must_use annotations in a focused pass"
)]
#![expect(
    clippy::exhaustive_structs,
    reason = "frontend diagnostics and contexts are constructed directly by workspace callers"
)]
#![expect(
    clippy::arithmetic_side_effects,
    reason = "identifier conversion walks byte offsets derived from validated string boundaries"
)]
#![expect(
    clippy::shadow_reuse,
    reason = "identifier conversion rebinds neighboring-character options while normalizing names"
)]
#![expect(
    clippy::wildcard_enum_match_arm,
    reason = "Oxc AST fallback arms intentionally group unsupported syntax for diagnostics"
)]
#![expect(
    clippy::expect_used,
    reason = "tests use parser expectations to keep fixture setup compact"
)]
#![allow(
    clippy::match_same_arms,
    clippy::unnecessary_wraps,
    reason = "lowering helpers keep Result return types for call-site uniformity while diagnostics evolve"
)]

mod asserted_targets;
mod class_copies;
mod commonjs_modules;
mod context;
mod declared_types;
mod error;
mod generator_params;
mod global_declarations;
mod global_targets;
mod host_classes;
mod ident;
mod loaded_modules;
mod lowering;
mod merged_interfaces;
mod module_graph;
mod module_references;
mod module_requests;
mod module_shapes;
mod program_facts;
mod prototype_members;
mod published_types;
mod reached_code;
mod recursive_aliases;
mod reflect_calls;
mod replaced_classes;
mod strict_code;
#[doc(hidden)]
pub mod test_support;
mod type_declarations;
mod type_imports;
mod untyped_declarations;
mod untyped_imports;
mod untyped_places;
pub use program_facts::{
    AbstractMembers, ClassObjects, ErrorOptions, OwnMethodFields, PrivateNames, TypeOnlyBrands,
    analyze_abstract_members, analyze_class_objects, analyze_error_options,
    analyze_own_method_fields, analyze_private_names, analyze_type_only_brands,
};
pub use replaced_classes::ReplacedClasses;
pub use untyped_imports::untyped_callback_parameter_spans;

pub use context::{
    BoundAccess, CloserResults, ExportTable, HirCtx, ModuleKey, ObjectConst, ObjectConstEntry,
    ObjectConstEntryValue, ObjectConstValue, OverloadSignature, QualifiedExport, project_relative,
};
pub use error::SmeltError;
pub use ident::camel_to_snake;
pub use lowering::{
    ConstCollection, ConstLiteral, DeclaredTypeName, EnumFacts, FrontendOptions,
    InterfaceHeritageRef, LoadedModule, ProgramRun, RestParam, ScannedTypeNames, SourceTrust,
    ambient_test_globals, analyze_program, declare_early_bindings, modeled_module_declarations,
    names_decorator_context, predeclare_program_types, predeclare_type_declarations_with_facts,
    predeclare_type_declarations_with_path, record_class_copies, record_loaded_modules,
    record_module_declarations, record_module_references, record_prototype_members,
    record_replaced_classes, scan_declared_type_names, scan_makes_iterators,
    scan_sets_integrity_levels, scan_written_host_globals, to_hir, to_hir_with_options,
    to_hir_with_path,
};
pub use module_graph::{AbsentError, AbsentModule, ModuleGraph, ModuleRecord};
pub use module_requests::{ModuleRequest, ReExport, scan_module_requests, scan_re_exports};
pub use published_types::published_module_text;
pub use reached_code::{ProgramModule, Reached, reached_code};

#[cfg(test)]
mod tests;
