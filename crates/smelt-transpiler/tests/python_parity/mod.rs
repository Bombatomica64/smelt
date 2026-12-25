//! Python parity tests, one module per feature.
//!
//! A new test goes into the module of its feature, or into a new module here.
//! Tests appended to the end of `python_parity_tests.rs` on two branches merge
//! into each other without a conflict; two modules do not.

mod bool_in_an_int;
mod changed_lists;
mod class_attribute_defaults;
mod collection_walks;
mod container_text;
mod control_flow;
mod dynamic_values;
mod early_references;
mod float_dict_keys;
mod float_text;
mod function_identity;
mod generic_callables;
mod generic_union_containers;
mod immutable_containers;
mod init_on_the_instance;
mod instance_tests;
mod int_in_a_float;
mod list_copies;
mod literal_types;
mod loops;
mod method_arguments;
mod module_values;
mod operand_order;
mod printed_text;
mod subclass_slots;
mod super_members;
mod text_appends;
mod text_walks;
mod tuple_keys;
mod tuple_loops;
mod type_parameter_text;
mod union_type_arguments;
mod unset_attributes;
mod value_positions;
