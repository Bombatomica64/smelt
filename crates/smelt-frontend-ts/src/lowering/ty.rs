//! Type-system lowering: TS type annotations, generic type parameters, and
//! interface/heritage field lookup.

mod annotations;
mod assignability;
pub(in crate::lowering) mod bound_access;
mod callable_members;
pub(in crate::lowering) mod callable_params;
pub(in crate::lowering) mod computed_key_symbols;
mod conditional_types;
mod decode_facts;
pub(in crate::lowering) mod deferred_index;
pub(in crate::lowering) mod element_params;
pub(in crate::lowering) mod generics;
mod interface_lookup;
pub(in crate::lowering) mod primitive_params;

pub(in crate::lowering) use annotations::OpenIntersection;
