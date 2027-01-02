//! Whole-program facts decided once, before any module is lowered.
//!
//! Some lowering choices depend on what the WHOLE program does, not on the
//! module being lowered: whether anything can write an arrow-valued class
//! field (decision F, [`own_method_fields`]) and whether anything observes a
//! type-only brand's members (decision G, [`type_only_brands`]), and whether a
//! subclass computes an abstract property ([`abstract_members`]), and whether an object
//! seen through an interface can be a class ([`class_statics`]), and whether a
//! class declares a private name of its base ([`private_names`]), and whether it gives an
//! error class without a constructor the options of `Error` ([`error_options`]). Each scans
//! every TypeScript source of the crate with the checker's facts; both read
//! the program's class declarations ([`classes`]).

mod abstract_members;
mod class_statics;
mod classes;
mod error_options;
mod own_method_fields;
mod private_names;
mod type_only_brands;

pub use abstract_members::{AbstractMembers, analyze_abstract_members};
pub use class_statics::{ClassObjects, analyze_class_objects};
#[expect(
    clippy::redundant_pub_crate,
    reason = "the lowering reads it; `pub` here would be an unreachable_pub"
)]
pub(crate) use classes::private_names as declared_private_names;
pub use error_options::{ErrorOptions, analyze_error_options};
pub use own_method_fields::{OwnMethodFields, analyze_own_method_fields};
pub use private_names::{PrivateNames, analyze_private_names};
pub use type_only_brands::{TypeOnlyBrands, analyze_type_only_brands};
