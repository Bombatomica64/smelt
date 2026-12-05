//! Whole-program facts decided once, before any module is lowered.
//!
//! Some lowering choices depend on what the WHOLE program does, not on the
//! module being lowered: whether anything can write an arrow-valued class
//! field (decision F, [`own_method_fields`]) and whether anything observes a
//! type-only brand's members (decision G, [`type_only_brands`]). Each scans
//! every TypeScript source of the crate with the checker's facts; both read
//! the program's class declarations ([`classes`]).

mod classes;
mod own_method_fields;
mod type_only_brands;

pub use own_method_fields::{OwnMethodFields, analyze_own_method_fields};
pub use type_only_brands::{TypeOnlyBrands, analyze_type_only_brands};
