//! Python parity tests, one module per feature.
//!
//! A new test goes into the module of its feature, or into a new module here.
//! Tests appended to the end of `python_parity_tests.rs` on two branches merge
//! into each other without a conflict; two modules do not.

mod dynamic_values;
mod function_identity;
mod generic_callables;
mod generic_union_containers;
mod instance_tests;
mod list_fill_capacity;
mod literal_types;
mod loops;
mod subclass_slots;
mod union_type_arguments;
mod value_positions;
