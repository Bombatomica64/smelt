//! Whole-program MIR analyses that run after core HIR-to-MIR lowering.
//!
//! These passes operate over already-lowered MIR and are kept separate from
//! expression lowering so ABI and capture invariants have a narrow home.
//!
//! Closure-specific analyses (escape analysis and throwing-closure type
//! widening) live in [`super::closures`], which owns the closure ABI end to
//! end. This module hosts the general function-throwing propagation in
//! [`throwing`], whose `can_throw` results the closure widening consumes, as well
//! as the [`generic_records`] pass.

pub(super) mod abstract_class_unions;
mod checked_reads;
pub(super) mod erased_reads;
pub(super) mod frozen_writes;
pub(super) mod generic_records;
pub(super) mod inherited_types;
mod kept_reads;
pub(super) mod list_checks;
mod map_entries;
pub(super) mod null_checks;
pub(super) mod number_sums;
pub(super) mod shown_values;
pub(super) mod spread_reads;
pub(super) mod tested_keys;
pub(super) mod throwing;
pub(super) mod unbound_bindings;
pub(super) mod unset_fields;
pub(super) mod walk_checks;
pub(super) mod wide_reads;

pub use kept_reads::read_kept_values;
pub use map_entries::sets_entries_untyped;
pub use wide_reads::KeptValues;
